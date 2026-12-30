// SPDX-License-Identifier: MPL-2.0

//! LLE mode, `--dsp lle`: the Lead3 runs the die's own DSP image as the node's agent 1. It is held from power-on,
//! released by the MCU's unmodified boot (`DSP_DMIfCtrlR1 ← 0x0AA9`), then runs beside the MCU in item 16b of the
//! step.
//!
//! What LLE mode adds to HLE mode's machine:
//!
//! | Part | What | Where |
//! |---|---|---|
//! | the one fabric | the shared stores once, and the DSP's views of them | [`one_fabric`] |
//! | the RHEA dual view | every block at `o = 2p` for the DSP, the CTSI's DSP half and routes, the latch for undeclared ports | [`rhea`] |
//! | the blocks' DSP sides | DSPMIF (hold and reset nets), the PLLs (DSPPLL's rate), LEAD3MMI, STI, TESTIF, ACCIF | `with_lle` |
//! | LLE mode's own blocks | the RHEA bridge, the megacell's pages and DMA, named latches, the MDI's state machine and interrupt logic, the codec interface | [`LleDevs`] |
//! | the radio | the MFI's RX and TX sides: the noise floor, or the cell's air both ways; the RF die and DBUS | [`air`], [`rf`] |
//! | agent 1 | the Lead3 subsystem's agent over the fabric | [`LleAgent`] |
//!
//! Agent 1's inputs are sampled after every step and device phase where they can move (`UppNode::refresh_agents`):
//! DSPMIF's nets, the power, the CTSI's DSP-side interrupt requests and the DSP clock (DSPPLL's rate at its rated lock,
//! else `DspTiming`'s bypass). `CLOCK_CONTROL` never holds the DSP \[D: the DSP keeps running after it clears its deep
//! sleep's clock-control bits; its `IDLE` stops it\]. The timing engine's compares are CTSI dues (`Ctsi::tick_due`);
//! the memory's wait states add none.
//!
//! The rings' gate (`crate::lle::one_fabric::RingsGate` \[S\], readings and evidence there): SSSR bit 0, sampled with
//! the other inputs; no due time. Reading (a), the whole DSP held, is the default; `UppNode::set_rings_gate` selects
//! reading (b).
//!
//! Item 16b (`UppNode::run_lle`): agent 1 runs to the step's boundary, its accesses at the step's time. The node first
//! hands the core the code others wrote (the one fabric's watches), and again whenever the core yields. The MDI tap
//! brackets the run ([`TapState`]), and the MDI's interrupt logic then raises the MCU's `0x405`/`0x406` from the
//! cursors the DSP moved \[S\]. A stop prints its report, and the machine stops at the next step's top.
//!
//! In the plain batch (`crate::plain`), a step whose instruction opens agent 1's gate is the batch's last, with item
//! 16b run before its device phase; a gate that a device phase opens ends the batch after that phase.
//!
//! The repeated-NOP wait: the later DSP generation waits in a single repeat of `NOP` where the earlier executes `IDLE`.
//! In the plain batch, a run ending in such a repeat with its last iteration a step or more ahead
//! (`ngfxe_cpu_c55x::Lead3::nop_steady`) idles agent 1 under [`NOP_WAIT`] until then. Each sampling first brings the
//! core to where the skipped runs would have left it (`ngfxe_cpu_c55x::nopwait`) and releases the gate once anything
//! the core would see moves, so at every sampling and save the core is as the interpreter leaves it. The gate ends with
//! the batch (the machine's view of it is state); the wait is not state. Tests can turn it off
//! (`UppNode::nop_wait_knob`).
//!
//! The poll wait: the later generation's audio handler polls `UIFCSTR` for the codec frame sync
//! (`ngfxe_cpu_c55x::pollwait`). A run ending in a confirmed poll whose read the bus holds steady for a step or more
//! (`ngfxe_cpu_c55x::C55xBus::port_steady`) idles agent 1 the same way, until the read's steady end
//! ([`LleAgent::park`]). Samplings also release it when the port's answer changes (the interface started or stopped,
//! its latch written, a reset). Each such change is an access or a device phase followed by a sampling, so the core's
//! earlier reads got the old answer, as the interpreted core's would.
//!
//! Sections, LLE mode's only: the blocks' `.lle` sections after their blocks', the megacell's and the named latches'
//! after the scratch census, `mdi.sm` and `mdi.irq` after `mdi`, the core's `lead3` and the agent's `lead3.agent` after
//! the one fabric's.
//!
//! Private modules: `devs`, `paths` and `dma` (LLE mode's own blocks), `tap` and `transcript` (the MDI tap), `attach`
//! (the composition and knobs), `run` (item 16b).

pub mod air;
mod attach;
pub mod crates;
mod devs;
mod dma;
pub mod one_fabric;
mod paths;
pub mod rf;
pub mod rhea;
mod run;
pub mod shadow;
mod tap;
mod transcript;

use ngfxe_subsys_lead3::run::{observe, or_default_clock};

pub(crate) use run::{agent1_stop, dsp_lines};

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use ngfxe_cpu_c55x::{Config, int_line};
use ngfxe_emu_bus::{DevId, Device};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{Access, AgentId, Ctx, Effects, MasterId, ResetKind, RunExit, Stream, Time, Width};
use ngfxe_ip_upp::cdma::Cdma;
use ngfxe_ip_upp::clock::MASTER_HZ;
use ngfxe_ip_upp::coder::Coder;
use ngfxe_ip_upp::mdi::MdiWin;
use ngfxe_ip_upp::mdi::irq::{MdiIrq, MdiIrqConfig};
use ngfxe_ip_upp::mdi::sm::MdiSm;
use ngfxe_ip_upp::mfi::{self, BLOCK_SAMPLES, Mfi};
use ngfxe_ip_upp::rxm::{self, Rxm};
use ngfxe_ip_upp::scu::{self, Scu};
use ngfxe_ip_upp::testif::TestIf;
use ngfxe_ip_upp::uif::codec::{self, UifCodec};
use ngfxe_mdi::Ring;
use ngfxe_mdi::mdit;
use ngfxe_mdi::tap::MdiTap;
use ngfxe_mdi::transcript::{Dir, Entry, TranscriptSink};
use ngfxe_part_audio::{Audio, Mic};
use ngfxe_pmic_uem::audio;
use ngfxe_subsys_lead3::rx::RxAir;
use ngfxe_um::iq::Iq;

use crate::config::UppOptions;

/// Agent 1 idled by the node in a repeated `NOP` or a poll: the UPP node's gate reason 1
/// ([`ngfxe_emu_core::GateReasons::node`]: bit 9), held only in the machine's view of the agent.
pub const NOP_WAIT: ngfxe_emu_core::GateReasons = ngfxe_emu_core::GateReasons(1 << 9);
use crate::devs::id;
use crate::fabric::Fab;
use crate::lle::air::{CellAir, TX_FORMAT, cell_carrier, cell_format};
use crate::lle::crates::agent::Inputs;
use crate::lle::crates::megacell;
use crate::lle::crates::megacell::dma::{Dma, LocalMap};
use crate::lle::crates::megacell::pages::{self, Page};
use crate::lle::crates::megacell::pcm::PcmPort;
use crate::lle::crates::megacell::rhea::Rhea;
use crate::lle::one_fabric::{Ahead, PROGRAM_SPACE, RINGS_READY, RingsGate};
use crate::lle::rf::LleRf;
use crate::node::{Answer, TPS, UppNode};

/// The megacell's private pages LLE mode keeps as latches: `ngfxe_ip_lead3::pages::PAGES` except the DMA's `0x1800`
/// ([`DMA_NAME`]).
pub const LATCH_PAGES: [u16; 3] = [0x0800, 0x2800, 0x3800];
/// Their regions in the DSP's I/O view, by page.
pub const PAGE_NAMES: [&str; 3] = ["page-0800", "page-2800", "page-3800"];
/// Their sections' instances (`ngfxe_ip_lead3::pages::Page::instance`), by page.
pub const PAGE_INSTANCES: [&str; 3] = ["0800", "2800", "3800"];
/// The megacell DMA's region in the DSP's I/O view (the private page `0x1800`, `ngfxe_ip_lead3::dma`).
pub const DMA_NAME: &str = "dma-1800";

// The RHEA bridge's first MCU byte is stated in two crates that may not reach each other: the megacell's (the bridge)
// and the UPP blocks' (`ngfxe_ip_upp::lle::RHEA_BASE`, every block's port arithmetic). The node composes both and keeps
// the copies equal.
#[cfg(feature = "dsp-lle")]
const _: () = assert!(megacell::rhea::MCU_BASE == ngfxe_ip_upp::lle::RHEA_BASE);

/// LLE mode's device for the UPP block `answer`, where it models one (a scratch block in HLE mode): the RHEA bridge,
/// the named latches (RxM at `0x06010600`, SCU at `0x06010700` \[S\]), and TESTIF's DSP side without the self-test
/// wiring.
#[must_use]
pub fn lle_dev(answer: Answer, wiring: bool) -> Option<DevId> {
    Some(match answer {
        Answer::Rhea => id::LLE_RHEA,
        Answer::Coder => id::LLE_CODER,
        Answer::Rxm => id::LLE_RXM,
        Answer::Scu => id::LLE_SCU,
        Answer::Mfi => id::LLE_MFI,
        Answer::Cdma => id::LLE_CDMA,
        Answer::Testif if !wiring => id::LLE_TESTIF,
        _ => return None,
    })
}

/// The name LLE mode gives the block at `base`: RxM and SCU by the devices it puts there (`ngfxe_ip_upp::scu` \[S\]),
/// else `name`. HLE mode keeps the access-control table's names (changing them moves goldens).
#[must_use]
pub fn block_name(base: u32, name: &'static str) -> &'static str {
    match base {
        rxm::BASE => "RxM",
        scu::BASE => "SCU",
        _ => name,
    }
}

/// LLE mode's own blocks, and the MDI's state machine and interrupt logic.
#[derive(Clone, Debug)]
pub struct LleDevs {
    /// The RHEA bridge (DSP ports `0x0000`–`0x0006`, MCU `0x06000000`).
    pub rhea: Rhea,
    /// The megacell's private pages that stay latches ([`LATCH_PAGES`]).
    pub pages: [Page; 3],
    /// The DSP's serial port, on a board that has the voice bus to another node on it: the first three words of the page
    /// `0x3800`, latches elsewhere.
    pub voice: Option<Box<PcmPort>>,
    /// The megacell's DMA: the private page `0x1800`, which the speech code's overlays load through (the node moves
    /// the words, `crate::lle::dma`).
    pub dma: Dma,
    /// CODER.
    pub coder: Coder,
    /// RxM (`0x06010600`).
    pub rxm: Rxm,
    /// SCU (`0x06010700`).
    pub scu: Scu,
    /// MFI.
    pub mfi: Mfi,
    /// The `0x06011000` block.
    pub cdma: Cdma,
    /// TESTIF's DSP side, on a board without the self-test wiring.
    pub testif: Option<TestIf>,
    /// The MDI's state machines (`0x428` on an m2d post: v14's source).
    pub sm: MdiSm,
    /// The MDI's interrupt logic (`0x405`, `0x406` from what the DSP does).
    pub irq: MdiIrq,
    /// The noise floor the MFI hears with no network (`ngfxe_subsys_lead3::rx`).
    pub air: RxAir,
    /// The cell's air, with the network on ([`crate::lle::air::CellAir`]).
    pub cell: Option<Box<CellAir>>,
    /// The receive chain's delay line, on a board whose RF die names a receive delay ([`crate::lle::air::RxDelay`]).
    pub rx_delay: Option<Box<air::RxDelay>>,
    /// The RF front end ([`crate::lle::rf`]).
    pub rf: LleRf,
    /// The UIF's codec interface (`UIFCTDB`/`UIFCRDB`, `HW_AudioInt` frames at 8 kHz). In LLE mode the node hands it
    /// the UIF's five codec registers (`crate::devs::Devs`'s dispatch).
    pub codec: UifCodec,
    /// Tests only: the codec interface unfitted (the UIF's latches answer its registers; no frame runs). Not state.
    pub codec_unfitted: bool,
    /// Tests only: the megacell's DMA unfitted (its registers latch; no transfer ends). Not state.
    pub dma_unfitted: bool,
}

// --- the MDI tap --------------------------------------------------------------------------------------------------

/// The MDI tap: around agent 1's runs in LLE mode (its entries are the `--dsp-log` lines), and around the HLE's tick
/// while a transcript is written. Not state: a load stands it at the cursors anew.
#[derive(Debug)]
pub struct TapState {
    /// The tap.
    pub tap: MdiTap,
    /// The rings it reads, m2d and d2m: the window's, in the DSP program's layout.
    pub rings: [Ring; 2],
    /// The window's fold mask.
    pub mask: u32,
    /// Its entries are the `--dsp-log` lines (LLE mode).
    pub log: bool,
    /// The transcript being written (the frontend's `--mdi-transcript`).
    pub file: Option<mdit::Writer>,
}

/// `Shadow`'s slot as the tap feeds it ([`crate::lle::shadow`]), and what the predictor reads of the machine at the
/// bracket: the latch, the shared bank through the MCU's view, the microphone.
pub(crate) struct ShadowFeed<'s, 'r> {
    /// The slot.
    pub(crate) slot: &'s mut ngfxe_emu_core::lle::LlePart<shadow::ShadowSlot>,
    /// The reads.
    pub(crate) reads: &'r ngfxe_dsp_hle_mdi::predict::Reads<'r, crate::ports::ViewPeek<'r>, crate::ports::MicIn<'r>>,
}

/// Where the tap's items go: `--dsp-log` lines, the transcript, `Shadow`'s slot, and a stderr line for a desync.
struct TapSink<'a, 's, 'r> {
    fx: &'a mut Effects,
    log: bool,
    file: Option<&'a mut mdit::Writer>,
    shadow: Option<&'a mut ShadowFeed<'s, 'r>>,
}

// --- agent 1 ------------------------------------------------------------------------------------------------------

/// The Lead3 subsystem's run types (`ngfxe_subsys_lead3::run`), for agent 1 on this node's fabric.
pub use ngfxe_subsys_lead3::run::{ClockInputs, DspObserver, DspStep, PollPark, XlatSend};

/// LLE mode's agent 1: the Lead3 on the node's fabric.
pub type LleAgent = ngfxe_subsys_lead3::run::Lead3Agent<Fab>;

/// The DSP's translator ([`LleAgent::xlat`]): `ngfxe-xlat-c55x`'s `Dispatcher` over an executor
/// (`crate::lle::crates::xlat::translator`), used in item 16b's run-ahead runs. Not state.
pub type DspXlat = ngfxe_subsys_lead3::run::DspXlat<Fab>;

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::{MasterId, Place};

    /// The pages' and the PLLs' sections are their models' leaves under each copy's instance, with the flat names on
    /// a one-node board.
    #[test]
    fn the_copies_sections_are_the_models_leaves_and_their_instances() {
        let dsp = MasterId(2);
        let of_record = crate::sections::of(true);
        for (k, &base) in LATCH_PAGES.iter().enumerate() {
            let page = Page::new(base, dsp);
            assert_eq!(page.instance(), PAGE_INSTANCES[k]);
            assert!(pages::PAGES.contains(&base), "a page of the census");
            assert_eq!(
                of_record
                    .name(Place::instance(page.instance()), &pages::SECTION)
                    .unwrap(),
                ["lead3.page.0800", "lead3.page.2800", "lead3.page.3800"][k]
            );
        }
        assert!(pages::PAGES.contains(&megacell::dma::BASE) && !LATCH_PAGES.contains(&megacell::dma::BASE));
        for (k, p) in crate::wiring::plls(64).iter().enumerate() {
            let at = Place::instance(p.name);
            assert_eq!(
                of_record.name(at, &ngfxe_ip_upp::pll::SECTION).unwrap(),
                ["upp.pll.DSPPLL", "upp.pll.MCUPLL", "upp.pll.ACCPLL"][k]
            );
            assert_eq!(
                of_record.name(at, &ngfxe_ip_upp::pll::LLE_SECTION).unwrap(),
                ["upp.pll.DSPPLL.lle", "upp.pll.MCUPLL.lle", "upp.pll.ACCPLL.lle"][k]
            );
        }
    }

    /// LLE mode's map: the blocks it models by base, TESTIF only without the wiring, the SCU/RxM pair named by its
    /// devices.
    #[test]
    fn the_blocks_lle_mode_models() {
        let at = |base, wiring| lle_dev(Answer::of(base), wiring);
        assert_eq!(at(0x0600_0000, false), Some(id::LLE_RHEA));
        assert_eq!(at(0x0601_0600, false), Some(id::LLE_RXM));
        assert_eq!(at(0x0601_0700, true), Some(id::LLE_SCU));
        assert_eq!(at(0x0600_F000, false), Some(id::LLE_TESTIF));
        assert_eq!(at(0x0600_F000, true), None, "the wiring's TESTIF");
        assert_eq!(at(0x0601_0A00, false), None, "BIF stays scratch");
        assert_eq!(block_name(0x0601_0600, "SCU"), "RxM");
        assert_eq!(block_name(0x0601_0700, "RxM"), "SCU");
        assert_eq!(block_name(0x0601_0000, "CTSI"), "CTSI");
        assert!(id::is_lle(DevId(id::LLE_PAGE0 + 2)) && id::is_lle(id::LLE_DMA));
        assert!(!id::is_lle(DevId(id::LLE_DMA.0 + 1)) && id::LLE_DMA.0 == id::LLE_PAGE0 + id::LLE_PAGES);
    }
}
