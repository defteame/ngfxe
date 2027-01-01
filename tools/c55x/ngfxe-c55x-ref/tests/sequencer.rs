// SPDX-License-Identifier: MPL-2.0

//! The sequencer against the manuals' examples and descriptions, a file a subject in `sequencer/`: single repeats
//! (`repeat`), block repeats (`block_repeat`), execute conditionally (`xcc`), calls and returns (`calls`), software and
//! hardware interrupts (`interrupts`), IDLE and reset (`idle_reset`), the pairing rules (`pairing`), branches
//! (`branches`), the Lead3's soft-dual packets (`soft_dual`), and the rows' semantics the sequencer meets
//! (`semantics`: the C54x-compatible mode, M40, the swap codes, the operand forms that stop). Each file cites its
//! pages; where a test builds its own program it says which text it checks. Here, what they share.

mod support;

#[path = "sequencer/block_repeat.rs"]
mod block_repeat;
#[path = "sequencer/branches.rs"]
mod branches;
#[path = "sequencer/calls.rs"]
mod calls;
#[path = "sequencer/idle_reset.rs"]
mod idle_reset;
#[path = "sequencer/interrupts.rs"]
mod interrupts;
#[path = "sequencer/pairing.rs"]
mod pairing;
#[path = "sequencer/repeat.rs"]
mod repeat;
#[path = "sequencer/semantics.rs"]
mod semantics;
#[path = "sequencer/soft_dual.rs"]
mod soft_dual;
#[path = "sequencer/xcc.rs"]
mod xcc;

use ngfxe_c55x_ref::decode::delta_row;
use ngfxe_c55x_ref::model::machine::{WRITTEN_TWICE, not_repeatable, reserved_bits, uses_stack};
use ngfxe_c55x_ref::model::sem::swap_code_defined;
use ngfxe_c55x_ref::model::status::Flag;
use ngfxe_c55x_ref::model::{Config, Reference};
use ngfxe_c55x_ref::shared::{Lines, Memory, Outcome, PageModel, Stop};
use support::*;

const R: PageModel = PageModel::Rev2;
const L3: PageModel = PageModel::Lead3Mdp;

fn mem() -> Memory {
    Memory::new(0x5EED)
}

fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

fn end(code: &[u8]) -> u32 {
    CODE + code.len() as u32
}

/// The data of p. 5-362's and p. 5-364's examples.
fn mac_data() -> Memory {
    let mut mm = mem();
    for (a, v) in [
        (0x200, 0xAC03),
        (0x201, 0x3468),
        (0x202, 0xFE00),
        (0x203, 0x23DC),
        (0x400, 0xD768),
        (0x401, 0x6987),
        (0x402, 0x3400),
        (0x403, 0x7900),
    ] {
        mm.set_data(a, v);
    }
    mm
}
