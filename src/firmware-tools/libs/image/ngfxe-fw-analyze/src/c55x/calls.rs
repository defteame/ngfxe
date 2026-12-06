// SPDX-License-Identifier: MPL-2.0

//! The call graph of the reached code, the MDI's rings as the DSP's code sets them up, and the static facts behind
//! "which interrupt sources does the DSP need before its first d2m post, its first m2d record and its first RET write".
//!
//! Functions. A function is a root (a live vector's handler, `init`, `main`) or a static call target, with its own
//! code: the descent from its entry with its calls not followed ([`super::descent::descend_calls`] at depth 0). A site
//! may belong to several functions (shared tails). The edges are the static calls; an indirect call (`CALL ACx`) is no
//! edge, so a chain found is a real path and a chain not found proves nothing.
//!
//! The MDI (the MCU's layout of the API RAM: the m2d ring's 250 16-bit elements at its start, the d2m ring right after,
//! then four cursors: m2d head, m2d tail, d2m head, d2m tail): the DSP's code configures two circular buffers back to
//! back (`MOV #k16, BSAxx` with `MOV #k12, BKxx`), the lower of 250 elements, m2d, the upper d2m (of 250 in the first
//! layout, 500 in the later DSP generation's); the four words after the upper are the cursors, each with the
//! sites that read and write it through an absolute operand (`*abs16(#k16)` on data page 0 \[S: the code sets `DPH` 0
//! at reset and the ring code does not change it\], `*(#k23)`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ngfxe_fw_mcu::dsp::{Program, Vector, VectorClass};
use ngfxe_isa_c55x::decode::Form;
use ngfxe_isa_c55x::operand::{MemMode, mem_mode};
use ngfxe_isa_c55x::table::Flow;

use super::descent::{Options, Reach, descend_calls};

/// A root of the call graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Root {
    /// A vector's handler (the reset vector's is the reset handler).
    Vector(u8),
    /// The C runtime's initialisation call the reset handler makes.
    Init,
    /// `main`.
    Main,
}

impl core::fmt::Display for Root {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Root::Vector(v) => write!(f, "v{v}"),
            Root::Init => f.write_str("init"),
            Root::Main => f.write_str("main"),
        }
    }
}

/// One function: its entry, its own code and its static calls.
#[derive(Clone, Debug)]
pub struct Function {
    /// The entry (a run-time program address).
    pub entry: u32,
    /// Its own code (calls not followed).
    pub code: Reach,
    /// Its static calls: `(call site, target)`.
    pub calls: BTreeSet<(u32, u32)>,
}

/// The call graph from a set of roots.
#[derive(Clone, Debug, Default)]
pub struct CallGraph {
    /// The roots and their entries.
    pub roots: Vec<(Root, u32)>,
    /// Every function reached, by entry.
    pub functions: BTreeMap<u32, Function>,
}

/// One step of a chain: a function, and the call site in it that leads to the next (none for the last).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// The function's entry.
    pub function: u32,
    /// The call site towards the next link.
    pub call: Option<u32>,
}

impl CallGraph {
    /// The graph from the live and reset vectors (stubs aside) and the reset handler's `init` and `main`.
    #[must_use]
    pub fn build(program: &Program<'_>, vectors: &[Vector], init: Option<u32>, main: Option<u32>) -> CallGraph {
        let mut roots: Vec<(Root, u32)> = vectors
            .iter()
            .filter(|v| v.class != VectorClass::Stub)
            .map(|v| (Root::Vector(v.index), v.target))
            .collect();
        roots.extend(init.map(|a| (Root::Init, a)));
        roots.extend(main.map(|a| (Root::Main, a)));
        let mut functions = BTreeMap::new();
        let mut work: Vec<u32> = roots.iter().map(|r| r.1).collect();
        while let Some(e) = work.pop() {
            if functions.contains_key(&e) {
                continue;
            }
            let code = descend_calls(program, &[e], &Options::LEAD3, 0);
            let mut calls = BTreeSet::new();
            for (t, sites) in &code.xrefs {
                for s in sites {
                    let call = code
                        .sites
                        .get(s)
                        .and_then(|x| x.insn.row())
                        .is_some_and(|r| matches!(r.flow, Flow::Call | Flow::CondCall));
                    if call {
                        calls.insert((*s, *t));
                        work.push(*t);
                    }
                }
            }
            functions.insert(e, Function { entry: e, code, calls });
        }
        CallGraph { roots, functions }
    }

    /// The functions whose own code holds `site`.
    #[must_use]
    pub fn holders(&self, site: u32) -> Vec<u32> {
        self.functions
            .values()
            .filter(|f| f.code.sites.contains_key(&site))
            .map(|f| f.entry)
            .collect()
    }

    /// The shortest chain of static calls from `root`'s entry to a function holding `site`.
    #[must_use]
    pub fn chain(&self, root: u32, site: u32) -> Option<Vec<Link>> {
        let holders: BTreeSet<u32> = self.holders(site).into_iter().collect();
        let mut prev: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        let mut seen: BTreeSet<u32> = BTreeSet::from([root]);
        let mut queue = VecDeque::from([root]);
        while let Some(f) = queue.pop_front() {
            if holders.contains(&f) {
                let mut chain = vec![Link {
                    function: f,
                    call: None,
                }];
                let mut at = f;
                while let Some(&(caller, call)) = prev.get(&at) {
                    chain.push(Link {
                        function: caller,
                        call: Some(call),
                    });
                    at = caller;
                }
                chain.reverse();
                return Some(chain);
            }
            for &(call, t) in self.functions.get(&f).map(|x| &x.calls).into_iter().flatten() {
                if seen.insert(t) {
                    prev.insert(t, (f, call));
                    queue.push_back(t);
                }
            }
        }
        None
    }

    /// For each root that reaches `site` by static calls, its shortest chain.
    #[must_use]
    pub fn reached_from(&self, site: u32) -> Vec<(Root, Vec<Link>)> {
        self.roots
            .iter()
            .filter_map(|&(r, e)| self.chain(e, site).map(|c| (r, c)))
            .collect()
    }
}

/// A circular buffer the code configures: a `MOV #k16, BSAxx` and a `MOV #k12, BKxx` of the same pointer group within
/// four instructions of each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ring {
    /// The `BSAxx` load's site.
    pub site: u32,
    /// The buffer's first data word (on the pointers' page).
    pub base: u32,
    /// Its size in words.
    pub size: u32,
}

/// The circular buffers `reach` configures with constants.
#[must_use]
pub fn rings(reach: &Reach) -> Vec<Ring> {
    // BSAxx → the BKxx that serves the same pointers (SPRU371F §2.6: BK03 for AR0–AR3, BK47 for AR4–AR7, BKC for CDP)
    const PAIRS: [(&str, &str); 5] = [
        ("MOV {k}, BSA01", "MOV {k}, BK03"),
        ("MOV {k}, BSA23", "MOV {k}, BK03"),
        ("MOV {k}, BSA45", "MOV {k}, BK47"),
        ("MOV {k}, BSA67", "MOV {k}, BK47"),
        ("MOV {k}, BSAC", "MOV {k}, BKC"),
    ];
    let sites: Vec<(u32, ngfxe_isa_c55x::Insn)> = reach.sites.iter().map(|(a, s)| (*a, s.insn)).collect();
    let mut out = BTreeSet::new();
    for (k, (a, i)) in sites.iter().enumerate() {
        let Some(row) = i.row() else { continue };
        let Some(&(_, bk)) = PAIRS.iter().find(|(bsa, _)| *bsa == row.syntax) else {
            continue;
        };
        let Some((base, _)) = i.field(b'k') else { continue };
        let near = sites.iter().skip(k.saturating_sub(4)).take(9);
        let size = near
            .filter(|(_, j)| j.row().is_some_and(|r| r.syntax == bk))
            .find_map(|(_, j)| j.field(b'k').map(|f| f.0));
        if let Some(size) = size {
            out.insert(Ring { site: *a, base, size });
        }
    }
    out.into_iter().collect()
}

/// The MDI's m2d ring's slots, in words (the same in the later layout) \[D\].
pub const MDI_SLOTS: u32 = 250;

/// The MDI as the DSP's code shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mdi {
    /// The m2d ring's first data word: the API RAM's start in the DSP's data space.
    pub m2d: u32,
    /// The d2m ring's.
    pub d2m: u32,
    /// The d2m ring's slots: 250 in the first layout, 500 in the later DSP generation's.
    pub d2m_slots: u32,
    /// The cursor cells in the MCU's order (m2d head, m2d tail, d2m head, d2m tail): the sites that read each and
    /// the sites that write it.
    pub cursors: [(BTreeSet<u32>, BTreeSet<u32>); 4],
    /// The rings' set-up sites.
    pub setups: Vec<Ring>,
}

impl Mdi {
    /// The first cursor's data word, the m2d head's: the word after the d2m ring.
    #[must_use]
    pub const fn cursor_base(&self) -> u32 {
        self.d2m.wrapping_add(self.d2m_slots)
    }
}

/// The MDI: an [`MDI_SLOTS`]-word circular buffer and the one right after it (of [`MDI_SLOTS`] too where the code sets
/// one up so, the first layout; else of the one size the code gives it), and the reads and writes of the four words
/// after the second.
#[must_use]
pub fn mdi(reach: &Reach) -> Option<Mdi> {
    let all = rings(reach);
    let m2ds = || all.iter().filter(|r| r.size == MDI_SLOTS).map(|r| r.base);
    let after = |b: u32| all.iter().filter(move |r| r.base == b.wrapping_add(MDI_SLOTS));
    let first = m2ds().find(|&b| after(b).any(|r| r.size == MDI_SLOTS));
    let (m2d, d2m_slots) = match first {
        Some(b) => (b, MDI_SLOTS),
        None => {
            let b = m2ds().find(|&b| after(b).next().is_some())?;
            let sizes: BTreeSet<u32> = after(b).map(|r| r.size).collect();
            match sizes.first() {
                Some(&n) if sizes.len() == 1 => (b, n),
                _ => return None,
            }
        }
    };
    let d2m = m2d.wrapping_add(MDI_SLOTS);
    let setups = all
        .iter()
        .filter(|r| (r.base == m2d && r.size == MDI_SLOTS) || (r.base == d2m && r.size == d2m_slots))
        .copied()
        .collect();
    let cursor_base = d2m.wrapping_add(d2m_slots);
    let mut cursors: [(BTreeSet<u32>, BTreeSet<u32>); 4] = Default::default();
    for (&a, s) in &reach.sites {
        let i = s.insn;
        let (Form::Known(k), Some(m)) = (i.form, i.mem_byte()) else {
            continue;
        };
        let addr = match mem_mode(m) {
            MemMode::Abs16 => k.ext & 0xFFFF,
            MemMode::Abs23 => k.ext & 0x7F_FFFF,
            _ => continue,
        };
        let Some(slot) = addr.checked_sub(cursor_base).filter(|o| *o < 4) else {
            continue;
        };
        let written = super::census::mem_written(&i);
        if let Some(c) = cursors.get_mut(slot as usize) {
            if written {
                c.1.insert(a);
            } else {
                c.0.insert(a);
            }
        }
    }
    Some(Mdi {
        m2d,
        d2m,
        d2m_slots,
        cursors,
        setups,
    })
}
