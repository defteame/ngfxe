// SPDX-License-Identifier: MPL-2.0

//! Replay formats 11 to 19 and their options' format 7: a replay log's header and options without the streaming
//! server's switch ([`CellOptions::stream`](crate::options::CellOptions::stream)). They are read into [`ReplayHeader`]
//! and [`SessionOptions`], and written for a session without the server ([`crate::encode_replay_header`]), so its log
//! keeps the bytes it had before format 8. Every field but the network's group has the current type, in the current
//! order; the network's group ([`NetV7`]) is format 6's too (`wire6`).

use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use super::cell::{CellWire, InternetWire};
use crate::api::{BlobKind, ReplayHeader};
use crate::common::{MediaSlot, RtcState};
use crate::options::{
    BatteryOptions, BoardOptions, CameraOptions, InstrumentOptions, LinkOptions, MachineOptions, MediaOptions,
    MicOptions, NetHostEvent, NetOptions, OutputOptions, PhoneFolderRef, RtcOptions, RunOptions, ScriptOptions,
    SessionOptions, SimOptions, SnapshotOptions,
};

/// The network's group in options formats 6 and 7: the cell without the streaming server's switch, then the host
/// script; read.
#[derive(Deserialize)]
pub(crate) struct NetV7 {
    cell: CellWire<InternetWire>,
    host: Vec<NetHostEvent>,
}

impl From<NetV7> for NetOptions {
    fn from(v: NetV7) -> NetOptions {
        NetOptions {
            cell: v.cell.into(),
            host: v.host,
        }
    }
}

/// The network's group, written in options format 6 or 7 (the streaming server's switch left out).
#[derive(Serialize)]
pub(crate) struct NetV7Ref<'a> {
    cell: CellWire<InternetWire>,
    host: &'a Vec<NetHostEvent>,
}

impl<'a> NetV7Ref<'a> {
    /// `n` as formats 6 and 7 write it.
    pub(crate) fn of(n: &'a NetOptions) -> NetV7Ref<'a> {
        NetV7Ref {
            cell: n.cell.clone().into(),
            host: &n.host,
        }
    }
}

/// The options in format 7, read.
#[derive(Deserialize)]
struct OptionsV7 {
    media: MediaOptions,
    board: BoardOptions,
    net: NetV7,
    sim: SimOptions,
    battery: BatteryOptions,
    camera: CameraOptions,
    mic: Option<MicOptions>,
    links: LinkOptions,
    rtc: RtcOptions,
    keep: Option<PhoneFolderRef>,
    instruments: InstrumentOptions,
    scripts: ScriptOptions,
    snapshots: SnapshotOptions,
    machine: MachineOptions,
    outputs: OutputOptions,
    run: RunOptions,
}

/// [`SessionOptions`] written in format 7.
#[derive(Serialize)]
struct OptionsV7Ref<'a> {
    media: &'a MediaOptions,
    board: &'a BoardOptions,
    net: NetV7Ref<'a>,
    sim: &'a SimOptions,
    battery: &'a BatteryOptions,
    camera: &'a CameraOptions,
    mic: &'a Option<MicOptions>,
    links: &'a LinkOptions,
    rtc: &'a RtcOptions,
    keep: &'a Option<PhoneFolderRef>,
    instruments: &'a InstrumentOptions,
    scripts: &'a ScriptOptions,
    snapshots: &'a SnapshotOptions,
    machine: &'a MachineOptions,
    outputs: &'a OutputOptions,
    run: &'a RunOptions,
}

impl<'a> OptionsV7Ref<'a> {
    /// `o` as format 7 writes it.
    fn of(o: &'a SessionOptions) -> OptionsV7Ref<'a> {
        OptionsV7Ref {
            media: &o.media,
            board: &o.board,
            net: NetV7Ref::of(&o.net),
            sim: &o.sim,
            battery: &o.battery,
            camera: &o.camera,
            mic: &o.mic,
            links: &o.links,
            rtc: &o.rtc,
            keep: &o.keep,
            instruments: &o.instruments,
            scripts: &o.scripts,
            snapshots: &o.snapshots,
            machine: &o.machine,
            outputs: &o.outputs,
            run: &o.run,
        }
    }
}

impl From<OptionsV7> for SessionOptions {
    fn from(v: OptionsV7) -> SessionOptions {
        SessionOptions {
            media: v.media,
            board: v.board,
            net: v.net.into(),
            sim: v.sim,
            battery: v.battery,
            camera: v.camera,
            mic: v.mic,
            links: v.links,
            rtc: v.rtc,
            keep: v.keep,
            instruments: v.instruments,
            scripts: v.scripts,
            snapshots: v.snapshots,
            machine: v.machine,
            outputs: v.outputs,
            run: v.run,
        }
    }
}

/// A replay log's header in formats 11 to 19, read.
#[derive(Deserialize)]
pub(crate) struct HeaderV19 {
    options: OptionsV7,
    start_media: Vec<(MediaSlot, [u8; 32])>,
    rtc: Option<RtcState>,
    blobs: Vec<(BlobKind, [u8; 32])>,
    machine_behaviour: Option<u32>,
}

/// A [`ReplayHeader`] written in formats 11 to 19 (options format 7).
#[derive(Serialize)]
pub(crate) struct HeaderV19Ref<'a> {
    options: OptionsV7Ref<'a>,
    start_media: &'a Vec<(MediaSlot, [u8; 32])>,
    rtc: &'a Option<RtcState>,
    blobs: &'a Vec<(BlobKind, [u8; 32])>,
    machine_behaviour: &'a Option<u32>,
}

impl<'a> HeaderV19Ref<'a> {
    /// `h` as formats 11 to 19 write it.
    pub(crate) fn of(h: &'a ReplayHeader) -> HeaderV19Ref<'a> {
        HeaderV19Ref {
            options: OptionsV7Ref::of(&h.options),
            start_media: &h.start_media,
            rtc: &h.rtc,
            blobs: &h.blobs,
            machine_behaviour: &h.machine_behaviour,
        }
    }
}

impl From<HeaderV19> for ReplayHeader {
    fn from(v: HeaderV19) -> ReplayHeader {
        ReplayHeader {
            headset_jack: false,
            options: v.options.into(),
            start_media: v.start_media,
            rtc: v.rtc,
            blobs: v.blobs,
            machine_behaviour: v.machine_behaviour,
        }
    }
}
