// SPDX-License-Identifier: MPL-2.0

//! **The toy phone node** (the seam-proof kit's light half: a designed seam's test that can fail): the smallest node a
//! phone family would write — its own SoC, a step agent over a bus view, a display and keys, a power supervisor —
//! built and run by the machine's step (`ngfxe-emu-machine`'s `Machine::stepped`, `tests/toy_phone.rs`) with no UPP
//! code: no UPP crate is linked, and nothing here is the UPP's.
//!
//! **What it proves**: the framework's traits ([`Node`], [`StepNode`], [`Processor`]/[`RunOn`],
//! [`Device`]/[`DeviceSet`] behind a [`Bus`], [`Timed`]) and a part model (`ngfxe-part-display`'s [`Lcd`]) carry a
//! phone that is not the UPP's. It has its own SoC id ([`SOC`], what [`Node::kind`] answers and the D4SN version-3 node
//! table records), its own time base from its board ([`TIME_BASE`]: 65 master ticks a step at 38.4 MHz, not the UPP's
//! 90 at 26 MHz), its own memory map, interrupt nets and registers, its own display interface and view in front of the
//! catalogued controller model (96 × 65 cells), its own key codes ([`key`]) resolved from the runner's key cadence
//! ([`PhoneIo::input`]), and its own sections, composed from its models' leaves. A machine test fails once shared code
//! assumes the UPP node: a step clock, a section name or place, a node kind, a display geometry, a key's wiring.
//!
//! **Seam by seam** (each shown by `tests/toy_phone.rs`):
//!
//! - **Its own time base**: the toy's board supplies [`TIME_BASE`] (a 2.496 GHz master, a 38.4 MHz step:
//!   [`TimeBase`]), and the framework takes it for the machine's step clock and runner cadences
//!   (`MachineConfig::stepped`) and the step agent's domain; the machine counts in the base it is given.
//! - **Inspectors and the read side**: the toy registers its memory space (`ram`), its processor's register set (`cpu`)
//!   and its counters (`toy`) as named inspectors ([`Inspect`]), and answers `PhoneIo`'s read side ([`PhoneIo`]): its
//!   display as a frame source, its panel's outputs (a backlight while on) and supply (its rails and a cell of its
//!   own), each only where it has the surface ([`Surfaces`]: a toy may be built headless, as a two-node phone's modem
//!   is, or with no supply, as its application engine is), so a machine of two toys reads each part from the node that
//!   has it.
//! - **Sections composed by the node**: every model the toy holds declares a leaf, and the toy composes each section's
//!   local name (the core's under its agent: `mcu.toy-isa`), never an id. The machine's layout alone qualifies a node's
//!   sections (`Layout::Tree`), so two toys in one machine are `cmt.…` and `ape.…`, and a second toy under the first's
//!   id is refused when the machine is built.
//! - **The inputs**: a key reaches the toy as an [`Input`] through [`PhoneIo::input`] (its index in the board's key
//!   set, the toy's own code, [`key`]), and the toy answers every other kind the seam carries: a **plug** (its charger,
//!   resolved against its own level), a **lid switch**, a **stepped input** (a wheel), a **pointer** on its glass and a
//!   **card** in its slot ([`control`], [`Controls`]), each only where it has the surface (the power key and the
//!   charger are the supply's, the rest the face's). On two toys shaped as the 9500, the power key and the charger go
//!   to the modem node and the keys, lid and glass to the application node.
//! - **The node that answers**: the toy declares the scalar parts of the surface it answers ([`PhoneIo::answers`]):
//!   whether its outputs have power and its vibra (it buzzes while it powers up) with its outputs, its rails and cell
//!   with its supply. It lists its lights ([`PhoneIo::lights`]: the display's with its outputs; a red charge light, lit
//!   while the charger is in, with its supply) and records their changes for the reserved drain
//!   ([`PhoneIo::light_edges`]). So on two toys shaped as the catalog's two-node phones (outputs and supply on the
//!   modem node's power chip, the face on the application node) each part is read from the node that answers it, and
//!   two toys that both answer the supply are a board refused.
//! - **A second display**, the cover's ([`COVER`]: a strip that shows the queued key events as a bar), so a machine's
//!   display list is the nodes' lists concatenated, two to a toy with its face; and the toy's builder has the shape
//!   every node crate's has (`toy_phone`'s).
//!
//! **The firmware.** The agent runs a fixed program, at most a bus access an instruction, one instruction a step. At
//! power-on it wakes the display (SLPOUT, COLMOD 16 bpp, DISPON) and paints the view white; then it waits for an
//! interrupt with its clock stopped ([`GateReasons::CLOCK_CONTROL`]), so the machine may skip the steps. On a key's
//! interrupt it reads the keypad's events: a digit paints a block of the key's colour at the next of 12 × 8 places and
//! logs the key in RAM; the power key switches the phone off through the power supervisor. The timer's interrupt blinks
//! a cursor at the next place. While off, a power-key press starts the power-up sequence ([`POWER_UP_STEPS`]), and the
//! phone boots again.
//!
//! This module holds the vocabulary (the SoC's map, the key codes, the devices' types, [`ToyPhone`] and its surfaces)
//! and the phone's construction; `devices`, `cpu`, `node` and `surface` hold the behaviour.

mod cpu;
mod devices;
mod node;
mod surface;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_bus::{
    Bus, BusObserver, DevId, Device, DeviceSet, Fidelity, NoObserver, Region, Rung, SpaceState, Stores, View, kind,
    regs, widths,
};
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, InspectorKind, Register};
use ngfxe_emu_core::surface::{
    Applied, FrameSource, Input, Light, LightEdge, LightKind, Panel, PhoneIo, PixelFormat, PlugHow, Supply,
    SurfaceParts, Vibra,
};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AddrRange, AgentId, AgentInfo, Ctx, DebugPort, EffectSink, Effects, GateReasons,
    IrqInputs, Jump, Leaf, MasterId, NetId, Node, NodeClock, Origin, Place, PowerMode, PowerNote, PowerWake, Processor,
    ResetKind, ResetNote, RunExit, RunOn, SectionDecl, Sections, StepNode, StoreId, Time, TimeBase, Timed, ViewId,
    Width, leaf,
};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_part_display::panel::panel_by_name;
use ngfxe_part_display::{Lcd, LcdView, PanelDesc};

// --- the toy SoC --------------------------------------------------------------------------------------------------

/// The toy phone's SoC id: what [`Node::kind`] answers, and the D4SN version-3 node table records and compares.
pub const SOC: &str = "toy-soc";

/// The toy board's time base (the seam's proof): a 2.496 GHz master (38.4 MHz × 65) and a 38.4 MHz step clock,
/// its system clock — its own, not the UPP boards' 2.34 GHz and 26 MHz, and no step of 38.4 MHz exists on their master
/// (it is 60.9375 ticks). The board supplies it and the framework takes it: the machine's step clock is built from it
/// (`MachineConfig::stepped`), the step agent's domain is its step domain.
pub const TIME_BASE: TimeBase = TimeBase::new(2_496_000_000, 38_400_000).expect("38.4 MHz divides 2.496 GHz");
/// The toy's master clock: 2.496 GHz.
pub const MASTER_HZ: u64 = TIME_BASE.master_hz();
/// The toy's step clock (its system clock): 38.4 MHz.
pub const STEP_HZ: u64 = TIME_BASE.step_hz();
/// Master ticks a step: 65.
pub const TICKS_PER_STEP: u64 = TIME_BASE.ticks_per_step();
const _: () = assert!(TICKS_PER_STEP == 65);

/// The power-up sequence: from a power-key press while off to the processor's release, 0.5 ms.
pub const POWER_UP_STEPS: u64 = STEP_HZ / 2000;
/// The timer's period: 1 ms.
pub const TIMER_STEPS: u64 = STEP_HZ / 1000;

/// The memory map the agent sees (one view; below the bus's decodable 256 MiB).
const RAM: u32 = 0x0000_0000;
const RAM_BYTES: usize = 0x1000;
const KEYPAD: u32 = 0x0400_0000;
const LCDIF: u32 = 0x0400_0100;
const INTC: u32 = 0x0400_0200;
const POWER: u32 = 0x0400_0300;

/// The keypad's interrupt net.
pub const NET_KEY: NetId = NetId(0);
/// The timer's interrupt net.
pub const NET_TIMER: NetId = NetId(1);

/// The keypad's registers.
const KEY_EVENT: u32 = 0x00;
/// The display interface's registers: a command byte, a parameter byte.
const LCD_CMD: u32 = 0x00;
const LCD_DATA: u32 = 0x02;
/// The interrupt controller's registers.
const INTC_PEND: u32 = 0x00;
const INTC_ACK: u32 = 0x02;
/// The power supervisor's register: 1 switches the phone off.
const POWER_OFF: u32 = 0x00;

/// What the keypad's event register reads with no event queued.
const NO_EVENT: u32 = 0xFFFF;
/// An event's pressed bit; its low byte is the key's code.
const EVENT_DOWN: u32 = 1 << 8;

/// The toy's keys: its own codes — a key's code is its index in the toy board's key set, which the runner passes as
/// `Input::Key`'s `id` ([`PhoneIo::input`]).
pub mod key {
    /// The power key: switches the phone off; while off, its press starts the power-up sequence.
    pub const POWER: u32 = 0x01;
    /// The charger: a key of the set that is a plug (`Input::Plug`'s `id`), put in or pulled out.
    pub const CHARGER: u32 = 0x02;
    /// The digit keys, `DIGIT_0 + n`.
    pub const DIGIT_0: u32 = 0x10;
    /// The last digit key.
    pub const DIGIT_9: u32 = DIGIT_0 + 9;
}

/// The toy board's other controls, as [`PhoneIo::input`]'s kinds name them.
pub mod control {
    /// The lid's switch (`Input::Switch`'s `id`): position 0 closed, 1 open.
    pub const LID: u16 = 0;
    /// The wheel (`Input::Step`'s `id`).
    pub const WHEEL: u16 = 0;
    /// The glass as a touch surface (`Input::Pointer`'s `surface`): its display's view, in cells.
    pub const GLASS: u8 = 0;
    /// The card slot (`Input::Medium`'s `slot`).
    pub const CARD: u16 = 0;
}

/// The person's side of the toy's controls beyond its keypad, as its inputs left them: no model of the toy reads them
/// (its program reads the keypad alone), so they are not machine state and no section saves them — the toy answers
/// them so that every kind of input is seen to reach the node it names.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Controls {
    /// The charger is in.
    pub charger: bool,
    /// The lid's position (0: closed).
    pub lid: u8,
    /// The wheel's detents, summed.
    pub wheel: i32,
    /// Where a contact touches the glass, `(column, row)`; `None`: nothing touches it.
    pub pointer: Option<(u16, u16)>,
    /// A card is in the slot.
    pub card: bool,
}

/// The display's view: 96 columns × 65 rows from controller cell (0, 0).
pub const VIEW: LcdView = LcdView {
    org_row: 0,
    org_col: 0,
    rows: 65,
    cols: 96,
};
/// The display controller fitted: one of the catalogued panels, by the name a part list uses.
const PANEL: &str = "lds172";

/// The background, white in RGB565.
pub const BACKGROUND: u16 = 0xFFFF;
/// The cursor's colour.
pub const CURSOR: u16 = 0x001F;
/// A place's size, in cells.
pub const PLACE_W: u8 = 8;
/// A place's height.
pub const PLACE_H: u8 = 8;
/// Places a row.
pub const PLACES_PER_ROW: u32 = 12;
/// Rows of places.
pub const PLACE_ROWS: u32 = 8;

/// Whether `code` is a key of the toy board's set.
const fn is_key(code: u32) -> bool {
    code == key::POWER || (code >= key::DIGIT_0 && code <= key::DIGIT_9)
}

/// A key's colour on the display (RGB565), never the background's.
#[must_use]
pub const fn key_colour(code: u32) -> u16 {
    ((code as u16).wrapping_mul(0x2F1B)) & 0xF7DE
}

/// Where place `n` is: its top-left cell `(column, row)`.
#[must_use]
pub const fn place(n: u32) -> (u8, u8) {
    let n = n % (PLACES_PER_ROW * PLACE_ROWS);
    (
        ((n % PLACES_PER_ROW) * PLACE_W as u32) as u8,
        ((n / PLACES_PER_ROW) * PLACE_H as u32) as u8,
    )
}

// --- the devices ----------------------------------------------------------------------------------------------------

/// The keypad: a FIFO of key events, its net raised when one is queued.
#[derive(ngfxe_emu_state::Visit, Default)]
struct Keypad {
    #[state]
    fifo: [u16; 8],
    #[state]
    head: u8,
    #[state]
    n: u8,
    #[state]
    n_events: u32,
    #[state]
    n_lost: u32,
}

/// The display interface: the toy SoC's own port to the display controller — a command byte or a parameter byte, the
/// D/C bit chosen by the register written. The controller is the part model, the board's choice of panel.
// The cover's display is the second (`surface.rs`); each is a frame source the node owns.
struct LcdIf {
    lcd: Lcd,
}

/// The interrupt controller: pending latches set by the nets, cleared by acknowledgement.
#[derive(ngfxe_emu_state::Visit, Default)]
struct Intc {
    #[state]
    pending: u32,
    #[state]
    n_raise: u32,
}

/// The power supervisor's modes.
const MODE_ON: u8 = 0;
const MODE_OFF: u8 = 1;
const MODE_UP: u8 = 2;

/// The power supervisor: on, off, or in the power-up sequence; its register switches the phone off at the next device
/// phase, and a power-key press while off starts the sequence.
#[derive(ngfxe_emu_state::Visit)]
struct Power {
    /// The processors have power.
    #[state]
    on: bool,
    #[state]
    mode: u8,
    /// The step the power-up sequence ends at.
    #[state]
    until: u64,
    /// The program asked to switch off: retired at the next device phase.
    #[state]
    off_pending: bool,
    #[state]
    n_off: u32,
    #[state]
    n_on: u32,
}

/// The periodic timer: raises [`NET_TIMER`] every [`TIMER_STEPS`] while the phone is on.
#[derive(ngfxe_emu_state::Visit)]
struct Timer {
    /// The step of its next tick; `u64::MAX` when stopped.
    #[state]
    next: u64,
    #[state]
    fired: u32,
}

/// The node's devices, dispatched by id; its interrupt fabric is the controller.
struct Devs {
    keypad: Keypad,
    lcdif: LcdIf,
    intc: Intc,
    power: Power,
    timer: Timer,
}

// --- the agent ------------------------------------------------------------------------------------------------------

/// What the program is doing.
const TASK_IDLE: u8 = 0;
const TASK_BOOT: u8 = 1;
const TASK_PAINT: u8 = 2;
const TASK_OFF: u8 = 3;
const TASK_ACK_KEY: u8 = 4;
const TASK_LOG: u8 = 5;

/// The boot's display words before the paint: SLPOUT, COLMOD 16 bpp, DISPON — `(parameter, byte)`.
const BOOT_WORDS: [(bool, u8); 4] = [(false, 0x11), (false, 0x3A), (true, 0x05), (false, 0x29)];

/// The toy processor: the step agent, a bus access at most an instruction, one instruction a step. Its program is fixed
///; its registers are a task, a word index and a paint's block.
#[derive(ngfxe_emu_state::Visit)]
pub struct Cpu {
    /// Why it is stopped: its clock (the wait for an interrupt).
    #[state]
    gate: u16,
    /// The step its next instruction starts at: the step's own, set at each (the step agent runs at the step).
    #[skip(derived)]
    next: u64,
    /// What it is doing: booting, painting, logging a key, acknowledging the keypad, switching off, or idle.
    #[state]
    task: u8,
    /// The word of the task's stream.
    #[state]
    i: u32,
    /// The block being painted: x, y, w, h, colour.
    #[state]
    block: [u16; 5],
    /// The key being logged.
    #[state]
    code: u32,
    /// The places painted since power-on: where the next key and the cursor go.
    #[state]
    pub places: u32,
    /// Whether the cursor shows.
    #[state]
    cursor: bool,
    /// Key presses handled.
    #[state]
    pub n_keys: u32,
    /// Timer ticks handled.
    #[state]
    pub n_ticks: u32,
    /// Instructions retired.
    #[state]
    pub retired: u64,
    /// Its interrupt inputs: the controller's pending nets (re-derived by the node).
    #[skip(derived)]
    irq: u64,
    /// The debug port's view of the registers (refreshed when asked for).
    #[skip(derived)]
    dbg: Regs,
}

/// The processor's debug surface: two named registers, read-only (its register set an inspector too: the node's
/// [`Inspect`]).
#[derive(Default)]
struct Regs {
    task: u64,
    i: u64,
}

// --- the node -------------------------------------------------------------------------------------------------------

/// The toy phone node: one step agent over one view, a keypad, a display behind its interface, an
/// interrupt controller, a power supervisor, a timer and 4 KiB of RAM.
pub struct ToyPhone {
    /// Its context: the step count and its time in steps (`now`), its scheduler, its effects.
    pub ctx: Ctx,
    views: [View; 1],
    stores: Stores,
    ram: StoreId,
    devs: Devs,
    /// Its agent.
    pub cpu: Cpu,
    obs: NoObserver,
    infos: [AgentInfo; 1],
    /// The kind it answers ([`SOC`] unless changed by [`ToyPhone::with_soc`]).
    soc: &'static str,
    /// The parts of the user's surface it has ([`ToyPhone::with_surfaces`]).
    surfaces: Surfaces,
    /// Its controls beyond the keypad, as its inputs left them (not state: [`Controls`]).
    controls: Controls,
    /// Its lights' changes since the last drain, oldest first (not state: [`PhoneIo::light_edges`]).
    light_edges: Vec<LightEdge>,
    /// Its sections, as it composed them ([`sections`]).
    sections: Vec<SectionDecl>,
    /// The quiet window: the device phase changes nothing before this step unless something touched the node (a cache,
    /// not state; zero after a load or the runner's end of the window).
    quiet_until: u64,
    /// Something touched the node since its device phase (not state).
    touched: bool,
}

/// The toy's one agent, as its core's sections name it.
pub const AGENT: &str = "mcu";

/// The toy's own models' sections: their leaves — what each is, never where it sits. The processor's is its instruction
/// set: the toy's own, as its SoC is.
const KEYPAD_SECTION: Leaf = leaf!("keypad", 1);
const INTC_SECTION: Leaf = leaf!("intc", 1);
const POWER_SECTION: Leaf = leaf!("power", 1);
const TIMER_SECTION: Leaf = leaf!("timer", 1);
/// The toy's core's section: named for its instruction set.
pub const CORE_SECTION: Leaf = leaf!("toy-isa", 1);

/// The toy's sections, in registration order: **local names**, composed from its models' leaves — the context's and
/// the memory's (the framework's), the display's (the part's), its own devices', and its core's under its agent
/// (`mcu.toy-isa`). No id of its own: a machine's layout puts them under the id the toy has on its board
/// (`cmt.mcu.toy-isa`, `ape.lcd`), and a toy alone in the one-node layout keeps them as they are.
fn sections() -> Vec<SectionDecl> {
    let mut s = Sections::new();
    for (at, leaf) in [
        (Place::ONLY, ngfxe_emu_core::ctx::SECTION),
        (Place::ONLY, ngfxe_emu_bus::SPACE_SECTION),
        (Place::ONLY, KEYPAD_SECTION),
        (Place::ONLY, ngfxe_part_display::state::SECTION),
        (Place::ONLY, INTC_SECTION),
        (Place::ONLY, POWER_SECTION),
        (Place::ONLY, TIMER_SECTION),
        (Place::core(AGENT), CORE_SECTION),
    ] {
        s.add_at(at, &leaf).expect("the toy's leaves are its own, each once");
    }
    s.into_decls()
}

/// **The toy's builder**: the builder shape every node crate's has ([`ngfxe_emu_core::build`]), over the toy's own
/// knobs ([`Surfaces`]: the parts of the user's surface it has). No `SocKind` names the toy, so the assembly's
/// dispatch never reaches it: its tests call it. It has no media, runs on its own time base and starts no thread.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ToyBuilder;

impl ToyBuilder {
    /// The toy of `node` (the type's docs), switched on at step 0.
    ///
    /// # Errors
    ///
    /// A medium laid for it (it has none).
    pub fn build(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &Surfaces,
        media: LaidMedia,
        accel: &Accel,
    ) -> Result<ToyPhone, NodeRefusal> {
        let _ = (machine, accel);
        if let Some(m) = media.media.first() {
            return Err(NodeRefusal(format!(
                "node {}: the toy has no medium for `{}`",
                node.node.id, m.slot
            )));
        }
        Ok(toy_phone().with_surfaces(*knobs))
    }
}

/// The toy phone, switched on at step 0 — what [`ToyBuilder`] makes.
///
/// # Panics
///
/// Never: the panel is catalogued and the view fits its controller.
#[must_use]
pub fn toy_phone() -> ToyPhone {
    let panel: &'static PanelDesc = panel_by_name(PANEL).expect("a catalogued panel");
    let lcd = Lcd::new(panel, &VIEW).expect("the view fits the controller");
    let mut stores = Stores::new();
    let ram = stores.add_zeroed("ram", RAM_BYTES);
    let mut view = View::new(ViewId(0));
    view.add(
        Region {
            backing: Some(ngfxe_emu_bus::Backing { store: ram, offset: 0 }),
            ..Region::new("ram", RAM, RAM_BYTES as u32, kind::RAM)
        },
        &stores,
    )
    .expect("the RAM region");
    for (i, (name, base)) in [("keypad", KEYPAD), ("lcdif", LCDIF), ("intc", INTC), ("power", POWER)]
        .into_iter()
        .enumerate()
    {
        view.add(
            Region {
                widths: widths::W16,
                dev: Some(DevId(i as u16)),
                ..Region::new(name, base, 0x10, kind::MMIO)
            },
            &stores,
        )
        .expect("an MMIO region");
    }
    let domain = TIME_BASE.step_domain();
    let mut n = ToyPhone {
        ctx: Ctx::new("toy"),
        views: [view],
        stores,
        ram,
        devs: Devs {
            keypad: Keypad::default(),
            lcdif: LcdIf { lcd },
            intc: Intc::default(),
            power: Power {
                on: true,
                mode: MODE_ON,
                until: 0,
                off_pending: false,
                n_off: 0,
                n_on: 1,
            },
            timer: Timer {
                next: TIMER_STEPS,
                fired: 0,
            },
        },
        cpu: Cpu::power_on(),
        obs: NoObserver,
        infos: [AgentInfo {
            id: AgentId(0),
            master: MasterId::MCU,
            domain,
            local: Time::ZERO,
        }],
        soc: SOC,
        surfaces: Surfaces::ALL,
        controls: Controls::default(),
        light_edges: Vec::new(),
        sections: sections(),
        quiet_until: 0,
        touched: false,
    };
    n.sync();
    n
}

// --- the user's surface and the inspectors ------------------------------------------------------

/// The parts of the user's surface a toy has (`ngfxe_emu_core::surface`: a node answers the parts it models) — what
/// it shows, and the inputs it takes ([`PhoneIo::input`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Surfaces {
    /// Its display (a frame source); the keypad's digits, the lid, the wheel, the glass as a touch surface and the
    /// card slot.
    pub face: bool,
    /// Its outputs, what a power chip drives: whether they have power, the display's light, the vibra.
    pub outputs: bool,
    /// Its supply: its rails and its cell, and the charge light; the power key and the charger.
    pub supply: bool,
}

impl Surfaces {
    /// Everything: a one-node phone.
    pub const ALL: Surfaces = Surfaces {
        face: true,
        outputs: true,
        supply: true,
    };
    /// A headless modem's with the board's power chip: the supply and the outputs, no face — the modem node of the
    /// catalog's two-node phones, whose lights and vibra hang on its power chip.
    pub const MODEM: Surfaces = Surfaces {
        face: false,
        outputs: true,
        supply: true,
    };
    /// An application engine's: the face — the display, the keys, the glass — and neither supply nor outputs of its
    /// own.
    pub const APPLICATION: Surfaces = Surfaces {
        face: true,
        outputs: false,
        supply: false,
    };
}

/// The toy's cell, as it measures it: a constant 3,800 mV (a toy has no charger and no ADC).
pub const CELL_MV: u32 = 3_800;

/// The toy's display's light: its name on the toy board (`Light::id`). Full while the toy is on.
pub const DISPLAY_LIGHT: &str = "display";

/// The toy's charge light, a light that signals: lit while the charger is in.
pub const CHARGE_LIGHT: &str = "charge";

/// The charge light's colour: red.
pub const CHARGE_RGB: [u8; 3] = [0xFF, 0x20, 0x10];

/// The vibra's level while the toy buzzes — while it powers up.
pub const BUZZ_LEVEL: u8 = 15;

/// How many changes of its lights the toy keeps between two drains ([`PhoneIo::light_edges`]): the newest.
pub const LIGHT_EDGES: usize = 16;

/// The toy's inspectors: its RAM, its processor's registers, its counters.
pub const INSPECTORS: [InspectorInfo; 3] = [
    InspectorInfo {
        at: "ram",
        name: "memory",
        kind: InspectorKind::Memory,
        about: "the toy's 4 KiB of RAM: the key log",
    },
    InspectorInfo {
        at: "cpu",
        name: "registers",
        kind: InspectorKind::Registers,
        about: "the toy processor's task, word and places",
    },
    InspectorInfo {
        at: "toy",
        name: "counters",
        kind: InspectorKind::Counters,
        about: "key events queued and lost, switch-offs and power-ups, timer ticks, instructions retired",
    },
];

/// The cover's display (the toy's second display), its size: a strip of 16 × 8 cells.
pub const COVER: (u16, u16) = (16, 8);

#[cfg(test)]
mod builder_tests {
    use super::*;

    /// The toy's builder over a toy's resolved node — a registered board's descriptor with its one node named `toy` —
    /// makes the toy with the knobs it is given; a medium laid for it is refused with a message.
    #[test]
    fn the_toy_is_built_by_a_builder_of_the_one_shape() {
        use ngfxe_desc::{Board, Node};
        let b = ngfxe_catalogue::CATALOGUE.boards().next().expect("a registered board");
        let toy: &'static Node = Box::leak(Box::new(Node {
            id: "toy",
            ..*b.step_node
        }));
        let board: &'static Board = Box::leak(Box::new(Board {
            nodes: Box::leak(Box::new([toy])),
            step_node: toy,
            ui_node: toy,
            ..*b
        }));
        let r = ResolvedNode::of(board, "toy").expect("the toy node");
        let build = |media: LaidMedia| {
            ToyBuilder::build(
                &r,
                &NodeBuildOptions::default(),
                &Surfaces::MODEM,
                media,
                &Accel::default(),
            )
        };
        let n = build(LaidMedia::default()).expect("the toy builds");
        assert_eq!(
            (n.kind(), n.displays(), n.answers().has(SurfaceParts::SUPPLY)),
            (SOC, 0, true)
        );
        let nor = LaidMedia::one("nor", vec![0xFF; 4].into_boxed_slice());
        assert!(build(nor).is_err_and(|e| e.0.contains("no medium for `nor`")));
    }
}
