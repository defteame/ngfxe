// SPDX-License-Identifier: MPL-2.0

//! The UPP node's machine options: the command-line switches that shape the machine (the assembly's `NodeKnobs::Upp`),
//! beside the board's facts ([`crate::board::BoardFacts`]). Nothing here names a product.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bts::AirConfig;
use ngfxe_emu_instruments::knobs::RunKnobs;
use ngfxe_emu_instruments::landmarks::Landmarks;
use ngfxe_part_camera::Scene;
use ngfxe_part_mem::nor::NorJedec;
use ngfxe_part_sim::Holder;
use ngfxe_pmic_uem::RtcState;

/// The panel (`--lcd`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum PanelChoice {
    /// The board's first panel (the default).
    #[default]
    Board,
    /// A panel by its catalogue name.
    Named(String),
    /// No panel on the link (`--lcd none`).
    None,
}

/// What the camera sees (`--camera`), or no camera module.
#[derive(Clone, Debug, Default)]
pub enum CameraChoice {
    /// The built-in test card (`pattern`, the default).
    #[default]
    Pattern,
    /// A picture the host loaded (`--camera FILE`) and its spelling for the options hash.
    Scene(Scene, String),
    /// No camera module (`--camera none`).
    None,
}

/// The run's machine options.
#[derive(Clone, Debug)]
pub struct UppOptions {
    /// The knobs every node crate takes.
    pub run: RunKnobs,
    /// Interrupt delivery (on by default; `--no-irq-deliver`).
    pub irq_deliver: bool,
    /// A zero-time NOR die (`--nor-instant`, debug).
    pub nor_instant: bool,
    /// The pre-service-table boot ROM (`--bootrom-legacy`).
    pub bootrom_legacy: bool,
    /// The OSMO sink mapped (the default; `--no-osmo`).
    pub osmo: bool,
    /// The air between the cell and the handset (`--net ber= seed= speech= codec= cs=`), read by LLE mode's
    /// burst-level network (`crate::lle::air::CellAir`). The assembly's network takes the far end's speech from it, and
    /// in LLE mode the codec and scheme.
    pub air: AirConfig,
    /// `--dsp-log`.
    pub dsp_log: bool,
    /// The landmarks `--signatures` resolved over the MCU span (`ngfxe-fw-mcu`); the panic check binds to
    /// `assert_fail` and `hw_reset_generate`. `None` leaves it off.
    pub landmarks: Option<Landmarks>,
    /// `--adc CH=V,...` over the board's readings.
    pub adc: Vec<(u8, u16)>,
    /// `--lcd`.
    pub panel: PanelChoice,
    /// `--camera`.
    pub camera: CameraChoice,
    /// `--sim`: what the SIM holder holds.
    pub sim: Holder,
    /// `--fit cover=ACCESSORY`: the shell fitted at the functional cover contacts when the phone is made, by catalogue
    /// id (`fun-shell`, `gps-shell`; `ngfxe_part_input::cover`). `None` leaves the pins' latches as on every board.
    pub cover: Option<&'static str>,
    /// `--cover-suite`: the suite the fitted cover pushes onto the phone once linked; `None` for a cover without one.
    pub cover_suite: Option<CoverSuite>,
    /// `--fit pop-port=ACCESSORY`: the identified accessory fitted at the Pop-Port when the phone is made, from the
    /// build's table ([`crate::accline`]). `None` leaves PUP's latches, the line's readings and the sections as on
    /// every board.
    pub accessory: Option<crate::accline::AccessoryFit>,
    /// `--battery PCT` as the state of charge in permille (`(pct * 10 + 0.5)`); `None`: VBAT pinned at the board's
    /// reading.
    pub battery_permille: Option<u32>,
    /// `--flash-id` over the board's JEDEC triple.
    pub flash_id: Option<NorJedec>,
    /// `--rtc`'s backup cell, when the file held one.
    pub rtc: Option<RtcState>,
    /// `--mic`: 16-bit mono PCM and its rate.
    pub mic: Option<(Vec<i16>, u32)>,
    /// The microphone's default with no `--mic`: the built-in sample, fetched from the host when the phone first
    /// listens. False (`--mic none`, a file, a live microphone, tests): silence.
    pub mic_sample: bool,
    /// A second, permanently gated agent (a `NullDsp`) registered on the node: nothing may move.
    pub null_dsp_agent: bool,
    /// The DSP slot behind the MDI; the HLE by default.
    pub dsp: DspSetup,
    /// The shared memory map; `MemoryMap::Hle` by default.
    pub memory: MemoryMap,
    /// The DSP program's mailbox layout (`ngfxe_desc::DspProgram::mailbox`), which sets the API RAM's window, store,
    /// rings and cursors. `None`: the verified builds' layout (`ngfxe_mdi::Layout::RINGS_250_250`).
    pub mailbox: Option<ngfxe_desc::MailboxLayout>,
    /// Whether LLE mode translates the DSP's code where the build has a translator (on by default). Not state: the
    /// machine runs the same either way.
    pub dsp_xlat: bool,
    /// A translator profile for a warm start (`UppNode::dsp_xlat_profile`'s bytes): its blocks are made at first
    /// meeting. Not state.
    pub dsp_xlat_profile: Option<Vec<u8>>,
}

/// The memory the node's masters share, and how each sees it ([`DspSetup::memory_map`] chooses).
///
/// The one fabric with the HLE behind the mailbox builds and runs but is no product mode: the HLE reads a song through
/// the MCU's addresses (the bank-peek back door), and bank 8 leaves them once the MCU hands it back
/// (`crate::lle::one_fabric::banks`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum MemoryMap {
    /// HLE mode's map: the MCU's 32 regions, PDRAM one MCU RAM, the DSP's boot window a separate 256-byte RAM, banks
    /// 3–6 unmapped, no DSP views.
    #[default]
    Hle,
    /// LLE mode's map (`--dsp lle`, `shadow`): every store both masters reach exists once (the PDRAM holding banks 2, 7
    /// and 8, banks 3–6 as one store with the boot window at its top, the API RAM, the NOR) beside the DSP's internal
    /// RAM. The DSP sees them through views built from the silicon's `DspFacts` ([`crate::lle::one_fabric`]); its I/O
    /// view, the RHEA dual view, is attached after the build (`UppNode::attach_dsp_io`).
    OneFabric(crate::lle::one_fabric::DspFabricConfig),
}

/// What sits behind the MDI: the [`crate::DspSlot`] a node is built with.
#[derive(Clone, Debug, Default)]
pub enum DspSetup {
    /// The MDI's HLE (`ngfxe-dsp-hle-mdi`).
    #[default]
    Hle,
    /// Nothing behind the mailbox: the MCU's own reaction is the measurement.
    Null,
    /// A recorded transcript replayed into the mailbox (`ngfxe_dsp::ReplayDsp`), for mailbox regressions under the
    /// permissive watchdog.
    Replay(ngfxe_mdi::Transcript),
    /// The Lead3 running the die's DSP image as agent 1 (`--dsp lle`, [`crate::lle`]). Needs
    /// [`MemoryMap::OneFabric`]; a build on `MemoryMap::Hle` is refused.
    Lle,
    /// `Lle` plus the HLE predicting beside the Lead3, with a comparator between them (`--dsp shadow`,
    /// [`crate::lle::shadow`]).
    Shadow,
}

impl DspSetup {
    /// Whether the DSP's own code runs on the Lead3 as a bus master (`Lle`, `Shadow`). The memory map, the DR4T
    /// header's version and LLE mode's network follow this.
    #[must_use]
    pub const fn runs_own_code(&self) -> bool {
        matches!(self, DspSetup::Lle | DspSetup::Shadow)
    }

    /// The memory map for this DSP: the one fabric where the Lead3 runs, its top bank whole when the DSP program copies
    /// into it (`top_bank`); `MemoryMap::Hle` for a DSP behind the mailbox alone.
    #[must_use]
    pub fn memory_map(&self, top_bank: bool) -> MemoryMap {
        if self.runs_own_code() {
            MemoryMap::OneFabric(crate::lle::one_fabric::DspFabricConfig {
                top_bank,
                ..crate::lle::one_fabric::DspFabricConfig::default()
            })
        } else {
            MemoryMap::Hle
        }
    }
}

/// The suite a fitted cover holds and pushes, and where the build keeps suites (`ngfxe_part_input::cover::push`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CoverSuite {
    /// The build's Applications folder id (its content caps).
    pub folder: u32,
    /// The type the build gives a JAD.
    pub jad_type: u32,
    /// The type the build gives a JAR.
    pub jar_type: u32,
    /// The JAD's bytes.
    pub jad: Vec<u8>,
    /// The JAR's bytes.
    pub jar: Vec<u8>,
}

impl Default for UppOptions {
    fn default() -> Self {
        UppOptions {
            run: RunKnobs::default(),
            irq_deliver: true,
            nor_instant: false,
            bootrom_legacy: false,
            osmo: true,
            air: AirConfig::default(),
            dsp_log: false,
            landmarks: None,
            adc: Vec::new(),
            panel: PanelChoice::Board,
            camera: CameraChoice::Pattern,
            sim: Holder::Mini,
            cover: None,
            cover_suite: None,
            accessory: None,
            battery_permille: None,
            flash_id: None,
            rtc: None,
            mic: None,
            mic_sample: false,
            null_dsp_agent: false,
            dsp: DspSetup::Hle,
            memory: MemoryMap::Hle,
            mailbox: None,
            dsp_xlat: true,
            dsp_xlat_profile: None,
        }
    }
}
