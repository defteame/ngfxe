// SPDX-License-Identifier: MPL-2.0

//! Blocks by a pseudonymous id, and the operator's store of abusers' addresses.
//!
//! A block id is 16 hexadecimal digits of an HMAC-SHA-256 of the client's key (its IPv4 address or IPv6 /64) under the
//! block key (`NGFXE_GW_BLOCK_KEY`, from a Secret): stable across days, unlike the log's `client=` hash, and never an
//! address. It is never written to the log, so the shipped lines cannot be joined across days. The operator finds one
//! on the admin port, from today's `client=` hash or an address (`GET /block-id`) or in the store below, and blocks it
//! there (`POST /block`: at once, for 30 days or as asked); the same id in `NGFXE_GW_BLOCKS` keeps it across restarts,
//! with its end. A blocked client's requests and relay links are refused (`403`; the socket closes with `1008`).
//!
//! The abuse store holds abusers alone: a client that trips an abuse limit (the rate, the scan pause, the relay's far
//! addresses: [`crate::limits::RefusalKind::is_abuse`]) is noted once a day and limit with its address, its block id
//! and the day's `client=` hash, so the operator can block it at the gateway or its address at the edge. No one else's
//! address is kept. The lines go to `NGFXE_GW_ABUSE_DIR` (its own folder, never the log's, never shipped), a file a
//! day kept seven days ([`crate::days::Days`]), or else to memory, the last [`KEPT_LINES`]. Only the admin port reads
//! them (`GET /abuse/<YYYY-MM-DD>`, through `kubectl port-forward`), never standard output.
//!
//! ```text
//! 2026-10-29T12:34:56Z env=prod client=3f2a9c1b0d4e5f67 block=9c0d4e1f2a3b5c6d address=203.0.113.9 limit=rate
//! ```

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};

use ngfxe_digest::{Hex, hmac_sha256};

use crate::days::{DayLines, Days, is_day};
use crate::limits::DAY_MS;
use crate::log::Sink;

/// A block id's hexadecimal digits.
pub(crate) const ID_DIGITS: usize = 16;

/// A block's days when none are asked \[S\].
pub(crate) const BLOCK_DAYS: u64 = 30;

/// A block's days at most \[S\]: a year; past it, the operator blocks again.
pub(crate) const BLOCK_DAYS_MAX: u64 = 366;

/// Clients and limits noted a day at most \[S\]: past them, a flood of fresh addresses is counted, not kept.
pub(crate) const NOTED_A_DAY: usize = 10_000;

/// The store's lines kept in memory without its folder \[S\].
pub(crate) const KEPT_LINES: usize = 4096;

/// Whether `s` is a block id: 16 lower-case hexadecimal digits.
#[must_use]
pub(crate) fn is_id(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, ID_DIGITS)
}

/// A block in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Its end, ms (exclusive).
    pub until: u64,
    /// Kept across restarts (`NGFXE_GW_BLOCKS`), or the admin port's alone.
    pub kept: bool,
}

/// The blocks in force.
pub struct Blocks {
    key: [u8; 32],
    list: Mutex<BTreeMap<String, Block>>,
}

impl std::fmt::Debug for Blocks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Blocks").finish_non_exhaustive()
    }
}

impl Blocks {
    /// The blocks under `key`, those `kept` (an id and its end, ms) in force from the start.
    #[must_use]
    pub fn new(key: [u8; 32], kept: &[(String, u64)]) -> Blocks {
        let list = kept
            .iter()
            .map(|(id, until)| {
                (
                    id.clone(),
                    Block {
                        until: *until,
                        kept: true,
                    },
                )
            })
            .collect();
        Blocks {
            key,
            list: Mutex::new(list),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Block>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The block id of the client whose key is `client`.
    #[must_use]
    pub fn id(&self, client: &str) -> String {
        Hex(&hmac_sha256(&self.key, client.as_bytes())[..ID_DIGITS / 2]).to_string()
    }

    /// Whether the client whose key is `client` is blocked at `now` (ms). No block in force: no HMAC computed.
    #[must_use]
    pub fn blocked(&self, client: &str, now: u64) -> bool {
        let list = self.lock();
        if list.is_empty() {
            return false;
        }
        list.get(&self.id(client)).is_some_and(|b| b.until > now)
    }

    /// Blocks `id` until `until` (ms), at once; a longer block kept stands.
    pub fn block(&self, id: &str, until: u64) {
        let mut list = self.lock();
        let b = list.entry(id.to_owned()).or_insert(Block { until, kept: false });
        b.until = b.until.max(until);
    }

    /// Lifts the block of `id` until the gateway restarts (a kept one comes back with `NGFXE_GW_BLOCKS` unless it is
    /// taken out there too); whether there was one.
    pub fn unblock(&self, id: &str) -> bool {
        self.lock().remove(id).is_some()
    }

    /// The blocks in force at `now` (ms), the ended ones dropped.
    pub fn list(&self, now: u64) -> Vec<(String, Block)> {
        let mut list = self.lock();
        list.retain(|_, b| b.until > now);
        list.iter().map(|(id, b)| (id.clone(), *b)).collect()
    }
}

/// The abuse store's lines in memory (no folder of its own): the last [`KEPT_LINES`].
#[derive(Debug, Default)]
struct Memory(Mutex<VecDeque<String>>);

impl Sink for Memory {
    fn line(&self, line: &str) {
        let mut l = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if l.len() >= KEPT_LINES {
            l.pop_front();
        }
        l.push_back(line.to_owned());
    }
}

impl Memory {
    /// The lines of `day` (`YYYY-MM-DD`).
    #[must_use]
    fn day(&self, day: &str) -> String {
        let l = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut out = String::new();
        for line in l.iter().filter(|x| x.starts_with(day)) {
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

/// Where the store's lines go.
#[derive(Debug)]
enum Store {
    /// A folder of its own, a file a day kept seven days.
    Dir(Days),
    /// Memory.
    Memory(Memory),
}

/// The operator's store of abusers' addresses.
#[derive(Debug)]
pub(crate) struct Abuse {
    env: &'static str,
    store: Store,
    /// Today's noted clients and limits, and the day.
    noted: Mutex<(u64, BTreeSet<(String, &'static str)>)>,
}

impl Abuse {
    /// The store of `env`, in `dir` or in memory.
    #[must_use]
    pub(crate) fn new(env: &'static str, dir: Option<&std::path::Path>) -> Abuse {
        let store = match dir {
            Some(d) => Store::Dir(Days::new(d).named("the abuse store's folder")),
            None => Store::Memory(Memory::default()),
        };
        Abuse {
            env,
            store,
            noted: Mutex::new((u64::MAX, BTreeSet::new())),
        }
    }

    /// The lines of `day`, from its folder or from memory.
    #[must_use]
    pub(crate) fn day(&self, day: &str) -> DayLines {
        match &self.store {
            Store::Dir(days) => days.day(day),
            Store::Memory(m) if is_day(day) => DayLines::Text(m.day(day)),
            Store::Memory(_) => DayLines::NotADay,
        }
    }

    /// Notes that the client `client` tripped the abuse limit `limit` at `now` (ms) from `address`: one line a day and
    /// limit (`hash`: the day's `client=` hash; `id`: its block id). Returns whether it was written.
    pub(crate) fn note(
        &self,
        now: u64,
        client: &str,
        hash: &str,
        id: &str,
        address: IpAddr,
        limit: &'static str,
    ) -> bool {
        {
            let mut n = self.noted.lock().unwrap_or_else(PoisonError::into_inner);
            let day = now / DAY_MS;
            if n.0 != day {
                *n = (day, BTreeSet::new());
            }
            if n.1.len() >= NOTED_A_DAY || !n.1.insert((client.to_owned(), limit)) {
                return false;
            }
        }
        let line = format!(
            "{} env={} client={hash} block={id} address={address} limit={limit}",
            ngfxe_host::clock::Utc(now / 1000),
            self.env
        );
        match &self.store {
            Store::Dir(days) => days.line(&line),
            Store::Memory(m) => m.line(&line),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_id_is_stable_its_block_ends_and_a_kept_one_stands() {
        let b = Blocks::new([7; 32], &[("0123456789abcdef".into(), 5_000)]);
        let id = b.id("203.0.113.9");
        assert!(is_id(&id), "{id}");
        assert_eq!(id, b.id("203.0.113.9"), "the same client, the same id");
        assert_ne!(id, b.id("203.0.113.10"));
        assert_ne!(
            id,
            Blocks::new([8; 32], &[]).id("203.0.113.9"),
            "another key, another id"
        );
        assert!(!b.blocked("203.0.113.9", 0));
        b.block(&id, 10_000);
        assert!(b.blocked("203.0.113.9", 9_999));
        assert!(!b.blocked("203.0.113.9", 10_000), "ended");
        // a shorter block leaves a longer one standing
        b.block(&id, 2_000);
        assert!(b.blocked("203.0.113.9", 9_000));
        assert_eq!(b.list(6_000).len(), 1, "the kept one ended at 5,000");
        assert!(b.unblock(&id));
        assert!(!b.blocked("203.0.113.9", 0));
        assert!(!is_id("0123456789ABCDEF") && !is_id("0123") && !is_id("0123456789abcdeg"));
    }

    #[test]
    fn an_abuser_is_noted_once_a_day_and_limit() {
        let a = Abuse::new("prod", None);
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        // 2026-10-29T12:00:00Z
        let now = 1_761_739_200_000 + 365 * DAY_MS;
        assert!(a.note(now, "203.0.113.9", "h1", "0123456789abcdef", ip, "rate"));
        assert!(
            !a.note(now + 1000, "203.0.113.9", "h1", "0123456789abcdef", ip, "rate"),
            "once a day"
        );
        assert!(
            a.note(now + 1000, "203.0.113.9", "h1", "0123456789abcdef", ip, "scanning"),
            "another limit"
        );
        assert!(
            a.note(now + DAY_MS, "203.0.113.9", "h2", "0123456789abcdef", ip, "rate"),
            "another day"
        );
        let DayLines::Text(day) = a.day("2026-10-29") else {
            panic!("the store's lines are in memory")
        };
        assert_eq!(day.lines().count(), 2, "{day}");
        assert!(
            day.starts_with(
                "2026-10-29T12:00:00Z env=prod client=h1 block=0123456789abcdef address=203.0.113.9 limit=rate\n"
            ),
            "{day}"
        );
        assert_eq!(a.day("2026-10-3"), DayLines::NotADay);
    }
}
