// SPDX-License-Identifier: MPL-2.0

//! A service as octets, for a program that has it for a while ([`Service::octets`], [`Service::of_octets`]): the form's
//! number in two octets, then every field in its order, numbers little-endian, a length before each text and list. What
//! the service has to tell stays behind.

use alloc::string::String;
use alloc::vec::Vec;

use crate::message::WORD_MAX;
use crate::service::{ITEMS_MAX, OCTETS_MAX, STORES, Service, Session, Stage, Syncing, Waited};
use crate::store::{Entry, Old, Store};

/// The form's number: another where a field comes, goes or moves.
const FORM: u16 = 1;

/// The octets written so far.
struct Out(Vec<u8>);

impl Out {
    fn flag(&mut self, x: bool) {
        self.0.push(u8::from(x));
    }

    fn number(&mut self, x: u32) {
        self.0.extend(x.to_le_bytes());
    }

    fn long(&mut self, x: u64) {
        self.0.extend(x.to_le_bytes());
    }

    fn octets(&mut self, x: &[u8]) {
        self.number(u32::try_from(x.len()).unwrap_or(u32::MAX));
        self.0.extend_from_slice(x);
    }

    fn list<T>(&mut self, all: &[T], each: impl Fn(&mut Out, &T)) {
        self.number(u32::try_from(all.len()).unwrap_or(u32::MAX));
        for x in all {
            each(self, x);
        }
    }

    fn numbers(&mut self, all: &[u32]) {
        self.list(all, |o, n| o.number(*n));
    }

    fn store(&mut self, s: &Store) {
        self.list(&s.entries, |o, e| {
            o.number(e.id);
            o.long(e.changed);
            o.long(e.there);
            o.flag(e.sent);
            o.flag(e.gone);
            o.octets(e.kind.as_bytes());
            o.octets(&e.data);
        });
        self.long(s.count);
        self.number(s.ids);
        self.octets(s.anchor.as_bytes());
        self.octets(s.before.as_bytes());
        self.list(&s.map, |o, m| {
            o.octets(m.0.as_bytes());
            o.number(m.1);
        });
        self.list(&s.old, |o, x| {
            o.number(x.id);
            o.number(x.was);
            o.number(x.most);
        });
        self.flag(s.short);
        self.flag(s.seen);
    }

    fn session(&mut self, s: &Session) {
        self.octets(s.id.as_bytes());
        self.octets(s.phone.as_bytes());
        self.number(s.messages);
        self.0.push(s.stage as u8);
        self.number(s.largest);
        self.list(&s.stores, |o, y| {
            o.number(y.store);
            o.number(y.how);
            o.octets(y.theirs.as_bytes());
            o.octets(y.next.as_bytes());
            o.flag(y.met);
            o.number(y.known);
            o.flag(y.free.is_some());
            o.number(y.free.unwrap_or(0));
            o.number(y.again);
            o.numbers(&y.had);
            o.numbers(&y.left);
            o.numbers(&y.refused);
            for n in y.counts {
                o.number(n);
            }
        });
        self.list(&s.waited, |o, w| {
            for n in [w.message, w.command, w.store, w.entry] {
                o.number(n);
            }
            o.octets(w.phone.as_bytes());
        });
        self.flag(s.part.is_some());
        if let Some((store, phone, data)) = &s.part {
            self.number(*store);
            self.octets(phone.as_bytes());
            self.octets(data);
        }
    }
}

/// The octets still to read. Every read is `None` where they end early or hold what a service has not.
struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (x, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*x)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.array::<1>()? {
            [0] => Some(false),
            [1] => Some(true),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn long(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    /// A length of at most `most`.
    fn length(&mut self, most: usize) -> Option<usize> {
        usize::try_from(self.number()?).ok().filter(|n| *n <= most)
    }

    fn octets(&mut self, most: usize) -> Option<&'a [u8]> {
        let n = self.length(most)?;
        let (x, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(x)
    }

    fn text(&mut self) -> Option<String> {
        core::str::from_utf8(self.octets(WORD_MAX)?).ok().map(String::from)
    }

    fn list<T>(&mut self, most: usize, each: impl Fn(&mut In<'a>) -> Option<T>) -> Option<Vec<T>> {
        let n = self.length(most)?;
        (0..n).map(|_| each(self)).collect()
    }

    fn numbers(&mut self) -> Option<Vec<u32>> {
        self.list(ITEMS_MAX, In::number)
    }

    fn store(&mut self) -> Option<Store> {
        Some(Store {
            entries: self.list(ITEMS_MAX, |i| {
                Some(Entry {
                    id: i.number()?,
                    changed: i.long()?,
                    there: i.long()?,
                    sent: i.flag()?,
                    gone: i.flag()?,
                    kind: i.text()?,
                    data: i.octets(OCTETS_MAX)?.to_vec(),
                })
            })?,
            count: self.long()?,
            ids: self.number()?,
            anchor: self.text()?,
            before: self.text()?,
            map: self.list(ITEMS_MAX, |i| Some((i.text()?, i.number()?)))?,
            old: self.list(ITEMS_MAX, |i| {
                let (id, was, most) = (i.number()?, i.number()?, i.number()?);
                Some(Old { id, was, most })
            })?,
            short: self.flag()?,
            seen: self.flag()?,
        })
    }

    fn session(&mut self) -> Option<Session> {
        Some(Session {
            id: self.text()?,
            phone: self.text()?,
            messages: self.number()?,
            stage: self.array::<1>().and_then(|[n]| Stage::from_u8(n))?,
            largest: self.number()?,
            stores: self.list(STORES, |i| {
                Some(Syncing {
                    store: i.number()?,
                    how: i.number()?,
                    theirs: i.text()?,
                    next: i.text()?,
                    met: i.flag()?,
                    known: i.number()?,
                    free: match (i.flag()?, i.number()?) {
                        (true, n) => Some(n),
                        (false, _) => None,
                    },
                    again: i.number()?,
                    had: i.numbers()?,
                    left: i.numbers()?,
                    refused: i.numbers()?,
                    counts: [i.number()?, i.number()?, i.number()?, i.number()?, i.number()?],
                })
            })?,
            waited: self.list(STORES.saturating_mul(ITEMS_MAX), |i| {
                Some(Waited {
                    message: i.number()?,
                    command: i.number()?,
                    store: i.number()?,
                    entry: i.number()?,
                    phone: i.text()?,
                })
            })?,
            part: if self.flag()? {
                Some((self.number()?, self.text()?, self.octets(OCTETS_MAX)?.to_vec()))
            } else {
                None
            },
        })
    }
}

impl Service {
    /// The service as octets (module head).
    #[must_use]
    pub fn octets(&self) -> Vec<u8> {
        let mut o = Out(Vec::from(FORM.to_le_bytes()));
        for s in &self.stores {
            o.store(s);
        }
        o.session(&self.session);
        o.0
    }

    /// The service in `octets`; `None`: they are cut short, of another form, or hold more than a service may.
    #[must_use]
    pub fn of_octets(octets: &[u8]) -> Option<Service> {
        let mut i = In(octets);
        if u16::from_le_bytes(i.array()?) != FORM {
            return None;
        }
        let service = Service {
            stores: [i.store()?, i.store()?, i.store()?],
            session: i.session()?,
            told: Vec::new(),
        };
        let held = service.stores.iter().flat_map(|s| &s.entries);
        let held = held.fold(0usize, |n, e| n.saturating_add(e.data.len()));
        (i.0.is_empty() && held <= OCTETS_MAX).then_some(service)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;
    use alloc::vec;

    use super::*;

    /// A service with something in every field.
    fn full() -> Service {
        let mut s = Service::default();
        s.put(&[("text/x-vcard", b"BEGIN:VCARD"), ("text/plain", b"Milk, bread")])
            .unwrap();
        s.stores[0].anchor = "12".to_string();
        s.stores[0].before = "9".to_string();
        (s.stores[0].entries[0].there, s.stores[0].entries[0].sent) = (1 << 40, true);
        s.stores[0].map.push(("7".to_string(), 1));
        s.stores[1].old.push(Old { id: 1, was: 6, most: 5 });
        (s.stores[1].short, s.stores[2].seen) = (true, true);
        s.stores[2].entries[0].gone = true;
        s.session = Session {
            id: "3".to_string(),
            phone: "a phone".to_string(),
            messages: 4,
            stage: Stage::Results,
            largest: 9_000,
            stores: vec![Syncing {
                store: 2,
                how: 201,
                theirs: "./notes".to_string(),
                next: "13".to_string(),
                met: true,
                known: 1,
                free: Some(6),
                again: 2,
                had: vec![1],
                left: vec![2, 3],
                refused: vec![4],
                counts: [1, 2, 3, 4, 5],
            }],
            waited: vec![Waited {
                message: 1,
                command: 2,
                store: 0,
                entry: 1,
                phone: "7".to_string(),
            }],
            part: Some((1, "8".to_string(), b"BEGIN".to_vec())),
        };
        s
    }

    #[test]
    fn a_service_goes_and_comes_back() {
        for s in [Service::default(), full()] {
            assert_eq!(Service::of_octets(&s.octets()), Some(s));
        }
    }

    #[test]
    fn what_is_no_service_is_refused() {
        let whole = full().octets();
        for n in 0..whole.len() {
            assert_eq!(Service::of_octets(&whole[..n]), None, "cut to {n}");
        }
        assert_eq!(Service::of_octets(&[&whole[..], &[0]].concat()), None, "longer");
        let mut later = whole.clone();
        later[0] += 1;
        assert_eq!(Service::of_octets(&later), None, "another form");
        let mut many = whole;
        many[2..6].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Service::of_octets(&many), None, "more than a store holds");
    }
}
