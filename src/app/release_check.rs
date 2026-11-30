//! Read-only update discovery for published Windows Setup releases.
use crate::transport::winhttp_get::{self, Proxy, Request};
use serde::Deserialize;
use std::time::{Duration, Instant};

const REPO: &str = "https://github.com/376east/prismestra";
const BODY_LIMIT: usize = 512 * 1024;
const DEADLINE: Duration = Duration::from_secs(8);
const PAGE_SIZE: usize = 10;
const MAX_PAGES: usize = 4;
const REQUEST: Request<'static> = Request {
    agent: "Prismestra/release-check",
    host: "api.github.com",
    port: 443,
    path: "/repos/376east/prismestra/releases",
    secure: true,
    proxy: Proxy::Automatic,
    headers: "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
    max_body: BODY_LIMIT,
    io_timeout_ms: 2_000,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Version([u16; 3]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InstalledVersion {
    version: Version,
    revision: u16,
}

fn number(text: &str) -> Option<u16> {
    if text.is_empty()
        || !text.bytes().all(|b| b.is_ascii_digit())
        || (text.len() > 1 && text.starts_with('0'))
    {
        return None;
    }
    text.parse().ok()
}

fn core(text: &str) -> Option<[u16; 3]> {
    let mut parts = text.split('.');
    let core = [
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    ];
    parts.next().is_none().then_some(core)
}

impl InstalledVersion {
    pub(crate) fn from_setup(text: &str) -> Option<Self> {
        let (base, revision) = text.rsplit_once('.')?;
        Some(Self {
            version: Version(core(base)?),
            revision: number(revision)?,
        })
    }

    pub(crate) fn identifier(self) -> String {
        if self.revision == 0 {
            return self.version.tag();
        }
        let [major, minor, patch] = self.version.0;
        format!("{major}.{minor}.{patch}.{}", self.revision)
    }
}

impl Version {
    pub(crate) fn from_tag(text: &str) -> Option<Self> {
        Some(Self(core(text.strip_prefix('v')?)?))
    }

    pub(crate) fn tag(self) -> String {
        let [major, minor, patch] = self.0;
        format!("v{major}.{minor}.{patch}")
    }

    pub(crate) fn page(self) -> String {
        format!("{REPO}/releases/tag/{}", self.tag())
    }

    pub(crate) fn is_update_for(self, current: InstalledVersion) -> bool {
        // Published installers use revision zero. With the same core version
        // they cannot upgrade any installed revision.
        self.0 > current.version.0
    }

    fn setup_asset(self) -> String {
        let [major, minor, patch] = self.0;
        format!("Prismestra-Setup-{major}.{minor}.{patch}.0-x64.exe")
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ResultState {
    Available(Version),
    NoNewer,
    Unavailable,
}

fn eligible_releases(releases: Vec<Release>) -> impl Iterator<Item = Version> {
    releases.into_iter().filter_map(|release| {
        let version = Version::from_tag(&release.tag_name)?;
        if release.draft || release.prerelease || release.html_url != version.page() {
            return None;
        }
        let name = version.setup_asset();
        let mut assets = release.assets.iter().filter(|asset| asset.name == name);
        let asset = assets.next()?;
        if assets.next().is_some() || asset.state != "uploaded" || asset.size == 0 {
            return None;
        }
        let digest = asset.digest.as_deref()?.strip_prefix("sha256:")?;
        (digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())).then_some(version)
    })
}

fn check_with(
    current: InstalledVersion,
    mut fetch: impl FnMut(&Request<'_>, Instant) -> Result<Vec<u8>, winhttp_get::Error>,
) -> ResultState {
    let deadline = Instant::now() + DEADLINE;
    let mut newest: Option<Version> = None;
    for page in 1..=MAX_PAGES {
        if Instant::now() >= deadline {
            return ResultState::Unavailable;
        }
        let path = format!("{}?per_page={PAGE_SIZE}&page={page}", REQUEST.path);
        let request = Request {
            path: &path,
            ..REQUEST
        };
        let Ok(body) = fetch(&request, deadline) else {
            return ResultState::Unavailable;
        };
        if Instant::now() >= deadline || body.len() > BODY_LIMIT {
            return ResultState::Unavailable;
        }
        let Ok(releases) = serde_json::from_slice::<Vec<Release>>(&body) else {
            return ResultState::Unavailable;
        };
        if releases.len() > PAGE_SIZE {
            return ResultState::Unavailable;
        }
        let exhausted = releases.len() < PAGE_SIZE;
        for version in eligible_releases(releases) {
            if newest.is_none_or(|item| version.0 > item.0) {
                newest = Some(version);
            }
        }
        if exhausted {
            break;
        }
    }
    match newest {
        Some(version) if version.is_update_for(current) => ResultState::Available(version),
        Some(_) => ResultState::NoNewer,
        None => ResultState::Unavailable,
    }
}

pub(crate) fn check(current: InstalledVersion) -> ResultState {
    check_with(current, |request, deadline| {
        winhttp_get::get(request, deadline, &mut || false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn release(tag: &str) -> Value {
        let version = Version::from_tag(tag).unwrap();
        json!({
            "tag_name": tag,
            "html_url": version.page(),
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": version.setup_asset(),
                "state": "uploaded",
                "size": 1,
                "digest": format!("sha256:{}", "a".repeat(64)),
            }]
        })
    }

    fn check_fixture(current: &str, values: Vec<Value>) -> ResultState {
        check_with(
            InstalledVersion::from_setup(current).unwrap(),
            |request, deadline| {
                assert_eq!(request.host, "api.github.com");
                assert!(request.secure && request.port == 443);
                assert_eq!(request.proxy, Proxy::Automatic);
                assert_eq!(
                    request.path,
                    "/repos/376east/prismestra/releases?per_page=10&page=1"
                );
                assert!(deadline > Instant::now());
                Ok(serde_json::to_vec(&values).unwrap())
            },
        )
    }

    #[test]
    fn setup_and_tag_follow_the_numeric_release_contract() {
        assert_eq!(
            InstalledVersion::from_setup("0.1.0.7")
                .unwrap()
                .identifier(),
            "0.1.0.7"
        );
        assert_eq!(
            InstalledVersion::from_setup("1.2.3.0")
                .unwrap()
                .identifier(),
            "v1.2.3"
        );
        assert_eq!(
            Version::from_tag("v1.2.3").unwrap().setup_asset(),
            "Prismestra-Setup-1.2.3.0-x64.exe"
        );
        for invalid in [
            "v01.1.0",
            "v0.1.0-rc.1",
            "v0.1.0.1",
            "v0.1.0+build",
            "v0.1.65536",
            "v0.1.0/../release",
        ] {
            assert!(Version::from_tag(invalid).is_none(), "{invalid}");
        }
        assert!(InstalledVersion::from_setup("0.1.0.07").is_none());
    }

    #[test]
    fn selects_the_highest_newer_windows_release_numerically() {
        assert_eq!(
            check_fixture(
                "0.1.7.0",
                vec![release("v0.1.9"), release("v0.1.10"), release("v0.1.6"),]
            ),
            ResultState::Available(Version::from_tag("v0.1.10").unwrap())
        );
        assert_eq!(
            check_fixture("0.1.7.0", vec![release("v0.1.6"), release("v0.1.7")]),
            ResultState::NoNewer
        );
    }

    #[test]
    fn finds_release_on_the_next_page_after_ten_drafts() {
        let mut draft = release("v3.0.0");
        draft["draft"] = json!(true);
        let drafts = vec![draft; 10];
        let mut calls = Vec::new();
        let result = check_with(
            InstalledVersion::from_setup("1.0.0.0").unwrap(),
            |request, deadline| {
                assert_eq!(request.host, "api.github.com");
                assert!(request.secure && request.port == 443);
                assert_eq!(request.proxy, Proxy::Automatic);
                calls.push((request.path.to_owned(), deadline));
                let page = match request.path {
                    "/repos/376east/prismestra/releases?per_page=10&page=1" => drafts.clone(),
                    "/repos/376east/prismestra/releases?per_page=10&page=2" => {
                        vec![release("v1.0.0"), release("v2.0.0")]
                    }
                    _ => panic!("unexpected page {}", request.path),
                };
                Ok(serde_json::to_vec(&page).unwrap())
            },
        );
        assert_eq!(
            result,
            ResultState::Available(Version::from_tag("v2.0.0").unwrap())
        );
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, calls[1].1);
    }

    #[test]
    fn offers_a_release_with_a_higher_core_than_the_installed_setup() {
        let stable = Version::from_tag("v0.2.0").unwrap();
        assert_eq!(
            check_fixture("0.1.0.30", vec![release("v0.1.0"), release("v0.2.0")]),
            ResultState::Available(stable)
        );
        assert_eq!(
            check_fixture("0.3.0.1", vec![release("v0.2.0")]),
            ResultState::NoNewer
        );
        assert_eq!(
            check_fixture("0.2.0.1", vec![release("v0.2.0")]),
            ResultState::NoNewer
        );
    }

    #[test]
    fn caps_the_number_of_requests_when_every_page_is_full() {
        let mut draft = release("v3.0.0");
        draft["draft"] = json!(true);
        let full_page = vec![draft; 10];
        let body = serde_json::to_vec(&full_page).unwrap();
        let mut paths = Vec::new();
        let result = check_with(
            InstalledVersion::from_setup("2.0.0.0").unwrap(),
            |request, _| {
                paths.push(request.path.to_owned());
                Ok(body.clone())
            },
        );
        assert_eq!(result, ResultState::Unavailable);
        assert_eq!(
            paths,
            [1, 2, 3, 4]
                .map(|n| format!("/repos/376east/prismestra/releases?per_page=10&page={n}"))
        );
    }

    #[test]
    fn refuses_drafts_prereleases_external_links_and_bad_assets() {
        let mut external = release("v0.1.10");
        external["html_url"] = json!("https://example.test/Setup.exe");
        let mut draft = release("v0.1.10");
        draft["draft"] = json!(true);
        let mut unfinished = release("v0.1.10");
        unfinished["assets"][0]["state"] = json!("new");
        let mut no_digest = release("v0.1.10");
        no_digest["assets"][0]["digest"] = json!("sha256:bad");
        let mut prerelease = release("v0.1.10");
        prerelease["prerelease"] = json!(true);
        let mut wrong_revision = release("v0.1.10");
        wrong_revision["assets"][0]["name"] = json!("Prismestra-Setup-0.1.10.1-x64.exe");
        assert_eq!(
            check_fixture(
                "0.1.7.0",
                vec![
                    external,
                    draft,
                    unfinished,
                    no_digest,
                    prerelease,
                    wrong_revision,
                ]
            ),
            ResultState::Unavailable
        );
    }

    #[test]
    fn network_errors_deadlines_and_invalid_json_are_unavailable() {
        let current = InstalledVersion::from_setup("0.1.7.0").unwrap();
        for error in [
            winhttp_get::Error::WinHttp(12007),
            winhttp_get::Error::Deadline,
            winhttp_get::Error::Http(302),
        ] {
            assert_eq!(
                check_with(current, |_, _| Err(error)),
                ResultState::Unavailable
            );
        }
        assert_eq!(
            check_with(current, |_, _| Ok(b"not JSON".to_vec())),
            ResultState::Unavailable
        );
        assert_eq!(
            check_with(current, |_, _| Ok(vec![0; BODY_LIMIT + 1])),
            ResultState::Unavailable
        );
    }
}
