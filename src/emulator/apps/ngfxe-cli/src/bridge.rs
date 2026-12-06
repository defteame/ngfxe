// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge` (`ngfxe_hostlink::bridge`): a web page's host links — the phone's cable and air to a PC tool on this
//! computer — for a page served elsewhere: previewed on this machine (`npm run preview`, whose origin it allows unless
//! told others) or hosted. It runs until the process is stopped; what it does is printed a line at a time. The page
//! itself is served by its own static servers: `npm run preview`, the local stack, the hosted site.

use std::sync::Arc;

use ngfxe_host::console::{Console, To};
use ngfxe_hostlink::bridge::{BRIDGE_LIMITS, Options, Server};
use ngfxe_site_policy::{BRIDGE_PORT, PREVIEW_PORT};

use crate::exit;

/// `ngfxe bridge`'s arguments.
#[derive(clap::Args, Debug)]
pub(crate) struct BridgeArgs {
    /// The port on 127.0.0.1 the page's WebSockets come to (the local site's page looks for it there)
    #[arg(long, value_name = "PORT", default_value_t = BRIDGE_PORT)]
    port: u16,
    /// A page's origin that may open the links (`https://example.org`); repeat for more (default: the page previewed
    /// on this computer, http://127.0.0.1:8431)
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    origins: Vec<String>,
}

/// What the server's threads say, a line each on stderr (the console is this thread's).
#[allow(
    clippy::print_stderr,
    reason = "the server's threads report as they go; the console belongs to the main thread"
)]
fn say() -> ngfxe_hostlink::bridge::Say {
    Arc::new(|l: &str| eprintln!("ngfxe: {l}"))
}

/// `ngfxe bridge`: until the process is stopped.
pub(crate) fn bridge(a: &BridgeArgs, con: &mut Console) -> u8 {
    let origins = if a.origins.is_empty() {
        vec![format!("http://127.0.0.1:{PREVIEW_PORT}")]
    } else {
        a.origins.clone()
    };
    let s = match Server::bind(
        Options {
            port: a.port,
            origins: origins.clone(),
        },
        say(),
    ) {
        Ok(s) => s,
        Err(e) => {
            con.text(
                To::Err,
                &format!("ngfxe bridge: cannot listen on 127.0.0.1:{}: {e}\n", a.port),
            );
            return exit::REJECTED;
        }
    };
    let port = s.addr().port();
    let told = if port == BRIDGE_PORT {
        String::from("the local site's page looks for it here")
    } else {
        format!(
            "the local site's page looks for ws://127.0.0.1:{BRIDGE_PORT}; open it with ?links=ws://127.0.0.1:{port} (its \
             CSP connect-src must allow it)"
        )
    };
    con.text(
        To::Out,
        &format!(
            "ngfxe bridge: ws://127.0.0.1:{port}/link for the pages of {} ({told})\n{BRIDGE_LIMITS}\n",
            origins.join(", "),
        ),
    );
    con.flush();
    s.run();
    exit::OK
}
