// SPDX-License-Identifier: MPL-2.0

//! A GitHub release as its REST API answers one (`GET /repos/{owner}/{repo}/releases/latest`, `…/releases/tags/{tag}`),
//! or a list of them (`…/releases`:
//! the fields read are `tag_name`, `html_url`, `draft`, `prerelease` and each asset's `name`, `size`, `state`,
//! `browser_download_url` and `digest`: `sha256:` and 64 hexadecimal digits, which GitHub computes as an asset is
//! uploaded `[W: GitHub's REST API documentation, release assets]`), and the judgement of it for one program: whether
//! it carries something newer than the program runs.
//!
//! A release may carry the previous release's programs (a release that changed nothing of them attaches the same files
//! again, under the same names): its tag is newer than the program's version, but its file is the program's own. So a
//! newer tag alone is no update: the file's SHA-256 is set beside the one the program's own release carries under the
//! same name, and the same digest means nothing new ([`judge`]). In a list ([`list`]) such a file is of the oldest
//! release that carries it ([`newest`]).

use serde::Deserialize;

use crate::version::Version;

/// A release: its version, its page, its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The tag's version (`vX.Y.Z`).
    pub version: Version,
    /// Its page on GitHub (`html_url`): its notes and its files.
    pub page: String,
    /// Its files, those uploaded whole.
    pub assets: Vec<Asset>,
}

/// A release's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    /// Its name, the same in every release.
    pub name: String,
    /// Its size, bytes.
    pub size: u64,
    /// Its SHA-256 as GitHub gives it (`digest`), where it does.
    pub sha256: Option<[u8; 32]>,
    /// Where it downloads from (`browser_download_url`).
    pub url: String,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    size: u64,
    #[serde(default)]
    state: Option<String>,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

/// A `digest` as GitHub writes it (`sha256:` and 64 hexadecimal digits, either case) as its bytes; `None` for any other
/// form.
#[must_use]
pub fn sha256_of(digest: &str) -> Option<[u8; 32]> {
    digest.strip_prefix("sha256:").and_then(ngfxe_digest::unhex::<32>)
}

/// The API's answer as a release: a published release (no draft, no pre-release) whose tag is a version; its files
/// uploaded whole.
///
/// # Errors
/// Why it is not one.
pub fn parse(json: &[u8]) -> Result<Release, String> {
    let raw: RawRelease =
        serde_json::from_slice(json).map_err(|e| format!("the release's answer does not read: {e}"))?;
    if raw.draft || raw.prerelease {
        return Err(format!("{} is a draft or a pre-release", raw.tag_name));
    }
    let version =
        Version::of_tag(&raw.tag_name).ok_or_else(|| format!("the tag {:?} is no release's (vX.Y.Z)", raw.tag_name))?;
    Ok(release(raw, version))
}

/// The API's list of releases, those a person is offered: published (no draft, no pre-release), the tag a release's,
/// `vX.Y.Z` or an app's own beside it (`android-vX.Y.Z`).
///
/// # Errors
/// Why it is not one.
pub fn list(json: &[u8]) -> Result<Vec<Release>, String> {
    let raw: Vec<RawRelease> =
        serde_json::from_slice(json).map_err(|e| format!("the releases' answer does not read: {e}"))?;
    let of = |r: RawRelease| {
        let tag = r.tag_name.strip_prefix("android-").unwrap_or(&r.tag_name);
        let version = Version::of_tag(tag).filter(Version::is_release)?;
        Some(release(r, version))
    };
    Ok(raw
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(of)
        .collect())
}

/// The release that brought the newest file named `asset` among `releases`: of those with a file of that name the one of
/// the highest version, or, where that one carries an earlier release's file again (the same SHA-256), the first that did.
#[must_use]
pub fn newest<'a>(releases: &'a [Release], asset: &str) -> Option<&'a Release> {
    let with = || releases.iter().filter_map(|r| r.asset(asset).map(|a| (r, a)));
    let (highest, file) = with().max_by(|(a, _), (b, _)| a.version.cmp(&b.version))?;
    with()
        .filter(|(_, a)| a.sha256.is_some() && a.sha256 == file.sha256)
        .map(|(r, _)| r)
        .min_by(|a, b| a.version.cmp(&b.version))
        .or(Some(highest))
}

/// `raw` as the release of `version`.
fn release(raw: RawRelease, version: Version) -> Release {
    let assets = raw
        .assets
        .into_iter()
        .filter(|a| a.state.as_deref().is_none_or(|s| s == "uploaded"))
        .map(|a| Asset {
            sha256: a.digest.as_deref().and_then(sha256_of),
            name: a.name,
            size: a.size,
            url: a.browser_download_url,
        })
        .collect();
    Release {
        version,
        page: raw.html_url,
        assets,
    }
}

impl Release {
    /// The file named `name`.
    #[must_use]
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// What the newest release holds for a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing newer than the program's version, or no file for this program in it (another system's build).
    Current,
    /// A newer release whose file is the one the program's own release carries (the same SHA-256): nothing new.
    Same,
    /// A newer release with the program's file and its SHA-256.
    Newer {
        /// The release's version.
        version: Version,
        /// Its page.
        page: String,
        /// The program's file.
        asset: Asset,
    },
    /// A newer release with no update manifest the program's keys verify, or one its file is not: no update.
    Refused {
        /// The release's version.
        version: Version,
        /// Why.
        why: String,
    },
    /// A newer release whose file has no SHA-256 to check it by (GitHub gives none): its page only. Only a release not
    /// held to its manifest ([`held_to`]) can be judged so; the updater always holds one.
    Unchecked {
        /// The release's version.
        version: Version,
        /// Its page.
        page: String,
    },
}

/// The newest release `latest` held to its signed update manifest (`crate::manifest`): the manifest's version is the
/// release's, and the program's file `asset` is the manifest's: its size, and its SHA-256, which then stands for the
/// file (GitHub's own digest, where it gives one, must be the same).
///
/// # Errors
/// Why the release is not the manifest's.
pub fn held_to(latest: &mut Release, manifest: &crate::manifest::Manifest, asset: &str) -> Result<(), String> {
    if Version::parse(&manifest.version).as_ref() != Some(&latest.version) {
        return Err(format!(
            "its update manifest is {}'s, not {}'s",
            manifest.version, latest.version
        ));
    }
    let Some(file) = latest.assets.iter_mut().find(|a| a.name == asset) else {
        return Ok(()); // no file for this program: nothing to hold
    };
    let Some((size, sha)) = manifest.file(asset) else {
        return Err(format!("its update manifest does not name {asset}"));
    };
    if file.size != size || file.sha256.is_some_and(|g| g != sha) {
        return Err(format!("{asset} is not the file its update manifest names"));
    }
    file.sha256 = Some(sha);
    Ok(())
}

/// The newest release `latest` judged for the program running `current` whose file is named `asset`;
/// `own`: the program's own release, where it was read (`None`: not asked, or none of that tag).
#[must_use]
pub fn judge(current: &Version, latest: &Release, own: Option<&Release>, asset: &str) -> Verdict {
    if latest.version <= *current {
        return Verdict::Current;
    }
    let Some(file) = latest.asset(asset) else {
        return Verdict::Current;
    };
    let Some(sha) = file.sha256 else {
        return Verdict::Unchecked {
            version: latest.version.clone(),
            page: latest.page.clone(),
        };
    };
    if own.and_then(|o| o.asset(asset)).and_then(|a| a.sha256) == Some(sha) {
        return Verdict::Same;
    }
    Verdict::Newer {
        version: latest.version.clone(),
        page: latest.page.clone(),
        asset: file.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZIP: &str = "ngfxe-windows-x64-portable.zip";
    const STUDIO_ZIP: &str = "ngfxe-fw-studio-windows-x64-portable.zip";

    fn digest(b: u8) -> String {
        format!("sha256:{}", ngfxe_digest::Hex(&[b; 32]))
    }

    /// An answer as the API gives one (its fields beyond those read left in, as GitHub sends them).
    fn answer(tag: &str, files: &[(&str, Option<String>)]) -> Vec<u8> {
        let assets: Vec<serde_json::Value> = files
            .iter()
            .map(|(name, d)| {
                serde_json::json!({
                    "url": "https://api.github.com/repos/defteame/ngfxe/releases/assets/1",
                    "id": 1,
                    "name": name,
                    "label": "",
                    "content_type": "application/zip",
                    "state": "uploaded",
                    "size": 31_200_000,
                    "digest": d,
                    "download_count": 3,
                    "browser_download_url": format!("https://github.com/defteame/ngfxe/releases/download/{tag}/{name}"),
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag,
            "name": format!("ngfxe {}", &tag[1..]),
            "html_url": format!("https://github.com/defteame/ngfxe/releases/tag/{tag}"),
            "draft": false,
            "prerelease": false,
            "assets": assets,
        }))
        .unwrap()
    }

    fn v(t: &str) -> Version {
        Version::parse(t).unwrap()
    }

    #[test]
    fn digests_read_as_github_writes_them() {
        let d = sha256_of(&digest(0xab)).unwrap();
        assert_eq!(d, [0xab; 32]);
        for bad in [
            "",
            "sha256:",
            "sha1:abcd",
            "sha256:zz",
            &format!("sha256:{}", "a".repeat(63)),
        ] {
            assert_eq!(sha256_of(bad), None, "{bad:?}");
        }
        assert_eq!(sha256_of(&format!("sha256:{}", "AB".repeat(32))), Some([0xab; 32]));
        assert_eq!(
            sha256_of(&format!("sha256:{}", "+a".repeat(32))),
            None,
            "a sign is not a digit"
        );
    }

    #[test]
    fn a_release_reads_with_its_files_and_their_digests() {
        let r = parse(&answer("v0.1.3", &[(ZIP, Some(digest(1))), (STUDIO_ZIP, None)])).unwrap();
        assert_eq!(r.version, v("0.1.3"));
        assert_eq!(r.page, "https://github.com/defteame/ngfxe/releases/tag/v0.1.3");
        assert_eq!(r.asset(ZIP).unwrap().sha256, Some([1; 32]));
        assert_eq!(r.asset(ZIP).unwrap().size, 31_200_000);
        assert!(
            r.asset(ZIP)
                .unwrap()
                .url
                .ends_with("/v0.1.3/ngfxe-windows-x64-portable.zip")
        );
        assert_eq!(r.asset(STUDIO_ZIP).unwrap().sha256, None);
        assert!(r.asset("ngfxe-windows-x64-setup.exe").is_none());
    }

    /// A file's name and its digest.
    type File<'a> = (&'a str, Option<String>);

    /// A list of releases as the API answers one.
    fn listed(all: &[(&str, &[File<'_>])]) -> Vec<serde_json::Value> {
        all.iter()
            .map(|(tag, files)| serde_json::from_slice(&answer(tag, files)).unwrap())
            .collect()
    }

    fn read(all: &[serde_json::Value]) -> Vec<Release> {
        list(&serde_json::to_vec(all).unwrap()).unwrap()
    }

    #[test]
    fn a_list_holds_the_published_releases_alone() {
        const APK: &str = "ngfxe-android.apk";
        let mut all = listed(&[
            ("v0.6.0", &[(APK, Some(digest(6)))]),
            ("v0.5.3", &[(APK, Some(digest(5)))]),
            ("nightly", &[(APK, Some(digest(4)))]),
            ("v0.5.2-rc.1", &[(APK, Some(digest(3)))]),
            ("android-v0.5.1", &[(APK, Some(digest(2)))]),
            ("v0.5.0", &[(ZIP, Some(digest(1)))]),
        ]);
        all[0]["draft"] = true.into();
        all[1]["prerelease"] = true.into();
        let read = read(&all);
        let versions: Vec<String> = read.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(versions, ["0.5.1", "0.5.0"]);
        assert_eq!(
            read[0].page,
            "https://github.com/defteame/ngfxe/releases/tag/android-v0.5.1"
        );
        assert!(list(b"{\"message\":\"API rate limit exceeded\"}").is_err());
        assert_eq!(list(b"[]"), Ok(Vec::new()));
    }

    #[test]
    fn the_newest_file_of_a_name_is_of_the_first_release_that_carries_it() {
        const APK: &str = "ngfxe-android.apk";
        let (old, new) = (Some(digest(1)), Some(digest(2)));
        let zip = (ZIP, Some(digest(9)));
        // in the order the API has them, which is not the versions'
        let all = read(&listed(&[
            ("v0.5.0", &[zip.clone(), (APK, old.clone())]),
            ("v0.5.4", std::slice::from_ref(&zip)),
            ("v0.5.3", &[zip.clone(), (APK, new.clone())]),
            ("v0.5.2", &[zip.clone(), (APK, new)]),
            ("v0.5.1", &[zip.clone(), (APK, old)]),
        ]));
        let of = |all: &[Release]| newest(all, APK).map(|r| r.version.to_string());
        assert_eq!(of(&all).as_deref(), Some("0.5.2"));
        // the older file on a newer release is no newer file
        assert_eq!(of(&[all[0].clone(), all[4].clone()]).as_deref(), Some("0.5.0"));
        assert_eq!(of(&[all[1].clone()]), None);
        // files with no SHA-256 are never one another's
        let bare = read(&listed(&[("v0.5.1", &[(APK, None)]), ("v0.5.0", &[(APK, None)])]));
        assert_eq!(of(&bare).as_deref(), Some("0.5.1"));
    }

    #[test]
    fn what_is_no_release_is_refused() {
        assert!(parse(b"{\"message\":\"Not Found\"}").is_err());
        assert!(parse(b"not json").is_err());
        assert!(parse(&answer("nightly", &[])).is_err());
        let mut pre: serde_json::Value = serde_json::from_slice(&answer("v0.2.0", &[])).unwrap();
        pre["prerelease"] = serde_json::Value::Bool(true);
        assert!(parse(&serde_json::to_vec(&pre).unwrap()).is_err());
        // a file still being uploaded is not offered
        let mut part: serde_json::Value = serde_json::from_slice(&answer("v0.2.0", &[(ZIP, Some(digest(1)))])).unwrap();
        part["assets"][0]["state"] = serde_json::Value::String("starter".to_owned());
        assert!(parse(&serde_json::to_vec(&part).unwrap()).unwrap().asset(ZIP).is_none());
    }

    #[test]
    fn each_program_takes_its_own_file() {
        let r = parse(&answer(
            "v0.1.3",
            &[(ZIP, Some(digest(1))), (STUDIO_ZIP, Some(digest(2)))],
        ))
        .unwrap();
        let app = judge(&v("0.1.2"), &r, None, ZIP);
        let studio = judge(&v("0.1.2"), &r, None, STUDIO_ZIP);
        match (app, studio) {
            (Verdict::Newer { asset: a, .. }, Verdict::Newer { asset: s, .. }) => {
                assert_eq!((a.name.as_str(), a.sha256), (ZIP, Some([1; 32])));
                assert_eq!((s.name.as_str(), s.sha256), (STUDIO_ZIP, Some([2; 32])));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_a_newer_release_with_another_file_is_an_update() {
        let latest = parse(&answer("v0.1.3", &[(ZIP, Some(digest(3)))])).unwrap();
        // the same version, or an older one: nothing
        assert_eq!(judge(&v("0.1.3"), &latest, None, ZIP), Verdict::Current);
        assert_eq!(judge(&v("0.2.0"), &latest, None, ZIP), Verdict::Current);
        // newer, its own release not read or not found: an update
        assert!(matches!(judge(&v("0.1.2"), &latest, None, ZIP), Verdict::Newer { .. }));
        // newer, but the file the program's own release carries: the previous release's programs attached again
        let own = parse(&answer("v0.1.2", &[(ZIP, Some(digest(3)))])).unwrap();
        assert_eq!(judge(&v("0.1.2"), &latest, Some(&own), ZIP), Verdict::Same);
        // newer and another file: an update
        let older = parse(&answer("v0.1.1", &[(ZIP, Some(digest(9)))])).unwrap();
        assert!(matches!(
            judge(&v("0.1.1"), &latest, Some(&older), ZIP),
            Verdict::Newer { .. }
        ));
        // no file for this program (another system's): nothing said
        assert_eq!(
            judge(&v("0.1.2"), &latest, None, "ngfxe-linux-x64-portable.zip"),
            Verdict::Current
        );
        // a file with no digest cannot be checked: its page alone
        let bare = parse(&answer("v0.1.3", &[(ZIP, None)])).unwrap();
        assert!(matches!(
            judge(&v("0.1.2"), &bare, None, ZIP),
            Verdict::Unchecked { .. }
        ));
    }
}
