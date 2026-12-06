// SPDX-License-Identifier: MPL-2.0

//! Which way the internet goes and where the pages come from, as the session driver reports it: in the browser, the
//! gateway the page's `env.json` names ([`InternetWay::Gateway`], told at `hello`) or none ([`NO_SITE_RELAY`]);
//! natively, this computer ([`THROUGH_HOST`]). A page shows the core's text as given (`ready`'s `unavailable`, the
//! status's `through`); the options' words are the page's own
//! (`src/emulator/apps/ngfxe-app-ui/src/model/options/internet.ts`). The gateway's own words, status and socket are
//! [`crate::gateway`]'s; the operator's settings command is [`crate::settings`]'s.

use serde::{Deserialize, Serialize};

/// Which way the web phone's internet goes, from the page's environment (`env.json`'s `internet`), told to the core at
/// `hello`; a page without an environment has none ([`InternetWay::default`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InternetWay {
    /// A gateway (the hosted one, or a local `ngfxe-gateway`), cross-origin with credentials (tagged `relay` in
    /// `env.json`).
    #[serde(rename = "relay")]
    Gateway {
        /// Its URL, its wire version in its path (`crate::env::Gateway::relay`).
        relay: String,
        /// The access code's cookie it needs, if any.
        cookie: Option<String>,
        /// The page holds that cookie (it reads its own cookies; the core cannot); without it the core asks nothing and
        /// reports [`NO_CODE`](crate::gateway::NO_CODE).
        code: bool,
    },
    /// None, and why (an `env.json` that names no relay, or no `env.json`: [`NO_SITE_RELAY`]).
    Off {
        /// The reason; empty: [`NO_SITE_RELAY`] (the page has no copy of the words).
        reason: String,
    },
}

impl Default for InternetWay {
    /// Off for want of a relay: a page whose server gives it no environment (the dev server's).
    fn default() -> Self {
        Self::Off { reason: String::new() }
    }
}

/// Why a hosted page has no internet through a relay: its environment names none.
pub const NO_SITE_RELAY: &str = "No gateway on this site";

/// Where the pages come from in the browser through the hosted relay: ngfxe's gateway, as the note under *Enable
/// internet* names it.
pub const THROUGH_RELAY: &str = "ngfxe's gateway";

/// What a host without a relay answers a phone's own connection.
pub const NO_RELAY: &str = "this computer carries no direct connections (the relay)";

/// Where the pages come from, natively (in the browser: [`THROUGH_RELAY`]).
pub const THROUGH_HOST: &str = "this computer";

#[cfg(test)]
mod tests {
    use super::*;

    /// The way's words, and its JSON as `env.json` and the page spell it: a gateway's tag `relay`.
    #[test]
    fn the_way_is_spelled_as_the_environment_says() {
        for w in [NO_SITE_RELAY, crate::env::LINKS_OFF, crate::gateway::NO_RELAY_GATEWAY] {
            assert!(!w.contains("  ") && !w.ends_with('.'), "{w}");
        }
        assert_eq!(NO_SITE_RELAY, "No gateway on this site");
        assert_eq!(crate::gateway::NO_RELAY_GATEWAY, "No direct connections on this site");
        assert_eq!(crate::env::LINKS_OFF, "PC tools need the desktop app or ngfxe bridge");
        assert_eq!(
            serde_json::to_string(&InternetWay::Gateway {
                relay: String::from("https://gw.ngfxe.com/api/internet/v1"),
                cookie: Some(String::from("c")),
                code: true
            })
            .unwrap(),
            r#"{"kind":"relay","relay":"https://gw.ngfxe.com/api/internet/v1","cookie":"c","code":true}"#
        );
        // the retired way (the web backend's proxy) is no way: a page without an environment has none
        assert!(serde_json::from_str::<InternetWay>(r#"{"kind":"page"}"#).is_err());
        assert_eq!(InternetWay::default(), InternetWay::Off { reason: String::new() });
    }
}
