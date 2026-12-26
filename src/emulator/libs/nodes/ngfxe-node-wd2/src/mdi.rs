// SPDX-License-Identifier: MPL-2.0

//! The MDI around the DSP's runs: the MCU's two interrupts raised from what the DSP's own code does to the rings'
//! cursors (`ngfxe-ip-upp`'s `mdi::irq`), and the tap that writes the canonical transcript from the API RAM
//! (`ngfxe-mdi`'s `MdiTap`), each bracketing every run of the DSP as on the UPP's boards.
//!
//! The layout of the rings is the DSP program's (the build's `MailboxLayout`, [`crate::Wd2Options::mailbox`]), else the
//! first layout's cells (the verified builds' programs') in the API RAM the descriptor gives \[C:fw: the cellular
//! software's MDI descriptor holds the first layout's offsets at `0x0C100000`\]. The codec reads the cells through the
//! layout's fold mask, so the API RAM's base on the MCU's bus is no parameter of it.
//!
//! The interrupts \[C:fw: the descriptor's `0x405` and `0x406`, the UPP8M's `HW_D2MInt` and `HW_M2DInt`\]: after a run
//! that moved the DSP's d2m head, `0x405` while mail waits; after one that moved its m2d tail, `0x406` (the UPP's rule,
//! \[S\]; known-limitations row `ngfxe-ip-upp::mdi.irq`). The MCU's MDI receive task reads the d2m ring only on its
//! interrupt \[C: the UPP's LLE mode, `ngfxe-ip-upp`'s `mdi::irq`\]. Both enter the CTSI by its ids, as the node's
//! other 2G-body lines do.
//!
//! The shared-memory state machines (`ngfxe-ip-upp`'s `mdi::sm`, LLE mode only, its section `mdi.sm`): the DSP's m2d
//! source raised when the MCU's m2d head moves past the DSP's tail, so the DSP's v14 takes the MCU's mail (its route in
//! `crate::dsp::DSP_ROUTES`); the d2m twin off, as on the UPP's boards. Their sources are [`SM_NETS`].

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::{Effects, NetId, Stream};
use ngfxe_ip_upp::mdi::MdiNets;
use ngfxe_ip_upp::mdi::irq::{MdiIrq, MdiIrqConfig};
use ngfxe_ip_upp::mdi::sm::{MdiSm, MdiSmConfig};
use ngfxe_mdi::mdit;
use ngfxe_mdi::tap::MdiTap;
use ngfxe_mdi::transcript::{Dir, Entry, TranscriptSink};
use ngfxe_mdi::{Layout, Ring};

/// The MCU's two MDI interrupts: the CTSI's ids \[C:fw: the cellular software's MDI descriptor\].
pub const NETS: MdiNets = MdiNets {
    d2m: NetId(0x405),
    m2d: NetId(0x406),
};

/// The MDI's two shared-memory sources as the node's CTSI numbers its sources, the UPP8M's way: the DSP's m2d source
/// at group 4 bit 0 (`0x428`) and its d2m twin at bit 1 (`0x427`). The 7610's software numbers them `0x427` and
/// `0x426` \[C:fw: its MDI descriptor holds those in the fields where a DCT-4 image's (RH-20 04.08) holds the UPP8M's
/// `0x428` and `0x427`, after the same `0x406` and `0x405`; its DSP's v14 handler takes its group's bit 0 for the m2d
/// ring, whose cursors it compares\], one lower \[D: its table lists 67 sources, the UPP's group 2 bit 6 not among
/// them; known-limitations row `ngfxe-node-wd2::ctsi`\].
pub const SM_NETS: MdiNets = MdiNets {
    d2m: NetId(0x427),
    m2d: NetId(0x428),
};

/// The records the tap keeps for a report or a trial, the first ones.
pub const KEPT: usize = 16;

/// The layout of the rings: `mailbox`'s (the build's), else the first layout's cells in an API RAM of `api_bytes`.
///
/// # Errors
///
/// A layout that does not close (`ngfxe_mdi::Layout::of`).
pub fn layout(mailbox: Option<&ngfxe_desc::MailboxLayout>, api_bytes: u32) -> Result<Layout, &'static str> {
    let f = Layout::RINGS_250_250;
    match mailbox {
        Some(m) => Layout::of(m.m2d_slots, m.d2m_slots, m.cursors, m.frame_counter, m.window),
        None => Layout::of(
            f.m2d_slots,
            f.d2m_slots,
            f.cursors - ngfxe_mdi::WIN_BASE,
            f.frame - ngfxe_mdi::WIN_BASE,
            api_bytes,
        ),
    }
}

/// The MDI's interrupt logic, its section `mdi.irq` (`ngfxe_ip_upp::mdi::irq::SECTION`).
#[must_use]
pub fn irq(layout: Layout) -> MdiIrq {
    MdiIrq::new(MdiIrqConfig {
        raise: true,
        nets: NETS,
        layout,
    })
}

/// The MDI's state machines (`ngfxe_ip_upp::mdi::sm`): v14's source on, the d2m twin off, over the cursors of `layout`
/// as the API RAM's bytes `ram` hold them.
#[must_use]
pub fn sm(layout: Layout, ram: &[u8]) -> MdiSm {
    MdiSm::new(MdiSmConfig::new(SM_NETS).with_layout(layout), ram)
}

/// The tap as the node runs it: the codec's tap over the rings, what it prints, the transcript's writer while one is
/// written, and the first records it decoded. Not state: a restored run's tap stands at the cursors it finds.
#[derive(Debug)]
pub struct TapState {
    /// The codec's tap.
    pub tap: MdiTap,
    /// The rings, m2d first.
    pub rings: [Ring; 2],
    /// The fold mask over the API RAM's store.
    pub mask: u32,
    /// The records' lines printed (stdout; `--dsp-log`).
    pub log: bool,
    /// The transcript being written, if any.
    pub file: Option<mdit::Writer>,
    /// The first [`KEPT`] records decoded: their way, machine tick and bytes.
    pub first: Vec<(Dir, u64, Vec<u8>)>,
}

impl TapState {
    /// A tap standing at the DSP's cursors in `ram`, on the rings of `layout`.
    #[must_use]
    pub fn new(layout: &Layout, ram: &[u8], log: bool) -> Box<TapState> {
        let (m2d, d2m, mask) = (layout.m2d(), layout.d2m(), layout.mask());
        Box::new(TapState {
            tap: MdiTap::new(ram, mask, &m2d, &d2m),
            rings: [m2d, d2m],
            mask,
            log,
            file: None,
            first: Vec::new(),
        })
    }

    /// The DSP's own cursors in `ram`: its m2d tail and its d2m head.
    #[must_use]
    pub fn dsp_cursors(&self, ram: &[u8]) -> (u16, u16) {
        let [m2d, d2m] = &self.rings;
        (m2d.tail(ram, self.mask), d2m.head(ram, self.mask))
    }

    /// Before the DSP runs, at machine tick `at`: a cursor the MCU moved is a wipe.
    pub fn before(&mut self, ram: &[u8], at: u64, fx: &mut Effects) {
        let mut sink = Sink {
            fx,
            log: self.log,
            file: self.file.as_mut(),
            first: &mut self.first,
        };
        let [m2d, d2m] = &self.rings;
        self.tap.before_dsp(ram, self.mask, m2d, d2m, at, &mut sink);
    }

    /// After it ran: the records it took and posted.
    pub fn after(&mut self, ram: &[u8], at: u64, fx: &mut Effects) {
        let mut sink = Sink {
            fx,
            log: self.log,
            file: self.file.as_mut(),
            first: &mut self.first,
        };
        let [m2d, d2m] = &self.rings;
        self.tap.after_dsp(ram, self.mask, m2d, d2m, at, &mut sink);
    }
}

/// The tap's sink: a record's line (stdout, the UPP node's form), the transcript, the first records kept.
struct Sink<'a, 'b> {
    fx: &'a mut Effects,
    log: bool,
    file: Option<&'b mut mdit::Writer>,
    first: &'a mut Vec<(Dir, u64, Vec<u8>)>,
}

impl TranscriptSink for Sink<'_, '_> {
    fn entry(&mut self, e: &Entry<'_>) {
        if self.log && e.bytes.len() >= 10 {
            self.fx.print(Stream::Stdout, format_args!("{e}"));
        }
        if let Some(f) = self.file.as_deref_mut() {
            f.entry(e);
        }
        if self.first.len() < KEPT {
            self.first.push((e.dir, e.at, e.bytes.to_vec()));
        }
    }

    fn wipe(&mut self, dir: Dir, at: u64) {
        if let Some(f) = self.file.as_deref_mut() {
            f.wipe(dir, at);
        }
    }

    fn desync(&mut self, dir: Dir, at: u64, from: u16, to: u16) {
        self.fx.print(
            Stream::Stderr,
            format_args!(
                "MDI tap   {} cursor moved from {from} to {to} at {at}, not a whole run of records: resynchronised",
                dir.name()
            ),
        );
        if let Some(f) = self.file.as_deref_mut() {
            f.desync(dir, at, from, to);
        }
    }
}

impl crate::fabric::Fab {
    /// The MDI's bracket's first half, before a run of the DSP: the tap stands at the cursors (a cursor the MCU moved
    /// meanwhile is a wipe); returns the DSP's own cursors.
    pub(crate) fn mdi_before(&mut self) -> Option<(u16, u16)> {
        let at = self.cx.now;
        let ram = self.mem.stores.bytes(self.d.api_ram);
        let t = self.tap.as_deref_mut()?;
        t.before(ram, at, &mut self.cx.fx);
        Some(t.dsp_cursors(ram))
    }

    /// Its second half, after the run: the DSP's register writes the MCU sees into the transcript, the records it took
    /// and posted, then the MCU's interrupts from the cursors it moved.
    pub(crate) fn mdi_after(&mut self, before: Option<(u16, u16)>) {
        let at = self.cx.now;
        let Some(t) = self.tap.as_deref_mut() else { return };
        if let Some(d) = self.dsp.as_deref_mut()
            && let Some(regs) = d.reg_log.as_mut()
        {
            if let Some(file) = t.file.as_mut() {
                for &(tick, addr, value) in regs.iter() {
                    file.reg_write(tick, addr, value);
                }
            }
            regs.clear();
        }
        let ram = self.mem.stores.bytes(self.d.api_ram);
        t.after(ram, at, &mut self.cx.fx);
        let after = t.dsp_cursors(ram);
        let Some(before) = before else { return };
        let (took, posted) = (after.0 != before.0, after.1 != before.1);
        if (took || posted)
            && let Some(l) = self.d.lle.as_deref_mut()
        {
            let raised = l.irq.after_dsp(took, posted, ram, &mut self.cx.fx);
            if let Some(file) = t.file.as_mut() {
                for (k, net) in [NETS.d2m, NETS.m2d].into_iter().enumerate() {
                    if raised[k] {
                        file.irq(at, net.0);
                    }
                }
            }
        }
    }
}
