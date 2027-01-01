// SPDX-License-Identifier: MPL-2.0

//! Replay format 10 and its options' format 6: a replay log's header and options without
//! [`BoardOptions::fitted`](crate::options::BoardOptions::fitted). They are read into [`ReplayHeader`] and
//! [`SessionOptions`], and written for a session that format 10 holds ([`crate::encode_replay_header`]). Every field
//! but the board's group and the network's has the current type, in the current order; the network's group is format
//! 7's (`wire7`).

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use super::wire7::{NetV7, NetV7Ref};
use crate::api::{BlobKind, ReplayHeader};
use crate::common::{MediaSlot, RtcState};
use crate::options::{
    BatteryOptions, BoardOptions, CameraOptions, InstrumentOptions, JedecId, LinkOptions, MachineOptions, MediaOptions,
    MicOptions, OutputOptions, PhoneFolderRef, RtcOptions, RunOptions, ScriptOptions, SessionOptions, SimOptions,
    SnapshotOptions,
};

/// The board's group in format 6 (no accessory fitted), read.
#[derive(Deserialize)]
pub(crate) struct BoardV6 {
    id: Option<String>,
    flash_id: Option<JedecId>,
    lcd: Option<String>,
}

/// The board's group, written in format 6.
#[derive(Serialize)]
struct BoardV6Ref<'a> {
    id: &'a Option<String>,
    flash_id: &'a Option<JedecId>,
    lcd: &'a Option<String>,
}

/// The options in format 6, read.
#[derive(Deserialize)]
struct OptionsV6 {
    media: MediaOptions,
    board: BoardV6,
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

/// [`SessionOptions`] with nothing fitted, written in format 6.
#[derive(Serialize)]
struct OptionsV6Ref<'a> {
    media: &'a MediaOptions,
    board: BoardV6Ref<'a>,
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

impl<'a> OptionsV6Ref<'a> {
    /// `o` as format 6 writes it; `None` when an accessory is fitted, which format 6 cannot hold.
    fn of(o: &'a SessionOptions) -> Option<OptionsV6Ref<'a>> {
        o.board.fitted.is_empty().then_some(OptionsV6Ref {
            media: &o.media,
            board: BoardV6Ref {
                id: &o.board.id,
                flash_id: &o.board.flash_id,
                lcd: &o.board.lcd,
            },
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
        })
    }
}

impl From<OptionsV6> for SessionOptions {
    fn from(v: OptionsV6) -> SessionOptions {
        SessionOptions {
            media: v.media,
            board: BoardOptions {
                id: v.board.id,
                flash_id: v.board.flash_id,
                lcd: v.board.lcd,
                fitted: Vec::new(),
                usb_cable: false,
                stereo_headset: false,
            },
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

/// A replay log's header in format 10, read.
#[derive(Deserialize)]
pub(crate) struct HeaderV10 {
    options: OptionsV6,
    start_media: Vec<(MediaSlot, [u8; 32])>,
    rtc: Option<RtcState>,
    blobs: Vec<(BlobKind, [u8; 32])>,
    machine_behaviour: Option<u32>,
}

/// A [`ReplayHeader`] with nothing fitted, written in format 10.
#[derive(Serialize)]
pub(crate) struct HeaderV10Ref<'a> {
    options: OptionsV6Ref<'a>,
    start_media: &'a Vec<(MediaSlot, [u8; 32])>,
    rtc: &'a Option<RtcState>,
    blobs: &'a Vec<(BlobKind, [u8; 32])>,
    machine_behaviour: &'a Option<u32>,
}

impl<'a> HeaderV10Ref<'a> {
    /// `h` as format 10 writes it; `None` when its options fit an accessory.
    pub(crate) fn of(h: &'a ReplayHeader) -> Option<HeaderV10Ref<'a>> {
        Some(HeaderV10Ref {
            options: OptionsV6Ref::of(&h.options)?,
            start_media: &h.start_media,
            rtc: &h.rtc,
            blobs: &h.blobs,
            machine_behaviour: &h.machine_behaviour,
        })
    }
}

impl From<HeaderV10> for ReplayHeader {
    fn from(v: HeaderV10) -> ReplayHeader {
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
