// SPDX-License-Identifier: MPL-2.0

//! **Cell broadcast** (`--net broadcast=on`; 3GPP TS 23.041): texts that every phone in the cell receives without a
//! connection, each on a topic. A phone shows those on the topics its own menu has on, and in the languages it has on
//! there, and the area's name (topic 050) by its operator's name where its cell information is on.
//!
//! The cell sends them on the CBCH, in the place of one SDCCH/8 subchannel ([`cbs::SUBCHANNEL`]), which SI4 announces
//! (`bss::sysinfo`) and no phone is then given for a connection. A page takes four blocks, one a multiframe, and the
//! next page goes four multiframes later: one page every 1.88 s. The messages go in turn, over and over, so a phone
//! that has just been switched on receives them too; one on the air before its topic was turned on some phones have for
//! an old one and never show. A new text on a topic takes the place of the one before it.
//!
//! Without the option the cell has no CBCH, and every block it sends is what it was.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::broadcast::{NoBroadcast, TOPIC_AREA, broadcast, pages};
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_gsm::cbs;

use crate::{Effects, L2Block, UmBlock, UmChan, Vnet, vout};

/// The section's leaf (`net.broadcast`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.broadcast", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// The most messages on the air: a new one past them takes the oldest one's place.
const MESSAGES_MAX: usize = 16;
/// The octets of a language.
const LANGUAGE_MAX: usize = 2;
/// The most octets of a text: fifteen pages of the default alphabet's two-octet characters.
const TEXT_MAX: usize = 15 * 93 * 2;
/// The area's name the cell sends from its start \[S\].
const AREA: &str = "Area 1";

/// The serial number's geographical scope (23.041 s9.4.1.2.1): shown at once, the cell's own; and shown as the phone's
/// user has it, the whole network's.
const SCOPE_CELL_NOW: u16 = 0 << 14;
const SCOPE_NETWORK: u16 = 1 << 14;

/// A message on the air.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Message {
    topic: u16,
    serial: u16,
    language: String,
    text: String,
}

/// The cell's messages and where their sending stands.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Broadcast {
    messages: Vec<Message>,
    /// The next message's code: a phone takes a message whose serial number it knows for one it has shown.
    code: u16,
    /// The page to send next, counted over every message's pages.
    next: u32,
    /// The page being sent (none: nothing, or the extended channel's turn).
    page: Option<[u8; cbs::PAGE_BYTES]>,
    /// The pages sent.
    pub n_pages: u32,
}

impl Default for Broadcast {
    fn default() -> Self {
        let mut b = Broadcast {
            messages: Vec::new(),
            code: 1,
            next: 0,
            page: None,
            n_pages: 0,
        };
        b.put(TOPIC_AREA, "", AREA);
        b
    }
}

impl Broadcast {
    /// Puts `text` in `language` on the air on `topic`, in the place of the message on that topic; one that no
    /// broadcast holds ([`broadcast`]) is left out.
    fn put(&mut self, topic: u16, language: &str, text: &str) {
        if broadcast(topic, language, text).is_err() {
            return;
        }
        let scope = if topic == TOPIC_AREA {
            SCOPE_CELL_NOW
        } else {
            SCOPE_NETWORK
        };
        self.messages.retain(|m| m.topic != topic);
        if self.messages.len() >= MESSAGES_MAX {
            self.messages.remove(0);
        }
        self.messages.push(Message {
            topic,
            serial: scope | ((self.code & 0x3FF) << 4),
            language: String::from(language),
            text: String::from(text),
        });
        self.code = self.code.wrapping_add(1);
    }

    /// The page whose turn it is.
    fn page_due(&self) -> Option<[u8; cbs::PAGE_BYTES]> {
        let of = |m: &Message| pages(&m.language, &m.text).count();
        let all: usize = self.messages.iter().map(of).sum();
        let mut at = usize::try_from(self.next).ok()?.checked_rem(all)?;
        for m in &self.messages {
            let n = of(m);
            if at < n {
                let cut = pages(&m.language, &m.text);
                let t = cbs::Text {
                    language: &m.language,
                    alphabet: cut.alphabet(),
                    text: cut.clone().nth(at)?,
                };
                let place = (u8::try_from(at + 1).ok()?, u8::try_from(n).ok()?);
                return Some(cbs::page(m.serial, m.topic, place, &t));
            }
            at -= n;
        }
        None
    }

    /// The CBCH's block in frame `fn_`'s multiframe. A page is taken whole at its first block, so a text put on the air
    /// meanwhile cuts none in two.
    pub fn block(&mut self, fn_: u32, out: &mut [u8; cbs::BLOCK_BYTES]) {
        let n = cbs::turn(fn_);
        if n == 0 {
            self.page = self.page_due();
            self.next = self.next.wrapping_add(1);
        }
        match &self.page {
            Some(p) if n < cbs::BLOCKS => {
                cbs::block(p, n, out);
                if n + 1 == cbs::BLOCKS {
                    self.page = None;
                    self.n_pages = self.n_pages.wrapping_add(1);
                }
            }
            _ => cbs::null(out),
        }
    }
}

impl Vnet {
    /// Whether subchannel `sub` of the SDCCH/8 is the cell's CBCH, which no phone is given.
    pub(crate) fn is_cbch(&self, sub: u8) -> bool {
        self.broadcast.is_some() && sub == cbs::SUBCHANNEL
    }

    /// The CBCH's block, if `b` is one: a block of its subchannel that no connection has (one from a snapshot may).
    pub(crate) fn cbch_dl(&mut self, b: &UmBlock, l2: &mut L2Block) -> bool {
        let here = b.arfcn == self.cell.arfcn && b.chan == UmChan::Sdcch && b.tn == self.cell.sdcch_tn;
        match self.broadcast.as_deref_mut() {
            Some(c) if here && b.sub == cbs::SUBCHANNEL => {
                c.block(b.frame, l2);
                true
            }
            _ => false,
        }
    }

    /// Broadcasts `text` in `language` (empty: none said) on `topic`, in the place of the text on that topic. False,
    /// with a line, without cell broadcast, and for what no broadcast holds ([`ngfxe_emu_core::broadcast`]).
    pub fn broadcast_put(&mut self, fx: &mut Effects, topic: u16, language: &str, text: &str) -> bool {
        let why = match (broadcast(topic, language, text), self.broadcast.as_deref_mut()) {
            (_, None) => Some("this network has none (--net broadcast=on)"),
            (Err(NoBroadcast::Topic), _) => Some("no such topic"),
            (Err(NoBroadcast::Language), _) => Some("its language is not two small letters"),
            (Err(NoBroadcast::Blank), _) => Some("it has no text"),
            (Err(NoBroadcast::Long), _) => Some("its text is too long"),
            (Ok(()), Some(b)) => {
                b.put(topic, language, text);
                None
            }
        };
        match why {
            None => {
                let n = pages(language, text).count();
                vout!(self, fx, "NET  cell broadcast on topic {topic:03}: {n} page(s)");
            }
            Some(why) => vout!(self, fx, "NET  cell broadcast: {why}"),
        }
        why.is_none()
    }

    /// The report's line of the broadcast texts.
    pub(crate) fn broadcast_report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let Some(b) = self.broadcast.as_deref() else {
            return Ok(());
        };
        writeln!(
            f,
            "vnet: cell broadcast: {} text(s), {} page(s) sent",
            b.messages.len(),
            b.n_pages
        )
    }
}

impl Visit for Broadcast {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let each = |m: &mut Message, v: &mut dyn Visitor| {
            v.field("m.topic");
            v.u16(&mut m.topic);
            v.field("m.serial");
            v.u16(&mut m.serial);
            for (s, max, field) in [
                (&mut m.language, LANGUAGE_MAX, "m.language"),
                (&mut m.text, TEXT_MAX, "m.text"),
            ] {
                let mut b = core::mem::take(s).into_bytes();
                visit_bytes(v, &mut b, max, field, Bound::Of("a broadcast's words"));
                *s = String::from_utf8(b).unwrap_or_default();
            }
            if v.loading() && v.ok() && broadcast(m.topic, &m.language, &m.text).is_err() {
                v.fail(ResultCode::ErrFormat, String::from("a broadcast no cell sends"));
            }
        };
        let words = Bound::Of("messages on the air");
        if !visit_list(
            v,
            &mut self.messages,
            MESSAGES_MAX,
            "messages_n",
            words,
            Message::default,
            each,
        ) {
            return;
        }
        v.field("code");
        v.u16(&mut self.code);
        v.field("next");
        v.u32(&mut self.next);
        let mut sending = self.page.is_some();
        v.field("sending");
        v.bool(&mut sending);
        let mut page = self.page.unwrap_or([0; cbs::PAGE_BYTES]);
        v.field("page");
        v.bytes(&mut page);
        if v.loading() && v.ok() {
            self.page = sending.then_some(page);
        }
        v.field("n_pages");
        v.u32(&mut self.n_pages);
    }
}
