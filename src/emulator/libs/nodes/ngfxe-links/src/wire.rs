// SPDX-License-Identifier: MPL-2.0

//! A wire: one direction of one link, from one node's port to another's, with the items in flight on it.

use alloc::format;
use alloc::vec::Vec;

use ngfxe_emu_core::visit::{Bound, visit_list};
use ngfxe_emu_core::{LinkItem, NodeId, PortId, ResultCode, Time, Visitor};

/// The most items a wire holds in flight. A character is in flight for its own line time, so a UART wire holds one at
/// a time; a level or a word stays its latency, so a wire holds what its sender sends in that time. A load refuses
/// more.
pub const MAX_FLIGHT: usize = 4096;

/// One end of a link: a node and its port.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct End {
    /// The node, by the machine's index.
    pub node: NodeId,
    /// Its port.
    pub port: PortId,
}

/// What a wire carries.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Takes {
    /// A UART's characters; the receiver's character time rides the far way ([`LinkItem::CharTime`]).
    Chars,
    /// A wire's levels (a net, a flow-control line).
    Levels,
    /// A PCM link's words.
    Words,
}

impl Takes {
    /// What a refusal calls the items.
    pub(crate) const fn items(self) -> &'static str {
        match self {
            Takes::Chars => "characters",
            Takes::Levels => "levels",
            Takes::Words => "words",
        }
    }

    /// Whether `item` is one this wire carries.
    pub(crate) const fn carries(self, item: &LinkItem) -> bool {
        matches!(
            (self, item),
            (Takes::Chars, LinkItem::Char { .. })
                | (Takes::Levels, LinkItem::Level(_))
                | (Takes::Words, LinkItem::Word(_))
        )
    }
}

/// An item in flight: when it was sent and when it arrives.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Entry {
    pub(crate) due: Time,
    pub(crate) at: Time,
    pub(crate) item: LinkItem,
}

impl Entry {
    const BLANK: Entry = Entry {
        due: Time::ZERO,
        at: Time::ZERO,
        item: LinkItem::Level(false),
    };
}

/// One direction of a link.
#[derive(Clone, Debug)]
pub(crate) struct Wire {
    /// Its link's index in the board's list.
    pub(crate) link: usize,
    pub(crate) from: End,
    pub(crate) to: End,
    pub(crate) takes: Takes,
    /// The declared latency: a level's or a word's own; for characters, the least line time a character may have.
    pub(crate) latency: Time,
    /// The latency's basis.
    pub(crate) basis: &'static str,
    /// Characters: the receiver's character time as it last told it, in master ticks (0: not told, or off). State.
    pub(crate) rx: u32,
    /// What is in flight, by due time (stable: those due at one time in the order they were sent). State.
    pub(crate) flight: Vec<Entry>,
}

impl Wire {
    pub(crate) fn new(link: usize, from: End, to: End, takes: Takes, latency: Time, basis: &'static str) -> Wire {
        Wire {
            link,
            from,
            to,
            takes,
            latency,
            basis,
            rx: 0,
            flight: Vec::new(),
        }
    }

    /// Puts an item in flight, due at `due`, after every item due at or before it.
    pub(crate) fn put(&mut self, at: Time, due: Time, item: LinkItem) {
        let i = self.flight.partition_point(|e| e.due <= due);
        self.flight.insert(i, Entry { due, at, item });
    }

    /// The first item in flight: its due time and send time.
    pub(crate) fn head(&self) -> Option<(Time, Time)> {
        self.flight.first().map(|e| (e.due, e.at))
    }

    /// Takes the first item in flight, with the rate check's verdict on a character.
    pub(crate) fn take(&mut self) -> LinkItem {
        let e = self.flight.remove(0);
        match e.item {
            LinkItem::Char { data, ticks, flags } if self.rx != 0 && off_rate(ticks, self.rx) => LinkItem::Char {
                data,
                ticks,
                flags: flags | LinkItem::FRAMING,
            },
            item => item,
        }
    }

    /// The wire's state: the receiver's character time (characters), then what is in flight.
    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        if self.takes == Takes::Chars {
            v.field("rx");
            v.u32(&mut self.rx);
        }
        let takes = self.takes;
        let ok = visit_list(
            v,
            &mut self.flight,
            MAX_FLIGHT,
            "flight",
            Bound::Count("items in flight"),
            || Entry::BLANK,
            |e, v| visit_entry(e, takes, v),
        );
        if !ok || !v.loading() {
            return;
        }
        // a load keeps the order the wire delivers in
        let sorted = self.flight.windows(2).all(|w| w[0].due <= w[1].due);
        if !sorted || self.flight.iter().any(|e| e.at > e.due) {
            let why = format!("section {}: a wire's items in flight are out of order", v.section());
            v.fail(ResultCode::ErrFormat, why);
        }
    }
}

/// An entry's fields: its times, then the item's, by what the wire carries.
fn visit_entry(e: &mut Entry, takes: Takes, v: &mut dyn Visitor) {
    v.field("due");
    v.u64(&mut e.due.0);
    v.field("at");
    v.u64(&mut e.at.0);
    let loading = v.loading();
    match takes {
        Takes::Chars => {
            let (mut data, mut ticks, mut flags) = match e.item {
                LinkItem::Char { data, ticks, flags } => (data, ticks, flags),
                _ => (0, 0, 0),
            };
            v.field("data");
            v.u16(&mut data);
            v.field("ticks");
            v.u32(&mut ticks);
            v.field("flags");
            v.u8(&mut flags);
            if loading {
                e.item = LinkItem::Char { data, ticks, flags };
            }
        }
        Takes::Levels => {
            let mut level = matches!(e.item, LinkItem::Level(true));
            v.field("level");
            v.bool(&mut level);
            if loading {
                e.item = LinkItem::Level(level);
            }
        }
        Takes::Words => {
            let mut word = match e.item {
                LinkItem::Word(w) => w,
                _ => 0,
            };
            v.field("word");
            v.u32(&mut word);
            if loading {
                e.item = LinkItem::Word(word);
            }
        }
    }
}

/// The rate check \[S\]: a receiver samples each bit at its middle, so over a frame of about ten bits a rate off by
/// more than half a bit in ten (1/20, 5 %) puts the last samples in the wrong bits, and the stop bit is not where the
/// receiver looks for it: a framing error.
pub(crate) const fn off_rate(ticks: u32, rx: u32) -> bool {
    (ticks.abs_diff(rx) as u64) * 20 > rx as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_check_takes_a_twentieth() {
        assert!(!off_rate(23_400, 23_400));
        assert!(!off_rate(24_570, 23_400), "5 % slow: sampled right");
        assert!(off_rate(24_571, 23_400), "just past 5 %");
        assert!(off_rate(22_229, 23_400), "just past 5 % fast");
        assert!(off_rate(2 * 23_400, 23_400), "half the rate");
    }

    #[test]
    fn items_due_at_one_time_keep_their_order() {
        let end = End {
            node: NodeId(0),
            port: PortId(0),
        };
        let mut l = Wire::new(0, end, end, Takes::Words, Time(10), "");
        l.put(Time(0), Time(20), LinkItem::Word(1));
        l.put(Time(5), Time(15), LinkItem::Word(2));
        l.put(Time(5), Time(20), LinkItem::Word(3));
        let order: Vec<LinkItem> = (0..3).map(|_| l.take()).collect();
        assert_eq!(order, [LinkItem::Word(2), LinkItem::Word(1), LinkItem::Word(3)]);
    }
}
