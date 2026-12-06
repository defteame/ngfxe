// SPDX-License-Identifier: MPL-2.0

//! The header policy the sites send: a static host's `_headers` and the local stack's nginx holding the same headers,
//! path by path; the landing site's `_headers` the same headers with its own policy.

/// The policy that a static host's `_headers`, the local stack's nginx and the preview's `site-policy.json` (its pair,
/// `site_policy.rs`) are written from.
#[test]
fn the_sites_policy() {
    let file = ngfxe_site_policy::headers_file(&[String::from("https://gw.ngfxe.com")]);
    for line in [
        "/*",
        "  Content-Security-Policy: script-src 'self' 'wasm-unsafe-eval'; connect-src 'self' https://gw.ngfxe.com; \
         manifest-src 'self'; worker-src 'self'; frame-ancestors 'none'",
        "  Cross-Origin-Opener-Policy: same-origin",
        "  Cross-Origin-Embedder-Policy: require-corp",
        "  Cross-Origin-Resource-Policy: same-origin",
        "  X-Content-Type-Options: nosniff",
        "  Referrer-Policy: no-referrer",
        "/env.json",
        "  Cache-Control: public, max-age=0, must-revalidate",
        "/pass/*",
        "  Cache-Control: no-store",
        // the installable page: its service worker revalidated at each check, its manifest's type
        "/sw.js",
        "  Cache-Control: no-cache",
        "/manifest.webmanifest",
        "  Content-Type: application/manifest+json",
    ] {
        assert!(file.lines().any(|l| l == line), "{line:?} in\n{file}");
    }
    assert_eq!(ngfxe_site_policy::csp(&[]), ngfxe_site_policy::CSP);
    // the local stack's nginx: the same headers, each location with every base one, `always`
    let gw = [String::from("http://127.0.0.1:8441")];
    let conf = ngfxe_site_policy::nginx_server(
        &gw,
        &ngfxe_site_policy::NginxSite {
            listen: 8080,
            root: "/srv/site",
            images: Some("/srv/images"),
        },
    );
    let policy = ngfxe_site_policy::csp(&gw);
    for at in [
        "location / {",
        "location = /env.json {",
        "location /pass/ {",
        "location = /sw.js {",
        "location = /manifest.webmanifest {",
        "location /images/ {",
    ] {
        let block = conf
            .split(at)
            .nth(1)
            .and_then(|b| b.split("\n    }").next())
            .unwrap_or_else(|| panic!("{at} in\n{conf}"));
        for (name, value) in ngfxe_site_policy::base_headers(&policy) {
            assert!(
                block.contains(&format!("add_header {name} \"{value}\" always;")),
                "{at}: {name} in\n{conf}"
            );
        }
    }
    for line in [
        "    listen 8080;",
        "    root /srv/site;",
        "    absolute_redirect off;",
        "    gzip off;",
        "        try_files $uri $uri/ =404;",
        "        add_header Cache-Control \"public, max-age=0, must-revalidate\" always;",
        "        add_header Cache-Control \"no-store\" always;",
        "        add_header Cache-Control \"no-cache\" always;",
        "        types { }",
        "        default_type application/manifest+json;",
        "        alias /srv/images/;",
    ] {
        assert!(conf.lines().any(|l| l == line), "{line:?} in\n{conf}");
    }
    // a type is the location's, never a second Content-Type header
    assert!(!conf.contains("add_header Content-Type"), "{conf}");
    // and the static host's file holds the same policy, path by path
    let hosted = ngfxe_site_policy::headers_file(&gw);
    for (name, value) in ngfxe_site_policy::base_headers(&policy) {
        assert!(hosted.contains(&format!("  {name}: {value}\n")), "{name}");
    }
    for (path, name, value) in ngfxe_site_policy::PATH_HEADERS {
        assert!(hosted.contains(&format!("{path}\n  {name}: {value}\n")), "{path}");
    }
}

/// The landing site's `_headers`: the app's headers, its own policy in place of the app's, every path; ngfxe's schemas
/// typed as JSON Schema and readable from any origin, the site's resource policy left as it is.
#[test]
fn the_landing_sites_policy() {
    let file = ngfxe_site_policy::site_headers_file();
    let mut want = String::from("/*\n");
    for (name, value) in ngfxe_site_policy::base_headers(ngfxe_site_policy::SITE_CSP) {
        want.push_str(&format!("  {name}: {value}\n"));
    }
    want.push_str("\n/schemas/*\n  Content-Type: application/schema+json\n  Access-Control-Allow-Origin: *\n");
    assert_eq!(file, want);
    // one resource policy for every path: a CORS answer is never held to it, and a second value would join the first
    assert_eq!(file.matches("Cross-Origin-Resource-Policy:").count(), 1);
    assert!(file.contains("  Content-Security-Policy: default-src 'self'; base-uri 'none'; form-action 'none'; "));
    assert!(!file.contains("wasm-unsafe-eval"), "the landing site runs no wasm");
}
