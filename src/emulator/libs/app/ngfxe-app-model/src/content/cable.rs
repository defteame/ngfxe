// SPDX-License-Identifier: MPL-2.0

//! What the running phone's cables and the PC's module exchange once a slice, as plain data on every build: the phone
//! as the module needs it ([`PcIdent`]), what each link's far end saw ([`Seen`]) and what an exchange gives back
//! ([`Exchanged`]). The PC module (`super::module::PcModule`, feature `content`) takes and answers these; the session
//! driver (`ngfxe-app-driver`, whose web build leaves `content` off) hands them over, natively to the module itself, in
//! the browser to the PC's wasm module through its hook.

/// What the operator's picture server tells of the pictures the phone uploads (`super::module::PcModule::uploaded`).
pub use ngfxe_emu_proto::payload::Upload;

/// How many links there are between a phone and the PC, and every exchange has them in one order: FBUS, IrDA, Bluetooth,
/// USB.
pub const LINKS: usize = 4;

/// The running phone as the PC module needs it (the driver's `pc_ident`): the image's identity and its board's links.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PcIdent {
    /// The image's type designator, as the identity spells it (empty: not identified).
    pub product: String,
    /// Its firmware version, as the identity spells it.
    pub version: String,
    /// The board has each link.
    pub links: [bool; LINKS],
    /// Its contacts are read from its memory ([`Exchanged::memory`]), and never asked for over its cable.
    pub memory: bool,
}

/// What the machine's far end of one link saw since the last exchange.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// The phone can be met on it: a cable always, but for the FBUS cable of a phone whose USB cable is in the connector
    /// they share; infrared or Bluetooth while the phone has it on.
    pub live: bool,
    /// The PC holds the cable: its engine runs, and the phone's bytes are its input.
    pub held: bool,
    /// The phone's bytes.
    pub bytes: Vec<u8>,
    /// Notes on the PC's work that waits for the cable (a PC tool has it).
    pub notes: Vec<String>,
    /// The phone went back to a snapshot: what the PC was doing with it as it was is over.
    pub replugged: bool,
}

/// What the running phone has to do with its network's Sync service for a synchronisation with the PC, after an exchange
/// (`super::syncs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncTurn {
    /// The next exchange is to bring a copy of the service (`PcModule::lent`).
    pub asks: bool,
    /// The PC has the copy: until it is back, what a person adds to the service would be lost.
    pub out: bool,
    /// What became of the copy, in its octets (`Command::SyncBack`).
    pub back: Option<Vec<u8>>,
}

/// What one exchange gives back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exchanged {
    /// The bytes for the phone on each link (only on one whose cable the PC holds): the far end's client's bytes at the
    /// next pump.
    pub out: [Vec<u8>; LINKS],
    /// Whether the PC wants each link's cable: a job running or queued there, the phone's own business with the PC under
    /// way, or bytes still to go.
    pub want: [bool; LINKS],
    /// Whether the PC is there for the phone on each link though it has nothing to do there: it takes a cable no tool
    /// may use, and is asked again once the phone sends something.
    pub there: [bool; LINKS],
    /// Work over the USB cable begins: the cable goes into the phone where it is not in. It stays in afterwards, and one a
    /// person pulls out meanwhile stays out until the next work.
    pub cable_in: bool,
    /// The USB cable is to go out and in again where it is in: work waits, and the phone has not noticed it. A phone
    /// notices a cable that goes in, not one that was in while it started.
    pub cable_again: bool,
    /// Nothing needs the USB cable any more: what came out of the connector for it may go back.
    pub cable_free: bool,
    /// What the phone's Sync service has to do with the PC.
    pub sync: SyncTurn,
    /// Whether the PC wants the part of the phone's flash that has its contacts, as it is at the next exchange. The
    /// driver knows where that is, and hands over nothing else.
    pub memory: bool,
    /// The steps, for the phone's log.
    pub lines: Vec<String>,
}
