// SPDX-License-Identifier: MPL-2.0

//! The site's header policy as strings (CSP, cross-origin isolation, per-path headers) for every server, and the local
//! ports. It holds nothing of a server's own (no socket, no file), so every server of the page sends the
//! same headers: the page's static servers (`npm run preview`, the local stack's nginx, the hosted site) and
//! `ngfxe bridge` (`ngfxe-hostlink`'s), with its refusals.
//!
//! The policy: [`CSP`] with the environment's origins added ([`csp`]); [`COOP`] and [`COEP`] for cross-origin
//! isolation, and [`CORP`]; `nosniff` and `no-referrer` ([`base_headers`]); and per-path extras ([`PATH_HEADERS`]).
//! It is rendered as the hosted site's `_headers` ([`headers_file`], `cargo xtask app render`), the local stack's nginx
//! block ([`nginx_server`]), `npm run preview`'s `_headers` (which `cargo xtask web` renders) and the pages' dev
//! servers' `site-policy.json` (`gen ts`). The landing site's `_headers` carries the same headers with its own policy,
//! a page that loads nothing but its own files ([`SITE_CSP`], [`site_headers_file`]), and serves ngfxe's schemas
//! ([`SITE_PATH_HEADERS`]).
//!
//! Also the ports on a person's own computer: the preview's ([`PREVIEW_PORT`]) and `ngfxe bridge`'s
//! ([`BRIDGE_PORTS`]), which the `connect-src` of every environment with links names ([`bridge_origins`]).

/// `npm run preview`'s port. Fixed: browser storage is per origin, so another port would lose the phones kept there.
pub const PREVIEW_PORT: u16 = 8431;
/// Where `ngfxe bridge` may be: it takes the first of these that is free, and a page that wants it looks at them in this
/// order. The list is short and fixed because a hosted page's policy has to name every address. The numbers keep clear
/// of the preview (8431) and the local stack (8433, 8434), and of the ports systems hand out themselves (from 32768).
pub const BRIDGE_PORTS: [u16; 4] = [8432, 8532, 18_432, 28_432];
/// The hosted app's origin: `ngfxe bridge` serves its page without being told to.
pub const HOSTED_APP: &str = "https://app.ngfxe.com";

/// The WebSocket origins `ngfxe bridge` may be at, in order ([`BRIDGE_PORTS`]).
#[must_use]
pub fn bridge_origins() -> Vec<String> {
    BRIDGE_PORTS.iter().map(|p| format!("ws://127.0.0.1:{p}")).collect()
}
/// The CSP every answer of the page carries: the page runs its own scripts and wasm, talks to its own origin (and the
/// origins [`csp`] adds), takes its own manifest and starts its own workers alone (the installable page's service
/// worker among them), and no page may frame it.
pub const CSP: &str = "script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; manifest-src 'self'; \
                       worker-src 'self'; frame-ancestors 'none'";
/// [`CSP`] with `connect`, the origins the page talks to beyond its own (an environment's relay), in its
/// `connect-src`.
#[must_use]
pub fn csp(connect: &[String]) -> String {
    if connect.is_empty() {
        return CSP.to_owned();
    }
    CSP.replacen(
        "connect-src 'self'",
        &format!("connect-src 'self' {}", connect.join(" ")),
        1,
    )
}

/// The policy of the workers that read what comes from strangers and need nothing but what the page hands them (a phone's
/// files, out of its flash image): their own code, no connection, no worker of their own. It is sent beside [`CSP`], and a
/// browser holds the worker to both.
pub const ALONE_CSP: &str =
    "script-src 'self' 'wasm-unsafe-eval'; connect-src 'none'; worker-src 'none'; frame-ancestors 'none'";

/// The headers every answer of the app carries, in this order: the policy `csp` (the page's: [`csp`] with its
/// environment's origins), cross-origin isolation's three headers, `nosniff`, `no-referrer`.
#[must_use]
pub fn base_headers(csp: &str) -> [(&'static str, &str); 6] {
    [
        ("Content-Security-Policy", csp),
        ("Cross-Origin-Opener-Policy", COOP),
        ("Cross-Origin-Embedder-Policy", COEP),
        ("Cross-Origin-Resource-Policy", CORP),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ]
}

/// The paths whose answers carry one header more, as a static host's patterns name them (a path, or a folder's `/*`).
/// The environment file is revalidated on every load and the access link's page (`/pass/`) is never stored; the service
/// worker is `no-cache` so each update check asks the site; the manifest's type is set whatever a host's own table says
/// of `.webmanifest`; the workers' scripts the page's build puts in `assets/alone/` have [`ALONE_CSP`].
pub const PATH_HEADERS: [(&str, &str, &str); 5] = [
    ("/env.json", "Cache-Control", "public, max-age=0, must-revalidate"),
    ("/pass/*", "Cache-Control", "no-store"),
    ("/sw.js", "Cache-Control", "no-cache"),
    ("/manifest.webmanifest", "Content-Type", "application/manifest+json"),
    ("/assets/alone/*", "Content-Security-Policy", ALONE_CSP),
];

/// A static host's `_headers` file (Cloudflare's and Netlify's form: a path pattern, then its headers indented) holding
/// the policy for the app's files: [`base_headers`] with [`csp`] of `connect` for every path (`/*`), then
/// [`PATH_HEADERS`].
#[must_use]
pub fn headers_file(connect: &[String]) -> String {
    let policy = csp(connect);
    let mut out = String::from("/*\n");
    for (name, value) in base_headers(&policy) {
        out.push_str(&format!("  {name}: {value}\n"));
    }
    for (path, name, value) in PATH_HEADERS {
        out.push_str(&format!("\n{path}\n  {name}: {value}\n"));
    }
    out
}

/// Where the local stack's nginx serves the site from ([`nginx_server`]).
#[derive(Clone, Copy, Debug)]
pub struct NginxSite<'a> {
    /// The port it listens on inside its container.
    pub listen: u16,
    /// The site's files: the app's (its `index.html` at `/`) and the environment's rendered beside them.
    pub root: &'a str,
    /// A folder `ngfxe factory publish --out` wrote, served at `/images/` (the local stack's images, on the page's own
    /// origin); `None`: no `/images/`.
    pub images: Option<&'a str>,
}

/// The policy as an nginx `server` block (the local stack's site): the site's files with the headers [`headers_file`]
/// gives a static host. Each path pattern is a location with every base header again (nginx's `add_header` is not
/// inherited by a location that has its own), `always` (a `404` and a `304` carry them too). An unknown path is a
/// `404` (never the single-page fallback, unlike the hosted site); no content coding; a folder's redirect is relative
/// (the container's port never in a `Location`). With `images`, the published folder is served at `/images/` with
/// the base headers.
///
/// # Panics
/// A header value with a double quote (the policy has none).
#[must_use]
pub fn nginx_server(connect: &[String], site: &NginxSite<'_>) -> String {
    let policy = csp(connect);
    let base: Vec<String> = base_headers(&policy)
        .iter()
        .map(|(name, value)| {
            assert!(!value.contains('"'), "{name}: a double quote");
            format!("        add_header {name} \"{value}\" always;\n")
        })
        .collect();
    let base = base.concat();
    let mut out = format!(
        "# The site's policy, rendered from ngfxe_site_policy by `cargo xtask app render --nginx`: the same\n\
         # headers the hosted site's `_headers` gives. Change the policy there, never this file.\n\
         server {{\n    listen {};\n    server_name _;\n    server_tokens off;\n    absolute_redirect off;\n    \
         gzip off;\n    root {};\n    index index.html;\n\n    location / {{\n{base}        try_files $uri $uri/ =404;\n    }}\n",
        site.listen, site.root
    );
    for (path, name, value) in PATH_HEADERS {
        let at = match path.strip_suffix('*') {
            Some(folder) => folder.to_owned(),
            None => format!("= {path}"),
        };
        // a type is the file's own header, which `add_header` would send a second time: the location's type instead
        let extra = if name.eq_ignore_ascii_case("Content-Type") {
            format!("        types {{ }}\n        default_type {value};\n")
        } else {
            format!("        add_header {name} \"{value}\" always;\n")
        };
        out.push_str(&format!("    location {at} {{\n{base}{extra}    }}\n"));
    }
    // a static host's own file (`_headers`, which a build carries beside each page) is never an answer
    out.push_str("    location ~ (^|/)_headers$ {\n        return 404;\n    }\n");
    if let Some(images) = site.images {
        let images = images.trim_end_matches('/');
        out.push_str(&format!(
            "    location /images/ {{\n        alias {images}/;\n{base}    }}\n"
        ));
    }
    out.push_str("}\n");
    out
}

/// `Cross-Origin-Opener-Policy` on every answer of the page: with [`COEP`], the page is cross-origin isolated
/// (`crossOriginIsolated`), so LLE mode's workers can share memory.
pub const COOP: &str = "same-origin";
/// `Cross-Origin-Embedder-Policy` on every answer: `require-corp`, which Safari supports (not `credentialless`). What the
/// page loads from another origin is CORS (the relay, an image store); a WebSocket (a link) is not subject to it.
pub const COEP: &str = "require-corp";
/// `Cross-Origin-Resource-Policy` on every response: no other origin's page loads these without CORS.
pub const CORP: &str = "same-origin";

/// The landing site's policy: its own files and nothing else, no base or form target, no plugin, never framed.
pub const SITE_CSP: &str =
    "default-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'";

/// The landing site's paths whose answers carry more headers, in a static host's patterns: ngfxe's schemas, each served
/// at its `$id` (`/schemas/<file>`, which the site's build copies), typed as JSON Schema whatever a host's own table
/// says of `.json`, and readable by a page of any origin, since a validator on another site fetches them (no
/// credentials, nothing private: `*`). The site's `Cross-Origin-Resource-Policy` stays `same-origin`: a CORS answer is
/// never held to it.
pub const SITE_PATH_HEADERS: [(&str, &str, &str); 2] = [
    ("/schemas/*", "Content-Type", "application/schema+json"),
    ("/schemas/*", "Access-Control-Allow-Origin", "*"),
];

/// The landing site's `_headers` (its Worker's, `deploy/workers/site/_headers`, its comments aside): every path, the
/// app's [`base_headers`] with [`SITE_CSP`]; then [`SITE_PATH_HEADERS`], a block a path.
#[must_use]
pub fn site_headers_file() -> String {
    let mut out = String::from("/*\n");
    for (name, value) in base_headers(SITE_CSP) {
        out.push_str(&format!("  {name}: {value}\n"));
    }
    let mut last = "";
    for (path, name, value) in SITE_PATH_HEADERS {
        if path != last {
            out.push_str(&format!("\n{path}\n"));
            last = path;
        }
        out.push_str(&format!("  {name}: {value}\n"));
    }
    out
}
