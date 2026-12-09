// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge` (`ngfxe_hostlink::bridge`): a web page's host links — the phone's cable and air to a PC tool on this
//! computer. It serves ngfxe's own pages, the hosted app's and the one previewed on this computer, and the origins
//! `--allow-origin` adds. It runs until the process is stopped; what it does is printed a line at a time.
//!
//! It takes the first free port of a short list, where the page looks too, so a person has nothing to set up. One is
//! enough for every page: a second says where the first is and ends.

use std::sync::Arc;

use ngfxe_host::console::{Console, To};
use ngfxe_hostlink::bridge::{OpenError, Options, Server};
use ngfxe_site_policy::{BRIDGE_PORTS, HOSTED_APP, PREVIEW_PORT};

use crate::exit;

/// `ngfxe bridge`'s arguments.
#[derive(clap::Args, Debug)]
pub(crate) struct BridgeArgs {
    /// One port on 127.0.0.1 instead of the first free one of the list (8432, 8532, 18432, 28432). The hosted site looks
    /// only at the list: another port is for a page you serve yourself
    #[arg(long, value_name = "PORT")]
    port: Option<u16>,
    /// Another page's origin that may open links (`https://example.org`), besides ngfxe's own; repeat for more
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    origins: Vec<String>,
    /// Serve only the pages --allow-origin names, not ngfxe's own
    #[arg(long, requires = "origins")]
    only: bool,
}

impl BridgeArgs {
    /// The pages it serves: ngfxe's own (the hosted app, the one previewed on this computer) unless `--only`, and those
    /// named.
    fn pages(&self) -> Vec<String> {
        let mut pages = Vec::new();
        if !self.only {
            pages.push(HOSTED_APP.to_owned());
            pages.push(format!("http://127.0.0.1:{PREVIEW_PORT}"));
        }
        for o in &self.origins {
            let o = o.trim_end_matches('/').to_owned();
            if !pages.contains(&o) {
                pages.push(o);
            }
        }
        pages
    }
}

/// What the server's threads say, a line each on stderr (the console is this thread's).
#[allow(
    clippy::print_stderr,
    reason = "the server's threads report as they go; the console belongs to the main thread"
)]
fn say() -> ngfxe_hostlink::bridge::Say {
    Arc::new(|l: &str| eprintln!("ngfxe: {l}"))
}

/// Why the bridge did not start, in words, and the exit code.
fn refusal(e: &OpenError, one: bool) -> (To, String, u8) {
    match e {
        OpenError::Running(port) => (
            To::Out,
            format!(
                "ngfxe bridge is running already, on port {port}. One is enough for every page: leave it running, and \
                 close this one. To start it with other options, stop the first."
            ),
            exit::OK,
        ),
        OpenError::Taken(ports) => {
            let ports: Vec<String> = ports.iter().map(ToString::to_string).collect();
            let what = if one {
                "Give --port another one, or leave it out: the bridge then finds a free one by itself."
            } else {
                "The site looks for the bridge at these ports alone: close one of the programs that use them (on \
                 Windows, `netstat -ano` lists who does), then start the bridge again."
            };
            (
                To::Err,
                format!(
                    "ngfxe bridge: no port to listen on. In use by other programs: {}. {what}",
                    ports.join(", ")
                ),
                exit::REJECTED,
            )
        }
        OpenError::Io(e) => (
            To::Err,
            format!("ngfxe bridge: this computer does not let it listen on 127.0.0.1 ({e})"),
            exit::REJECTED,
        ),
    }
}

/// `ngfxe bridge`: until the process is stopped.
pub(crate) fn bridge(a: &BridgeArgs, con: &mut Console) -> u8 {
    let pages = a.pages();
    let s = match Server::open(
        Options {
            ports: a.port.map_or_else(|| BRIDGE_PORTS.to_vec(), |p| vec![p]),
            origins: pages.clone(),
        },
        say(),
    ) {
        Ok(s) => s,
        Err(e) => {
            let (to, words, code) = refusal(&e, a.port.is_some());
            con.line(to, &words);
            return code;
        }
    };
    let port = s.addr().port();
    let elsewhere = if BRIDGE_PORTS.contains(&port) {
        String::new()
    } else {
        format!(
            "ngfxe's own pages do not look for it on port {port}: open a page with ?links=ws://127.0.0.1:{port}, and let \
             its Content-Security-Policy connect there.\n"
        )
    };
    con.text(
        To::Out,
        &format!(
            "ngfxe bridge is running on port {port}, for {}.\n{elsewhere}\
             Leave this window open while a phone in the browser uses a PC tool. Ctrl+C stops it.\n\
             In the page, turn a link on in the phone's PC tools. The browser then asks whether the site may reach other \
             apps on this device: choose Allow.\n\
             Safari does not let a site do that: use the desktop app there.\n",
            pages.join(" and ")
        ),
    );
    con.flush();
    s.run();
    exit::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(origins: &[&str], only: bool) -> BridgeArgs {
        BridgeArgs {
            port: None,
            origins: origins.iter().map(|o| (*o).to_owned()).collect(),
            only,
        }
    }

    #[test]
    fn ngfxes_own_pages_are_served_unless_only_others_are_wanted() {
        let own = ["https://app.ngfxe.com", "http://127.0.0.1:8431"];
        assert_eq!(args(&[], false).pages(), own);
        assert_eq!(
            args(&["https://a.example/", "https://app.ngfxe.com"], false).pages(),
            [own[0], own[1], "https://a.example"],
            "added to the defaults, once"
        );
        assert_eq!(args(&["https://a.example"], true).pages(), ["https://a.example"]);
    }

    #[test]
    fn why_it_did_not_start_is_said_in_words() {
        let (to, words, code) = refusal(&OpenError::Running(8532), false);
        assert!(
            matches!(to, To::Out) && code == exit::OK,
            "a bridge that runs is no failure"
        );
        assert!(words.contains("running already, on port 8532"), "{words}");
        let (_, words, code) = refusal(&OpenError::Taken(BRIDGE_PORTS.to_vec()), false);
        assert_eq!(code, exit::REJECTED);
        assert!(words.contains("8432, 8532, 18432, 28432"), "{words}");
        assert!(!words.contains("os error"), "{words}");
        assert!(refusal(&OpenError::Taken(vec![9]), true).1.contains("leave it out"));
    }
}
