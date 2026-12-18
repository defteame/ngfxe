// SPDX-License-Identifier: MPL-2.0

//! `release answers --site URL`: **how a hosted app answers for its WebAssembly modules.** Every `.wasm` file the app
//! loads must come content-encoded (`Content-Encoding` gzip, br, zstd, …) or with a `Content-Length`. Chrome stops a
//! dedicated worker's response body that has neither (a chunked body sent as it is) after 4 MiB while a DevTools session
//! is attached to the worker, measured on Chrome 153; the modules are 5.7-12.2 MB, so an answer like that would leave a
//! phone's start waiting for good wherever DevTools is open (a developer, a tester, a check driven through Chrome).
//! Encoded bodies and bodies with a length came whole in every run. Run by hand when a release is checked on its host.
//!
//! The modules are found as a browser finds them: the site's page, the scripts it names under `assets/`, the scripts
//! those name in turn (the workers), and every `.wasm` file any of them names. Each module is asked for as a browser
//! asks (`Accept-Encoding: gzip, deflate, br, zstd` and a browser's `User-Agent`, nothing that names who asks), its
//! body read and dropped. A module that fails is named with its status and the headers that decide it. curl makes the
//! requests (Windows ships it, as Linux does).

use std::collections::{BTreeSet, VecDeque};

use anyhow::{Context, Result, bail};

/// A browser's `User-Agent`, so that the host answers as it answers a browser; it names no one.
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Safari/537.36";
/// What a browser accepts.
const ACCEPT_ENCODING: &str = "gzip, deflate, br, zstd";
/// The most scripts followed: a page names a few dozen.
const MOST_SCRIPTS: usize = 400;

/// What decides an answer: its status and the headers that say how its body comes.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) status: Option<u16>,
    pub(crate) content_length: Option<String>,
    pub(crate) content_encoding: Option<String>,
    pub(crate) transfer_encoding: Option<String>,
}

impl Answer {
    /// The last response in `raw` (curl's `-D -`: one block a response, a redirect's or an interim one before it).
    pub(crate) fn parse(raw: &str) -> Answer {
        let mut a = Answer::default();
        for line in raw.lines().map(str::trim_end) {
            if line.starts_with("HTTP/") {
                a = Answer {
                    status: line.split_whitespace().nth(1).and_then(|s| s.parse().ok()),
                    ..Answer::default()
                };
            } else if let Some((k, v)) = line.split_once(':') {
                let v = Some(v.trim().to_owned());
                match k.trim().to_ascii_lowercase().as_str() {
                    "content-length" => a.content_length = v,
                    "content-encoding" => a.content_encoding = v,
                    "transfer-encoding" => a.transfer_encoding = v,
                    _ => {}
                }
            }
        }
        a
    }

    /// The headers that decide it, as a line.
    fn said(&self) -> String {
        let h = |v: &Option<String>| v.as_deref().unwrap_or("none").to_owned();
        format!(
            "status {}, Content-Length {}, Content-Encoding {}, Transfer-Encoding {}",
            self.status.map_or_else(|| String::from("none"), |s| s.to_string()),
            h(&self.content_length),
            h(&self.content_encoding),
            h(&self.transfer_encoding)
        )
    }
}

/// The rule for module `file`'s answer: a 200, its body content-encoded or of a stated length. The error names the
/// file, its headers and what the failure means.
pub(crate) fn verdict(file: &str, a: &Answer) -> Result<(), String> {
    if a.status != Some(200) {
        return Err(format!("{file}: not a 200 ({})", a.said()));
    }
    let encoded = a
        .content_encoding
        .as_deref()
        .is_some_and(|e| !e.is_empty() && !e.eq_ignore_ascii_case("identity"));
    if encoded || a.content_length.is_some() {
        return Ok(());
    }
    Err(format!(
        "{file}: neither content-encoded nor with a length ({}): Chrome can stop such a body after 4 MiB in a \
         worker with DevTools attached, and the phone's start then waits for good; serve it with its length or \
         encoded",
        a.said()
    ))
}

/// The `.js` and `.wasm` names in `text` (a page or a script): file names as a build names its assets.
fn names(text: &str, ext: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while let Some(at) = text[i..].find(ext).map(|k| k + i) {
        let end = at + ext.len();
        let mut start = at;
        while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || b"_-.".contains(&bytes[start - 1])) {
            start -= 1;
        }
        let name = text[start..end].trim_start_matches('.');
        // a file's name in a string or a path (after a quote or a slash), not a property of a minified variable
        // (`M.wasm`), a bare extension or a longer one's head
        let before = start.checked_sub(1).map(|k| bytes[k]);
        let next = bytes.get(end).copied().unwrap_or(b'"');
        let quoted = before.is_some_and(|b| b"\"'`/".contains(&b));
        if quoted && name.len() > ext.len() && !next.is_ascii_alphanumeric() {
            out.insert(name.to_owned());
        }
        i = end;
    }
    out
}

/// curl, as this command runs it.
fn curl() -> std::process::Command {
    let mut c = crate::util::process::clean("curl");
    c.args(["-s", "--proto", "=https,http", "-A", USER_AGENT]);
    c
}

/// `url`'s body as text, decoded (curl's `--compressed`); a failure names the address.
fn text(url: &str) -> Result<String> {
    let out = curl()
        .args(["-fL", "--compressed"])
        .arg(url)
        .output()
        .context("cannot run curl")?;
    if !out.status.success() {
        bail!("cannot read {url}: {}", crate::util::process::merged(&out));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `url` asked for as a browser asks: its answer's headers (its body read and dropped).
fn headers(url: &str) -> Result<Answer> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = curl()
        .args(["-D", "-", "-o", null, "-H"])
        .arg(format!("Accept-Encoding: {ACCEPT_ENCODING}"))
        .arg(url)
        .output()
        .context("cannot run curl")?;
    if !out.status.success() {
        bail!("cannot ask {url}: {}", crate::util::process::merged(&out));
    }
    Ok(Answer::parse(&String::from_utf8_lossy(&out.stdout)))
}

/// `release answers --site URL`: every module the app at `site` loads, held to [`verdict`]; whether all passed.
pub(crate) fn run(site: &str) -> Result<bool> {
    let base = format!("{}/", site.trim_end_matches('/'));
    let page = text(&base)?;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut todo: VecDeque<String> = names(&page, ".js").into_iter().collect();
    let mut modules: BTreeSet<String> = BTreeSet::new();
    while let Some(script) = todo.pop_front() {
        if !seen.insert(script.clone()) || seen.len() > MOST_SCRIPTS {
            continue;
        }
        // a script of the page's own (its assets); one the page names elsewhere is not followed
        let Ok(js) = text(&format!("{base}assets/{script}")) else {
            continue;
        };
        modules.extend(names(&js, ".wasm"));
        todo.extend(names(&js, ".js").into_iter().filter(|n| !seen.contains(n)));
    }
    if modules.is_empty() {
        bail!(
            "release answers: no .wasm file found from {base} ({} script(s) read): is it the app's address?",
            seen.len()
        );
    }
    let mut failed = 0;
    for m in &modules {
        let a = headers(&format!("{base}assets/{m}"))?;
        match verdict(m, &a) {
            Ok(()) => println!("release answers: {m}: ok ({})", a.said()),
            Err(why) => {
                failed += 1;
                println!("release answers: FAILED {why}");
            }
        }
    }
    println!(
        "release answers: {} module(s) from {} script(s) at {base}: {}",
        modules.len(),
        seen.len(),
        if failed == 0 {
            String::from("each content-encoded or with its length")
        } else {
            format!("{failed} FAILED")
        }
    );
    Ok(failed == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// prod's answer for a module (Cloudflare, 2026-12-11): chunked, compressed on the way
    const PROD: &str = "HTTP/1.1 200 OK\r\nDate: Thu, 10 Dec 2026 23:35:01 GMT\r\nContent-Type: application/wasm\r\n\
                        Transfer-Encoding: chunked\r\nConnection: keep-alive\r\nCF-Cache-Status: HIT\r\n\
                        Content-Encoding: zstd\r\nServer: cloudflare\r\n\r\n";
    /// the local preview's (`npm run preview`): its length, as it is
    const PREVIEW: &str = "HTTP/1.1 200 OK\r\nX-Content-Type-Options: nosniff\r\nContent-Length: 12226452\r\n\
                           Content-Type: application/wasm\r\n\r\n";
    /// a body streamed with neither (a server piping a file): the answer that stalls
    const CHUNKED: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/wasm\r\ncache-control: no-store\r\n\
                           Date: Thu, 10 Dec 2026 23:35:01 GMT\r\nConnection: keep-alive\r\nKeep-Alive: timeout=5\r\n\
                           Transfer-Encoding: chunked\r\n\r\n";

    #[test]
    fn an_encoded_body_or_one_with_its_length_passes() {
        assert_eq!(verdict("m.wasm", &Answer::parse(PROD)), Ok(()));
        assert_eq!(verdict("m.wasm", &Answer::parse(PREVIEW)), Ok(()));
        let h2 = "HTTP/2 200\r\ncontent-type: application/wasm\r\ncontent-length: 5717669\r\n\r\n";
        assert_eq!(verdict("m.wasm", &Answer::parse(h2)), Ok(()));
    }

    #[test]
    fn a_body_with_neither_fails_naming_the_file_and_its_headers() {
        let e = verdict("ngfxe_web_core_bg-1gGnwb9p.wasm", &Answer::parse(CHUNKED)).unwrap_err();
        assert!(
            e.starts_with("ngfxe_web_core_bg-1gGnwb9p.wasm: neither content-encoded nor with a length"),
            "{e}"
        );
        assert!(
            e.contains("status 200, Content-Length none, Content-Encoding none, Transfer-Encoding chunked"),
            "{e}"
        );
        assert!(e.contains("4 MiB") && e.contains("DevTools"), "the reason said: {e}");
        // `identity` encodes nothing; an HTTP/2 body with no length is the same
        let identity = CHUNKED.replace("\r\n\r\n", "\r\nContent-Encoding: identity\r\n\r\n");
        assert!(verdict("m.wasm", &Answer::parse(&identity)).is_err());
        let h2 = "HTTP/2 200\r\ncontent-type: application/wasm\r\n\r\n";
        assert!(verdict("m.wasm", &Answer::parse(h2)).is_err());
    }

    #[test]
    fn anything_but_a_200_fails_and_the_last_response_decides() {
        let e = verdict(
            "m.wasm",
            &Answer::parse("HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\n"),
        )
        .unwrap_err();
        assert!(e.contains("not a 200 (status 404"), "{e}");
        // an interim answer or a redirect before the module's own: the last block is the module's
        let two = format!("HTTP/1.1 100 Continue\r\n\r\n{PREVIEW}");
        assert_eq!(verdict("m.wasm", &Answer::parse(&two)), Ok(()));
        let redirected =
            format!("HTTP/1.1 301 Moved Permanently\r\nLocation: /x\r\nContent-Length: 0\r\n\r\n{CHUNKED}");
        assert!(verdict("m.wasm", &Answer::parse(&redirected)).is_err());
    }

    #[test]
    fn the_names_a_page_and_its_scripts_give() {
        let page = r#"<script type="module" src="./assets/main-BcbTOA1w.js"></script>
<link rel="modulepreload" href="./assets/src-BmpLTaUb.js">"#;
        assert_eq!(
            names(page, ".js").into_iter().collect::<Vec<_>>(),
            ["main-BcbTOA1w.js", "src-BmpLTaUb.js"]
        );
        let script = r#"new URL("worker-tiku-D6JyhPQQ.js",import.meta.url);"ngfxe_web_core_bg-CuPO4N7A.wasm";x.wasm2;M.wasm,N.wasm"#;
        assert_eq!(
            names(script, ".wasm").into_iter().collect::<Vec<_>>(),
            ["ngfxe_web_core_bg-CuPO4N7A.wasm"]
        );
        assert_eq!(
            names(script, ".js").into_iter().collect::<Vec<_>>(),
            ["worker-tiku-D6JyhPQQ.js"]
        );
    }
}
