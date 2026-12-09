// SPDX-License-Identifier: MPL-2.0

//! The emulator app's environment file, `env.json` (`ngfxe.env/1`): served beside the app's build and fetched by the
//! page (`./env.json`) before its core starts, so one artefact is promoted unchanged from dev to prod and each
//! environment states what differs. Its sources are `deploy/env/<env>.json`; `cargo xtask app render` writes the served
//! file, the `_headers` its policy needs and, on hosted environments, `pass/gate.json`. Nothing in it is secret.
//! Unknown keys are ignored.
//!
//! - [`EnvFile::env`], [`EnvFile::public`]: the environment's name (the page's badge outside prod) and whether an
//!   access gate is in front of it.
//! - [`EnvFile::overrides`], [`EnvFile::flags`]: the flag values this environment sets ([`crate::flags`]), and which
//!   overrides it allows the address and this browser (`any` in local and dev, `listed` in prod).
//! - [`EnvFile::internet`]: the relay ([`Gateway`]), the hosted gateway's URL with its wire version, called
//!   cross-origin with credentials, and the access code's cookie it needs. Absent or `null`: no internet through a
//!   relay, and the option says why.
//! - [`EnvFile::links`]: where the PC tools' links go. [`BRIDGE`] (`"bridge"`): `ngfxe bridge` on the visitor's own
//!   computer, at its ports (`ngfxe_site_policy::BRIDGE_PORTS`), each of which the policy's `connect-src` then names.
//!   A WebSocket origin (`ws://` or `wss://`): a bridge of one's own. `null`: off. Absent: as `"bridge"`, which a page's
//!   policy allows only where the file names it. A page looks there only once the person has turned a link on.
//! - [`EnvFile::gate`]: the access code's gate ([`Gate`]), the cookie the access link's page (`/pass/`) sets, its
//!   domain and lifetime; absent or `null` where nothing is gated. The page never holds the code: it reads the cookie
//!   only to renew it, to show *Opened with an access code* and to offer to forget it. The render writes these three
//!   into `pass/gate.json` for the access link's page, which is outside the gate (`env.json` is not).
//! - [`EnvFile::app`]: the app's own origin here (`https://app.ngfxe.com`, dev's `app-dev.`), which the site's buttons
//!   open (*Launch*, *Try it* at `/try/<build>`); read when the site is built, never by the app. Absent where no hosted
//!   app is named.
//! - [`EnvFile::site`]: the landing site's origin here (`https://ngfxe.com`, dev's `dev.`), where the hosted app's mark
//!   and Help menu lead back to in the same tab; absent (and no such link) where no site stands beside the app.
//! - [`EnvFile::registry`]: the registry the page reads flash images from ([`EnvFile::registry_of`]): an index's or
//!   folder's URL (`https://`, or `http://` on loopback), or a path on the page's own site (`/images/`), asked with the
//!   site's cookies (a server on another origin of the same site answers with CORS and credentials, as the registry's
//!   format page says under *Serving*). `null`: none. Absent: ngfxe's public registry ([`NGFXE_REGISTRY`], ungated,
//!   readable from any origin). Its origin is in the policy's `connect-src` ([`no_file_connect`] with no environment
//!   file). An `images` key is ignored.
//! - [`EnvFile::diag`]: a development build's diagnostics ([`Diag`]). Where named (dev, a local stack), the collector
//!   beside the page sends its session's facts, beats, errors and an unclean end to the relay's gateway
//!   (`/api/diag/v1`), and the Privacy notice says so; never in prod, never without a relay.
//! - [`EnvFile::check`]: what the renderer and the tests hold a file to.

use ngfxe_host::url::{Authority, is_loopback_host};
use serde::{Deserialize, Deserializer, Serialize};

/// The schema this build reads.
pub const SCHEMA: &str = "ngfxe.env/1";

/// ngfxe's public registry: what a page reads where its environment names none.
pub const NGFXE_REGISTRY: &str = ngfxe_signing::REGISTRY;

/// The file's name beside the app's `index.html`.
pub const ENV_JSON: &str = "env.json";

/// The relay's path for wire version `wire`.
#[must_use]
pub fn relay_path(wire: u16) -> String {
    format!("/api/internet/v{wire}")
}

/// The wire version this build speaks: a `NetRequest`'s and a `NetAnswer`'s canonical bytes as `ngfxe-emu-proto`
/// encodes them (`ngfxe_emu_proto::gateway::NET_WIRE`, the gateway's).
pub const WIRE: u16 = ngfxe_emu_proto::gateway::NET_WIRE;

/// `links` for `ngfxe bridge` on the visitor's own computer, at its ports.
pub const BRIDGE: &str = "bridge";

/// Why a page has no links for PC tools (`env.json`'s `links: null`): whoever serves it left them out.
pub const LINKS_OFF: &str = "This site has no links for PC tools; the desktop app has them";

/// The WebSocket origins a page's links are looked for at, in order: the bridge's ([`BRIDGE`]), the one `links` names,
/// or none (empty: off).
#[must_use]
pub fn link_origins(links: &str) -> Vec<String> {
    match links {
        "" => Vec::new(),
        BRIDGE => ngfxe_site_policy::bridge_origins(),
        one => vec![one.to_owned()],
    }
}

/// The hosted gateway the web phone's fetches go to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "Relay"))]
pub struct Gateway {
    /// Its URL, its wire version in its path: `https://gw.ngfxe.com/api/internet/v1` (dev `gw-dev.`); locally
    /// `http://127.0.0.1:8434/api/internet/v1`.
    pub relay: String,
    /// The wire version it is spoken in.
    pub wire: u16,
    /// The access code's cookie the relay needs (the page words a refusal by whether it holds one); `null` for a relay
    /// without a gate (a local one, a public site's).
    pub cookie: Option<String>,
}

/// The access code's gate in front of a hosted environment: the cookie `/pass/` sets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Gate {
    /// The cookie's name: `__Secure-ngfxe_code_<env>` (the prefix makes the browser take it only with `Secure`, over
    /// HTTPS).
    pub cookie: String,
    /// The domain it is set for: `ngfxe.com` — the app's host and the gateway's are same-site, so it reaches both.
    pub domain: String,
    /// Its lifetime, days (90, renewed by the app at each load; WebKit caps a script's cookie at seven).
    pub days: u16,
}

/// The longest lifetime a browser keeps a cookie for, days (Chrome caps every cookie at 400).
pub const GATE_DAYS_MAX: u16 = 400;

/// `pass/gate.json`'s schema.
pub const GATE_SCHEMA: &str = "ngfxe.gate/1";

impl Gate {
    /// `pass/gate.json` for the environment `env`: what the access link's page reads of the gate (the schema, the
    /// environment's name, the cookie, its domain and lifetime) as JSON, two spaces, a final newline. The render writes
    /// it (xtask's `ship::app`); the landing site's build writes its twin (its `vite.config.ts`).
    ///
    /// # Errors
    /// The JSON cannot be written (it always can: strings and a number).
    pub fn json(&self, env: &str) -> Result<String, serde_json::Error> {
        let v = serde_json::json!({
            "schema": GATE_SCHEMA,
            "env": env,
            "cookie": self.cookie,
            "domain": self.domain,
            "days": self.days,
        });
        Ok(format!("{}\n", serde_json::to_string_pretty(&v)?))
    }
}

/// `env.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EnvFile {
    /// [`SCHEMA`].
    pub schema: String,
    /// The environment's name (`local`, `dev`, `prod`): shown, never matched on.
    pub env: String,
    /// No gate in front (the public release).
    #[serde(default)]
    pub public: bool,
    /// The overrides it allows (absent: any, as a page without an environment).
    #[serde(default)]
    pub overrides: crate::flags::Overrides,
    /// The flags it sets, by key: a boolean, a word or a text, a number (absent: none).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, type = "Record<string, boolean | string | number>"))]
    pub flags: std::collections::BTreeMap<String, crate::flags::Given>,
    /// The relay; absent or `null`: none.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub internet: Option<Gateway>,
    /// The PC tools' links: `"bridge"` — `ngfxe bridge` on the visitor's computer, at its ports; a WebSocket origin —
    /// that one; `null` — off; absent — as `"bridge"`, outside the policy.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string | null"))]
    pub links: Option<Option<String>>,
    /// The access code's gate; absent or `null`: nothing gated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub gate: Option<Gate>,
    /// The app's own origin in this environment: `https://…` with no path, or `http://` on loopback; absent: none
    /// named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub app: Option<String>,
    /// The landing site's origin in this environment: `https://…` with no path, or `http://` on loopback; absent: none,
    /// and no link to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub site: Option<String>,
    /// The registry: its index's URL, its folder's, or a path on the page's own site; `null`: none; absent: ngfxe's
    /// public registry.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string | null"))]
    pub registry: Option<Option<String>>,
    /// A development build's diagnostics ([`Diag`]): when named, the collector beside the page sends them to the
    /// relay's gateway (`/api/diag/v1`); absent or `null`, it does nothing. Never in prod ([`EnvFile::check`]); a
    /// release build carries no collector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub diag: Option<Diag>,
}

/// A development build's diagnostics in an environment ([`EnvFile::diag`]): what the Privacy notice says of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Diag {
    /// The Privacy notice's line, in the page's words (one sentence or two).
    pub note: String,
}

/// Where the page's flash images come from ([`EnvFile::registry_of`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryOf {
    /// The file names it (`registry`): asked with the site's cookies.
    Named(String),
    /// ngfxe's public registry, the default: asked as any public site is.
    Ngfxe,
    /// None (`"registry": null`).
    Off,
}

/// The origins a page served with no environment file talks to beyond its own: ngfxe's public registry's (a build's own
/// `_headers`, what a static host serves when no render has laid an environment over the build).
#[must_use]
pub fn no_file_connect() -> Vec<String> {
    origin_of(NGFXE_REGISTRY).map(|(o, _)| vec![o]).unwrap_or_default()
}

/// Whether `c` is a cookie's name as the files write one.
fn cookie_name(c: &str) -> bool {
    !c.is_empty() && c.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

/// A field that may be absent (`None`), `null` (`Some(None)`) or a value.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Ok(Some(Option::deserialize(d)?))
}

/// An origin a field names (`app`, `site`): `https://` (or `http://` on loopback), no path.
fn check_origin(key: &str, whose: &str, a: &str) -> Result<(), String> {
    match origin_of(a) {
        Some((o, p)) if p.is_empty() && o == a && secure_or_loopback(&o) => Ok(()),
        _ => Err(format!(
            "{key} {a:?}: {whose} origin, https:// (or http:// on loopback), no path"
        )),
    }
}

/// A registry on another site (`registry`): `https://` (or `http://` on loopback), a host, and a path that is a folder
/// (empty or ending in `/`) or a `.json` file (its index or its manifest); no query or fragment.
fn check_registry_url(a: &str) -> Result<(), String> {
    let bad = || {
        Err(format!(
            "registry {a:?}: the images' server, https:// (or http:// on loopback), its folder (ending in /) or its \
             manifest (.json), no query"
        ))
    };
    let Some((o, p)) = origin_of(a) else {
        return bad();
    };
    let path_ok = (p.is_empty() || p.starts_with('/'))
        && !p.contains(['?', '#', '\\'])
        && !p.split('/').any(|s| s == "." || s == "..")
        && (p.is_empty() || p.ends_with('/') || (p.ends_with(".json") && !p.ends_with("/.json")));
    if secure_or_loopback(&o) && path_ok && p.bytes().all(|c| c.is_ascii_graphic()) {
        Ok(())
    } else {
        bad()
    }
}

/// A registry on the page's own site (`registry`): a path from its root, a folder (ending in `/`) or a `.json` file,
/// plain segments, no query.
fn check_site_path(p: &str) -> Result<(), String> {
    let segs_ok = p
        .trim_start_matches('/')
        .split('/')
        .all(|s| s != "." && s != ".." && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._~+-".contains(&c)));
    let ok = p.starts_with('/')
        && !p.starts_with("//")
        && segs_ok
        && (p.ends_with('/') || (p.ends_with(".json") && !p.ends_with("/.json")));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "registry {p:?}: a registry on the site's own origin is a path from its root, a folder (ending in /) or \
             its index (.json), no query"
        ))
    }
}

/// Whether `origin` is `https://`, or `http://` on a loopback host ([`is_loopback_host`]): what every URL a file names
/// must be.
fn secure_or_loopback(origin: &str) -> bool {
    origin.starts_with("https://") || (origin.starts_with("http://") && is_loopback_host(host_of(origin)))
}

/// An origin's host, without its port (`https://127.0.0.1:8434` → `127.0.0.1`).
fn host_of(origin: &str) -> &str {
    let host = origin.split_once("://").map_or("", |(_, h)| h);
    host.rsplit_once(':').map_or(
        host,
        |(h, p)| if p.bytes().all(|c| c.is_ascii_digit()) { h } else { host },
    )
}

/// A URL's scheme, host and port (`https://gw.ngfxe.com`), and its path; `None` when it is not `http(s)://` or
/// `ws(s)://` with a host.
#[must_use]
pub fn origin_of(url: &str) -> Option<(String, String)> {
    let a = Authority::of(url);
    let scheme = a.scheme?;
    if !matches!(scheme, "http" | "https" | "ws" | "wss") {
        return None;
    }
    let (auth, path) = (a.raw, a.rest);
    if auth.is_empty() || a.userinfo.is_some() || auth.bytes().any(|c| c.is_ascii_uppercase()) {
        return None;
    }
    Some((format!("{scheme}://{auth}"), path.to_owned()))
}

impl EnvFile {
    /// The file `text` holds.
    ///
    /// # Errors
    ///
    /// It is not JSON of this shape, or [`EnvFile::check`] refuses it.
    pub fn parse(text: &str) -> Result<EnvFile, String> {
        let f: EnvFile = serde_json::from_str(text).map_err(|e| format!("not an {SCHEMA} file: {e}"))?;
        f.check()?;
        Ok(f)
    }

    /// Whether the file is one this build reads: the schema, the relay's form (an `https://` URL, or `http://` on
    /// loopback, its path `/api/internet/v<wire>`), a cookie's name, the links' form, the gate's (a `__Secure-` cookie,
    /// the relay's own where both name one, a domain, a lifetime), the registry's (`https://` or `http://` on loopback,
    /// a folder or a `.json` file, no query; or a path on the page's own site).
    ///
    /// # Errors
    ///
    /// What is wrong, as a sentence.
    pub fn check(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("schema {:?}: this build reads {SCHEMA}", self.schema));
        }
        if self.env.is_empty() || !self.env.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') {
            return Err(format!("env {:?}: a lower-case name", self.env));
        }
        if let Some(r) = &self.internet {
            let (origin, path) =
                origin_of(&r.relay).ok_or_else(|| format!("internet.relay {:?}: not a URL", r.relay))?;
            if !secure_or_loopback(&origin) {
                return Err(format!(
                    "internet.relay {:?}: https://, or http:// on loopback",
                    r.relay
                ));
            }
            if path != relay_path(r.wire) {
                return Err(format!(
                    "internet.relay {:?}: its path is {} (wire {})",
                    r.relay,
                    relay_path(r.wire),
                    r.wire
                ));
            }
            if r.wire != WIRE {
                return Err(format!("internet.wire {}: this build speaks wire {WIRE}", r.wire));
            }
            if let Some(c) = &r.cookie
                && !cookie_name(c)
            {
                return Err(format!("internet.cookie {c:?}: a cookie's name"));
            }
        }
        if let Some(g) = &self.gate {
            self.check_gate(g)?;
        }
        // a development build's diagnostics: never prod's, and they need a gateway to go to
        if let Some(d) = &self.diag {
            if self.env == "prod" {
                return Err(String::from("diag: a development build's diagnostics, never prod's"));
            }
            if self.internet.is_none() {
                return Err(String::from(
                    "diag: the diagnostics go to the relay's gateway; name internet.relay",
                ));
            }
            if d.note.trim().is_empty() || d.note.len() > 400 {
                return Err(String::from("diag.note: the Privacy notice's line, 1 to 400 octets"));
            }
        }
        if let Some(a) = &self.app {
            check_origin("app", "the app's", a)?;
        }
        if let Some(s) = &self.site {
            check_origin("site", "the landing site's", s)?;
        }
        match &self.registry {
            Some(Some(r)) if r.starts_with('/') => check_site_path(r)?,
            Some(Some(r)) => check_registry_url(r)?,
            _ => {}
        }
        if let Some(Some(l)) = &self.links
            && l != BRIDGE
        {
            match origin_of(l) {
                Some((o, p)) if (o.starts_with("ws://") || o.starts_with("wss://")) && p.is_empty() => {}
                _ => {
                    return Err(format!(
                        "links {l:?}: \"bridge\", a ws:// or wss:// origin, or null (off)"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The gate's form.
    fn check_gate(&self, g: &Gate) -> Result<(), String> {
        if self.public {
            return Err(String::from("gate: a public environment has none (null)"));
        }
        if !cookie_name(&g.cookie) || !g.cookie.starts_with("__Secure-") {
            return Err(format!(
                "gate.cookie {:?}: a cookie's name with the __Secure- prefix",
                g.cookie
            ));
        }
        if let Some(c) = self.internet.as_ref().and_then(|r| r.cookie.as_ref())
            && c != &g.cookie
        {
            return Err(format!(
                "gate.cookie {:?} and internet.cookie {c:?}: the relay asks for the gate's cookie",
                g.cookie
            ));
        }
        let labels: Vec<&str> = g.domain.split('.').collect();
        let label = |l: &&str| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        };
        if labels.len() < 2 || !labels.iter().all(label) {
            return Err(format!("gate.domain {:?}: a domain's name (`ngfxe.com`)", g.domain));
        }
        if g.days == 0 || g.days > GATE_DAYS_MAX {
            return Err(format!("gate.days {}: 1 to {GATE_DAYS_MAX}", g.days));
        }
        Ok(())
    }

    /// The origins the page connects to beyond its own, for its policy's `connect-src`: the relay's internet route and
    /// WebSocket (`wss://`, `ws://` locally: by CSP Level 3's scheme-part matching an `https://` source does not cover
    /// `wss://`), the links' when they go elsewhere, and the registry's.
    #[must_use]
    pub fn connect_origins(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        match self.registry_of() {
            RegistryOf::Named(r) => out.extend(origin_of(&r).map(|(o, _)| o)),
            RegistryOf::Ngfxe => out.extend(no_file_connect()),
            RegistryOf::Off => {}
        }
        if let Some(r) = self.internet.as_ref() {
            if let Some((o, _)) = origin_of(&r.relay) {
                out.push(o);
            }
            if let Some((o, _)) = crate::gateway::relay_socket(&r.relay).as_deref().and_then(origin_of) {
                out.push(o);
            }
        }
        let links = self.links.as_ref().and_then(Option::as_deref).unwrap_or_default();
        out.extend(link_origins(links).iter().filter_map(|l| origin_of(l)).map(|(o, _)| o));
        out.sort();
        out.dedup();
        out
    }

    /// Where the page's flash images come from.
    #[must_use]
    pub fn registry_of(&self) -> RegistryOf {
        match &self.registry {
            Some(Some(r)) => RegistryOf::Named(r.clone()),
            Some(None) => RegistryOf::Off,
            None => RegistryOf::Ngfxe,
        }
    }

    /// Whether the host links are off (`"links": null`).
    #[must_use]
    pub fn links_off(&self) -> bool {
        matches!(self.links, Some(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GATED: &str = r#"{"schema": "ngfxe.env/1", "env": "dev",
        "internet": {"relay": "https://gw-dev.ngfxe.com/api/internet/v1", "wire": 1, "cookie": "__Secure-ngfxe_code_dev"},
        "links": null, "gate": {"cookie": "__Secure-ngfxe_code_dev", "domain": "ngfxe.com", "days": 90},
        "app": "https://app-dev.ngfxe.com", "site": "https://dev.ngfxe.com", "notice": "a key of another build"}"#;

    /// `pass/gate.json` as the render writes it for a gated environment (dev's): the schema, the environment and the
    /// gate's three, the keys in serde_json's order, two spaces, a final newline.
    #[test]
    fn the_gate_file_is_what_the_access_page_reads() {
        let file = EnvFile::parse(GATED).expect("a gated file");
        let gate = file.gate.expect("its gate");
        assert_eq!(
            gate.json("dev").expect("JSON"),
            "{
  \"cookie\": \"__Secure-ngfxe_code_dev\",
  \"days\": 90,
  \"domain\": \"ngfxe.com\",
  \"env\": \"dev\",
  \"schema\": \"ngfxe.gate/1\"
}
"
        );
    }

    #[test]
    fn a_hosted_file_names_its_relay_and_turns_the_links_off() {
        let f = EnvFile::parse(GATED).unwrap();
        assert_eq!(f.env, "dev");
        assert_eq!(f.app.as_deref(), Some("https://app-dev.ngfxe.com"));
        assert_eq!(f.site.as_deref(), Some("https://dev.ngfxe.com"));
        assert!(!f.public && f.links_off(), "unknown keys ignored");
        assert!(
            f.flags.is_empty() && f.overrides == crate::flags::Overrides::Any,
            "none set: every override"
        );
        let r = f.internet.as_ref().unwrap();
        assert_eq!((r.wire, r.cookie.as_deref()), (1, Some("__Secure-ngfxe_code_dev")));
        assert_eq!(
            f.connect_origins(),
            [
                "https://files.ngfxe.com",
                "https://gw-dev.ngfxe.com",
                "wss://gw-dev.ngfxe.com"
            ],
            "no registry named: ngfxe's public one"
        );
        let g = f.gate.as_ref().unwrap();
        assert_eq!(
            (g.cookie.as_str(), g.domain.as_str(), g.days),
            ("__Secure-ngfxe_code_dev", "ngfxe.com", 90)
        );
        let local = EnvFile::parse(
            r#"{"schema": "ngfxe.env/1", "env": "local",
               "internet": {"relay": "http://127.0.0.1:8434/api/internet/v1", "wire": 1, "cookie": null}}"#,
        )
        .unwrap();
        assert_eq!(
            (local.links.clone(), local.links_off()),
            (None, false),
            "absent: the bridge, not in the policy"
        );
        assert_eq!(
            local.connect_origins(),
            [
                "http://127.0.0.1:8434",
                "https://files.ngfxe.com",
                "ws://127.0.0.1:8434"
            ]
        );
        assert!(local.gate.is_none(), "absent: nothing gated");
        assert!(local.site.is_none(), "absent: no site beside the app, no link to one");
        assert_eq!(
            local.registry_of(),
            RegistryOf::Ngfxe,
            "absent: ngfxe's public registry"
        );
        let bridged =
            EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "local", "links": "ws://127.0.0.1:8432"}"#).unwrap();
        assert_eq!(
            bridged.connect_origins(),
            ["https://files.ngfxe.com", "ws://127.0.0.1:8432"]
        );
        assert!(bridged.internet.is_none());
        // the bridge on the visitor's computer: each of its ports, and no other address there
        let hosted = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "prod", "links": "bridge"}"#).unwrap();
        assert!(!hosted.links_off());
        assert_eq!(
            hosted.connect_origins(),
            [
                "https://files.ngfxe.com",
                "ws://127.0.0.1:18432",
                "ws://127.0.0.1:28432",
                "ws://127.0.0.1:8432",
                "ws://127.0.0.1:8532"
            ]
        );
        assert!(EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "prod", "links": "bridges"}"#).is_err());
        assert!(link_origins("").is_empty() && link_origins("ws://h:1") == ["ws://h:1"]);
        assert_eq!(
            link_origins(BRIDGE)[0],
            "ws://127.0.0.1:8432",
            "tried in the bridge's own order"
        );
    }

    #[test]
    fn a_development_build_s_diagnostics_are_never_prod_s_and_need_a_gateway() {
        let dev = r#"{"schema": "ngfxe.env/1", "env": "dev",
            "internet": {"relay": "https://gw-dev.ngfxe.com/api/internet/v1", "wire": 1, "cookie": null},
            "diag": {"note": "This development build sends diagnostics."}}"#;
        let f = EnvFile::parse(dev).unwrap();
        assert_eq!(
            f.diag.as_ref().map(|d| d.note.as_str()),
            Some("This development build sends diagnostics.")
        );
        let reread = EnvFile::parse(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(
            reread.diag, f.diag,
            "kept when the file is written again (the render's)"
        );
        assert!(
            EnvFile::parse(&dev.replace("\"dev\"", "\"prod\"")).is_err(),
            "never prod's"
        );
        assert!(
            EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "dev", "diag": {"note": "x"}}"#).is_err(),
            "no gateway to send to"
        );
        assert!(EnvFile::parse(&dev.replace("This development build sends diagnostics.", " ")).is_err());
        assert!(EnvFile::parse(GATED).unwrap().diag.is_none());
    }

    #[test]
    fn a_registry_on_another_site_is_named_by_its_index_or_its_folder_and_joins_the_policy() {
        let dev = EnvFile::parse(
            r#"{"schema": "ngfxe.env/1", "env": "dev",
               "internet": {"relay": "https://gw-dev.ngfxe.com/api/internet/v1", "wire": 1, "cookie": null},
               "registry": "https://files.ngfxe.com/manifest-dev.json"}"#,
        )
        .unwrap();
        assert_eq!(
            dev.registry_of(),
            RegistryOf::Named("https://files.ngfxe.com/manifest-dev.json".into())
        );
        assert_eq!(
            dev.connect_origins(),
            [
                "https://files.ngfxe.com",
                "https://gw-dev.ngfxe.com",
                "wss://gw-dev.ngfxe.com"
            ]
        );
        for good in [
            "https://files.ngfxe.com",
            "https://files.ngfxe.com/",
            "https://files.ngfxe.com/manifest.json",
            "https://example.org/pub/images/",
            "http://127.0.0.1:8444/manifest-dev.json",
        ] {
            let f = EnvFile::parse(&format!(
                r#"{{"schema": "ngfxe.env/1", "env": "x", "registry": "{good}"}}"#
            ));
            assert!(f.is_ok(), "{good}: {f:?}");
        }
        for bad in [
            "http://files.ngfxe.com/manifest.json",
            "https://files.ngfxe.com/manifest.json?sig=1",
            "https://files.ngfxe.com/pub",
            "https://files.ngfxe.com/../manifest.json",
            "https://files.ngfxe.com/.json",
            "https://Files.ngfxe.com/",
            "ftp://files.ngfxe.com/",
        ] {
            let e = EnvFile::parse(&format!(
                r#"{{"schema": "ngfxe.env/1", "env": "x", "registry": "{bad}"}}"#
            ))
            .unwrap_err();
            assert!(
                e.contains(&format!("registry {bad:?}: the images' server")),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn a_build_with_no_environment_reads_ngfxes_public_registry_and_its_policy_allows_it() {
        assert_eq!(NGFXE_REGISTRY, "https://files.ngfxe.com/registry.json");
        assert_eq!(no_file_connect(), ["https://files.ngfxe.com"]);
        let bare = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "mine"}"#).unwrap();
        assert_eq!(bare.registry_of(), RegistryOf::Ngfxe);
        assert_eq!(bare.connect_origins(), ["https://files.ngfxe.com"]);
        // named by its URL (prod's file): the same origin in the policy, asked as a named registry is
        let named = EnvFile::parse(&format!(
            r#"{{"schema": "ngfxe.env/1", "env": "prod", "public": true, "registry": "{NGFXE_REGISTRY}"}}"#
        ))
        .unwrap();
        assert_eq!(named.registry_of(), RegistryOf::Named(NGFXE_REGISTRY.into()));
        assert_eq!(named.connect_origins(), ["https://files.ngfxe.com"]);
        let off = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "mine", "registry": null}"#).unwrap();
        assert_eq!(
            (off.registry_of(), off.connect_origins()),
            (RegistryOf::Off, Vec::<String>::new())
        );
        let own = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "mine", "registry": "/images/"}"#).unwrap();
        assert_eq!(own.registry_of(), RegistryOf::Named("/images/".into()));
        assert!(own.connect_origins().is_empty(), "the page's own origin");
        let theirs = EnvFile::parse(
            r#"{"schema": "ngfxe.env/1", "env": "mine", "registry": "https://images.example/registry.json"}"#,
        )
        .unwrap();
        assert_eq!(theirs.connect_origins(), ["https://images.example"]);
        // an older file's `images` names nothing now: ngfxe's public registry, its policy ngfxe's alone
        let older = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "x", "images": "https://f.example/"}"#).unwrap();
        assert_eq!(
            (older.registry_of(), older.connect_origins()),
            (RegistryOf::Ngfxe, vec![String::from("https://files.ngfxe.com")])
        );
        let both = EnvFile::parse(
            r#"{"schema": "ngfxe.env/1", "env": "x", "registry": "https://a.example/", "images": "https://b.example/"}"#,
        )
        .unwrap();
        assert_eq!(both.registry_of(), RegistryOf::Named("https://a.example/".into()));
        for (bad, words) in [
            (r#""registry": "/images""#, "a path from its root"),
            (r#""registry": "/../x.json""#, "a path from its root"),
            (r#""registry": "//cdn.example/x.json""#, "a path from its root"),
            (
                r#""registry": "http://files.ngfxe.com/registry.json""#,
                "registry \"http",
            ),
        ] {
            let e = EnvFile::parse(&format!(r#"{{"schema": "ngfxe.env/1", "env": "x", {bad}}}"#)).unwrap_err();
            assert!(e.contains(words), "{bad}: {e}");
        }
    }

    #[test]
    fn a_malformed_file_is_refused_in_words() {
        for (text, words) in [
            (r#"{"schema": "ngfxe.env/2", "env": "prod"}"#, "this build reads"),
            (r#"{"schema": "ngfxe.env/1", "env": "Prod"}"#, "lower-case"),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "internet": {"relay": "http://gw.ngfxe.com/api/internet/v1", "wire": 1, "cookie": null}}"#,
                "https://",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "internet": {"relay": "https://gw.ngfxe.com/api/internet", "wire": 1, "cookie": null}}"#,
                "its path",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "internet": {"relay": "https://gw.ngfxe.com/api/internet/v2", "wire": 2, "cookie": null}}"#,
                "speaks wire",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "internet": {"relay": "https://gw.ngfxe.com/api/internet/v1", "wire": 1, "cookie": "a b"}}"#,
                "cookie's name",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "links": "https://x.example"}"#,
                "ws://",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "gate": {"cookie": "ngfxe_code_prod", "domain": "ngfxe.com", "days": 90}}"#,
                "__Secure-",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "internet": {"relay": "https://gw.ngfxe.com/api/internet/v1", "wire": 1, "cookie": "__Secure-ngfxe_code_dev"}, "gate": {"cookie": "__Secure-ngfxe_code_prod", "domain": "ngfxe.com", "days": 90}}"#,
                "the relay asks for the gate's cookie",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "gate": {"cookie": "__Secure-c", "domain": ".ngfxe.com", "days": 90}}"#,
                "a domain's name",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "gate": {"cookie": "__Secure-c", "domain": "ngfxe.com", "days": 401}}"#,
                "1 to 400",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "public": true, "gate": {"cookie": "__Secure-c", "domain": "ngfxe.com", "days": 90}}"#,
                "a public environment has none",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "app": "https://app.ngfxe.com/"}"#,
                "no path",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "app": "http://app.ngfxe.com"}"#,
                "the app's origin",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "site": "https://ngfxe.com/start"}"#,
                "no path",
            ),
            (
                r#"{"schema": "ngfxe.env/1", "env": "prod", "site": "http://ngfxe.com"}"#,
                "the landing site's origin",
            ),
            ("[]", "not an ngfxe.env/1 file"),
        ] {
            let e = EnvFile::parse(text).unwrap_err();
            assert!(e.contains(words), "{text}: {e}");
        }
    }
}
