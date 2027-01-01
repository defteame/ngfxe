// SPDX-License-Identifier: MPL-2.0

//! The versions of a phone with an application engine (the 7710's, the 9500's), whose memory a flash loader writes
//! (`PackageRule::loader`).
//!
//! A person knows such a phone's software by its engine's version (`05.22(07)`, `04.10.0`), and one modem's goes with
//! several of them (`2.300` with 04.03.0 and 04.10.0). A registered build's id has its modem's version
//! (`ra2-v4.55.01`), and its identity states its engine's (`BuildIdentity::WithEngine`). A build no product lists is
//! named by its engine's (`ra2-v5.22.1`, `rm12-v4.58.0`), and a version that is a registered build's engine's is that
//! build, never a second one ([`registered`]): `crate::support::unlisted_rule` gives none for it.

use alloc::format;
use alloc::string::String;

use ngfxe_desc::{Build, PackageRule, Product, SwVersion};

/// Whether a phone whose packages are read by `rule` has an application engine, by whose version its builds no product
/// lists are named.
#[must_use]
pub fn is_by_engine(rule: &PackageRule) -> bool {
    rule.loader.is_some()
}

/// The version an engine's software writes as `text`: `4.10.0`, `3.26`, `05.22(07)` (three numbers, the last in
/// brackets). `None` for another spelling.
#[must_use]
pub fn version_of(text: &str) -> Option<SwVersion> {
    let plain = text
        .strip_suffix(')')
        .map_or_else(|| text.into(), |t| t.replacen('(', ".", 1));
    let number = |t: &str| (1..=4).contains(&t.len()).then(|| t.parse::<u16>().ok()).flatten();
    let mut numbers = plain.split('.').map(number);
    let (major, minor) = (numbers.next()??, numbers.next()??);
    match (numbers.next(), numbers.next()) {
        (None, _) => Some(SwVersion::MajorMinor { major, minor }),
        (Some(patch), None) => Some(SwVersion::ShortDotted {
            major,
            minor,
            patch: patch?,
            padded: false,
        }),
        _ => None,
    }
}

/// `version` for a person, as `product`'s registered builds spell theirs: `05.22(01)` beside the 9500's `05.22(07)`,
/// `04.58.0` beside the 7710's `04.10.0`.
#[must_use]
pub fn text_of(product: &Product, version: SwVersion) -> String {
    let mut spelled = product.shared_builds().filter_map(|b| b.identity.engine());
    let bracketed = spelled.any(|t| t.ends_with(')'));
    match version {
        SwVersion::ShortDotted {
            major, minor, patch, ..
        } if bracketed => format!("{major:02}.{minor:02}({patch:02})"),
        SwVersion::ShortDotted {
            major, minor, patch, ..
        } => format!("{major:02}.{minor:02}.{patch}"),
        SwVersion::MajorMinor { .. } | SwVersion::Dotted { .. } => crate::support::version_text(version),
    }
}

/// The registered build of `product` whose engine has the version `version`.
#[must_use]
pub fn registered(product: &Product, version: SwVersion) -> Option<&'static Build> {
    product
        .shared_builds()
        .find(|b| b.identity.engine().and_then(version_of) == Some(version))
}
