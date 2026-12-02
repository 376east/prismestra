"""Publish the exact candidate approved for a protected Stable tag."""

from datetime import datetime, timezone
import hashlib
from http.client import HTTPException
import json
import re
import shutil
import subprocess
import time
from urllib.parse import quote, urlsplit
from urllib.request import HTTPRedirectHandler, build_opener

from component_archive import json_object, sha256
from release_minimum import baseline
from stable_candidate_provenance import positive_id, verify_provenance
from stable_release_record import (
    BUILD_SCOPE, OBJECT_ID, PAYLOAD_DIGESTS, REPOSITORY, STABLE_TAG, confirm_tag_binding, matches, read_record, version_for_tag,
)
from verify_candidate import RECEIPT, SHA256, payload_names, unpack, verify


ROUTE = f"repos/{REPOSITORY}"
RELEASES = f"{ROUTE}/releases"


class GitHub:
    def __init__(self, cwd, env):
        self.cwd = cwd
        self.env = env

    def run(self, *args):
        result = subprocess.run(["gh", *args], cwd=self.cwd, env=self.env, stdout=subprocess.PIPE, check=True)
        return result.stdout.decode("utf-8")

    def api(self, route, *args):
        return self.run("api", "--hostname", "github.com", route, *args)

    def obj(self, route, *args):
        return json_object(self.api(route, *args))

    def releases(self):
        pages = json.loads(self.api(f"{RELEASES}?per_page=100", "--paginate", "--slurp"))
        if (not isinstance(pages, list) or not all(isinstance(page, list) for page in pages)
                or not all(isinstance(release, dict) for page in pages for release in page)):
            raise ValueError("Could not read the public release versions.")
        return [release for page in pages for release in page]

    def download_artifact(self, route, archive):
        with archive.open("xb") as stream:
            subprocess.run(["gh", "api", "--hostname", "github.com", f"{route}/zip"],
                           cwd=self.cwd, env=self.env, stdout=stream, check=True)


class DirectDownload(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def download_reserve(url, path):
    try:
        uri = urlsplit(url)
        host = uri.hostname or ""
        address = host.rstrip(".").lower()
        if (uri.scheme != "https" or uri.port not in (443, None) or uri.username is not None or "#" in url
                or not matches(r"[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?\.?", host)
                or address.split(".")[-1].isdigit() or address in ("localhost", "loopback")
                or matches(r"(?:0x[0-9a-f]+|[0-9]+)(?:\.(?:0x[0-9a-f]+|[0-9]+)){0,3}", address)
                or any(ord(char) <= 32 or ord(char) == 127 for char in url) or "\\" in uri.netloc):
            raise ValueError
    except ValueError:
        raise ValueError("Expected a protected direct HTTPS reserve URL.") from None
    try:
        with build_opener(DirectDownload).open(url, timeout=480) as source, path.open("xb") as destination:
            shutil.copyfileobj(source, destination)
    except (OSError, ValueError, HTTPException):
        raise ValueError("Could not download the protected reserve ZIP.") from None


def checked_payload(directory, candidate, *, verified=None):
    if verified is None:
        verified = verify(directory, candidate["commit"], candidate["sums_sha256"], candidate["installer_version"])
    if any(verified[key] != candidate[field] for field, key in PAYLOAD_DIGESTS.items()):
        raise ValueError("Publication payload differs from the protected candidate.")
    with (directory / RECEIPT).open("rb") as stream:
        data = stream.read((64 << 10) + 1)
    if len(data) > 64 << 10 or verified["BuildReceiptSha256"] != hashlib.sha256(data).hexdigest():
        raise ValueError("Build receipt changed after candidate verification.")
    receipt = json_object(data)
    if candidate["scope"] == BUILD_SCOPE:
        if "release_minimum" in receipt:
            raise ValueError("The Stable build receipt contains release minimum evidence.")
        return
    evidence = receipt.get("release_minimum")
    pins = {field: candidate[field] for field in ("commit", "installer_version", "baseline_setup_sha256",
                                                "setup_sha256", "offline_setup_sha256", "sources_sha256")}
    reports = ("light_report_sha256", "offline_report_sha256", "upgrade_report_sha256")
    if (not isinstance(evidence, dict) or set(evidence) != {*pins, *reports}
            or any(evidence[field] != expected for field, expected in pins.items())
            or any(not matches(SHA256, evidence[field]) for field in reports)):
        raise ValueError("Release minimum evidence in the candidate archive differs from the receipt.")
    normalized = {field: evidence[field] for field in (*pins, *reports)}
    digest = hashlib.sha256(json.dumps(normalized, separators=(",", ":")).encode("utf-8")).hexdigest()
    if digest != candidate["release_minimum_sha256"]:
        raise ValueError("Release minimum evidence in the candidate archive differs from the receipt.")


def public_release(data):
    return data.get("draft") is False and data.get("prerelease") is False


def empty_starter(asset):
    return (asset.get("state") == "starter" and positive_id(asset.get("id"))
            and type(asset.get("size")) is int and asset["size"] == 0 and asset.get("digest") in (None, ""))


class StableRelease:
    def __init__(self, github, tag, commit, tag_object, record_path, checkout, env):
        self.github = github
        self.tag = tag
        self.commit = commit
        self.tag_object = tag_object
        self.record_path = record_path
        self.checkout = checkout
        self.env = env
        self.pin = baseline()
        self.version = version_for_tag(tag)
        self.title = f"Prismestra {tag[1:]}"

    def release_id(self, *, published=False):
        rows = [row for row in self.github.releases()
                if row.get("tag_name") == self.tag and (not published or public_release(row))]
        if len(rows) > 1 or any(not positive_id(row.get("id")) for row in rows):
            raise ValueError("Could not identify a unique release for this tag.")
        return rows[0]["id"] if rows else None

    def current_record(self):
        record, data = read_record(self.record_path, self.tag, self.commit, self.tag_object, self.pin["sha256"])
        if data != self.record_bytes:
            raise ValueError("The protected record changed during publication.")
        return record

    def live_tag(self):
        if self.github.obj(f"{ROUTE}/git/ref/tags/{self.tag}").get("object", {}).get("sha") != self.tag_object:
            raise ValueError("The live release tag differs from the expected tag object.")

    def live_master(self, *args):
        commit = self.github.obj(f"{ROUTE}/git/ref/heads/master", *args).get("object", {}).get("sha")
        if not matches(OBJECT_ID, commit):
            raise ValueError("Could not verify the live master ref.")
        return commit

    def verify_tag(self, *, replay=False):
        if not replay:
            ref = f"refs/tags/{self.tag}"
            def git(*args):
                return subprocess.check_output(["git", *args], cwd=self.checkout, env=self.env,
                                               text=True).splitlines()

            if git("cat-file", "-t", ref) != ["tag"]:
                raise ValueError("The release requires an annotated tag.")
            if git("rev-parse", ref, f"{ref}^{{commit}}", "HEAD") != [self.tag_object, self.commit, self.commit]:
                raise ValueError("The checked-out commit and tag must match the release inputs.")
            master = self.live_master()
            if master != self.commit:
                compare = self.github.obj(f"{ROUTE}/compare/{self.commit}...{master}?per_page=1")
                if compare.get("status") != "ahead" or compare.get("merge_base_commit", {}).get("sha") != self.commit:
                    raise ValueError("The release commit must be reachable from master.")
            runs = self.github.obj(f"{ROUTE}/actions/workflows/windows.yml/runs"
                                   f"?branch=master&event=push&head_sha={self.commit}&per_page=1").get("workflow_runs")
            if not isinstance(runs, list) or not runs or runs[0].get("conclusion") != "success":
                raise ValueError("The exact release commit must have successful Windows CI on a master push.")
            for row in self.github.releases():
                published_tag = row.get("tag_name")
                if public_release(row) and matches(STABLE_TAG, published_tag):
                    if tuple(map(int, self.tag[1:].split("."))) <= tuple(map(int, published_tag[1:].split("."))):
                        raise ValueError(f"The release version must be newer than the already published {published_tag}.")
        self.live_tag()
        object_id = self.tag_object
        for depth in range(8 if replay else 1):
            annotation = self.github.obj(f"{ROUTE}/git/tags/{object_id}")
            if annotation.get("sha") != object_id:
                raise ValueError("The live annotated tag object differs from the expected tag.")
            if depth == 0:
                confirm_tag_binding(annotation, self.record, self.record_bytes, replay=replay)
            target = annotation.get("object", {})
            if target.get("type") == "commit" and target.get("sha") == self.commit:
                return None if replay else master
            if target.get("type") != "tag" or not matches(OBJECT_ID, target.get("sha")):
                break
            object_id = target["sha"]
        raise ValueError("The release tag does not resolve to the expected commit.")

    def confirm_publishable(self):
        self.current_record()
        stable = self.github.obj(f"{RELEASES}/latest")
        light = [asset for asset in stable.get("assets", []) if asset.get("name") == self.pin["file"]]
        if (stable.get("tag_name") != "v" + self.pin["version"].removesuffix(".0") or not public_release(stable)
                or len(light) != 1 or light[0].get("digest") != f'sha256:{self.pin["sha256"]}'
                or light[0].get("state") != "uploaded" or light[0].get("browser_download_url") != self.pin["source"]
                or light[0].get("size") != self.pin["size"]):
            raise ValueError("The live stable upgrade baseline changed. Latest must match the pinned previous release.")
        return self.verify_tag()

    def check_assets(self, data, release_id, *, draft, allow_starter=False, replay=False):
        body = data.get("body")
        state = "Draft" if draft else "Published release"
        if (not positive_id(data.get("id")) or data["id"] != release_id or data.get("tag_name") != self.tag
                or data.get("draft") is not draft or data.get("prerelease") is not False
                or data.get("name") != self.title or not isinstance(body, str)
                or re.findall(r"<!-- Prismestra release [^>\r\n]* -->", body) != [self.marker]
                or not isinstance(data.get("assets"), list)):
            raise ValueError(f"{state} does not belong to this verified tag and workflow run.")
        for label, digest in self.advertised_hashes:
            lines = re.findall(rf"(?m)^{label}: (`?)({SHA256})\1\r?$", body)
            if len(lines) != 1 or lines[0][1] != digest:
                raise ValueError(f"Release notes must advertise the exact candidate hash for {label}.")
        if not replay:
            lines = re.split(r"\r?\n", body, maxsplit=3)
            if (len(lines) < 3 or lines[1] or lines[0] not in self.setup_lines
                    or lines[2].rstrip() not in self.offline_lines):
                raise ValueError(f"{state} notes must link directly to the verified Light and Offline Setup downloads.")
        missing = dict(self.assets)
        starter = None
        for asset in data["assets"]:
            name = asset.get("name") if isinstance(asset, dict) else None
            if not isinstance(name, str) or name not in missing:
                raise ValueError(f"{state} asset does not match the verified candidate.")
            digest = missing.pop(name)
            if draft and allow_starter and asset.get("state") == "starter":
                if (starter or not empty_starter(asset)
                        or sum(str(row.get("id")) == str(asset["id"]) for row in data["assets"] if isinstance(row, dict)) != 1):
                    raise ValueError("Draft starter asset is ambiguous.")
                starter = name, asset["id"]
            elif asset.get("state") != "uploaded" or asset.get("digest") != f"sha256:{digest}":
                raise ValueError(f"{state} asset does not match the verified candidate: {name}")
        return sorted(missing), starter

    def published_url(self, data, release_id, *, replay=False):
        missing, _ = self.check_assets(data, release_id, draft=False, replay=replay)
        url = data.get("html_url")
        if missing or not isinstance(url, str) or not url.strip():
            raise ValueError("The published release is missing verified assets or its URL.")
        return url

    def publish(self, get_archive):
        published = self.release_id(published=True)
        self.record, self.record_bytes = read_record(self.record_path, self.tag, self.commit, self.tag_object,
                                                    self.pin["sha256"], replay=published is not None)
        self.verify_tag(replay=published is not None)
        candidate = self.record["candidate"]
        setup, offline, sources, *_ = payload_names(self.version)
        self.assets = {setup: candidate["setup_sha256"], offline: candidate["offline_setup_sha256"],
                       sources: candidate["sources_sha256"]}
        self.advertised_hashes = (("Setup SHA-256", self.assets[setup]), ("Offline Setup SHA-256", self.assets[offline]))
        root = f"https://github.com/{REPOSITORY}"
        downloads = f"{root}/releases/download/{self.tag}"
        old_offline = (f"Setup includes OpenRGB and downloads Microsoft WebView2 only if needed. [Offline Setup]({downloads}/{offline})"
                       " includes the full runtime. The ZIP contains the corresponding sources.")
        self.setup_lines = (
            f"**[Download Windows Setup]({downloads}/{setup})** · [Windows 10 / 11 (x64)]({root}/blob/master/docs/windows-installer.md)",
            f"**[Download Windows x64 Setup]({downloads}/{setup})** · Windows 10 version 1903 or later, or Windows 11 (x64).",
        )
        self.offline_lines = (f"[Offline Setup]({downloads}/{offline}) includes the full WebView2 Runtime.",
                              old_offline, old_offline + " The Setup is unsigned.")
        self.marker = (f'<!-- Prismestra release run {candidate["run_id"]}, commit {self.commit}, tag {self.tag_object}, '
                       f'attempt {candidate["run_attempt"]}, artifact {candidate["artifact_id"]} sha256:{candidate["artifact_sha256"]} -->')
        if published is not None:
            data = self.github.obj(f"{RELEASES}/tags/{self.tag}")
            if (not positive_id(data.get("id")) or data["id"] != published
                    or data.get("tag_name") != self.tag or not public_release(data)):
                raise ValueError("Expected an already published stable release for this tag.")
            return self.published_url(self.github.obj(f"{RELEASES}/{published}"), published, replay=True)

        archive, expires = get_archive(candidate)
        directory = self.record_path.parent / "candidate"
        directory.mkdir()
        unpack(directory, archive, candidate["artifact_sha256"], self.version)
        checked_payload(directory, candidate)
        if expires is not None and expires <= (datetime.now(timezone.utc), "0"):
            raise ValueError("Candidate artifact provenance has expired.")
        release_id = self.release_id()
        if release_id is None:
            notes = (f"{self.setup_lines[0]}\n\n{self.offline_lines[0]}\n\n"
                     f"[Changelog]({root}/blob/{self.commit}/CHANGELOG.md) · "
                     "[Device compatibility](https://376east.github.io/prismestra/devices/)\n\n"
                     "<!-- Prismestra candidate digests\n"
                     + "\n".join(f"{label}: {digest}" for label, digest in self.advertised_hashes)
                     + f"\n-->\n{self.marker}")
            self.confirm_publishable()
            self.github.run("release", "create", self.tag, "--repo", f"github.com/{REPOSITORY}",
                            "--verify-tag", "--draft", "--title", self.title, "--notes", notes)
            for delay in (0, 1, 2, 4, 8):
                if delay:
                    time.sleep(delay)
                release_id = self.release_id()
                if release_id is not None:
                    break
            if release_id is None:
                raise ValueError("The new release draft was not found.")

        route = f"{RELEASES}/{release_id}"
        def draft_assets(*, allow_starter=False):
            return self.check_assets(self.github.obj(route), release_id, draft=True, allow_starter=allow_starter)

        missing, starter = draft_assets(allow_starter=True)
        if starter:
            name, asset_id = starter
            if self.release_id() != release_id or draft_assets(allow_starter=True)[1] != starter:
                raise ValueError("The draft starter changed before recovery.")
            asset_route = f"{RELEASES}/assets/{asset_id}"
            confirmed = self.github.obj(asset_route, "--header", "Accept: application/vnd.github+json")
            if not empty_starter(confirmed) or confirmed.get("id") != asset_id or confirmed.get("name") != name:
                raise ValueError("Draft starter asset differs from its direct record.")
            self.confirm_publishable()
            self.github.api(asset_route, "--method", "DELETE")
            missing, _ = draft_assets()
        for name in missing:
            if name not in draft_assets()[0]:
                continue
            path = directory / name
            self.confirm_publishable()
            if sha256(path) != self.assets[name]:
                raise ValueError(f"Candidate asset changed before upload: {name}")
            self.github.api(f"https://uploads.github.com/{route}/assets?name={quote(name)}", "--method", "POST",
                            "--input", str(path), "--header", "Content-Type: application/octet-stream",
                            "--header", f"Content-Length: {path.stat().st_size}")

        master = self.confirm_publishable()
        if self.release_id() != release_id:
            raise ValueError("The release draft ID changed before publication.")
        if draft_assets()[0]:
            raise ValueError("The release draft is missing verified assets.")
        self.current_record()
        self.live_tag()
        if self.live_master("--header", "Cache-Control: no-cache") != master:
            raise ValueError("The live master ref changed immediately before publication.")
        reply = self.github.obj(route, "--method", "PATCH", "-F", "draft=false", "-F", "prerelease=false",
                                "-f", "make_latest=true")
        return self.published_url(reply, release_id)


def promote_candidate(checkout, env, tag, commit, tag_object, record_path, reserve_url):
    github = GitHub(checkout, env)
    def get_archive(candidate):
        archive = record_path.parent / "candidate.zip"
        if reserve_url:
            download_reserve(reserve_url, archive)
            return archive, None
        route, expires = verify_provenance(github, candidate)
        github.download_artifact(route, archive)
        return archive, expires

    return StableRelease(github, tag, commit, tag_object, record_path, checkout, env).publish(get_archive)
