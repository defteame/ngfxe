// SPDX-License-Identifier: MPL-2.0

//! A group of blocks as one function (`lower_group`), and the link routines a group's code follows.

use super::*;

/// A group function: runs the `entry` parameter's block ([`WARM_ENTRY`]: none, back with 0 at once). At a chain point
/// whose cell holds a link into this function at the frame's generation, the link routine makes `HeldLink::holds`'
/// budget and checks and `HeldLink::enter`'s work, then runs the successor by a tail call of the function itself
/// (`index`), which the engines count toward their optimising tier. With `jumps`, its module importing the jump
/// ([`JUMPING`]), a cell may name a successor in another function ([`Cell::func`]), run by a tail call too. Any other
/// exit returns its block's slot plus one above bit 32.
#[must_use]
pub fn lower_group<G: Guest>(blocks: &[GroupBlock<'_>], index: u32, opts: Lowering, jumps: bool) -> Function {
    let nvars = blocks.iter().map(|b| b.frag.nvars).max().unwrap_or(0);
    let mut func = locals(nvars);
    let mut code = Vec::new();
    {
        let mut l = L::<G> {
            f: &mut code,
            labels: Vec::new(),
            loops: 0,
            opts,
            chains: Vec::new(),
            map: Vec::new(),
            inl: Vec::new(),
            pending: Vec::new(),
            homes: Vec::new(),
            fit: Vec::new(),
            guest: PhantomData,
        };
        // a warming call ([`WARM_ENTRY`]): back at once, before any field, memory, link, call or count
        l.i(I::LocalGet(ENTRY));
        l.i(I::I32Const(WARM_ENTRY.cast_signed()));
        l.i(I::I32Eq);
        l.i(I::If(BlockType::Empty));
        l.i(I::I64Const(0));
        l.i(I::Return);
        l.i(I::End);
        let linked = blocks.iter().any(|b| !b.cells.is_empty());
        // block $link { block $done { block $case(k-1) { … block $case0 { br_table entry } <block 0> <its links>
        // br $done } … } return exit } <the link routine>
        if linked {
            l.i(I::Block(BlockType::Empty));
            l.labels.push(Label::Link);
        }
        l.i(I::Block(BlockType::Empty));
        l.labels.push(Label::Done);
        if blocks.len() > 1 {
            for _ in blocks {
                l.i(I::Block(BlockType::Empty));
                l.labels.push(Label::Case);
            }
            l.i(I::LocalGet(ENTRY));
            let targets: Vec<u32> = (0..blocks.len() as u32).collect();
            l.i(I::BrTable(alloc::borrow::Cow::Owned(targets), 0));
        }
        for b in blocks {
            if blocks.len() > 1 {
                l.labels.pop();
                l.i(I::End);
            }
            l.f.extend_from_slice(&b.frag.code);
            if linked || jumps {
                // the block that leaves, named in the exit's value (one that others' links lead to, whatever its own)
                l.i(I::LocalGet(EXIT));
                l.i(I::I64Const((i64::from(b.slot) + 1) << 32));
                l.i(I::I64Or);
                l.i(I::LocalSet(EXIT));
            }
            for &(exit, cell) in b.cells {
                l.link_point(exit | ((i64::from(b.slot) + 1) << 32), cell);
            }
            let depth = l.depth(Label::Done);
            l.i(I::Br(depth));
        }
        l.labels.pop();
        l.i(I::End);
        if linked {
            l.i(I::LocalGet(EXIT));
            l.i(I::Return);
            l.labels.pop();
            l.i(I::End);
            l.link_routine(IMPORTED + index, jumps);
        }
        l.i(I::LocalGet(EXIT));
        l.i(I::End);
    }
    func.raw(code);
    func
}

impl<G: Guest> L<'_, G> {
    /// `local.get frame; i64.load off`.
    fn frame_load(&mut self, off: u32) {
        self.i(I::LocalGet(FRAME));
        self.i(I::I64Load(ma(off, 3)));
    }

    /// The cell's field at `off` (the cell's address in the scratch local): `i64.load`, or `i32.load` when `wide` is
    /// false.
    fn cell_load(&mut self, off: u32, wide: bool) {
        self.i(I::LocalGet(SCRATCH));
        self.i(if wide {
            I::I64Load(ma(off, 3))
        } else {
            I::I32Load(ma(off, 2))
        });
    }

    /// A chain point's code after its block's epilogue ([`lower_group`]): when the block left at `exit` and the cell at
    /// `cell` holds a link set at the frame's generation, the link routine with the cell's address in the scratch local.
    fn link_point(&mut self, exit: i64, cell: u32) {
        self.i(I::LocalGet(EXIT));
        self.i(I::I64Const(exit));
        self.i(I::I64Eq);
        self.i(I::If(BlockType::Empty));
        self.labels.push(Label::If);
        self.i(I::I32Const(cell as i32));
        self.i(I::I64Load(ma(0, 3)));
        self.frame_load(LINK_GEN);
        self.i(I::I64Eq);
        self.i(I::If(BlockType::Empty));
        self.labels.push(Label::If);
        self.i(I::I32Const(cell as i32));
        self.i(I::LocalSet(SCRATCH));
        let depth = self.depth(Label::Link);
        self.i(I::Br(depth));
        self.labels.pop();
        self.i(I::End);
        self.labels.pop();
        self.i(I::End);
    }

    /// The link routine ([`lower_group`]), the cell's address in the scratch local and the block's exit in the exit
    /// local: `HeldLink::holds`' budget and checks; when they hold, `HeldLink::enter`'s work and the successor's case
    /// by a tail call of function `me` (with `jumps`, of the cell's function where it names one); else the exit returned.
    fn link_routine(&mut self, me: u32, jumps: bool) {
        // the budget: the frame's counter plus the need within it (wrapping, unsigned)
        self.i(I::LocalGet(FRAME));
        self.cell_load(C_COUNTER, false);
        self.i(I::I32Add);
        self.i(I::I64Load(ma(0, 3)));
        self.cell_load(C_NEED, true);
        self.i(I::I64Add);
        self.frame_load(BUDGET);
        self.i(I::I64LeU);
        // the checks of the registers: four bytes at the offset, on the mask, equal to the value — or not
        for c in 0..CELL_CHECKS as u32 {
            let at = C_CHECKS + 16 * c;
            self.i(I::LocalGet(REGS));
            self.cell_load(at, false);
            self.i(I::I32Add);
            self.i(I::I32Load(ma(0, 0)));
            self.cell_load(at + 4, false);
            self.i(I::I32And);
            self.cell_load(at + 8, false);
            self.i(I::I32Eq);
            self.cell_load(at + 12, false);
            self.i(I::I32Xor);
            self.i(I::I32And);
        }
        self.i(I::If(BlockType::Empty));
        self.labels.push(Label::If);
        self.link_enter(me, jumps);
        self.labels.pop();
        self.i(I::End);
    }

    /// The link entered: `HeldLink::enter`'s work and the successor's case by a tail call of function `me`, or, with
    /// `jumps`, of the function the cell names.
    fn link_enter(&mut self, me: u32, jumps: bool) {
        // entered: the counters take the delta, the frame's entry and link the link's, a hop counted
        for i in 0..ngfxe_xlat::frame::NCTR as u32 {
            let off = G::info(G::COUNTERS[i as usize]).offset as u32;
            self.i(I::LocalGet(FRAME));
            self.frame_load(off);
            self.cell_load(C_DELTA + 8 * i, true);
            self.i(I::I64Add);
            self.i(I::I64Store(ma(off, 3)));
        }
        self.i(I::LocalGet(FRAME));
        self.cell_load(C_ENTRY, false);
        self.i(I::I64ExtendI32U);
        self.i(I::I64Store(ma(F_ENTRY, 3)));
        self.i(I::LocalGet(FRAME));
        self.cell_load(C_LINK, true);
        self.i(I::I64Store(ma(F_LINK, 3)));
        self.i(I::LocalGet(FRAME));
        self.frame_load(F_HOPS);
        self.i(I::I64Const(1));
        self.i(I::I64Add);
        self.i(I::I64Store(ma(F_HOPS, 3)));
        if jumps {
            self.cell_load(C_FUNC, false);
            self.i(I::If(BlockType::Empty));
            self.successor();
            self.cell_load(C_FUNC, false);
            self.i(I::ReturnCall(JUMP));
            self.i(I::End);
        }
        self.successor();
        self.i(I::ReturnCall(me));
    }

    /// The successor's arguments: the run's, and its case.
    fn successor(&mut self) {
        for p in [REGS, MEM, FRAME, CB] {
            self.i(I::LocalGet(p));
        }
        self.cell_load(C_CASE, false);
    }
}
