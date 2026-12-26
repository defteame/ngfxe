// SPDX-License-Identifier: MPL-2.0

//! A whole call of a PC through the phone's modem: the operator's network dialled, a file fetched from the operator's
//! site and the call ended. [`call`] takes any [`Line`] to the modem; [`super::way`] has the lines.

use std::time::Duration;

use ngfxe_ipnet::sample;
use ngfxe_pc::Error;
use ngfxe_pc::io::Line;

use super::page::Page;
use super::{Dialup, Stage};

/// The file: the site's picture.
const FILE: &str = "/photo.jpg";
/// How long an answer takes at most before the PC asks again: a modem that dials takes any byte for a hang-up (V.250
/// §5.6.1), so a command waits longer.
const AGAIN: Duration = Duration::from_secs(3);
const COMMAND: Duration = Duration::from_secs(30);
/// How long the way to an address takes at most, and the file.
const DIAL: Duration = Duration::from_secs(90);
const FETCH: Duration = Duration::from_secs(240);
/// A turn on the line.
const TURN: Duration = Duration::from_millis(100);

/// What a call came to.
#[derive(Debug)]
pub struct Call {
    /// The PC.
    pub pc: Dialup,
    /// The file as it came.
    pub page: Page,
    /// How long it took to the address.
    pub dialled: Option<Duration>,
    /// How long the file took from there.
    pub fetched: Option<Duration>,
    /// Where the call stood when the PC hung up.
    pub reached: Stage,
}

/// The call over `line`, from the first command to the modem's word that it hung up. A line that ends stops it where it
/// stood.
///
/// # Errors
/// The line's, but for its end.
pub async fn call<L: Line>(line: &mut L) -> Result<Call, Error> {
    let mut c = Call {
        pc: Dialup::new("internet"),
        page: Page::new(sample::HOST, FILE),
        dialled: None,
        fetched: None,
        reached: Stage::Command(0),
    };
    let from = line.io().now();
    let mut said_at = from;
    loop {
        let now = line.io().now();
        match c.pc.stage {
            Stage::Up => {
                let up = *c.dialled.get_or_insert(now - from);
                c.page.turn(now, &mut c.pc);
                if c.page.over {
                    c.fetched = Some(now - from - up);
                    break;
                }
                if now - from - up > FETCH {
                    break;
                }
            }
            Stage::Down(_) => break,
            _ if now - from > DIAL => break,
            Stage::Command(_) if now - said_at < COMMAND => {}
            _ if now - said_at > AGAIN => c.pc.again(),
            _ => {}
        }
        let out = c.pc.say();
        if !out.is_empty() {
            line.send(&out)?;
            said_at = now;
        }
        match line.receive(now + TURN).await {
            Ok(got) => c.pc.hear(&got),
            Err(Error::Closed) => break,
            Err(e) => return Err(e),
        }
    }
    c.reached = c.pc.stage.clone();
    if c.reached == Stage::Up {
        c.pc.hang_up();
        line.send(&c.pc.say())?;
        let until = line.io().now() + AGAIN;
        while line.io().now() < until && c.pc.stage == Stage::Up {
            match line.receive(until).await {
                Ok(got) => c.pc.hear(&got),
                Err(Error::Closed) => break,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(c)
}

impl Call {
    /// Whether the call did all it was for, in a line either way.
    ///
    /// # Errors
    /// It did not, and what is missing.
    pub fn judge(&self) -> Result<String, String> {
        let want = sample::fetch("GET", FILE, None, b"").body;
        let (head, body) = self.page.parts().unwrap_or_default();
        let secs = |d: Option<Duration>| d.map_or(-1.0, |d| d.as_secs_f64());
        let line = format!(
            "the modem answered {:?}; address {:?}, name servers {:?} after {:.1} s; {} of {} octets of the picture after \
             {:.1} s; {:?}",
            self.pc.lines,
            self.pc.address,
            self.pc.dns,
            secs(self.dialled),
            body.len(),
            want.len(),
            secs(self.fetched),
            self.pc.stage
        );
        let good = self.reached == Stage::Up
            && self.pc.address[..2] == ngfxe_ipnet::NET
            && self.pc.dns[0] == ngfxe_ipnet::GATEWAY
            && head.starts_with("HTTP/1.1 200")
            && body == want
            && self.pc.stage == Stage::Down(String::from("hung up"));
        if good { Ok(line) } else { Err(line) }
    }
}
