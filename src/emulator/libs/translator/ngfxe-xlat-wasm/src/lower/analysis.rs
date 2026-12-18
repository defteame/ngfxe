// SPDX-License-Identifier: MPL-2.0

//! The analyses a block's lowering runs first: the values' widths (`fits_of`), the variables' homes and the lean
//! prologue, the inlined reads, and the locals a function declares (`locals_of`) — each instruction's definitions and
//! uses as the IR gives them (`Inst::for_each_def`, `Inst::for_each_use`: its own, an `If`'s condition and not its
//! arms; their deep forms and `Inst::walk` for its arms and body too).

use super::*;

/// Whether an instruction is a pure definition (`Set`, `Bin`, `Un`, `Select`): its value an expression of its
/// operands alone.
const fn pure(x: &Inst) -> bool {
    matches!(x, Inst::Set(..) | Inst::Bin(..) | Inst::Un(..) | Inst::Select(..))
}

/// **The bits each variable's values fit in** (as the desktop executor's address masks: a data word's index
/// (`& 0xFFFF`) and a granule's (`& 0x7FF`) not masked where every definition of the value bounds it already — a narrow
/// field, a data word, a mask, a right shift of such): the engine's width analysis ([`ngfxe_xlat::opt::value_bits`]:
/// each variable from 0, wasm's 0 before any write) over this lowering's values — a field's load its width in the
/// guest's table, a home's every value its field's (its definitions are stores, truncated to the width), a port's or a
/// far word's value 62 bits (the trampoline's word shifted down by 2: a 16-bit word with its code below it), a port
/// write's result the trampoline's whole `i64`, a sum or a left shift any.
pub(super) fn fits_of<G: Guest>(
    prologue: &[Inst],
    body: &[Inst],
    epilogue: &[Inst],
    nvars: u32,
    homes: &[Option<Field>],
) -> Vec<u8> {
    ngfxe_xlat::opt::value_bits(
        prologue,
        body,
        epilogue,
        nvars,
        &|f| G::info(f).w.bits(),
        &ngfxe_xlat::opt::WidthRules {
            port_value: 62,
            port_write_ok: 64,
            bound_add_shl: false,
            pinned: homes,
        },
    )
}

/// **The fields a block caches, in their homes** (as `ngfxe-xlat-native`'s `homes`): a variable the prologue defines
/// (a field's load, or a value the block's key or entry assumes) and the epilogue stores to a field lives in that
/// field: no prologue definition or epilogue store, every read a load of the field, every write a store to it. Exact
/// as natively: the field holds that value at entry (the dispatcher enters a block only under its key; a chain's
/// counters go on in the frame), only the block's own writes change it while it runs (its ports reach no register or
/// frame), and the builder keeps each cached value within the field's width. A variable defined by an instruction that
/// leaves two values or keeps one in its local (a port's or a far word's read, a port's write, a crossing, a
/// coprocessor's operation) keeps a local. As locals, a block's dozens of cached fields spilled a quarter of its code
/// to the stack in JavaScriptCore's optimising tier.
pub(super) fn homes_of(prologue: &[Inst], body: &[Inst], epilogue: &[Inst], nvars: u32) -> Vec<Option<Field>> {
    let n = nvars as usize;
    let mut home = alloc::vec![None; n];
    // what the prologue defines each variable from: a field's load (`Some`), or a constant (`None`)
    let mut entry: Vec<Option<Option<Field>>> = alloc::vec![None; n];
    for x in prologue {
        let e = match x {
            Inst::Load(v, f) => Some((*v, Some(*f))),
            Inst::Set(v, Val::C(_)) => Some((*v, None)),
            _ => None,
        };
        if let Some((v, f)) = e
            && let Some(p) = entry.get_mut(v as usize)
        {
            *p = Some(f);
        }
    }
    for x in epilogue {
        if let Inst::Store(f, Val::V(v)) = x
            && let Some(Some(from)) = entry.get(*v as usize)
            && from.is_none_or(|g| g == *f)
            && let Some(h) = home.get_mut(*v as usize)
        {
            *h = Some(*f);
        }
    }
    // not where an instruction keeps the value in its local
    for x in prologue.iter().chain(body).chain(epilogue) {
        x.walk(&mut |y| {
            let local = matches!(
                y,
                Inst::PortRead { .. }
                    | Inst::FarRead { .. }
                    | Inst::FarRead2 { .. }
                    | Inst::PortWrite { .. }
                    | Inst::FarWrite { .. }
                    | Inst::Cross { .. }
            );
            #[cfg(feature = "copr")]
            let local = local || matches!(y, Inst::Copr { .. });
            if local {
                y.for_each_def(|v| {
                    if let Some(h) = home.get_mut(v as usize) {
                        *h = None;
                    }
                });
            }
        });
    }
    home
}

/// **Drops the stores that change nothing**: an epilogue's store of a variable the prologue loaded from the same field
/// and nothing set again (a block writes no field but in its epilogue, and its ports reach no register or frame), and
/// then a prologue's load nothing reads; a chain's counters are the commonest. Returns the prologue and epilogue left.
pub(super) fn lean(prologue: Vec<Inst>, body: &[Inst], epilogue: &[Inst], nvars: u32) -> (Vec<Inst>, Vec<Inst>) {
    let n = nvars as usize;
    let mut defs = alloc::vec![0u32; n];
    for x in prologue.iter().chain(body).chain(epilogue) {
        x.for_each_def_deep(|d| {
            if let Some(c) = defs.get_mut(d as usize) {
                *c += 1;
            }
        });
    }
    let mut loaded: Vec<Option<Field>> = alloc::vec![None; n];
    for x in &prologue {
        if let Inst::Load(d, f) = x
            && defs.get(*d as usize) == Some(&1)
        {
            loaded[*d as usize] = Some(*f);
        }
    }
    let epi: Vec<Inst> = epilogue
        .iter()
        .filter(|x| !matches!(x, Inst::Store(f, Val::V(v)) if loaded.get(*v as usize).copied().flatten() == Some(*f)))
        .cloned()
        .collect();
    let mut uses = alloc::vec![0u32; n];
    for x in prologue.iter().chain(body).chain(&epi) {
        x.for_each_use_deep(|u| {
            if let Some(c) = uses.get_mut(u as usize) {
                *c += 1;
            }
        });
    }
    let pro = prologue
        .into_iter()
        .filter(|x| !matches!(x, Inst::Load(d, _) if uses.get(*d as usize) == Some(&0)))
        .collect();
    (pro, epi)
}

/// **The values used once, computed where they are used**: a variable set once by a pure definition and read once by a
/// later instruction of the same list (its own operand, not in its arms or body), with nothing between them setting a
/// variable its expression reads, is emitted at the read on wasm's operand stack with no local (a baseline compiler
/// would store and load it in the frame). Returns which variables, and what each one's expression reads from locals.
pub(super) fn inlined(
    prologue: &[Inst],
    body: &[Inst],
    epilogue: &[Inst],
    nvars: u32,
    homed: &[bool],
) -> (Vec<bool>, Vec<Vec<u32>>) {
    let n = nvars as usize;
    let mut defs = alloc::vec![0u32; n];
    let mut uses = alloc::vec![0u32; n];
    for x in prologue.iter().chain(body).chain(epilogue) {
        x.for_each_def_deep(|d| {
            if let Some(c) = defs.get_mut(d as usize) {
                *c += 1;
            }
        });
        x.for_each_use_deep(|u| {
            if let Some(c) = uses.get_mut(u as usize) {
                *c += 1;
            }
        });
    }
    let mut inl = alloc::vec![false; n];
    // what an inlined variable's expression reads from locals
    let mut reads: Vec<Vec<u32>> = alloc::vec![Vec::new(); n];
    fn list(xs: &[Inst], defs: &[u32], uses: &[u32], homed: &[bool], inl: &mut [bool], reads: &mut [Vec<u32>]) {
        // where each variable read once is read by an operand of this list's instructions (one pass)
        let mut read_at: Vec<(u32, usize)> = Vec::new();
        for (j, y) in xs.iter().enumerate() {
            y.for_each_use(|u| {
                if uses.get(u as usize) == Some(&1) {
                    read_at.push((u, j));
                }
            });
        }
        read_at.sort_unstable();
        for (i, x) in xs.iter().enumerate() {
            for arm in x.arms() {
                list(arm, defs, uses, homed, inl, reads);
            }
            if !pure(x) {
                continue;
            }
            let mut d = u32::MAX;
            x.for_each_def(|v| d = v);
            let k = d as usize;
            // a home's write is its store
            if defs.get(k) != Some(&1) || uses.get(k) != Some(&1) || homed.get(k).copied().unwrap_or(false) {
                continue;
            }
            // its one read: an operand of a later instruction of this list
            let Ok(at) = read_at.binary_search_by(|e| e.0.cmp(&d)) else {
                continue;
            };
            let j = read_at[at].1;
            if j <= i {
                continue;
            }
            // what its expression reads from locals: its operands, an inlined one's reads in its place
            let mut r: Vec<u32> = Vec::new();
            x.for_each_use(|u| {
                if inl.get(u as usize).copied().unwrap_or(false) {
                    r.extend(reads[u as usize].iter().copied());
                } else {
                    r.push(u);
                }
            });
            // nothing between sets any of them
            let mut clash = false;
            for y in &xs[i + 1..j] {
                y.for_each_def_deep(|v| clash |= r.contains(&v));
                if clash {
                    break;
                }
            }
            if !clash {
                inl[k] = true;
                reads[k] = r;
            }
        }
    }
    list(prologue, &defs, &uses, homed, &mut inl, &mut reads);
    list(body, &defs, &uses, homed, &mut inl, &mut reads);
    list(epilogue, &defs, &uses, homed, &mut inl, &mut reads);
    (inl, reads)
}

/// **The block's variables in fewer locals**: each IR variable's live range in order (first appearance to last, a
/// loop's whole extent where it appears inside one), and variables whose ranges do not meet share the earliest free
/// local. A variable read before it is written in that order, or read by the epilogue without being set by the
/// prologue, keeps a local of its own (its 0 as wasm starts every local). A baseline compiler (JavaScriptCore's BBQ,
/// V8's Liftoff) keeps every local in the function's frame and clears them all at each call, and the IR numbers
/// hundreds of values a block: measured in the hot code's first seconds in JavaScriptCore's baseline tier.
///
/// The map from variable to local (offset from the variables' first) and the locals used.
pub(super) fn locals_of(
    prologue: &[Inst],
    body: &[Inst],
    epilogue: &[Inst],
    nvars: u32,
    skip: &[bool],
    reads: &[Vec<u32>],
) -> (Vec<u32>, u32) {
    let n = nvars as usize;
    const NONE: u32 = u32::MAX;
    let mut first = alloc::vec![NONE; n];
    let mut last = alloc::vec![0u32; n];
    let mut pinned = alloc::vec![false; n];
    // the outermost loops each variable appears in (the last one met, and every pair), and each loop's extent
    let mut outer = alloc::vec![NONE; n];
    let mut inside: Vec<(u32, u32)> = Vec::new();
    let mut loops: Vec<(u32, u32)> = Vec::new();
    struct Walk<'a> {
        pos: u32,
        skip: &'a [bool],
        reads: &'a [Vec<u32>],
        first: &'a mut [u32],
        last: &'a mut [u32],
        pinned: &'a mut [bool],
        outer: &'a mut [u32],
        inside: &'a mut Vec<(u32, u32)>,
        loops: &'a mut Vec<(u32, u32)>,
        open: Vec<u32>,
    }
    impl Walk<'_> {
        fn see(&mut self, v: u32, def: bool) {
            let i = v as usize;
            if self.skip.get(i).copied().unwrap_or(false) {
                // a value computed where it is read: what its expression reads is read here
                if !def {
                    for k in 0..self.reads.get(i).map_or(0, Vec::len) {
                        let r = self.reads[i][k];
                        self.see(r, false);
                    }
                }
                return;
            }
            let Some(f) = self.first.get_mut(i) else { return };
            if *f == u32::MAX {
                *f = self.pos;
                // read before any write in the code's order: it counts on wasm's 0
                if !def {
                    self.pinned[i] = true;
                }
            }
            self.last[i] = self.pos;
            if let Some(&o) = self.open.first()
                && self.outer[i] != o
            {
                self.outer[i] = o;
                self.inside.push((v, o));
            }
        }
        fn walk(&mut self, xs: &[Inst]) {
            for x in xs {
                self.pos += 1;
                // uses before the definition of the same instruction
                x.for_each_use(|u| self.see(u, false));
                x.for_each_def(|d| self.see(d, true));
                match x {
                    Inst::If(_, t, e) => {
                        self.walk(t);
                        self.walk(e);
                    }
                    Inst::Loop(b) => {
                        let id = self.loops.len() as u32;
                        self.loops.push((self.pos, 0));
                        self.open.push(id);
                        self.walk(b);
                        self.open.pop();
                        self.pos += 1;
                        self.loops[id as usize].1 = self.pos;
                    }
                    _ => {}
                }
            }
        }
    }
    let mut w = Walk {
        pos: 0,
        skip,
        reads,
        first: &mut first,
        last: &mut last,
        pinned: &mut pinned,
        outer: &mut outer,
        inside: &mut inside,
        loops: &mut loops,
        open: Vec::new(),
    };
    w.walk(prologue);
    let set_by_prologue: Vec<bool> = {
        let mut s = alloc::vec![false; n];
        for x in prologue {
            x.for_each_def(|d| {
                if let Some(b) = s.get_mut(d as usize) {
                    *b = true;
                }
            });
        }
        s
    };
    w.walk(body);
    w.pos += 1;
    let end = w.pos;
    w.walk(epilogue);
    for x in epilogue {
        x.for_each_use(|u| {
            if !set_by_prologue.get(u as usize).copied().unwrap_or(true)
                && let Some(p) = pinned.get_mut(u as usize)
            {
                *p = true;
            }
        });
    }
    let _ = end;
    // the ranges, a loop's whole extent where a variable appears in it
    for &(v, o) in &inside {
        if let Some(&(ls, le)) = loops.get(o as usize) {
            let i = v as usize;
            first[i] = first[i].min(ls);
            last[i] = last[i].max(le);
        }
    }
    let mut ranges: Vec<(u32, u32, u32)> = Vec::new();
    for v in 0..n {
        if first[v] != NONE {
            ranges.push((first[v], last[v], v as u32));
        }
    }
    ranges.sort_unstable();
    // the earliest free local for each range in order of its start; a pinned variable's never shared
    let mut map = alloc::vec![0u32; n];
    let mut free: Vec<u32> = Vec::new();
    // the locals in use: their range's end and the local
    let mut busy: Vec<(u32, u32)> = Vec::new();
    let mut count = 0u32;
    for (a, b, v) in ranges {
        busy.retain(|&(e, l)| {
            if e < a {
                free.push(l);
                false
            } else {
                true
            }
        });
        let l = if pinned[v as usize] {
            count += 1;
            count - 1
        } else {
            // the lowest free local (the same few locals in every block of a group)
            match free.iter().enumerate().min_by_key(|(_, l)| **l) {
                Some((k, _)) => free.swap_remove(k),
                None => {
                    count += 1;
                    count - 1
                }
            }
        };
        map[v as usize] = l;
        if !pinned[v as usize] {
            busy.push((b, l));
        }
    }
    (map, count)
}
