// SPDX-License-Identifier: MPL-2.0

//! How the engine's software maps its memory and where its MPU runs in that map (`phone --pages`): what a translator of
//! that code may take for granted. It reads the tables as a debugger does and changes nothing.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_cpu_arm::{TablePage, mode, psr};
use ngfxe_node_omap1::Omap1Node;

/// A page as a class: its domain, who may read and write it, a section's or a page's entry, and the entry's C and B.
type Class = (u8, [bool; 2], [bool; 2], bool, u8);

/// The tables' page at `va` and its class.
fn page(e: &Omap1Node, va: u32) -> Option<(TablePage, Class)> {
    let read = |pa| {
        let b = e.fab().peek(pa, 4)?;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    };
    let (p, (l1, l2)) = e.core().mmu().table_page(va, read)?;
    let entry = read(l2.unwrap_or(l1))?;
    Some((p, (p.domain, p.reads, p.writes, l2.is_some(), (entry >> 2 & 3) as u8)))
}

fn shown(c: &Class) -> String {
    let who = |w: usize| format!("{}{}", if c.1[w] { 'r' } else { '-' }, if c.2[w] { 'w' } else { '-' });
    format!(
        "domain {:2}, user {}, privileged {}, {}, {}{}",
        c.0,
        who(0),
        who(1),
        if c.3 { "page   " } else { "section" },
        if c.4 & 2 != 0 { 'C' } else { '-' },
        if c.4 & 1 != 0 { 'B' } else { '-' }
    )
}

/// The map as it stands: each class with its pages, the places behind them, and the first of its ranges.
pub(crate) fn map(e: &Omap1Node) {
    let m = e.core().mmu();
    println!(
        "MAP control {:08X}, tables {:08X}, domains {:08X}, process {:08X}",
        m.control(),
        m.ttb(),
        m.dacr(),
        m.fcse()
    );
    let mut by: BTreeMap<Class, Vec<(u32, u32)>> = BTreeMap::new();
    let mut behind: BTreeMap<u32, BTreeSet<Class>> = BTreeMap::new();
    for n in 0..1u32 << 20 {
        if let Some((p, c)) = page(e, n << 12) {
            by.entry(c).or_default().push((n, p.pa >> 12));
            if e.fab().peek(p.pa, 4).is_some() {
                behind.entry(p.pa >> 12).or_default().insert(c);
            }
        }
    }
    for (c, pages) in &by {
        let places: BTreeSet<u32> = pages.iter().map(|p| p.1).collect();
        let memory = places.iter().filter(|p| behind.contains_key(p)).count();
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for (n, _) in pages {
            match runs.last_mut() {
                Some(r) if r.1 + 1 == *n => r.1 = *n,
                _ => runs.push((*n, *n)),
            }
        }
        let first: Vec<String> = runs
            .iter()
            .take(6)
            .map(|r| format!("{:08X}-{:08X}", r.0 << 12, r.1 << 12 | 0xFFF))
            .collect();
        println!(
            "MAP {}: {} pages, {} places, {memory} of them memory, {} ranges: {}",
            shown(c),
            pages.len(),
            places.len(),
            runs.len(),
            first.join(" ")
        );
    }
    let mut mixed: BTreeMap<Vec<Class>, u32> = BTreeMap::new();
    for classes in behind.values().filter(|c| c.len() > 1) {
        *mixed.entry(classes.iter().copied().collect()).or_default() += 1;
    }
    for (classes, n) in mixed {
        let all: Vec<String> = classes.iter().map(shown).collect();
        println!("MAP {n} places of memory are mapped as: {}", all.join(" AND "));
    }
}

/// Where a sample found the MPU: its mode, whether in Thumb state, the page's class.
type At = (u32, bool, Option<Class>);

/// Where the MPU was at the samples of one second.
#[derive(Default)]
pub(crate) struct Seen {
    at: BTreeMap<At, (u64, BTreeSet<u32>)>,
    domains: BTreeMap<u32, u64>,
    regimes: BTreeSet<(u32, u32, u32)>,
    waits: u64,
    was: Option<[u64; 5]>,
}

impl Seen {
    fn counts(e: &Omap1Node) -> [u64; 5] {
        let (m, k) = (e.core().mmu(), e.core().mmu().counts());
        [
            u64::from(m.standing().0),
            k.flushes,
            k.invalidations,
            k.replaced,
            k.first,
        ]
    }

    /// One sample.
    pub(crate) fn look(&mut self, e: &Omap1Node) {
        self.was.get_or_insert_with(|| Self::counts(e));
        let (c, m) = (e.core(), e.core().mmu());
        if c.waiting() {
            self.waits += 1;
            return;
        }
        let place = page(e, c.pc());
        let s = self
            .at
            .entry((c.cpsr() & psr::MODE, c.is_thumb(), place.map(|p| p.1)))
            .or_default();
        s.0 += 1;
        s.1.insert(place.map_or(c.pc(), |p| p.0.pa) >> 12);
        *self.domains.entry(m.dacr()).or_default() += 1;
        self.regimes.insert((m.control(), m.ttb(), m.fcse()));
    }

    /// What the samples showed.
    pub(crate) fn tell(&self, e: &Omap1Node, second: u64) {
        let was = self.was.unwrap_or_default();
        let d: Vec<u64> = Self::counts(e)
            .iter()
            .zip(was)
            .map(|(n, w)| n.wrapping_sub(w))
            .collect();
        println!(
            "SEEN {second}\t{} waiting; regime moved {}, TLB emptied {}, one entry dropped {}, replaced {}, walks {}",
            self.waits, d[0], d[1], d[2], d[3], d[4]
        );
        println!("SEEN {second}\tcontrol, tables, process: {:08X?}", self.regimes);
        println!("SEEN {second}\tdomains: {:08X?}", self.domains);
        for ((bits, thumb, class), (n, places)) in &self.at {
            println!(
                "SEEN {second}\t{n} in {} {}, {} places, {}",
                mode_name(*bits),
                if *thumb { "Thumb" } else { "ARM" },
                places.len(),
                class.as_ref().map_or_else(|| String::from("no page"), shown)
            );
        }
    }
}

fn mode_name(bits: u32) -> &'static str {
    match bits {
        mode::USER => "User",
        mode::FIQ => "FIQ",
        mode::IRQ => "IRQ",
        mode::SUPERVISOR => "Supervisor",
        mode::ABORT => "Abort",
        mode::UNDEFINED => "Undefined",
        mode::SYSTEM => "System",
        _ => "no mode",
    }
}
