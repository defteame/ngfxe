// SPDX-License-Identifier: MPL-2.0

//! Test plumbing shared by the reference's tests: machines built from a state and program bytes, and the
//! encoder by row and field values.

#![allow(dead_code)] // each test file uses a subset

use ngfxe_c55x_ref::decode::Decoder;
use ngfxe_c55x_ref::encode::encode;
use ngfxe_c55x_ref::model::status::{Flag, place};
use ngfxe_c55x_ref::model::{Config, Reference};
use ngfxe_c55x_ref::shared::{Lines, MachineState, Memory, Outcome, PageModel};

/// Where the tests put code (clear of the MMR block and of the data the examples use).
pub(crate) const CODE: u32 = 0x8000;

/// Bytes of row `id` with `values` (fields in pattern order, then the extension).
pub(crate) fn enc(model: PageModel, id: u16, values: &[u32]) -> Vec<u8> {
    let d = Decoder::new(model);
    encode(&d, id, values).unwrap_or_else(|e| panic!("row {id}: {e:?}"))
}

/// A state with the given status bits, everything else the default, PC at [`CODE`], the stacks at 0x4000.
pub(crate) fn state(model: PageModel) -> MachineState {
    let mut st = MachineState {
        pc: CODE,
        sp: 0x4000,
        ssp: 0x5000,
        ..MachineState::default()
    };
    st.st = match model {
        // SXMD on, the rest of the reset values off (C54CM off, INTM set)
        PageModel::Rev2 => [0x0000, 0x0900, 0x6000, 0x0C00],
        PageModel::Lead3Mdp => [0x0000, 0x0401, 0x0000, 0x0000],
    };
    st
}

/// Sets or clears a status flag.
pub(crate) fn setf(model: PageModel, st: &mut MachineState, f: Flag, on: bool) {
    let (r, b) = place(model, f).expect("the layout has the flag");
    if on {
        st.st[r] |= 1 << b;
    } else {
        st.st[r] &= !(1 << b);
    }
}

/// Reads a status flag.
pub(crate) fn getf(model: PageModel, st: &MachineState, f: Flag) -> bool {
    let (r, b) = place(model, f).expect("the layout has the flag");
    st.st[r] >> b & 1 == 1
}

/// `nop` with its enable bit clear (row 55, `0010000E`).
pub(crate) const NOP: u8 = 0x20;

/// A machine with `bytes` at [`CODE`], followed by `nop`s: the packet decoder looks past the last instruction for a
/// partner (an enable bit, a qualifier), and the background bytes there could pair with it.
pub(crate) fn machine(model: PageModel, st: MachineState, mut mem: Memory, bytes: &[u8]) -> Reference {
    let mut code = bytes.to_vec();
    code.extend_from_slice(&[NOP; 8]);
    mem.put_prog(CODE, &code);
    Reference::new(Config::new(model), st, mem)
}

/// A machine with `bytes` (then `nop`s) at `pc`, and PC there.
pub(crate) fn machine_at(model: PageModel, mut st: MachineState, mut mem: Memory, pc: u32, bytes: &[u8]) -> Reference {
    let mut code = bytes.to_vec();
    code.extend_from_slice(&[NOP; 8]);
    mem.put_prog(pc, &code);
    st.pc = pc;
    Reference::new(Config::new(model), st, mem)
}

/// Runs one boundary and expects a retired packet.
pub(crate) fn step_ok(r: &mut Reference) {
    let o = r.step(&Lines::default());
    assert_eq!(o, Outcome::Retired, "at {:06x}", r.st.pc);
}

/// Runs `n` retired boundaries.
pub(crate) fn steps(r: &mut Reference, n: usize) {
    for _ in 0..n {
        step_ok(r);
    }
}

/// An addressing byte for `*ARn` (Table 6-2 p. 6-16: `PPP0 0001`).
pub(crate) const fn ar(n: u32) -> u32 {
    n << 5 | 0x01
}

/// `*ARn+`.
pub(crate) const fn ar_inc(n: u32) -> u32 {
    n << 5 | 0x03
}

/// `*ARn-`.
pub(crate) const fn ar_dec(n: u32) -> u32 {
    n << 5 | 0x05
}

/// `*(ARn + T0)`.
pub(crate) const fn ar_t0(n: u32) -> u32 {
    n << 5 | 0x07
}

/// `*ARn(T0)`.
pub(crate) const fn ar_idx_t0(n: u32) -> u32 {
    n << 5 | 0x0B
}

/// `*abs16(#k16)` (the extension value follows the fields).
pub(crate) const ABS16: u32 = 0x11;

/// `*(#k23)`.
pub(crate) const K23: u32 = 0x31;

/// `*CDP`.
pub(crate) const CDP: u32 = 0x71;

/// A FSSS/FDDD code: AC0-3 = 0-3, T0-3 = 4-7, AR0-7 = 8-15.
pub(crate) const fn acr(n: u32) -> u32 {
    n
}

/// Tn's code.
pub(crate) const fn tr(n: u32) -> u32 {
    4 + n
}

/// ARn's code.
pub(crate) const fn arr(n: u32) -> u32 {
    8 + n
}
