// SPDX-License-Identifier: MPL-2.0

//! The IrDA transceiver's power as the 6230's 05.50 drives its shutdown line: low powers it (`0xC0F42`), high shuts it
//! down (`0xC0F84`).

use ngfxe_part_wireless::Cim50m5a;

#[test]
fn its_shutdown_line_powers_it_low() {
    let ir = Cim50m5a::SD_HIGH;
    assert!(ir.powered(false));
    assert!(!ir.powered(true));
    // a board that wired the line the other way round
    let other = Cim50m5a { sd_active_high: false };
    assert!(other.powered(true) && !other.powered(false));
}
