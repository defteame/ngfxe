// SPDX-License-Identifier: MPL-2.0

//! Where a page's search for `ngfxe bridge` goes next ([`Walk`]), from what the browser has said of the socket it waits
//! for and of its permission. Apart from the sockets (`crate::web`), so it is tested without a browser.
//!
//! The bridge's ports are tried in order, one at a time. The browser may ask the person whether the page may reach this
//! computer, and one question has to do for the whole search. Measured with Chrome 158 and Firefox 161 on an https page,
//! the sockets opened by a worker as the app's are \[C:run\]:
//!
//! - a port nothing listens on fails whatever the person answers: at once in Chrome, which shows its question all the
//!   same, and after 2 s in Firefox on Windows, which shows none;
//! - a port something listens on brings the question, and its socket stays connecting until it is answered. The browser
//!   has connected by then and says nothing yet: a server that does not wait for it (the bridge gives a request 5 s) has
//!   hung up when the person takes longer, and the socket then fails as *Allow* is chosen. So the port the question
//!   stood at is tried again;
//! - *Allow* answers for every port after it (the permission `loopback-network` is then `granted`), and *Block* ends
//!   this socket and the next ones at once (`denied`);
//! - a question closed without an answer ends the socket and leaves `prompt`: the next port would ask again, so the
//!   search stops there. Firefox also ends a socket 20 s after it was opened, with its question still standing: the
//!   search then waits for the permission alone, and goes on when the answer is *Allow*.

use crate::state::LinkState;

/// How long a program that took the connection may take to be the bridge, once the browser lets the page through.
const ANSWER_US: u64 = 3_000_000;
/// A socket still connecting after this is waiting for the person: a port nothing listens on has failed by then.
const CHROMIUM_ASKS_US: u64 = 300_000;
/// The same for the browsers that try a dead port again for two seconds.
const OTHERS_ASK_US: u64 = 2_500_000;
/// How long the permission may take to follow the end of the socket that waited for it.
const SETTLES_US: u64 = 500_000;

/// What the browser says of reaching this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leave {
    /// Allowed, or a browser that asks nobody (or has not said yet).
    Free,
    /// The person is asked, or would be.
    Asks,
    /// Not allowed.
    Denied,
}

/// The socket the search waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waits {
    /// The server is the bridge, and has the page's request.
    pub(crate) bridge: bool,
    /// The socket ended: how long it lived, and how long ago.
    pub(crate) ended: Option<(u64, u64)>,
}

/// What the search does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Waits for this socket.
    Wait,
    /// Opens another to the same port.
    Again,
    /// Goes on to the next port.
    Next,
    /// Lets the socket go, and waits for the person's answer alone.
    Park,
    /// Ends without a link: what is shown says why.
    End,
}

/// The search at one port after another.
#[derive(Clone, Debug)]
pub(crate) struct Walk {
    asks_us: u64,
    /// When this socket was opened, and when the browser let it through.
    began: u64,
    through: Option<u64>,
    /// The question stood at this port, whose server may have given up before it was answered.
    asked_here: bool,
}

impl Walk {
    /// A search in a Chromium browser, or another.
    pub(crate) const fn new(chromium: bool) -> Walk {
        Walk {
            asks_us: if chromium { CHROMIUM_ASKS_US } else { OTHERS_ASK_US },
            began: 0,
            through: None,
            asked_here: false,
        }
    }

    /// A socket to the next port, or the same one again, is opened at `now`.
    pub(crate) fn opens(&mut self, now: u64) {
        (self.began, self.through) = (now, None);
    }

    /// The search at `now`: what it does, and what to show meanwhile. No socket: it waits for the person's answer.
    pub(crate) fn look(&mut self, now: u64, leave: Leave, w: Option<Waits>) -> (Turn, LinkState) {
        let asks = leave == Leave::Asks;
        let Some(w) = w else {
            self.asked_here = false;
            return match leave {
                Leave::Asks => (Turn::Wait, LinkState::Unanswered),
                Leave::Free => (Turn::Again, LinkState::Looking),
                Leave::Denied => (Turn::End, LinkState::Denied),
            };
        };
        if let Some((lived, since)) = w.ended {
            if leave == Leave::Denied {
                return (Turn::End, LinkState::Denied);
            }
            if asks && lived >= self.asks_us {
                // the socket may end a moment before the permission says what was answered
                return if since < SETTLES_US {
                    (Turn::Wait, LinkState::Asking)
                } else {
                    (Turn::Park, LinkState::Unanswered)
                };
            }
            let again = core::mem::take(&mut self.asked_here);
            return (if again { Turn::Again } else { Turn::Next }, LinkState::Looking);
        }
        if asks && !w.bridge {
            // the person's time is not the server's
            self.through = None;
            let standing = now.saturating_sub(self.began) >= self.asks_us;
            self.asked_here |= standing;
            let shown = if standing {
                LinkState::Asking
            } else {
                LinkState::Looking
            };
            return (Turn::Wait, shown);
        }
        // the browser is out of the way: a program that is not the bridge has this long to say so
        let through = *self.through.get_or_insert(now);
        if now.saturating_sub(through) > ANSWER_US {
            self.asked_here = false;
            return (Turn::Next, LinkState::Looking);
        }
        (Turn::Wait, LinkState::Looking)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000;
    const WAITS: Option<Waits> = Some(Waits {
        bridge: false,
        ended: None,
    });

    const fn ended(lived: u64, since: u64) -> Option<Waits> {
        Some(Waits {
            bridge: false,
            ended: Some((lived, since)),
        })
    }

    fn walk(chromium: bool) -> Walk {
        let mut w = Walk::new(chromium);
        w.opens(10 * S);
        w
    }

    #[test]
    fn a_dead_port_is_passed_by_whatever_the_browser_would_ask() {
        for (chromium, lived) in [(true, 30_000), (false, 2_050_000)] {
            for leave in [Leave::Free, Leave::Asks] {
                let mut w = walk(chromium);
                // the phone may look late: how long the socket lived counts
                assert_eq!(w.look(19 * S, leave, ended(lived, 6 * S)).0, Turn::Next, "{leave:?}");
            }
        }
    }

    #[test]
    fn the_person_may_take_as_long_as_they_like() {
        // the permission is read a moment after the search began: nothing of that moment counts against the server
        let mut w = walk(true);
        assert_eq!(w.look(10 * S, Leave::Free, WAITS), (Turn::Wait, LinkState::Looking));
        assert_eq!(w.look(10 * S + 100_000, Leave::Asks, WAITS).1, LinkState::Looking);
        assert_eq!(w.look(11 * S, Leave::Asks, WAITS), (Turn::Wait, LinkState::Asking));
        assert_eq!(w.look(600 * S, Leave::Asks, WAITS), (Turn::Wait, LinkState::Asking));
        assert_eq!(w.look(601 * S, Leave::Free, WAITS), (Turn::Wait, LinkState::Looking));
        // the server had hung up meanwhile: the same port again, once
        assert_eq!(w.look(601 * S, Leave::Free, ended(591 * S, 0)).0, Turn::Again);
        w.opens(601 * S);
        assert_eq!(w.look(601 * S, Leave::Free, ended(20_000, 0)).0, Turn::Next);
    }

    #[test]
    fn a_refusal_and_a_closed_question_end_the_search() {
        let mut w = walk(true);
        assert_eq!(w.look(12 * S, Leave::Asks, WAITS).1, LinkState::Asking);
        assert_eq!(
            w.look(13 * S, Leave::Denied, ended(3 * S, 0)),
            (Turn::End, LinkState::Denied)
        );
        let mut w = walk(true);
        assert_eq!(w.look(12 * S, Leave::Asks, WAITS).1, LinkState::Asking);
        // a moment for the permission to follow: it may have been Allow
        assert_eq!(
            w.look(13 * S, Leave::Asks, ended(3 * S, 1000)),
            (Turn::Wait, LinkState::Asking)
        );
        assert_eq!(w.clone().look(13 * S, Leave::Free, ended(3 * S, 2000)).0, Turn::Again);
        assert_eq!(
            w.look(14 * S, Leave::Asks, ended(3 * S, S)),
            (Turn::Park, LinkState::Unanswered)
        );
        // the question may still stand: its answer counts whenever it comes
        assert_eq!(w.look(300 * S, Leave::Asks, None), (Turn::Wait, LinkState::Unanswered));
        assert_eq!(
            w.clone().look(301 * S, Leave::Denied, None),
            (Turn::End, LinkState::Denied)
        );
        assert_eq!(w.look(301 * S, Leave::Free, None), (Turn::Again, LinkState::Looking));
        w.opens(301 * S);
        assert_eq!(w.look(301 * S, Leave::Free, ended(20_000, 0)).0, Turn::Next);
    }

    #[test]
    fn a_program_that_says_nothing_is_left_after_three_seconds() {
        let mut w = walk(true);
        assert_eq!(w.look(10 * S, Leave::Free, WAITS).0, Turn::Wait);
        assert_eq!(w.look(13 * S, Leave::Free, WAITS).0, Turn::Wait);
        assert_eq!(w.look(13 * S + 1, Leave::Free, WAITS).0, Turn::Next);
        // and after the question, its three seconds begin with the answer
        let mut w = walk(false);
        assert_eq!(w.look(20 * S, Leave::Asks, WAITS).1, LinkState::Asking);
        assert_eq!(w.look(30 * S, Leave::Free, WAITS).0, Turn::Wait);
        assert_eq!(w.look(33 * S, Leave::Free, WAITS).0, Turn::Wait);
        assert_eq!(w.look(34 * S, Leave::Free, WAITS).0, Turn::Next);
    }
}
