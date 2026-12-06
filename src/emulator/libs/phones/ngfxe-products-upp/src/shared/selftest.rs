// SPDX-License-Identifier: MPL-2.0

//! The board nets the UPP8M's power-up self-tests close: UPP pin → UEM pin, in a fixed order (the links enter the
//! machine digest).
//!
//! The self-test wiring has three owners: the TESTIF lines are the UPP silicon's
//! (`ngfxe_parts::upp::TESTIF_LINES_UPP8M`), the loops inside the UEM the companion's
//! (`ngfxe_parts::uem::SELFTEST_LOOPS_UEMK`), and these nets (SoC pin to PMIC pin) the board's. The backup cell's state
//! is the board's UEM setup (`UemSetup::backup`); the FM receiver is a part on three GenIO lines.
//!
//! The RM-37 board shares them, measured: its build 03.10's `hw_st` connection table (`0x015D6100`) and function table
//! (`0x015D6178`) are byte-identical to RH-20's (`0x016CC040`, `0x016CC0B8`), and every power-up loop test 03.10 runs
//! passes against these nets and the UEM's loops, unforced (the result bytes at `0x48068..` all 0). The nets are the
//! UPP ↔ UEM interface every UPP8M + UEMK board shares \[D\]. The later boards are measured each \[C:run\]: the
//! 7250i's 5.41 and 4.22 `hw_st` tables equal the 6610i 03.10's, the 3220's connection and function tables equal
//! 04.08's in 03.30, 04.94, 05.90 and 06.22, and the 5140's 3.17 tables are byte-identical.

use ngfxe_desc::{Endpoint, Ev, Link, LinkKind, NetRole};

/// The schematic's evidence, balls included: EARDATA E2→B6, MICDATA F2←A6, TXID M2→A12, RXID L4←C11, TXQD N2→B12,
/// RXQD N4←A14, AUXDA L2→D11, UEMINT J2←A10, SLEEPX L1→B11, SLEEPCLK H3←D9, GENIO29 D2→A5, GENIO31 D1←B5, GENIO30
/// C2→C5, MBUSTX E3→C6, MBUSRX D3←D6.
const NET_EV: Ev = Ev::c("survey:boards (the schematic)");

/// A plain net from a UPP pin to a pin of the node's UEM.
const fn net(upp: &'static str, uem: &'static str) -> Link {
    Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Soc(upp),
        b: Endpoint::Companion(0, uem),
        ev: NET_EV,
    }
}

/// The fifteen self-test nets. The last two carry MBUS: on the RH-20 board the MBUS pad (UEM M6, a 4k7 internal
/// pull-up) has nothing else on it.
pub static SELFTEST_NETS: [Link; 15] = [
    net("EARDATA", "EARDATA"),
    net("MICDATA", "MICDATA"),
    net("TXID", "TXID"),
    net("RXID", "RXID"),
    net("TXQD", "TXQD"),
    net("RXQD", "RXQD"),
    net("AUXDA", "AUXD"),
    net("UEMINT", "UEMINT"),
    net("SLEEPX", "SLEEPX"),
    net("SLEEPCLK", "SLEEPCLK"),
    net("GENIO29", "SIMCLKI"),
    net("GENIO31", "SIMIODAI"),
    net("GENIO30", "SIMIOCTRL"),
    Link {
        kind: LinkKind::Net(NetRole::MbusTx),
        a: Endpoint::Soc("MBUSTX"),
        b: Endpoint::Companion(0, "MBUSTX"),
        ev: NET_EV,
    },
    Link {
        kind: LinkKind::Net(NetRole::MbusRx),
        a: Endpoint::Soc("MBUSRX"),
        b: Endpoint::Companion(0, "MBUSRX"),
        ev: NET_EV,
    },
];
