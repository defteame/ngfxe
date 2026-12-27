// SPDX-License-Identifier: MPL-2.0

//! The UPP node's section names: the local names it composes, and the flat names a one-node board keeps.
//!
//! Every model declares a leaf (what it is, never where it sits), and the node composes the local name
//! `[<agent>.]<leaf>[.<instance>][.<sub>]` (`ngfxe_emu_core::section`), such as `ctsi`, `pll.DSPPLL.lle`, `mcu.arm`
//! and `dsp.c55x`. The node writes no node id: only the machine's layout puts its sections under one (`cmt.mcu.arm` for
//! the modem node of a two-node phone).
//!
//! A one-node board keeps the flat names every 6220 and 6610i snapshot is written with: the SoC's blocks and its
//! companion under `upp.` ([`GROUP`]), everything else flat ([`FLAT`]). [`of`] gives a sole node those names, so every
//! existing section keeps its name and bytes.
//!
//! `tests/sections.rs` checks the table both ways: a one-node board's names match the recorded list; every row of
//! [`FLAT`] is a leaf the node declares; no local name carries the group.

use ngfxe_emu_core::{Leaf, Sections, leaf};

/// The group of the SoC's blocks and its companion in the flat names (`upp.ctsi`, `upp.uem`): the SoC line's name, not
/// a node id.
pub const GROUP: &str = "upp";

/// The UPP node's agents as its sections name them (`docs/architecture/overview.md#words`). The DSP's bus master
/// prints as `cdsp` ([`crate::masters`]), a frozen output name.
pub mod agents {
    /// The MCU, agent 0: the ARM.
    pub const MCU: &str = "mcu";
    /// The DSP, agent 1 (the Lead3's C55x core in LLE mode, or the HLE). The name comes from the die
    /// (`BoardFacts::dsp_agent`; `dsp` on every UPP8M); this is the fallback where a die records no DSP.
    pub const DSP: &str = "dsp";
}

/// The node's own section (`upp`; `cmt.upp` under a node id): the build facts and the reset counters.
pub const OWN: Leaf = leaf!("upp", 2);

/// The flat leaves (no group, no agent), each with its recorded name. Three differ from their leaves: the processors',
/// whose leaves are their instruction sets, and the DSP slot's.
pub const FLAT: &[(&str, &str)] = &[
    // the node's context, memory and own state
    ("ctx", "ctx"),
    ("space", "space"),
    ("upp", "upp"),
    // the processors and the DSP slot's implementation
    ("arm", "cpu"),
    ("c55x", "lead3"),
    ("hle", "dsp"),
    // the Lead3 megacell's blocks and the DSP's views (LLE mode)
    ("lead3.rhea", "lead3.rhea"),
    ("lead3.dma", "lead3.dma"),
    ("lead3.page", "lead3.page"),
    ("lead3.space", "lead3.space"),
    ("lead3.io", "lead3.io"),
    // the MDI window and its LLE-mode logic; the air the MFI hears
    ("mdi", "mdi"),
    ("mdi.sm", "mdi.sm"),
    ("mdi.irq", "mdi.irq"),
    ("mfi.air", "mfi.air"),
    ("mfi.cell", "mfi.cell"),
    // the parts
    ("nor", "nor"),
    ("lcd", "lcd"),
    ("camera", "camera"),
    ("battery", "battery"),
    ("sim.card", "sim.card"),
    ("sim.minisim", "sim.minisim"),
    ("cover", "cover"),
    ("accline", "accline"),
    ("lm4855", "lm4855"),
    ("magic", "magic"),
    ("tea5767", "tea5767"),
    ("three_wire", "three_wire"),
    ("audio", "audio"),
    ("rf.helgo", "rf.helgo"),
    ("rf.hagar", "rf.hagar"),
    ("rf.mjoelner", "rf.mjoelner"),
    ("rf.hugin", "rf.hugin"),
    ("osmo", "osmo"),
    // the network
    ("net", "net"),
    ("net.ota", "net.ota"),
    ("net.ip", "net.ip"),
    ("net.inet", "net.inet"),
    ("net.poc", "net.poc"),
    ("net.mms", "net.mms"),
    ("net.relay", "net.relay"),
    ("net.stream", "net.stream"),
    ("net.services", "net.services"),
    ("net.broadcast", "net.broadcast"),
    ("net.mail", "net.mail"),
    ("net.sync", "net.sync"),
    ("net.position", "net.position"),
    ("net.air", "net.air"),
    // the instruments and the node's own bindings
    ("polldet", "polldet"),
    ("panic", "panic"),
    ("outputs", "outputs"),
    ("power", "power"),
];

/// An empty section table: flat names for a board's only node (`sole`), local names otherwise. The machine's builder
/// picks the machine's layout by the same test.
#[must_use]
pub const fn of(sole: bool) -> Sections {
    if sole {
        Sections::of_record(GROUP, FLAT)
    } else {
        Sections::new()
    }
}
