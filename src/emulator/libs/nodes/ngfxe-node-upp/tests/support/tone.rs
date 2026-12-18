// SPDX-License-Identifier: MPL-2.0

//! A sound from the main processor, register for register as the driver of the two UPP2M firmwares sends it
//! (`hw_wav.c`: the 1600's 07.02 at `0x01106E50`–`0x01106F60`), on a registered board whose die is told to take it.

use ngfxe_emu_core::{Node, Time};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_pmic_uem::{audio, reg};

use super::{facts, lay};

/// The processor's pc for its accesses.
const PC: u32 = 0x0100_0100;
/// BRAIN.
const BRAIN: u32 = 0x0610_0000;
/// The UIF.
const UIF: u32 = 0x0601_0400;
/// Master ticks a machine tick.
const TPS: u64 = 90;

/// The facts of a registered board, its die's main processor able to send sound.
pub(crate) fn sounding(board: &str) -> BoardFacts {
    BoardFacts {
        mcu_sound: true,
        ..facts(board)
    }
}

/// Starts the sound of `words`, round and round: the boot's write to BRAIN, the interface taken, the ring's two bits,
/// channel 1 from the buffer with its words less one, and the first word by hand; then the companion's sound path,
/// poked in place of the CBUS write.
pub(crate) fn start(n: &mut UppNode, words: &[i16]) {
    let buffer = n.fab().pdram_base() + 0x6000;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
    lay(n, buffer, &bytes);
    let mut wr = |size, addr, v| n.fab_mut().write(By::Cpu(PC), size, addr, v);
    wr(2, BRAIN, 0x2800);
    wr(2, UIF + 0x3C, 1);
    wr(2, BRAIN, 0x20);
    wr(2, BRAIN, 0x08);
    wr(4, BRAIN + 0x28, UIF + 0x38);
    wr(4, BRAIN + 0x2C, buffer);
    wr(2, BRAIN + 0x24, words.len() as u32 - 1);
    wr(2, BRAIN + 0x20, 0x0199);
    wr(2, UIF + 0x38, u32::from(words[0] as u16));
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = audio::CODEC_ON;
}

/// Stops it: the channel, the interface given back, and the ten zeros the driver ends with.
pub(crate) fn stop(n: &mut UppNode) {
    let mut wr = |addr, v| n.fab_mut().write(By::Cpu(PC), 2, addr, v);
    wr(BRAIN + 0x20, 2);
    wr(BRAIN + 0x24, 0);
    wr(UIF + 0x3C, 0);
    wr(UIF + 0x3A, 0x2800);
    for _ in 0..10 {
        wr(UIF + 0x38, 0);
    }
}

/// The device phases due in the next `ticks` machine ticks, both processors asleep.
pub(crate) fn run(n: &mut UppNode, ticks: u64) {
    let end = n.fab().ctx().now + ticks;
    while n.fab().ctx().now < end {
        let now = n.fab().ctx().now;
        let due = n.next_due().0 / TPS;
        n.device_phase(Time(due.clamp(now + 1, end) * TPS));
    }
}
