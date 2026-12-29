// SPDX-License-Identifier: MPL-2.0

//! The FM tuner told a frequency over its GenIO lines, as the phones' software sends its registers.

use ngfxe_ip_upp::pup;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_wireless::air;

/// The processor's pc for its accesses.
const PC: u32 = 0x0100_0100;
/// The tuner's third byte: high-side injection and a search up, in stereo or with mono forced.
pub(crate) const STEREO: u8 = 0xB0;
pub(crate) const MONO: u8 = 0xB8;

/// Moves GenIO `pin` to `level` by its bank's set or clear register.
pub(crate) fn pin(n: &mut UppNode, pin: u8, level: bool) {
    let off = match (pin < 16, level) {
        (true, true) => pup::PSR1,
        (true, false) => pup::PCR1,
        (false, true) => pup::PSR2,
        (false, false) => pup::PCR2,
    };
    n.fab_mut().write(By::Cpu(PC), 2, pup::BASE + off, 1 << (pin % 16));
}

/// Tunes the TEA5767 to `khz` with the third byte `third`, its first byte's upper bits `first`.
pub(crate) fn tune_to(n: &mut UppNode, khz: i64, first: u8, third: u8) {
    let word = air::pll_for(&[0, 0, third, 0x10, 0], khz * 1000).to_be_bytes();
    pin(n, 8, true);
    for byte in [word[0] | first, word[1], third, 0x10, 0] {
        for k in (0..8).rev() {
            pin(n, 12, byte >> k & 1 != 0);
            pin(n, 11, true);
            pin(n, 11, false);
        }
    }
    pin(n, 8, false);
}
