// SPDX-License-Identifier: MPL-2.0

//! The clock graph of the GSM UPP8M boards: a 26 MHz VCTCXO, CBUS at 1 MHz, and the master time base.
//!
//! RH-20: "26 MHz VCTCXO -> CTSI -> MCU, DSP, HELGA/PLL" and "RFBUSCLK 13MHz, DBUSCLK 13MHz, CBUSCLK 1MHz, LCDCLK max.
//! 6.5MHz" (its system module manual pp.36-37). RM-37's clock tree is the same (its system module manual p.41). The
//! 7250i's three boards, the 3220's and the 5140's take it unmeasured \[S\]: each fits the family's die and a GSM RF
//! die on its bus, and their builds register on it \[C:run\]. The graph carries only the two clocks the machine uses,
//! the VCTCXO and CBUS.

use ngfxe_desc::{BusKind, Clock, ClockGraph, ClockRole, ClockSource, Fact};

/// The 26 MHz VCTCXO: the system clock, and the reference whose period is one public step. The rate is \[C\]; one step
/// per period is the emulator's convention \[S\] (the MCU's own rate is unknown: the MCUPLL may multiply).
pub static VCTCXO_26MHZ: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(26_000_000, "survey:boards (the system module manuals' clock trees)"),
    source: ClockSource::Crystal,
};

/// CBUS at 1 MHz, divided from the system clock by the UIF's CBUS master.
pub static CBUS_1MHZ: Clock = Clock {
    id: "cbus",
    role: ClockRole::Bus(BusKind::Cbus),
    hz: Fact::c(
        1_000_000,
        "survey:boards (the system module manual p.37: \"CBUSCLK 1MHz\")",
    ),
    source: ClockSource::Derived(&VCTCXO_26MHZ),
};

/// The clock graph: 2.34 GHz master ticks (a common multiple of 26, 13, 117 and 130 MHz, in which the GSM quarter-bit,
/// 2,160 ticks, and the TDMA frame, 10,800,000 ticks, are integral; one step is 90 ticks), the VCTCXO and CBUS.
pub static GSM_26MHZ: ClockGraph = ClockGraph {
    master_hz: Fact::d(
        2_340_000_000,
        "design:architecture (26, 13, 117 and 130 MHz, the quarter-bit and the TDMA frame integral)",
    ),
    clocks: &[&VCTCXO_26MHZ, &CBUS_1MHZ],
};
