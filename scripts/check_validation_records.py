"""Validate historical JSON receipts linked from project documentation."""

import json
from pathlib import Path
import re
from urllib.parse import unquote, urlsplit


LINK_DESTINATION = re.compile(r"\]\([ \t]*(?:<([^>\n]+)>|([^()\s>]+))(?=[ \t)])")


def reject_constant(value):
    raise ValueError(f"{value} is not a JSON value")


def main():
    root = Path("docs/validation").resolve()
    records = set(root.glob("*.json"))
    for path in sorted(records):
        try:
            record = json.loads(path.read_text(encoding="utf-8"), parse_constant=reject_constant)
        except ValueError as error:
            raise SystemExit(f"{path.name}: {error}") from error
        if not isinstance(record, dict):
            raise SystemExit(f"{path.name}: expected a JSON object")

    guides = sorted([*Path(".").glob("*.md"), *Path("docs").rglob("*.md")])
    for guide in guides:
        for bracketed, plain in LINK_DESTINATION.findall(guide.read_text(encoding="utf-8")):
            link = bracketed or plain
            if "validation/" not in unquote(link):
                continue
            url = urlsplit(link)
            if url.scheme or url.netloc:
                continue
            target = (guide.parent / unquote(url.path)).resolve()
            if target.parent == root and target.suffix == ".json" and target not in records:
                raise SystemExit(f"{guide}: missing validation record {link}")


if __name__ == "__main__":
    main()
