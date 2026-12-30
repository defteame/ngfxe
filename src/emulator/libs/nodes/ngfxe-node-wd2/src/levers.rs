// SPDX-License-Identifier: MPL-2.0

//! Execution switches for comparing a WD2 node with ordinary stepping.
//! The session sets them on the node after a restore. They never enter a snapshot.

use crate::quiet::{ALL_ROWS, ROWS};

/// An empty read of a controller's SOURCE need not bring a quiet device phase forward.
pub const QUIET_SOURCE: &str = "quiet-source";
/// Run complete steps together while the DSP is gated, within the machine's plain horizon.
pub const MCU_BATCH: &str = "mcu-batch";
/// In an MCU batch, keep the DSP inputs just sampled where a quiet phase cannot change them.
pub const DSP_SAMPLE: &str = "dsp-sample";

/// Advance a verified read-only polling pass in an MCU batch with quiet SOURCE reads and DSP input reuse.
pub const MCU_WAIT: &str = "mcu-wait";

/// Run the MCU's instructions of many steps of a quiet interval one after another (`crate::node`'s `stretch`), in an MCU
/// batch with quiet SOURCE reads and DSP input reuse.
pub const MCU_STRETCH: &str = "mcu-stretch";

/// Run the MCU's code translated in the same stretches ([`crate::mcu_xlat_setup`]), [`MCU_STRETCH`] on or off. The node
/// holds it: it is no `Levers` field.
pub const MCU_XLAT: &str = "mcu-xlat";

/// Take the steps in which the MCU waits and the DSP runs many at a time, the DSP's run across their ends
/// (`crate::node`'s `dsp_batch`).
pub const DSP_BATCH: &str = "dsp-batch";

/// A DSP's port access that moves nothing a step's end looks at is no event and touches nothing ([`crate::quiet`]). Each
/// row of the rule has its own name too, `quiet-ports.ROW` ([`crate::quiet::ROWS`]), for the tests.
pub const QUIET_PORTS: &str = "quiet-ports";

/// In the runs of [`DSP_BATCH`] and of [`MCU_LEAD`], run the DSP's code translated (`crate::dsp_xlat`), in a build with an
/// executor.
/// `dsp-xlat.hot-N`, given before it, sets the meetings of an address before its block is made. The node holds both: they
/// are no `Levers` fields.
pub const DSP_XLAT: &str = "dsp-xlat";

/// The steps in which the MCU and the DSP both run as a lead of the MCU's, the DSP and the devices after it
/// (`crate::lead`), in an MCU batch with quiet SOURCE reads and DSP input reuse.
pub const MCU_LEAD: &str = "mcu-lead";
/// With [`MCU_LEAD`], the MCU set back in every lead (for the tests).
pub const MCU_LEAD_BACK: &str = "mcu-lead.always-back";
/// With [`MCU_LEAD`] and [`MCU_XLAT`], the MCU's code translated in a lead too, its blocks noting what they write.
pub const MCU_LEAD_BLOCKS: &str = "mcu-lead.blocks";

/// A DSP's write of the value its API RAM has already is no event and touches nothing: neither the MCU nor the step's end
/// can tell it was made (`Fab::api_holds`).
pub const QUIET_WRITES: &str = "quiet-writes";
/// The quiet window ends at the CTSI's next acting tick (`ngfxe_ip_upp::ctsi::Ctsi::acting_due`), not at every input edge
/// of its sleep clock. The next phase, and a save, take the edges passed over as their own ticks would have.
pub const CTSI_EDGES: &str = "ctsi-edges";
/// The MCU's store to the timers that moves no request of theirs is no event and touches nothing: a zero it brings nearer
/// ends the quiet window sooner (`crate::fabric`'s `quiet`).
pub const QUIET_TIMERS: &str = "quiet-timers";

/// The DSP on a processor core of its own (`crate::beside`): off as built, on in the apps, whose host lends the core
/// where the computer has one to spare. `two-cores.PART` turns a part of it for the tests: `back.N`, `random.SEED` and
/// `home.N` set it back or take it home where nothing asks for it, `idle` keeps it out wherever it can be, `lead.N` and
/// `every.N` are its reach and its kept points' distance in steps, `after.N` how many milliseconds it is at work before it
/// goes out, `places.N` the places its translator takes before it begins anew. The node holds it: it is no `Levers`
/// field.
pub const TWO_CORES: &str = "two-cores";

/// The switches of the one core. The node starts with them off.
#[cfg(mcu_xlat)]
pub const ALL: [&str; 14] = [
    QUIET_SOURCE,
    MCU_BATCH,
    DSP_SAMPLE,
    MCU_WAIT,
    MCU_STRETCH,
    MCU_XLAT,
    DSP_BATCH,
    DSP_XLAT,
    QUIET_PORTS,
    MCU_LEAD,
    MCU_LEAD_BLOCKS,
    QUIET_WRITES,
    CTSI_EDGES,
    QUIET_TIMERS,
];
/// The same in a build without the translators.
#[cfg(not(mcu_xlat))]
pub const ALL: [&str; 11] = [
    QUIET_SOURCE,
    MCU_BATCH,
    DSP_SAMPLE,
    MCU_WAIT,
    MCU_STRETCH,
    DSP_BATCH,
    QUIET_PORTS,
    MCU_LEAD,
    QUIET_WRITES,
    CTSI_EDGES,
    QUIET_TIMERS,
];

/// The app enables these switches unless explicitly overridden: [`ALL`], then [`TWO_CORES`].
pub const APP: [&str; ALL.len() + 1] = {
    let mut app = [TWO_CORES; ALL.len() + 1];
    let mut i = 0;
    while i < ALL.len() {
        app[i] = ALL[i];
        i += 1;
    }
    app
};

/// The boards, by their ids, whose DSP takes turns with the MCU on one core in the apps too: [`APP`] without
/// [`TWO_CORES`]. A phone that a second core makes no faster goes here, with the reason.
const BY_TURNS: [&str; 0] = [];

/// The switches the apps turn on for a phone of the board `board`.
#[must_use]
pub fn app(board: &str) -> &'static [&'static str] {
    app_but(board, &BY_TURNS)
}

fn app_but(board: &str, by_turns: &[&str]) -> &'static [&'static str] {
    if by_turns.contains(&board) { &ALL } else { &APP }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Levers {
    pub(crate) quiet_source: bool,
    pub(crate) mcu_batch: bool,
    pub(crate) dsp_sample: bool,
    pub(crate) mcu_wait: bool,
    pub(crate) mcu_stretch: bool,
    pub(crate) dsp_batch: bool,
    pub(crate) mcu_lead: bool,
    pub(crate) lead_back: bool,
    pub(crate) lead_blocks: bool,
    pub(crate) quiet_writes: bool,
    pub(crate) ctsi_edges: bool,
    pub(crate) quiet_timers: bool,
    /// [`QUIET_PORTS`]'s rows that are on (`ngfxe_ip_upp::quiet::Port::bit`); none: off.
    pub(crate) quiet_rows: u8,
}

impl Levers {
    /// The switches as bytes, or from them, for the DSP's own node ([`TWO_CORES`]).
    pub(crate) fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        for on in [
            &mut self.quiet_source,
            &mut self.mcu_batch,
            &mut self.dsp_sample,
            &mut self.mcu_wait,
            &mut self.mcu_stretch,
            &mut self.dsp_batch,
            &mut self.mcu_lead,
            &mut self.lead_back,
            &mut self.lead_blocks,
            &mut self.quiet_writes,
            &mut self.ctsi_edges,
            &mut self.quiet_timers,
        ] {
            v.bool(on);
        }
        v.u8(&mut self.quiet_rows);
    }

    pub(crate) fn set(&mut self, name: &str, on: bool) -> bool {
        if let Some(rest) = name.strip_prefix(QUIET_PORTS) {
            let row = rest
                .strip_prefix('.')
                .and_then(|r| ROWS.iter().find(|(n, _)| *n == r))
                .map(|(_, p)| p.bit());
            let Some(bits) = row.or_else(|| rest.is_empty().then_some(ALL_ROWS)) else {
                return false;
            };
            self.quiet_rows = if on {
                self.quiet_rows | bits
            } else {
                self.quiet_rows & !bits
            };
            return true;
        }
        let slot = match name {
            QUIET_SOURCE => &mut self.quiet_source,
            MCU_BATCH => &mut self.mcu_batch,
            DSP_SAMPLE => &mut self.dsp_sample,
            MCU_WAIT => &mut self.mcu_wait,
            MCU_STRETCH => &mut self.mcu_stretch,
            DSP_BATCH => &mut self.dsp_batch,
            MCU_LEAD => &mut self.mcu_lead,
            MCU_LEAD_BACK => &mut self.lead_back,
            MCU_LEAD_BLOCKS => &mut self.lead_blocks,
            QUIET_WRITES => &mut self.quiet_writes,
            CTSI_EDGES => &mut self.ctsi_edges,
            QUIET_TIMERS => &mut self.quiet_timers,
            _ => return false,
        };
        *slot = on;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_switches_start_off() {
        let mut v = Levers::default();
        let last = [MCU_LEAD_BACK, MCU_LEAD_BLOCKS, QUIET_WRITES, CTSI_EDGES, QUIET_TIMERS];
        for (i, key) in ALL
            .into_iter()
            .filter(|k| ![MCU_XLAT, DSP_XLAT, QUIET_PORTS].contains(k) && !last.contains(k))
            .chain(last)
            .enumerate()
        {
            assert_eq!(v, Levers::default());
            assert!(v.set(key, true));
            assert_eq!(
                [
                    v.quiet_source,
                    v.mcu_batch,
                    v.dsp_sample,
                    v.mcu_wait,
                    v.mcu_stretch,
                    v.dsp_batch,
                    v.mcu_lead,
                    v.lead_back,
                    v.lead_blocks,
                    v.quiet_writes,
                    v.ctsi_edges,
                    v.quiet_timers
                ],
                core::array::from_fn(|k| k == i)
            );
            let before = v;
            assert!(!v.set("unknown", false));
            assert_eq!(v, before);
            assert!(v.set(key, false));
        }
        assert_eq!(v, Levers::default());
    }

    #[test]
    fn a_board_by_itself_goes_without_the_dsp_s_own_core() {
        assert_eq!(app_but("one", &["other"]), APP);
        assert_eq!(app_but("one", &["other", "one"]), ALL);
        assert!(!ALL.contains(&TWO_CORES) && APP.contains(&TWO_CORES));
    }

    #[test]
    fn a_row_of_the_quiet_ports_has_its_own_name() {
        let mut v = Levers::default();
        assert!(v.set(QUIET_PORTS, true));
        assert_eq!(v.quiet_rows, ALL_ROWS);
        assert!(v.set("quiet-ports.codec", false));
        assert_eq!(v.quiet_rows, ALL_ROWS & !crate::quiet::Port::Codec.bit());
        assert!(!v.set("quiet-ports.none", true) && !v.set("quiet-portsx", true));
        assert!(v.set(QUIET_PORTS, false));
        assert!(v.set("quiet-ports.rx-fifo", true));
        assert_eq!(v.quiet_rows, crate::quiet::Port::RxFifo.bit());
    }
}
