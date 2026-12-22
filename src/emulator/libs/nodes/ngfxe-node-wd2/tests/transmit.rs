// SPDX-License-Identifier: MPL-2.0

//! The transmit sequencer as the node sets it up, on a made-up program with the shape of a call's. No firmware or other
//! external input.

use ngfxe_ip_upp::mfi::fsm::{self, Fsm, IDLE};
use ngfxe_ip_upp::scu::RfBusTarget;
use ngfxe_node_wd2::MFI_FSM;

/// The die's side of the bus: the registers written, in order.
#[derive(Default)]
struct Die(Vec<u8>);

impl RfBusTarget for Die {
    fn transfer(&mut self, addr: u8, _: u8, _: u32) -> Option<u32> {
        self.0.push(addr >> 1);
        None
    }
}

/// An RF-bus write of `data` to register `reg`.
const fn rf(reg: u32, data: u32) -> u32 {
    (0b10001 << 27) | (reg << 21) | (data << 5) | 0x1E
}

/// The DSP's code builds a call's transmit program on its stack and writes the entries behind the jump only where the
/// jump leads to them: in a call they hold what the stack held. The run passes them, so one that reads as a write to
/// the synthesiser leaves the phone on its carrier.
#[test]
fn a_call_s_transmit_run_passes_the_entries_left_unwritten() {
    const TX_ON: u32 = (0x07 << 21) | 0x1F;
    const TX_OFF: u32 = (0x08 << 21) | 0x1F;
    const STOP: u32 = (0x03 << 21) | (1 << 5) | 0x1F;
    const JUMP: u32 = (3 << 21) | 0x07;
    for left in [rf(11, 0x17FF), rf(8, 0xD7A0), rf(30, 0x0C0C), STOP, 0x001F_FFEB] {
        let mut f = Fsm::new(26_000_000, 13_000_000);
        f.facts = MFI_FSM;
        for (k, w) in [TX_ON, rf(7, 0x062E), JUMP, left, left, TX_OFF, rf(7, 0x000E), STOP]
            .into_iter()
            .enumerate()
        {
            f.write(fsm::FPRAR, fsm::TX_BASE + k as u16, 0);
            f.write(fsm::TXPTR, w as u16, 0);
            f.write(fsm::TXPTR, (w >> 16) as u16, 0);
        }
        let mut die = Die::default();
        f.write(fsm::FSMCR, fsm::CR_TX_START, 100);
        for (now, line) in [(1_000, true), (20_000, false), (40_000, false)] {
            while f.step(now, &mut die).is_some() {}
            f.tx_line(line, now);
        }
        assert_eq!((die.0, f.tx, f.n_tx_ends), (vec![7, 7], IDLE, 1), "left {left:08X}");
    }
}
