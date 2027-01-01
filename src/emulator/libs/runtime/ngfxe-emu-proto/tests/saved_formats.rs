// SPDX-License-Identifier: MPL-2.0

//! The saved formats, byte for byte. The `LOG_*` fixtures are whole replay logs of formats 10, 11, 12, 14 to 17 and 20
//! (options formats 6, 7 and 8), as `encode_replay_header` and `encode_replay_record` first wrote them over
//! [`kept_options`], [`kept_log`] and the logs built on them. Each reads back to the value it was written from, and
//! the encoders write that value again to the same bytes, or one octet apart where the format number or the cell's
//! GPRS differs. A change to a type the formats carry, its order or its encoding fails here before it reaches a file.
//! Every other format is refused by its number. The fixtures ran before the network's time (format 21): their options
//! have it off ([`NetTime::BEFORE`]). What each format adds is documented on the `REPLAY_*` constants
//! (`src/saved.rs`).

use ngfxe_emu_proto::options::{
    CellOptions, Content, DspChoice, FarSpeech, FbusScript, FbusSend, Fitted, ImageSource, Internet, NetHost,
    NetHostEvent, NetTime, PdchCoding, PhoneFolderRef, SettingsFormat, SnapEvent, SnapshotPoint, SpeechCodec,
};
use ngfxe_emu_proto::payload::{
    InputKind, KeptMail, Mailbox, MmsPart, NetAnswer, NetFailure, NetMethod, NetOutcome, RelayAnswer, RelayFailure,
    SyncEntry,
};
use ngfxe_emu_proto::{
    BlobKind, Command, HostPath, KeyId, MediaSlot, OPTIONS_FORMAT, PoseId, ProtoError, REPLAY_FORMAT, ReplayEntry,
    ReplayHeader, ReplayRecord, RtcState, Saved, SessionOptions, decode_replay, encode_replay_header,
    encode_replay_record,
};

/// A kept phone's options: an LLE session on a GPRS cell with the host's internet, an AMR codec on CS-3, a noisy
/// channel with the far end echoing, a settings message and a message due, two snapshot points and an FBUS script.
/// Every group around the air holds something, so a field read out of place shows. The cell's names are set, so a new
/// default cell name does not move the fixtures. The network's time is off, as before format 21.
fn kept_options() -> SessionOptions {
    let mut o = untimed(SessionOptions::default());
    o.net.cell.name = String::from("Kept Net");
    o.net.cell.short_name = String::from("KEPT");
    o.media.image = Some(ImageSource::Flash(HostPath(String::from(
        "phones/kept-6/media/flash.bin",
    ))));
    o.board.lcd = Some(String::from("lcd-b"));
    o.keep = Some(PhoneFolderRef {
        folder: String::from("phones/kept-6"),
    });
    o.instruments.poll_k = 3;
    o.outputs.quiet = true;
    o.run.steps = 424_242;
    o.machine.dsp = DspChoice::Lle;
    o.net.cell.rxlev_dbm = -70;
    o.net.cell.gprs = true;
    o.net.cell.rac = 9;
    o.net.cell.air.ber_ppm = 3_000;
    o.net.cell.air.seed = 0x7FFF_FFFF;
    o.net.cell.air.speech = FarSpeech::Echo;
    o.net.cell.air.codec = SpeechCodec::Amr7_4;
    o.net.cell.air.cs = PdchCoding::Cs3;
    o.net.cell.internet = Internet::Host;
    o.net.host = vec![
        NetHostEvent {
            at: 700_000_000,
            what: NetHost::Settings {
                format: SettingsFormat::Oma,
            },
        },
        NetHostEvent {
            at: 900_000_000,
            what: NetHost::Sms {
                from: String::from("+15551234"),
                text: String::from("kept"),
            },
        },
    ];
    o.snapshots.at = vec![
        SnapshotPoint {
            event: None,
            at: 100_000_000,
        },
        SnapshotPoint {
            event: Some(SnapEvent::ALL[1]),
            at: 0,
        },
    ];
    o.links.fbus_script = Some(FbusScript {
        sends: vec![FbusSend {
            at: 52_000_000,
            msg_type: 0xD1,
            payload: vec![0x00, 0x03, 0x01],
        }],
        until: None,
        walk: None,
    });
    o
}

/// Its replay log: a header with machine behaviour 9, the start medium's and two blobs' hashes, and five records (a
/// key, a settings message, the host's answer to the internet port, a snapshot load and a supplied input).
fn kept_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let header = ReplayHeader {
        headset_jack: false,
        options: kept_options(),
        start_media: vec![(MediaSlot(String::from("nor")), [0x44; 32])],
        rtc: Some(RtcState {
            seconds: 2_000_000,
            mar: 4,
            har: 5,
            cal: 6,
        }),
        blobs: vec![(BlobKind::Image, [0x55; 32]), (BlobKind::DspScript, [0x66; 32])],
        machine_behaviour: Some(9),
    };
    let records = vec![
        ReplayRecord {
            epoch: 0,
            step: 4_096,
            entry: ReplayEntry::Command(Command::Key {
                key: KeyId(3),
                down: true,
            }),
        },
        ReplayRecord {
            epoch: 0,
            step: 8_192,
            entry: ReplayEntry::Command(Command::SettingsIn {
                format: SettingsFormat::Ota,
            }),
        },
        ReplayRecord {
            epoch: 0,
            step: 16_384,
            entry: ReplayEntry::Command(Command::InternetAnswer(Box::new(NetAnswer {
                id: 1,
                outcome: NetOutcome::Page {
                    status: 200,
                    url: String::from("http://example.test/"),
                    content_type: String::from("text/vnd.wap.wml"),
                    body: b"<wml/>".to_vec(),
                    set_cookies: vec![String::from("sid=1; Path=/")],
                },
            }))),
        },
        ReplayRecord {
            epoch: 1,
            step: 32_768,
            entry: ReplayEntry::Load { sha256: [0x77; 32] },
        },
        ReplayRecord {
            epoch: 1,
            step: 65_536,
            entry: ReplayEntry::Supply {
                kind: InputKind::Mic,
                sha256: [0x88; 32],
            },
        },
    ];
    (header, records)
}

/// The whole replay log of [`kept_log`]: `NGRL`, format 10, the header (options format 6), the records.
const LOG_10: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x0A, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x01, 0x3E,
    0x0D, 0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04, 0x4B,
    0x45, 0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x02, 0x02,
    0x80, 0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35, 0x35,
    0x31, 0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x01, 0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D, 0x70,
    0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xA0, 0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x80,
    0xC2, 0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73, 0x6E,
    0x61, 0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01, 0xB2,
    0xF2, 0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x01, 0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80, 0x80,
    0x01, 0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61, 0x6D,
    0x70, 0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64, 0x2E,
    0x77, 0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69, 0x64,
    0x3D, 0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
];

/// The whole replay log of [`kept_log`] with the Fun Shell fitted: `NGRL`, format 11, the header (options format 7:
/// format 6's bytes with the fitted list after the board's panel), the records.
const LOG_11: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x0B, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x01, 0x05,
    0x63, 0x6F, 0x76, 0x65, 0x72, 0x09, 0x66, 0x75, 0x6E, 0x2D, 0x73, 0x68, 0x65, 0x6C, 0x6C, 0x01, 0x3E, 0x0D, 0x01,
    0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04, 0x4B, 0x45, 0x50,
    0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x02, 0x02, 0x80, 0xCE,
    0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35, 0x35, 0x31, 0x32,
    0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x80,
    0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D, 0x70, 0x68, 0x6F,
    0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA0, 0x1F,
    0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x80, 0xC2, 0xD7,
    0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73, 0x6E, 0x61, 0x70,
    0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01, 0xB2, 0xF2, 0x19,
    0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x01,
    0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80, 0x80, 0x01, 0x00,
    0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61, 0x6D, 0x70, 0x6C,
    0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64, 0x2E, 0x77, 0x61,
    0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69, 0x64, 0x3D, 0x31,
    0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
];

/// The whole replay log of [`poc_log`]: `NGRL`, format 12, the header (as format 11's, options format 7), the records.
const LOG_12: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x0C, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x00, 0x01,
    0x3E, 0x0D, 0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04,
    0x4B, 0x45, 0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x07,
    0x02, 0x80, 0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35,
    0x35, 0x31, 0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x01, 0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D,
    0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xA0, 0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
    0x80, 0xC2, 0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73,
    0x6E, 0x61, 0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01,
    0xB2, 0xF2, 0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x01, 0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80,
    0x80, 0x01, 0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61,
    0x6D, 0x70, 0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64,
    0x2E, 0x77, 0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69,
    0x64, 0x3D, 0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x01, 0x80, 0x80, 0x08, 0x00, 0x15, 0x06, 0x48, 0x01,
    0x03, 0x62, 0x6F, 0x62,
];

/// The whole replay log of [`mms_log`]: `NGRL`, format 14, the header (as format 11's, options format 7), the records.
const LOG_14: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x0E, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x00, 0x01,
    0x3E, 0x0D, 0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04,
    0x4B, 0x45, 0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x02,
    0x02, 0x80, 0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35,
    0x35, 0x31, 0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x01, 0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D,
    0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xA0, 0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
    0x80, 0xC2, 0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73,
    0x6E, 0x61, 0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01,
    0xB2, 0xF2, 0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x01, 0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80,
    0x80, 0x01, 0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61,
    0x6D, 0x70, 0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64,
    0x2E, 0x77, 0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69,
    0x64, 0x3D, 0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x01, 0x80, 0x80, 0x0C, 0x00, 0x16, 0x09, 0x2B, 0x31,
    0x35, 0x35, 0x35, 0x31, 0x32, 0x33, 0x34, 0x02, 0x48, 0x69, 0x02, 0x09, 0x69, 0x6D, 0x61, 0x67, 0x65, 0x2F, 0x67,
    0x69, 0x66, 0x05, 0x61, 0x2E, 0x67, 0x69, 0x66, 0x06, 0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x19, 0x74, 0x65, 0x78,
    0x74, 0x2F, 0x70, 0x6C, 0x61, 0x69, 0x6E, 0x3B, 0x20, 0x63, 0x68, 0x61, 0x72, 0x73, 0x65, 0x74, 0x3D, 0x75, 0x74,
    0x66, 0x2D, 0x38, 0x00, 0x05, 0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x01, 0x80, 0x80, 0x10, 0x00, 0x17, 0x01,
];

/// The whole replay log of [`ota_log`]: `NGRL`, format 15, the header (as format 11's, options format 7), the records
/// ([`LOG_14`]'s, then a suite offered over the air).
const LOG_15: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x0F, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x00, 0x01,
    0x3E, 0x0D, 0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04,
    0x4B, 0x45, 0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x02,
    0x02, 0x80, 0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35,
    0x35, 0x31, 0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x01, 0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D,
    0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xA0, 0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
    0x80, 0xC2, 0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73,
    0x6E, 0x61, 0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01,
    0xB2, 0xF2, 0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x01, 0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80,
    0x80, 0x01, 0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61,
    0x6D, 0x70, 0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64,
    0x2E, 0x77, 0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69,
    0x64, 0x3D, 0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x01, 0x80, 0x80, 0x0C, 0x00, 0x16, 0x09, 0x2B, 0x31,
    0x35, 0x35, 0x35, 0x31, 0x32, 0x33, 0x34, 0x02, 0x48, 0x69, 0x02, 0x09, 0x69, 0x6D, 0x61, 0x67, 0x65, 0x2F, 0x67,
    0x69, 0x66, 0x05, 0x61, 0x2E, 0x67, 0x69, 0x66, 0x06, 0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x19, 0x74, 0x65, 0x78,
    0x74, 0x2F, 0x70, 0x6C, 0x61, 0x69, 0x6E, 0x3B, 0x20, 0x63, 0x68, 0x61, 0x72, 0x73, 0x65, 0x74, 0x3D, 0x75, 0x74,
    0x66, 0x2D, 0x38, 0x00, 0x05, 0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x01, 0x80, 0x80, 0x10, 0x00, 0x17, 0x01, 0x01, 0x80,
    0x80, 0x14, 0x00, 0x1A, 0x43, 0x4D, 0x49, 0x44, 0x6C, 0x65, 0x74, 0x2D, 0x4E, 0x61, 0x6D, 0x65, 0x3A, 0x20, 0x50,
    0x72, 0x6F, 0x62, 0x65, 0x0D, 0x0A, 0x4D, 0x49, 0x44, 0x6C, 0x65, 0x74, 0x2D, 0x4A, 0x61, 0x72, 0x2D, 0x55, 0x52,
    0x4C, 0x3A, 0x20, 0x50, 0x72, 0x6F, 0x62, 0x65, 0x2E, 0x6A, 0x61, 0x72, 0x0D, 0x0A, 0x4D, 0x49, 0x44, 0x6C, 0x65,
    0x74, 0x2D, 0x4A, 0x61, 0x72, 0x2D, 0x53, 0x69, 0x7A, 0x65, 0x3A, 0x20, 0x34, 0x0D, 0x0A, 0x04, 0x50, 0x4B, 0x03,
    0x04,
];

/// The whole replay log of [`plug_log`], format 16: [`LOG_15`]'s records, the phone made with a car kit at the
/// Pop-Port, the car kit pulled out and put in again.
const LOG_16: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x10, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x01, 0x08,
    0x70, 0x6F, 0x70, 0x2D, 0x70, 0x6F, 0x72, 0x74, 0x07, 0x63, 0x61, 0x72, 0x2D, 0x6B, 0x69, 0x74, 0x01, 0x3E, 0x0D,
    0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04, 0x4B, 0x45,
    0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x02, 0x02, 0x80,
    0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35, 0x35, 0x31,
    0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00, 0x01, 0x01,
    0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D, 0x70, 0x68,
    0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA0,
    0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x80, 0xC2,
    0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73, 0x6E, 0x61,
    0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01, 0xB2, 0xF2,
    0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x01, 0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80, 0x80, 0x01,
    0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61, 0x6D, 0x70,
    0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64, 0x2E, 0x77,
    0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69, 0x64, 0x3D,
    0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x01, 0x80, 0x80, 0x0C, 0x00, 0x16, 0x09, 0x2B, 0x31, 0x35, 0x35,
    0x35, 0x31, 0x32, 0x33, 0x34, 0x02, 0x48, 0x69, 0x02, 0x09, 0x69, 0x6D, 0x61, 0x67, 0x65, 0x2F, 0x67, 0x69, 0x66,
    0x05, 0x61, 0x2E, 0x67, 0x69, 0x66, 0x06, 0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x19, 0x74, 0x65, 0x78, 0x74, 0x2F,
    0x70, 0x6C, 0x61, 0x69, 0x6E, 0x3B, 0x20, 0x63, 0x68, 0x61, 0x72, 0x73, 0x65, 0x74, 0x3D, 0x75, 0x74, 0x66, 0x2D,
    0x38, 0x00, 0x05, 0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x01, 0x80, 0x80, 0x10, 0x00, 0x17, 0x01, 0x01, 0x80, 0x80, 0x14,
    0x00, 0x1A, 0x43, 0x4D, 0x49, 0x44, 0x6C, 0x65, 0x74, 0x2D, 0x4E, 0x61, 0x6D, 0x65, 0x3A, 0x20, 0x50, 0x72, 0x6F,
    0x62, 0x65, 0x0D, 0x0A, 0x4D, 0x49, 0x44, 0x6C, 0x65, 0x74, 0x2D, 0x4A, 0x61, 0x72, 0x2D, 0x55, 0x52, 0x4C, 0x3A,
    0x20, 0x50, 0x72, 0x6F, 0x62, 0x65, 0x2E, 0x6A, 0x61, 0x72, 0x0D, 0x0A, 0x4D, 0x49, 0x44, 0x6C, 0x65, 0x74, 0x2D,
    0x4A, 0x61, 0x72, 0x2D, 0x53, 0x69, 0x7A, 0x65, 0x3A, 0x20, 0x34, 0x0D, 0x0A, 0x04, 0x50, 0x4B, 0x03, 0x04, 0x01,
    0x80, 0x80, 0x18, 0x00, 0x02, 0x06, 0x02, 0x01, 0x80, 0x80, 0x1C, 0x00, 0x02, 0x06, 0x01,
];

/// The whole replay log of [`relay_log`]: `NGRL`, format 17, the header (as format 11's, options format 7), the
/// records.
const LOG_17: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x11, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x00, 0x01,
    0x3E, 0x0D, 0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04,
    0x4B, 0x45, 0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x0A,
    0x02, 0x80, 0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35, 0x35,
    0x35, 0x31, 0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x01, 0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0D,
    0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xA0, 0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
    0x80, 0xC2, 0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E, 0x73,
    0x6E, 0x61, 0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x01,
    0xB2, 0xF2, 0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x01, 0x09, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01, 0x00, 0x80,
    0x80, 0x01, 0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65, 0x78, 0x61,
    0x6D, 0x70, 0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76, 0x6E, 0x64,
    0x2E, 0x77, 0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D, 0x73, 0x69,
    0x64, 0x3D, 0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x01, 0x80, 0x80, 0x14, 0x00, 0x14, 0x02, 0x03, 0x01,
    0x02, 0x03, 0x04, 0x01, 0x80, 0x80, 0x18, 0x00, 0x19, 0x00, 0x01, 0x01, 0x80, 0x80, 0x1C, 0x00, 0x19, 0x02, 0x01,
    0x04, 0x65, 0x63, 0x68, 0x6F, 0x01, 0x80, 0x80, 0x20, 0x00, 0x19, 0x01, 0x02, 0x01, 0x09, 0x74, 0x69, 0x6D, 0x65,
    0x64, 0x20, 0x6F, 0x75, 0x74,
];

/// The whole replay log of [`stream_log`]: `NGRL`, format 20, the header (options format 8: [`LOG_17`]'s with the
/// streaming server's switch, 1, after the cell's internet field), a false headset flag, [`LOG_17`]'s records.
const LOG_20: &[u8] = &[
    0x4E, 0x47, 0x52, 0x4C, 0x14, 0x00, 0x01, 0x01, 0x1D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70,
    0x74, 0x2D, 0x36, 0x2F, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x2F, 0x66, 0x6C, 0x61, 0x73, 0x68, 0x2E, 0x62, 0x69, 0x6E,
    0x00, 0x00, 0x80, 0x80, 0x80, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x6C, 0x63, 0x64, 0x2D, 0x62, 0x00, 0x01,
    0x3E, 0x0D, 0x01, 0x01, 0x00, 0x01, 0x01, 0x8B, 0x01, 0x08, 0x4B, 0x65, 0x70, 0x74, 0x20, 0x4E, 0x65, 0x74, 0x04,
    0x4B, 0x45, 0x50, 0x54, 0xB8, 0x17, 0x01, 0x09, 0xB8, 0x17, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x01, 0x05, 0x02, 0x0A,
    0x01, 0x02, 0x80, 0xCE, 0xE4, 0xCD, 0x02, 0x03, 0x02, 0x80, 0xD2, 0x93, 0xAD, 0x03, 0x00, 0x09, 0x2B, 0x31, 0x35,
    0x35, 0x35, 0x31, 0x32, 0x33, 0x34, 0x04, 0x6B, 0x65, 0x70, 0x74, 0x04, 0x6D, 0x69, 0x6E, 0x69, 0x00, 0x00, 0x00,
    0x00, 0x01, 0x01, 0x80, 0xEA, 0xE5, 0x18, 0xD1, 0x03, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x0D, 0x70, 0x68, 0x6F, 0x6E, 0x65, 0x73, 0x2F, 0x6B, 0x65, 0x70, 0x74, 0x2D, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xA0, 0x1F, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x28, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02,
    0x00, 0x80, 0xC2, 0xD7, 0x2F, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0B, 0x72, 0x65, 0x77, 0x69, 0x6E, 0x64, 0x2E,
    0x73, 0x6E, 0x61, 0x70, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00,
    0x01, 0xB2, 0xF2, 0x19, 0x00, 0x00, 0x01, 0x03, 0x6E, 0x6F, 0x72, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
    0x44, 0x44, 0x44, 0x44, 0x44, 0x01, 0x80, 0x89, 0x7A, 0x04, 0x05, 0x06, 0x02, 0x00, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55,
    0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x09, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x01, 0x09, 0x00, 0x00, 0x80, 0x20, 0x00, 0x00, 0x03, 0x01, 0x00, 0x80, 0x40, 0x00, 0x13, 0x01,
    0x00, 0x80, 0x80, 0x01, 0x00, 0x14, 0x01, 0x00, 0xC8, 0x01, 0x14, 0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F, 0x65,
    0x78, 0x61, 0x6D, 0x70, 0x6C, 0x65, 0x2E, 0x74, 0x65, 0x73, 0x74, 0x2F, 0x10, 0x74, 0x65, 0x78, 0x74, 0x2F, 0x76,
    0x6E, 0x64, 0x2E, 0x77, 0x61, 0x70, 0x2E, 0x77, 0x6D, 0x6C, 0x06, 0x3C, 0x77, 0x6D, 0x6C, 0x2F, 0x3E, 0x01, 0x0D,
    0x73, 0x69, 0x64, 0x3D, 0x31, 0x3B, 0x20, 0x50, 0x61, 0x74, 0x68, 0x3D, 0x2F, 0x01, 0x80, 0x80, 0x02, 0x01, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77,
    0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x01, 0x80, 0x80, 0x04, 0x02, 0x01, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88,
    0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x01, 0x80, 0x80, 0x14, 0x00, 0x14, 0x02,
    0x03, 0x01, 0x02, 0x03, 0x04, 0x01, 0x80, 0x80, 0x18, 0x00, 0x19, 0x00, 0x01, 0x01, 0x80, 0x80, 0x1C, 0x00, 0x19,
    0x02, 0x01, 0x04, 0x65, 0x63, 0x68, 0x6F, 0x01, 0x80, 0x80, 0x20, 0x00, 0x19, 0x01, 0x02, 0x01, 0x09, 0x74, 0x69,
    0x6D, 0x65, 0x64, 0x20, 0x6F, 0x75, 0x74,
];

/// [`relay_log`] with the operator's streaming server on (`--net stream=on`; the kept options have the internet on a
/// GPRS cell).
fn stream_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let (mut header, records) = relay_log();
    header.options.net.cell.stream = true;
    (header, records)
}

/// [`kept_log`] with the relay on (`--net relay=on`; the kept options have the host's internet on a GPRS cell), then a
/// name's address from the host and three relay answers: a link opened, the far end's octets, a failure.
fn relay_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let (mut header, mut records) = kept_log();
    header.options.net.cell.relay = true;
    let at = |step: u64, c: Command| ReplayRecord {
        epoch: 1,
        step,
        entry: ReplayEntry::Command(c),
    };
    records.push(at(
        327_680,
        Command::InternetAnswer(Box::new(NetAnswer {
            id: 2,
            outcome: NetOutcome::Address { addr: [1, 2, 3, 4] },
        })),
    ));
    records.push(at(
        393_216,
        Command::RelayAnswer(Box::new(RelayAnswer::Opened { id: 1 })),
    ));
    records.push(at(
        458_752,
        Command::RelayAnswer(Box::new(RelayAnswer::Data {
            id: 1,
            data: b"echo".to_vec(),
        })),
    ));
    records.push(at(
        524_288,
        Command::RelayAnswer(Box::new(RelayAnswer::Failed {
            id: 2,
            why: RelayFailure::Timeout,
            detail: String::from("timed out"),
        })),
    ));
    (header, records)
}

/// [`kept_log`] with the push-to-talk service on (`--net poc=on`; the kept options have the host's internet) and a
/// frame from the link after its records.
fn poc_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let (mut header, mut records) = kept_log();
    header.options.net.cell.poc = true;
    records.push(ReplayRecord {
        epoch: 1,
        step: 131_072,
        entry: ReplayEntry::Command(Command::PocFrame(b"H\x01\x03bob".to_vec())),
    });
    (header, records)
}

/// A log of a session the host gave the built-in sounds: its header names the set (`BlobKind::Sounds`, the SHA-256 of
/// the set's manifest) and its records may hold a sound's supply (`InputKind::Sound`, the content's SHA-256).
fn sounds_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let (header, mut records) = kept_log();
    let mut header = no_gprs(&header);
    header.blobs.push((BlobKind::Sounds, [0x54; 32]));
    records.push(ReplayRecord {
        epoch: 1,
        step: 196_608,
        entry: ReplayEntry::Supply {
            kind: InputKind::Sound,
            sha256: [0xC5; 32],
        },
    });
    (header, records)
}

/// A session the host gives the built-in sounds (on a cell without the MMSC) is written as format 13 and reads back as
/// written, also with push-to-talk or an accessory. Without the sounds it is format 10, one octet apart from
/// [`LOG_10`] (the cell's GPRS). With the sounds and the internet for the phone it is format 15, and a message and a
/// sound's supply both read back.
#[test]
fn a_log_given_the_built_in_sounds_is_format_13_and_with_the_internet_15() {
    let (header, records) = sounds_log();
    let log = log_of(&header, &records);
    assert_eq!(log[4..6], 13u16.to_le_bytes(), "the built-in sounds' log is format 13");
    assert_eq!(
        decode_replay(&log).expect("format 13 reads"),
        (header.clone(), records.clone())
    );
    let mut poc = header.clone();
    poc.options.net.cell.poc = true;
    assert_eq!(encode_replay_header(&poc).unwrap()[4..6], 13u16.to_le_bytes());
    let mut fitted = header.clone();
    fitted.options.board.fitted = vec![Fitted::new("cover", "fun-shell")];
    assert_eq!(encode_replay_header(&fitted).unwrap()[4..6], 13u16.to_le_bytes());
    // without the sounds: format 10, the kept log's bytes but for its cell's GPRS
    let (plain, plain_records) = kept_log();
    let log = log_of(&no_gprs(&plain), &plain_records);
    assert_eq!(log[4..6], 10u16.to_le_bytes());
    assert!(one_octet_apart(&log, LOG_10), "the cell's GPRS alone");
    // with the internet too (the MMSC, the offer): format 15, a message and a sound's supply both read back
    let (mut both, mut both_records) = mms_log();
    both.blobs.push((BlobKind::Sounds, [0x54; 32]));
    both_records.extend(
        records
            .iter()
            .filter(|r| matches!(r.entry, ReplayEntry::Supply { .. }))
            .cloned(),
    );
    let log = log_of(&both, &both_records);
    assert_eq!(log[4..6], 15u16.to_le_bytes(), "the sounds and the internet: format 15");
    assert_eq!(decode_replay(&log).expect("format 15 reads"), (both, both_records));
}

/// A settings command's provisioning formats are written as their index, new ones appended, so every value keeps its
/// bytes ([`LOG_10`] holds `oma` in its options and `ota` in a record).
#[test]
fn the_settings_formats_are_appended() {
    use ngfxe_emu_proto::{decode_value, encode_value};
    let all = [
        SettingsFormat::Network,
        SettingsFormat::Ota,
        SettingsFormat::Oma,
        SettingsFormat::OmaNetwpin,
        SettingsFormat::OmaUserpin,
        SettingsFormat::CpNetwpin,
        SettingsFormat::CpUserpin,
        SettingsFormat::CpMms,
        SettingsFormat::OtaMms,
        SettingsFormat::Internet,
        SettingsFormat::Mms,
        SettingsFormat::Ptt,
        SettingsFormat::All,
        SettingsFormat::Mail,
        SettingsFormat::Sync,
        SettingsFormat::OtaSync,
    ];
    for (i, f) in all.into_iter().enumerate() {
        assert_eq!(encode_value(&f).unwrap(), [i as u8], "{f:?}");
        assert_eq!(decode_value::<SettingsFormat>(&[i as u8]).unwrap(), f);
    }
    assert_eq!(SettingsFormat::CpNetwpin.name(), "cp-netwpin");
    assert_eq!(SettingsFormat::from_name("cp-userpin"), Some(SettingsFormat::CpUserpin));
    // the MMS settings' two, appended
    assert_eq!(SettingsFormat::from_name("cp-mms"), Some(SettingsFormat::CpMms));
    assert_eq!(SettingsFormat::from_name("ota-mms"), Some(SettingsFormat::OtaMms));
    // the six named by what they carry, appended
    assert_eq!(SettingsFormat::from_name("all"), Some(SettingsFormat::All));
    assert_eq!(SettingsFormat::from_name("mail"), Some(SettingsFormat::Mail));
    assert_eq!(SettingsFormat::from_name("sync"), Some(SettingsFormat::Sync));
    assert_eq!(SettingsFormat::from_name("ota-sync"), Some(SettingsFormat::OtaSync));
    assert!(SettingsFormat::Ptt.by_content() && !SettingsFormat::CpMms.by_content());
}

/// A session that starts with a kept SIM card is written as format 18, whatever else it has, and reads back as
/// written: [`LOG_17`]'s and [`LOG_10`]'s sessions with the card's pin as one more start medium. Without it the format is
/// the one it was.
#[test]
fn a_log_with_a_kept_sim_card_is_format_18() {
    for (mut header, records, plain) in [
        (relay_log().0, relay_log().1, 17u16),
        (no_gprs(&kept_log().0), kept_log().1, 10),
    ] {
        assert_eq!(encode_replay_header(&header).unwrap()[4..6], plain.to_le_bytes());
        header.start_media.push((MediaSlot(String::from("sim")), [0x51; 32]));
        let log = log_of(&header, &records);
        assert_eq!(log[4..6], 18u16.to_le_bytes());
        assert_eq!(decode_replay(&log).expect("format 18 reads"), (header, records));
    }
}

/// The newest formats (options 8, replay 23), and each fixture's format number.
#[test]
fn the_formats_are_options_6_to_8_and_replay_10_to_23() {
    assert_eq!((OPTIONS_FORMAT, REPLAY_FORMAT), (8, 23));
    assert_eq!(Saved::ReplayLog.format(), 23);
    assert_eq!(LOG_20[4..6], 20u16.to_le_bytes(), "the fixture is format 20");
    assert_eq!(LOG_17[4..6], 17u16.to_le_bytes(), "the fixture is format 17");
    assert_eq!(LOG_14[4..6], 14u16.to_le_bytes(), "the fixture is format 14");
    assert_eq!(LOG_15[4..6], 15u16.to_le_bytes(), "the fixture is format 15");
    assert_eq!(LOG_16[4..6], 16u16.to_le_bytes(), "the fixture is format 16");
    assert_eq!(LOG_10[..4], *b"NGRL");
    assert_eq!(LOG_10[4..6], 10u16.to_le_bytes(), "the fixture is format 10");
    assert_eq!(LOG_11[4..6], 11u16.to_le_bytes(), "the fixture is format 11");
    assert_eq!(LOG_12[4..6], 12u16.to_le_bytes(), "the fixture is format 12");
}

/// A push-to-talk session's log reads back as [`LOG_12`]. On a cell without GPRS (no MMSC) it is still format 12, one
/// octet apart (the cell's GPRS), and also with an accessory. With the service off, or on with no internet, it is
/// format 10, or 11 when fitted. On a GPRS cell it has the MMSC: format 15
/// ([`an_internet_session_s_log_is_format_15_byte_for_byte`]).
#[test]
fn a_push_to_talk_session_s_log_is_format_12_byte_for_byte() {
    let (header, records) = poc_log();
    assert_eq!(
        decode_replay(LOG_12).expect("format 12 reads"),
        (header.clone(), records.clone())
    );
    let gprs_off = no_gprs(&header);
    let log = log_of(&gprs_off, &records);
    assert_eq!(log[4..6], 12u16.to_le_bytes());
    assert!(one_octet_apart(&log, LOG_12), "the cell's GPRS alone");
    assert_eq!(decode_replay(&log).unwrap(), (gprs_off.clone(), records));
    // fitted too: format 12; fitted without the service: format 11
    let mut fitted = gprs_off.clone();
    fitted.options.board.fitted = vec![Fitted::new("cover", "fun-shell")];
    assert_eq!(encode_replay_header(&fitted).unwrap()[4..6], 12u16.to_le_bytes());
    fitted.options.net.cell.poc = false;
    assert_eq!(encode_replay_header(&fitted).unwrap()[4..6], 11u16.to_le_bytes());
    // the service off, or on with no internet: format 10
    let mut off = gprs_off;
    off.options.net.cell.poc = false;
    assert_eq!(encode_replay_header(&off).unwrap()[4..6], 10u16.to_le_bytes());
    off.options.net.cell.poc = true;
    off.options.net.cell.internet = Internet::Off;
    assert_eq!(encode_replay_header(&off).unwrap()[4..6], 10u16.to_le_bytes());
    // on a GPRS cell with the internet off there is no MMSC: format 10
    off.options.net.cell.gprs = true;
    assert_eq!(encode_replay_header(&off).unwrap()[4..6], 10u16.to_le_bytes());
}

/// A header and its records as a log's bytes.
fn log_of(header: &ReplayHeader, records: &[ReplayRecord]) -> Vec<u8> {
    let mut log = encode_replay_header(header).unwrap();
    for r in records {
        log.extend(encode_replay_record(r).unwrap());
    }
    log
}

/// The header with its cell offering no GPRS: no MMSC.
fn no_gprs(h: &ReplayHeader) -> ReplayHeader {
    let mut h = h.clone();
    h.options.net.cell.gprs = false;
    h
}

/// Whether `a` and `b` are of one length and differ in exactly one octet.
fn one_octet_apart(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).filter(|(x, y)| x != y).count() == 1
}

/// [`kept_log`] with a message for the phone and the MMSC's echo after its records; the kept options' GPRS cell with
/// the host's internet has the operator's MMSC.
fn mms_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let (header, mut records) = kept_log();
    records.push(ReplayRecord {
        epoch: 1,
        step: 196_608,
        entry: ReplayEntry::Command(Command::MmsIn {
            from: String::from("+15551234"),
            subject: String::from("Hi"),
            parts: vec![
                MmsPart {
                    content_type: String::from("image/gif"),
                    name: String::from("a.gif"),
                    data: vec![0x47, 0x49, 0x46, 0x38, 0x39, 0x61],
                },
                MmsPart {
                    content_type: String::from("text/plain; charset=utf-8"),
                    name: String::new(),
                    data: b"Hello".to_vec(),
                },
            ],
        }),
    });
    records.push(ReplayRecord {
        epoch: 1,
        step: 262_144,
        entry: ReplayEntry::Command(Command::MmsEcho(true)),
    });
    (header, records)
}

/// [`mms_log`] with a suite offered over the air after its records: the kept options' GPRS cell with the host's
/// internet takes it.
fn ota_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    let (header, mut records) = mms_log();
    records.push(ReplayRecord {
        epoch: 1,
        step: 327_680,
        entry: ReplayEntry::Command(Command::OtaOffer {
            jad: b"MIDlet-Name: Probe\r\nMIDlet-Jar-URL: Probe.jar\r\nMIDlet-Jar-Size: 4\r\n".to_vec(),
            jar: b"PK".to_vec(),
        }),
    });
    (header, records)
}

/// A session with the internet for the phone (a GPRS cell with the operator's internet) is written as [`LOG_15`] and
/// reads back as written, also with push-to-talk, an accessory, or the relay on the operator's internet. [`LOG_14`]
/// reads as the same session without the offer; written again, it differs only in its format number.
#[test]
fn an_internet_session_s_log_is_format_15_byte_for_byte() {
    let (header, records) = ota_log();
    let log = log_of(&header, &records);
    assert_eq!(log, LOG_15);
    assert_eq!(
        decode_replay(LOG_15).expect("format 15 reads"),
        (header.clone(), records)
    );
    let (h14, r14) = mms_log();
    assert_eq!(
        decode_replay(LOG_14).expect("format 14 reads"),
        (h14.clone(), r14.clone())
    );
    assert!(one_octet_apart(&log_of(&h14, &r14), LOG_14), "format 15's number alone");
    let mut poc = header.clone();
    poc.options.net.cell.poc = true;
    assert_eq!(encode_replay_header(&poc).unwrap()[4..6], 15u16.to_le_bytes());
    let mut fitted = header.clone();
    fitted.options.board.fitted = vec![Fitted::new("cover", "fun-shell")];
    assert_eq!(encode_replay_header(&fitted).unwrap()[4..6], 15u16.to_le_bytes());
    let mut operator = header;
    operator.options.net.cell.internet = Internet::Operator;
    assert_eq!(encode_replay_header(&operator).unwrap()[4..6], 15u16.to_le_bytes());
    // the relay with the operator's internet is nothing: format 15 still
    operator.options.net.cell.relay = true;
    assert_eq!(encode_replay_header(&operator).unwrap()[4..6], 15u16.to_le_bytes());
}

/// [`ota_log`] with its phone made with a car kit at the Pop-Port, the car kit pulled out and put in again after its
/// records.
fn plug_log() -> (ReplayHeader, Vec<ReplayRecord>) {
    use ngfxe_emu_proto::{PlugAction, PlugAt};
    let (mut header, mut records) = ota_log();
    header.options.board.fitted = vec![Fitted::new("pop-port", "car-kit")];
    for (step, action) in [(393_216, PlugAction::Out), (458_752, PlugAction::In)] {
        records.push(ReplayRecord {
            epoch: 1,
            step,
            entry: ReplayEntry::Command(Command::Plug {
                what: PlugAt::new("pop-port", "car-kit"),
                action,
            }),
        });
    }
    (header, records)
}

/// A session whose phone is made with its Pop-Port fitted (`--fit pop-port=…`, `empty` among them) is written as
/// [`LOG_16`] and reads back as written; also without the internet for the phone. With the relay it is format 17, with
/// only a cover fitted format 15, and [`LOG_15`] still reads. The car kit's plug is written by its number, 6, after
/// format 10's three and the identified headset, loopset and handsfree.
#[test]
fn a_pop_port_session_s_log_is_format_16_byte_for_byte() {
    use ngfxe_emu_proto::{PlugAction, PlugAt};
    let (header, records) = plug_log();
    let log = log_of(&header, &records);
    assert_eq!(log, LOG_16);
    assert_eq!(
        decode_replay(LOG_16).expect("format 16 reads"),
        (header.clone(), records)
    );
    let (h15, r15) = ota_log();
    assert_eq!(decode_replay(LOG_15).expect("format 15 reads"), (h15, r15));
    let mut empty = header.clone();
    empty.options.board.fitted = vec![Fitted::new("pop-port", "empty")];
    assert_eq!(encode_replay_header(&empty).unwrap()[4..6], 16u16.to_le_bytes());
    assert_eq!(
        encode_replay_header(&no_gprs(&header)).unwrap()[4..6],
        16u16.to_le_bytes()
    );
    let mut relay = header.clone();
    relay.options.net.cell.relay = true;
    relay.options.net.cell.internet = Internet::Host;
    assert_eq!(encode_replay_header(&relay).unwrap()[4..6], 17u16.to_le_bytes());
    let mut cover = header;
    cover.options.board.fitted = vec![Fitted::new("cover", "fun-shell")];
    assert_eq!(encode_replay_header(&cover).unwrap()[4..6], 15u16.to_le_bytes());
    let plug = ReplayRecord {
        epoch: 0,
        step: 4_096,
        entry: ReplayEntry::Command(Command::Plug {
            what: PlugAt::new("pop-port", "car-kit"),
            action: PlugAction::In,
        }),
    };
    assert_eq!(
        encode_replay_record(&plug).unwrap(),
        [0x00, 0x80, 0x20, 0x00, 0x02, 0x06, 0x01]
    );
    for (i, (c, a)) in PlugAt::RECORDED.iter().enumerate() {
        assert_eq!(PlugAt::new(c, a).recorded(), Some(i as u32), "{c}/{a}");
    }
}

/// A session with the relay (`--net relay=on`, the internet through the host on a GPRS cell) is written as [`LOG_17`]
/// and reads back as written, also with push-to-talk or an accessory. Without the relay it is format 15; on a cell
/// without GPRS (no internet for the phone) the relay does nothing and the log takes the rest of the session's format,
/// here 10. A session with the built-in sounds, the MMSC and the relay is format 17 and every record reads back;
/// without the relay it is format 15.
#[test]
fn a_relay_session_s_log_is_format_17_byte_for_byte() {
    let (header, records) = relay_log();
    let log = log_of(&header, &records);
    assert_eq!(log, LOG_17);
    assert_eq!(
        decode_replay(LOG_17).expect("format 17 reads"),
        (header.clone(), records)
    );
    let mut poc = header.clone();
    poc.options.net.cell.poc = true;
    assert_eq!(encode_replay_header(&poc).unwrap()[4..6], 17u16.to_le_bytes());
    let mut fitted = header.clone();
    fitted.options.board.fitted = vec![Fitted::new("cover", "fun-shell")];
    assert_eq!(encode_replay_header(&fitted).unwrap()[4..6], 17u16.to_le_bytes());
    let mut off = header.clone();
    off.options.net.cell.relay = false;
    assert_eq!(encode_replay_header(&off).unwrap()[4..6], 15u16.to_le_bytes());
    assert_eq!(
        encode_replay_header(&no_gprs(&header)).unwrap()[4..6],
        10u16.to_le_bytes()
    );
    // the sounds, the MMSC and the relay together: format 17, every record read back
    let (_, mut all_records) = relay_log();
    let (_, mms_records) = mms_log();
    let (_, sound_records) = sounds_log();
    let extra = |rs: Vec<ReplayRecord>, keep: fn(&ReplayEntry) -> bool| rs.into_iter().filter(move |r| keep(&r.entry));
    all_records.extend(extra(mms_records, |e| {
        matches!(e, ReplayEntry::Command(Command::MmsIn { .. } | Command::MmsEcho(_)))
    }));
    all_records.extend(extra(sound_records, |e| {
        matches!(
            e,
            ReplayEntry::Supply {
                kind: InputKind::Sound,
                ..
            }
        )
    }));
    all_records.sort_by_key(|r| (r.epoch, r.step));
    let mut all = header;
    all.blobs.push((BlobKind::Sounds, [0x54; 32]));
    let log = log_of(&all, &all_records);
    assert_eq!(
        log[4..6],
        17u16.to_le_bytes(),
        "the sounds, the MMSC and the relay: format 17"
    );
    let count = |keep: fn(&ReplayEntry) -> bool| all_records.iter().filter(|r| keep(&r.entry)).count();
    assert_eq!(
        (
            count(|e| matches!(
                e,
                ReplayEntry::Supply {
                    kind: InputKind::Sound,
                    ..
                }
            )),
            count(|e| matches!(e, ReplayEntry::Command(Command::MmsIn { .. }))),
            count(|e| matches!(e, ReplayEntry::Command(Command::RelayAnswer(_)))),
        ),
        (1, 1, 3),
        "a sound's supply, a message and the relay's three answers"
    );
    assert_eq!(
        decode_replay(&log).expect("format 17 reads"),
        (all.clone(), all_records)
    );
    // without the relay: format 15
    all.options.net.cell.relay = false;
    assert_eq!(encode_replay_header(&all).unwrap()[4..6], 15u16.to_le_bytes());
}

/// `o` without the network's time, as every log before format 21 ran.
fn untimed(mut o: SessionOptions) -> SessionOptions {
    o.net.cell.time = NetTime::BEFORE;
    o
}

/// The kept options with the Fun Shell fitted.
fn fitted_options() -> SessionOptions {
    let mut o = kept_options();
    o.board.fitted = vec![Fitted::new("cover", "fun-shell")];
    o
}

/// A session with the network's time (the default since format 21) is written as format 21: the header in options
/// format 8, then the headset jack and the time. It reads back as written, with the computer's clock and zone as the
/// apps give them and with the headset jack. Every earlier format reads with the time off.
#[test]
fn a_log_with_the_network_s_time_is_format_21() {
    let (mut header, records) = kept_log();
    header.options = SessionOptions::default();
    let log = log_of(&header, &records);
    assert_eq!(log[4..6], 21u16.to_le_bytes(), "the network's time: format 21");
    assert_eq!(
        decode_replay(&log).expect("format 21 reads"),
        (header.clone(), records.clone())
    );
    // the header ends with the jack (no) and the default time (on, no clock, UTC, no daylight saving); cut short there,
    // it is refused
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(head[head.len() - 5..], [0x00, 0x01, 0x00, 0x00, 0x00]);
    assert_eq!(decode_replay(&head[..head.len() - 1]), Err(ProtoError::Decode));
    // the apps' clock and zone, daylight saving and the headset jack read back as written
    header.options.net.cell.time = NetTime {
        on: true,
        clock: Some(1_765_900_000),
        zone_q: -20,
        dst: 1,
    };
    header.headset_jack = true;
    let log = log_of(&header, &records);
    assert_eq!(log[4..6], 21u16.to_le_bytes());
    assert_eq!(
        decode_replay(&log).expect("format 21 reads"),
        (header.clone(), records.clone())
    );
    // the time off but given a zone: still format 21, as an earlier format cannot hold it
    header.options.net.cell.time = NetTime {
        on: false,
        zone_q: 8,
        ..NetTime::BEFORE
    };
    let log = log_of(&header, &records);
    assert_eq!(log[4..6], 21u16.to_le_bytes());
    assert_eq!(decode_replay(&log).expect("format 21 reads").0, header);
    // the earlier formats ran without the time
    for fixture in [LOG_10, LOG_11, LOG_12, LOG_14, LOG_15, LOG_16, LOG_17, LOG_20] {
        assert_eq!(decode_replay(fixture).unwrap().0.options.net.cell.time, NetTime::BEFORE);
    }
}

/// A session whose phone gets the operator's settings only when asked for is format 22: format 21's header, then that
/// they don't come by themselves. It reads back as written, with the time off too. Where they come by themselves the
/// log is the earlier format's, byte for byte, and format 22 is refused, as no writer makes it.
#[test]
fn a_log_of_a_phone_that_has_the_settings_is_format_22() {
    let (mut header, records) = kept_log();
    header.options = SessionOptions::default();
    let timed = encode_replay_header(&header).unwrap();
    assert_eq!(timed[4..6], 21u16.to_le_bytes());
    for time in [NetTime::default(), NetTime::BEFORE] {
        header.options.net.cell.time = time;
        header.options.net.cell.settings = false;
        let log = log_of(&header, &records);
        assert_eq!(log[4..6], 22u16.to_le_bytes());
        assert_eq!(
            decode_replay(&log).expect("format 22 reads"),
            (header.clone(), records.clone())
        );
    }
    header.options.net.cell.time = NetTime::default();
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(
        head[6..],
        [&timed[6..], &[0]].concat(),
        "format 21's header and one octet"
    );
    assert_eq!(decode_replay(&head[..head.len() - 1]), Err(ProtoError::Decode));
    let mut forged = head;
    *forged.last_mut().unwrap() = 1;
    assert_eq!(decode_replay(&forged), Err(ProtoError::Decode));
    // the earlier formats ran with the settings sent by themselves
    for fixture in [LOG_10, LOG_11, LOG_12, LOG_14, LOG_15, LOG_16, LOG_17, LOG_20] {
        assert!(decode_replay(fixture).unwrap().0.options.net.cell.settings);
    }
}

/// A session whose network answers the phone's service codes (`--net services=on`) is written as format 23, the option by
/// its name after the settings, and reads back as written, with the network's time or without and with the operator's
/// settings by themselves or not. Off, its log is the format it was.
#[test]
fn a_log_with_the_network_s_services_is_format_23() {
    let (mut header, records) = kept_log();
    header.options = SessionOptions::default();
    let before = log_of(&header, &records);
    assert_eq!(before[4..6], 21u16.to_le_bytes());
    header.options.net.cell.services = true;
    for (time, settings) in [
        (NetTime::default(), true),
        (NetTime::BEFORE, true),
        (NetTime::default(), false),
    ] {
        header.options.net.cell.time = time;
        header.options.net.cell.settings = settings;
        let log = log_of(&header, &records);
        assert_eq!(log[4..6], 23u16.to_le_bytes(), "the network's services: format 23");
        assert_eq!(
            decode_replay(&log).expect("format 23 reads"),
            (header.clone(), records.clone())
        );
        assert!(
            encode_replay_header(&header)
                .unwrap()
                .ends_with(b"\x01\x0cnet.services\x01\x01")
        );
    }
    assert!(!decode_replay(&before).unwrap().0.options.net.cell.services);
}

/// A format-23 log is format 22's with the options held by name after the settings. One that names an option this build
/// does not know is refused by that name, and one that names none (a session an earlier format holds) as undecodable.
#[test]
fn an_option_this_build_does_not_know_is_refused_by_name() {
    let (mut header, _) = kept_log();
    header.options = SessionOptions::default();
    let mut log = encode_replay_header(&header).unwrap();
    log[4..6].copy_from_slice(&23u16.to_le_bytes());
    let with = |list: &[u8]| decode_replay(&[&log[..], list].concat());
    let refused = with(b"\x01\x01\x09net.newer\x01\x01").unwrap_err();
    assert_eq!(refused, ProtoError::UnknownOption(String::from("net.newer")));
    assert_eq!(
        refused.to_string(),
        "the replay log has the option \"net.newer\", which this build does not know: a newer build's"
    );
    assert_eq!(with(b"\x01\x00"), Err(ProtoError::Decode), "no names");
    assert_eq!(with(b""), Err(ProtoError::Decode), "cut short");
}

/// A session with the operator's push server is format 23, naming `net.push`, and reads back with its service messages
/// and its texts for a port; without the server its log is the earlier format's.
#[test]
fn a_log_with_the_push_server_names_it() {
    let (mut header, mut records) = kept_log();
    header.options = SessionOptions::default();
    records.push(ReplayRecord {
        epoch: 0,
        step: 9_000_000,
        entry: ReplayEntry::Command(Command::ServiceIn {
            opens: false,
            url: String::from("http://wap.operator/"),
            text: String::from("News"),
        }),
    });
    records.push(ReplayRecord {
        epoch: 0,
        step: 9_100_000,
        entry: ReplayEntry::Command(Command::PortIn {
            from: String::from("+15550100"),
            port: 5000,
            text: String::from("Your move"),
        }),
    });
    assert_eq!(encode_replay_header(&header).unwrap()[4..6], 21u16.to_le_bytes());
    header.options.net.cell.push = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(head[4..6], 23u16.to_le_bytes());
    assert!(
        head.ends_with(b"\x01\x01\x08net.push\x01\x01"),
        "the settings sent, one name, on"
    );
    assert_eq!(
        decode_replay(&log_of(&header, &records)).expect("format 23 reads"),
        (header, records)
    );
}

/// A session with cell broadcast is format 23, naming `net.broadcast`, and reads back with its texts.
#[test]
fn a_log_with_cell_broadcast_names_it() {
    let (mut header, mut records) = kept_log();
    header.options = SessionOptions::default();
    records.push(ReplayRecord {
        epoch: 0,
        step: 9_000_000,
        entry: ReplayEntry::Command(Command::BroadcastIn {
            topic: 40,
            language: String::from("en"),
            text: String::from("Rain at noon"),
        }),
    });
    header.options.net.cell.broadcast = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(head[4..6], 23u16.to_le_bytes());
    assert!(head.ends_with(b"\x01\x01\x0dnet.broadcast\x01\x01"), "one name, on");
    assert_eq!(
        decode_replay(&log_of(&header, &records)).expect("format 23 reads"),
        (header, records)
    );
}

/// A session with the operator's mail service is format 23, with the service by its name, and reads back with it and
/// with a mail put into the phone's mailbox. Without the service the log is the earlier format's, byte for byte.
#[test]
fn a_log_with_the_mail_service_names_it() {
    let (mut header, mut records) = kept_log();
    header.options = SessionOptions::default();
    header.options.net.cell.gprs = true;
    header.options.net.cell.internet = Internet::Operator;
    let without = encode_replay_header(&header).unwrap();
    assert_eq!(without[4..6], 21u16.to_le_bytes());
    header.options.net.cell.mail = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(head[4..6], 23u16.to_le_bytes());
    // the earlier header, the settings by themselves, one option by name with its value
    assert_eq!(
        head[6..],
        [&without[6..], b"\x01\x01\x08net.mail\x01\x01"].concat(),
        "one name after the earlier header"
    );
    records.push(ReplayRecord {
        epoch: 1,
        step: 196_608,
        entry: ReplayEntry::Command(Command::MailIn {
            from: String::from("Ann <ann@example.org>"),
            subject: String::from("Lunch"),
            parts: vec![MmsPart {
                content_type: String::from("text/plain; charset=utf-8"),
                name: String::new(),
                data: b"At one?".to_vec(),
            }],
        }),
    });
    assert_eq!(decode_replay(&log_of(&header, &records)).unwrap(), (header, records));
}

/// A session whose host keeps the phone's mailbox names that beside the mail service, and the record that puts the
/// mailbox back reads back. The format is the mail service's, 23: an earlier build refuses the log by the name.
#[test]
fn a_log_with_a_kept_mailbox_names_it() {
    let (mut header, mut records) = kept_log();
    header.options = SessionOptions::default();
    header.options.net.cell.gprs = true;
    header.options.net.cell.internet = Internet::Operator;
    let without = encode_replay_header(&header).unwrap();
    header.options.net.cell.mail = true;
    header.options.net.cell.mailbox = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(head[4..6], 23u16.to_le_bytes());
    assert_eq!(
        head[6..],
        [&without[6..], b"\x01\x02\x08net.mail\x01\x01\x0bnet.mailbox\x01\x01"].concat(),
        "both names, in order"
    );
    records.push(ReplayRecord {
        epoch: 1,
        step: 0,
        entry: ReplayEntry::Command(Command::MailboxBack(Mailbox {
            next: 851_526_732,
            mails: vec![KeptMail {
                number: 851_526_731,
                flags: 65,
                date: 1_798_211_531,
                message: Some(b"Subject: Lunch\r\n\r\nAt one?\r\n".to_vec()),
            }],
        })),
    });
    assert_eq!(decode_replay(&log_of(&header, &records)).unwrap(), (header, records));
}

/// A session whose host may set the network's clock anew names that, and the record that does so reads back. An earlier
/// build refuses the log by the name.
#[test]
fn a_log_with_the_clock_set_anew_names_it() {
    let (mut header, mut records) = kept_log();
    header.options = SessionOptions::default();
    let without = encode_replay_header(&header).unwrap();
    header.options.net.cell.clock_again = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(head[4..6], 23u16.to_le_bytes());
    assert_eq!(head[6..], [&without[6..], b"\x01\x01\x09net.clock\x01\x01"].concat());
    records.push(ReplayRecord {
        epoch: 1,
        step: 8_192,
        entry: ReplayEntry::Command(Command::TimeIn {
            clock: 1_798_211_531,
            zone_q: 8,
            dst: 0,
            page: true,
        }),
    });
    assert_eq!(decode_replay(&log_of(&header, &records)).unwrap(), (header, records));
}

/// The operator's Sync service is held the same way, and with the mail service both are named, in the names' order. The
/// entries put into it, and the service as a computer brings it back, read back.
#[test]
fn a_log_with_the_sync_service_names_it() {
    let (mut header, mut records) = kept_log();
    header.options = SessionOptions::default();
    header.options.net.cell.gprs = true;
    header.options.net.cell.internet = Internet::Operator;
    let without = encode_replay_header(&header).unwrap();
    header.options.net.cell.sync = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(
        head[6..],
        [&without[6..], b"\x01\x01\x08net.sync\x01\x01"].concat(),
        "one name after the earlier header"
    );
    header.options.net.cell.mail = true;
    let head = encode_replay_header(&header).unwrap();
    assert_eq!(
        head[6..],
        [&without[6..], b"\x01\x02\x08net.mail\x01\x01\x08net.sync\x01\x01"].concat(),
        "both names, in order"
    );
    records.push(ReplayRecord {
        epoch: 1,
        step: 196_608,
        entry: ReplayEntry::Command(Command::SyncIn {
            entries: vec![SyncEntry {
                content_type: String::from("text/x-vcard"),
                data: b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Ann\r\nEND:VCARD\r\n".to_vec(),
            }],
            again: true,
        }),
    });
    records.push(ReplayRecord {
        epoch: 1,
        step: 262_144,
        entry: ReplayEntry::Command(Command::SyncBack(vec![1, 0, 0, 0, 7])),
    });
    assert_eq!(decode_replay(&log_of(&header, &records)).unwrap(), (header, records));
}

/// A streaming session with the network's time is format 21 and reads back with both; without the time it is format 20,
/// [`LOG_20`]'s bytes, as before.
#[test]
fn a_streaming_log_and_a_timed_one_both_read_back() {
    let (mut header, records) = stream_log();
    assert_eq!(log_of(&header, &records), LOG_20);
    header.options.net.cell.time = NetTime::default();
    let log = log_of(&header, &records);
    assert_eq!(log[4..6], 21u16.to_le_bytes(), "the server and the time: format 21");
    let back = decode_replay(&log).expect("format 21 reads");
    assert!(back.0.options.net.cell.stream && back.0.options.net.cell.time.on);
    // the switch on where the server cannot run, which no writer makes (it is written as off), is refused, as format 20
    // refuses it: read, it would not survive the header written again
    let mut quiet = header.clone();
    quiet.options.net.cell.stream = false;
    let quiet_log = log_of(&quiet, &records);
    let at = (0..log.len())
        .find(|&k| log[k] != quiet_log[k])
        .expect("the switch's octet");
    let mut cannot = quiet;
    cannot.options.net.cell.gprs = false;
    let mut forged = log_of(&cannot, &records);
    assert_eq!(forged[at], 0, "the switch, written as off");
    forged[at] = 1;
    assert_eq!(decode_replay(&forged), Err(ProtoError::Decode));
    assert_eq!(back, (header, records));
}

/// A session with an accessory fitted holds its options in format 7 (a header of format 11 or later) and reads back as
/// written; with nothing fitted they are format 6 (a header of format 10). Format 10's number over format 11's header
/// does not read.
#[test]
fn fitted_options_are_format_7_and_unfitted_ones_format_6_byte_for_byte() {
    assert_eq!(
        decode_replay(LOG_11).expect("format 11 reads").0.options,
        fitted_options()
    );
    let (mut plain, _) = kept_log();
    plain.options = untimed(SessionOptions::default());
    assert_eq!(encode_replay_header(&plain).unwrap()[4..6], 10u16.to_le_bytes());
    // format 6 read into the current types: nothing fitted
    assert!(decode_replay(LOG_10).unwrap().0.options.board.fitted.is_empty());
    // format 10's number over format 11's header does not read
    let mut swapped = LOG_11.to_vec();
    swapped[4..6].copy_from_slice(&10u16.to_le_bytes());
    assert_eq!(decode_replay(&swapped), Err(ProtoError::Decode));
}

/// An identified accessory fitted at the Pop-Port, alone or beside the cover, goes in options format 7's fitted list:
/// the log is format 16 and reads back as written.
#[test]
fn an_identified_accessory_fitted_is_format_7() {
    for fitted in [
        vec![Fitted::new("pop-port", "car-kit")],
        vec![Fitted::new("cover", "fun-shell"), Fitted::new("pop-port", "loopset")],
    ] {
        let (mut header, records) = kept_log();
        header.options.board.fitted = fitted;
        let log = log_of(&header, &records);
        assert_eq!(log[4..6], 16u16.to_le_bytes());
        assert_eq!(decode_replay(&log).expect("format 16 reads"), (header, records));
    }
}

/// A fitted session's log reads back as [`LOG_11`]. On a cell without GPRS (no MMSC) it is still format 11, one octet
/// apart; [`LOG_10`] reads with nothing fitted.
#[test]
fn a_fitted_session_s_log_is_format_11_byte_for_byte() {
    let (mut header, records) = kept_log();
    header.options = fitted_options();
    assert_eq!(
        decode_replay(LOG_11).expect("format 11 reads"),
        (header.clone(), records.clone())
    );
    let log = log_of(&no_gprs(&header), &records);
    assert_eq!(log[4..6], 11u16.to_le_bytes());
    assert!(one_octet_apart(&log, LOG_11), "the cell's GPRS alone");
    let (h10, _) = decode_replay(LOG_10).expect("format 10 reads");
    assert!(h10.options.board.fitted.is_empty());
}

/// The gateway's content setting has no format of its own: it rides in the options' internet field, beside the
/// internet option's three values, so content as served differs from adapted in that one octet, and each reads back as
/// written. The headers are the kept session's on a cell without GPRS: [`LOG_10`]'s but for the cell's GPRS, and with
/// push-to-talk on [`LOG_12`]'s, where the field sits one octet later (options format 7, past the fitted list).
#[test]
fn the_content_setting_rides_in_format_6s_internet_field() {
    assert_eq!(kept_options().net.cell.content, Content::Adapted);
    // a header's bytes, checked against its fixture, and its internet field: the one octet the content as served moves
    let field = |header: &ReplayHeader, fixture: &[u8]| {
        let bytes = encode_replay_header(header).unwrap();
        assert!(
            one_octet_apart(&bytes, &fixture[..bytes.len()]),
            "the cell's GPRS alone"
        );
        let mut served = header.clone();
        served.options.net.cell.content = Content::Served;
        let moved = encode_replay_header(&served).unwrap();
        assert_eq!(moved.len(), bytes.len());
        let at: Vec<usize> = (0..bytes.len()).filter(|&k| bytes[k] != moved[k]).collect();
        assert_eq!(at.len(), 1, "{at:?}");
        assert_eq!(decode_replay(&moved).unwrap().0, served);
        (bytes, at[0])
    };
    let off = no_gprs(&kept_log().0);
    let (plain, at) = field(&off, LOG_10);
    assert_eq!(plain[at], 2, "host, adapted");
    let mut talk = off.clone();
    talk.options.net.cell.poc = true;
    let (talk, at_talk) = field(&talk, LOG_12);
    assert_eq!((talk[at_talk], at_talk), (7, at + 1), "host, adapted, the service on");
    // push-to-talk rides there too (four more values, with the internet on), and the relay (four more, with the
    // internet through the host)
    for (value, internet, content, poc, relay) in [
        (0u8, Internet::Off, Content::Adapted, false, false),
        (1, Internet::Operator, Content::Adapted, false, false),
        (2, Internet::Host, Content::Adapted, false, false),
        (3, Internet::Off, Content::Served, false, false),
        (4, Internet::Operator, Content::Served, false, false),
        (5, Internet::Host, Content::Served, false, false),
        (6, Internet::Operator, Content::Adapted, true, false),
        (7, Internet::Host, Content::Adapted, true, false),
        (8, Internet::Operator, Content::Served, true, false),
        (9, Internet::Host, Content::Served, true, false),
        (10, Internet::Host, Content::Adapted, false, true),
        (11, Internet::Host, Content::Served, false, true),
        (12, Internet::Host, Content::Adapted, true, true),
        (13, Internet::Host, Content::Served, true, true),
    ] {
        let mut h = off.clone();
        h.options.net.cell.internet = internet;
        h.options.net.cell.content = content;
        h.options.net.cell.poc = poc;
        h.options.net.cell.relay = relay;
        let (mut want, k) = if poc {
            (talk.clone(), at_talk)
        } else {
            (plain.clone(), at)
        };
        want[k] = value;
        assert_eq!(
            encode_replay_header(&h).unwrap(),
            want,
            "{internet:?} {content:?} {poc} {relay}"
        );
        assert_eq!(decode_replay(&want).unwrap().0, h);
    }
    // the service without the internet is nothing, and is written as off
    let mut h = off.clone();
    h.options.net.cell.internet = Internet::Off;
    h.options.net.cell.poc = true;
    let mut want = plain;
    want[at] = 0;
    assert_eq!(encode_replay_header(&h).unwrap(), want);
    // the relay without the internet through the host is nothing, and is written as off
    let mut h = off;
    h.options.net.cell.internet = Internet::Operator;
    h.options.net.cell.relay = true;
    want[at] = 1;
    assert_eq!(encode_replay_header(&h).unwrap(), want);
}

/// A value of that field past the fourteen this build knows (a newer build's) is refused by the option's name, never
/// read as another setting or refused as a bare decoding failure. Checked with 14 and with 255, a varint of two octets
/// (`FF 01`).
#[test]
fn a_value_past_the_known_ones_is_refused_by_the_options_name() {
    let off = no_gprs(&kept_log().0);
    let mut served = off.clone();
    served.options.net.cell.content = Content::Served;
    let (plain, moved) = (
        encode_replay_header(&off).unwrap(),
        encode_replay_header(&served).unwrap(),
    );
    let at = (0..plain.len()).find(|&k| plain[k] != moved[k]).unwrap();
    const OPTION: &str =
        "the network's internet, content, push-to-talk and relay options (--net internet=, content=, poc=, relay=)";
    for (value, octets) in [(14u32, &[14u8][..]), (255, &[0xFF, 0x01])] {
        let refusal = ProtoError::Value {
            option: OPTION,
            value,
            known: 14,
        };
        let mut log = LOG_10[..at].to_vec();
        assert_eq!(LOG_10[at], 2, "the fixture's internet field");
        log.extend_from_slice(octets);
        log.extend_from_slice(&LOG_10[at + 1..]);
        assert_eq!(decode_replay(&log), Err(refusal.clone()), "value {value}");
        assert_eq!(
            refusal.to_string(),
            format!(
                "the record names value {value} for the network's internet, content, push-to-talk and relay options \
                 (--net internet=, content=, poc=, relay=), which this build does not know (it knows 0 to 13): a newer \
                 build's"
            )
        );
    }
    // a header damaged elsewhere is still a decoding failure: the option is named only when that field holds the value
    assert_eq!(
        decode_replay(&LOG_10[..at]),
        Err(ProtoError::Decode),
        "cut short before it"
    );
    let mut other = LOG_10.to_vec();
    other[at - 1] = 9; // the PDCH's coding scheme: 0 to 3
    assert_eq!(decode_replay(&other), Err(ProtoError::Decode));
}

/// [`LOG_10`] reads as the header and records it was written from. On a cell without GPRS (no MMSC) the session is
/// still format 10, one octet apart, and reads back as written. The kept session itself (a GPRS cell with the host's
/// internet, so the MMSC) is written as format 15.
#[test]
fn a_format_10_replay_log_reads_and_writes_byte_for_byte() {
    let (header, records) = kept_log();
    assert_eq!(
        decode_replay(LOG_10).expect("format 10 reads"),
        (header.clone(), records.clone())
    );
    let off = no_gprs(&header);
    let log = log_of(&off, &records);
    assert_eq!(log[4..6], 10u16.to_le_bytes());
    assert!(one_octet_apart(&log, LOG_10), "the cell's GPRS alone");
    assert_eq!(decode_replay(&log).unwrap(), (off, records.clone()));
    assert_eq!(log_of(&header, &records)[4..6], 15u16.to_le_bytes());
}

/// Every other format is refused by its number, naming the file: 0 to 9 (no release wrote them) and any past 23. Only
/// the number is judged: the bytes after it are a valid format 10 log.
#[test]
fn every_other_format_is_refused_by_its_number() {
    assert_eq!(Saved::ReplayLog.oldest(), 10);
    let log = |n: u16| {
        let mut b = LOG_10.to_vec();
        b[4..6].copy_from_slice(&n.to_le_bytes());
        decode_replay(&b)
    };
    for n in (0..10).chain([REPLAY_FORMAT + 1, u16::MAX]) {
        assert_eq!(
            log(n),
            Err(ProtoError::Format(Saved::ReplayLog, n)),
            "replay format {n}"
        );
    }
}

/// Refuse a log by its format number, just as a reader of formats 10 to 22 refuses format 23.
#[test]
fn a_refusal_says_why() {
    let say = |s, n| ProtoError::Format(s, n).to_string();
    assert_eq!(
        say(Saved::ReplayLog, 9),
        "the replay log is of format 9, from before the first release; this build reads formats \
         10 to 23"
    );
    assert_eq!(
        say(Saved::ReplayLog, 24),
        "the replay log is of format 24, a newer build's; this build reads formats 10 to 23"
    );
}

/// A session with the operator's streaming server (`--net stream=on` with the internet on a GPRS cell) is written as
/// [`LOG_20`] and reads back as written: options format 8, which is format 7's bytes with one octet more, the
/// server's switch (1) after the cell's internet field. [`LOG_20`] is [`LOG_17`] (the same session without the server)
/// with format number 20, that octet and the headset flag. With the server off, or on where it cannot run (no GPRS, the internet off,
/// the cell off), the log is the format it was, byte for byte, and reads back with the server off.
#[test]
fn a_streaming_session_s_log_is_format_20_byte_for_byte() {
    let (header, records) = stream_log();
    assert_eq!(log_of(&header, &records), LOG_20);
    assert_eq!(
        decode_replay(LOG_20).expect("format 20 reads"),
        (header.clone(), records.clone())
    );
    // The headset flag follows the header, before the first record.
    let mut as_17 = LOG_20.to_vec();
    assert_eq!(as_17.remove(347), 0);
    // The remaining difference from format 17 is the switch in the options and the format number.
    as_17[4..6].copy_from_slice(&17u16.to_le_bytes());
    let at = (0..as_17.len())
        .find(|&k| as_17[..k] == LOG_17[..k] && as_17[k + 1..] == LOG_17[k..])
        .expect("one octet more than format 17");
    assert_eq!((at, as_17[at]), (95, 1), "the switch, after the cell's internet field");
    // the server off: the old format, byte for byte
    let mut off = header.clone();
    off.options.net.cell.stream = false;
    assert_eq!(log_of(&off, &records), LOG_17);
    // on where it cannot run: written as off, the old format, read back off
    for cannot in [
        |c: &mut CellOptions| c.gprs = false,
        |c: &mut CellOptions| c.internet = Internet::Off,
        |c: &mut CellOptions| c.on = false,
    ] {
        let mut on = header.clone();
        cannot(&mut on.options.net.cell);
        let mut written_off = on.clone();
        written_off.options.net.cell.stream = false;
        let log = log_of(&on, &records);
        assert_ne!(log[4..6], 20u16.to_le_bytes());
        assert_eq!(log, log_of(&written_off, &records), "as with the server off");
        let (back, back_records) = decode_replay(&log).unwrap();
        assert!(!back.options.net.cell.stream, "read back off");
        assert_eq!(back_records, records);
    }
    // the operator's own internet carries the server too
    let mut operator = header;
    operator.options.net.cell.internet = Internet::Operator;
    operator.options.net.cell.relay = false;
    let log = log_of(&operator, &records);
    assert_eq!(log[4..6], 20u16.to_le_bytes());
    assert_eq!(decode_replay(&log).unwrap(), (operator, records));
}

/// A log too short for its magic or its format, or of another magic, is refused before its header is read; a log cut
/// short, or with a byte too many, is refused.
#[test]
fn not_a_log_and_a_damaged_file_are_refused() {
    assert_eq!(decode_replay(b"NGR"), Err(ProtoError::Truncated));
    assert_eq!(decode_replay(b"XXXX\x0A\x00"), Err(ProtoError::BadMagic));
    assert_eq!(decode_replay(b"NGRL\x0A"), Err(ProtoError::Truncated));
    assert!(decode_replay(&LOG_10[..LOG_10.len() - 1]).is_err());
    let mut long = LOG_10.to_vec();
    long.push(0);
    assert_eq!(decode_replay(&long), Err(ProtoError::Decode));
}

/// A plug record (an accessory at a connector, by their ids) is written byte for byte as format 10 writes it: the
/// record's step, the command `Plug` (2), the plug's number (`PlugAt::RECORDED`: the charger 0, the headset 1, the SIM
/// card 2) and the action (toggle 0, in 1, out 2). The bytes read back to the ids. A plug with no number in
/// `PlugAt::RECORDED` is not written: its record fails to encode.
#[test]
fn a_plug_is_written_as_format_10_wrote_it() {
    use ngfxe_emu_proto::{PlugAction, PlugAt};
    let plug = |c: &str, a: &str, action| ReplayRecord {
        epoch: 0,
        step: 4_096,
        entry: ReplayEntry::Command(Command::Plug {
            what: PlugAt::new(c, a),
            action,
        }),
    };
    for (record, bytes) in [
        (
            plug("charger-jack", "charger", PlugAction::Toggle),
            [0x00, 0x80, 0x20, 0x00, 0x02, 0x00, 0x00],
        ),
        (
            plug("pop-port", "headset", PlugAction::In),
            [0x00, 0x80, 0x20, 0x00, 0x02, 0x01, 0x01],
        ),
        (
            plug("sim", "sim-card", PlugAction::Out),
            [0x00, 0x80, 0x20, 0x00, 0x02, 0x02, 0x02],
        ),
    ] {
        assert_eq!(encode_replay_record(&record).unwrap(), bytes, "{record:?}");
        let mut log = encode_replay_header(&kept_log().0).unwrap();
        log.extend(bytes);
        assert_eq!(decode_replay(&log).expect("format 10 reads").1, [record]);
    }
    // the charger at the Pop-Port (a cradle's pads) has no recorded number
    assert_eq!(
        encode_replay_record(&plug("pop-port", "charger", PlugAction::In)),
        Err(ProtoError::Encode)
    );
    assert_eq!(PlugAt::new("sim", "sim-card").recorded(), Some(2));
    assert_eq!(PlugAt::new("sim", "charger").recorded(), None);
}

/// A phone brought in another position is written as the command `Pose` (38) with the position's id, behind any header:
/// the log's format does not move.
#[test]
fn a_position_is_written_by_its_id() {
    let record = ReplayRecord {
        epoch: 0,
        step: 4_096,
        entry: ReplayEntry::Command(Command::Pose(PoseId(String::from("closed")))),
    };
    let mut bytes = vec![0x00, 0x80, 0x20, 0x00, 38, 6];
    bytes.extend(b"closed");
    assert_eq!(encode_replay_record(&record).unwrap(), bytes);
    let log = log_of(&no_gprs(&kept_log().0), std::slice::from_ref(&record));
    assert_eq!(log[4..6], 10u16.to_le_bytes(), "the oldest format");
    assert_eq!(decode_replay(&log).expect("format 10 reads").1, [record]);
}

#[test]
fn format_20_needs_a_running_streaming_server() {
    // The format-20 fixture's GPRS and streaming switches. A header claiming a server on a cell
    // without GPRS could not be written back with the same options.
    for at in [82, 95] {
        let mut bytes = LOG_20.to_vec();
        assert_eq!(bytes[at], 1);
        bytes[at] = 0;
        assert_eq!(decode_replay(&bytes), Err(ProtoError::Decode));
    }
}

#[test]
fn a_streaming_log_keeps_the_headset_flag_and_the_records_after_it() {
    use ngfxe_emu_proto::{PlugAction, PlugAt};

    for jack in [false, true] {
        let (mut header, mut records) = stream_log();
        header.headset_jack = jack;
        if jack {
            records.push(ReplayRecord {
                epoch: 2,
                step: 4_096,
                entry: ReplayEntry::Command(Command::Plug {
                    what: PlugAt::new("headset-jack", "headset"),
                    action: PlugAction::In,
                }),
            });
        }
        let mut bytes = encode_replay_header(&header).unwrap();
        assert_eq!(bytes[4..6], 20u16.to_le_bytes());
        assert_eq!(bytes.pop(), Some(u8::from(jack)));
        assert!(decode_replay(&bytes).is_err());
        bytes.push(2);
        assert!(decode_replay(&bytes).is_err());
        assert_eq!(decode_replay(&log_of(&header, &records)).unwrap(), (header, records));
    }
}

#[test]
fn a_dedicated_headset_jack_is_recorded_in_format_19() {
    use ngfxe_emu_proto::{PlugAction, PlugAt};

    let (mut header, _) = kept_log();
    header.headset_jack = true;
    let record = ReplayRecord {
        epoch: 0,
        step: 4_096,
        entry: ReplayEntry::Command(Command::Plug {
            what: PlugAt::new("headset-jack", "headset"),
            action: PlugAction::In,
        }),
    };
    let log = log_of(&header, core::slice::from_ref(&record));
    assert_eq!(log[4..6], 19u16.to_le_bytes());
    assert!(log.ends_with(&[0x00, 0x80, 0x20, 0x00, 0x02, 0x08, 0x01]));
    assert_eq!(decode_replay(&log).unwrap(), (header, vec![record]));
}

#[test]
fn a_usb_cable_is_recorded_in_a_log_that_names_it() {
    use ngfxe_emu_proto::{PlugAction, PlugAt};

    let (mut header, _) = kept_log();
    let record = ReplayRecord {
        epoch: 0,
        step: 4_096,
        entry: ReplayEntry::Command(Command::Plug {
            what: PlugAt::new("pop-port", "usb-cable"),
            action: PlugAction::In,
        }),
    };
    header.options.board.usb_cable = true;
    let log = log_of(&header, core::slice::from_ref(&record));
    assert_eq!(log[4..6], 23u16.to_le_bytes());
    let named = b"\x01\x0fboard.usb-cable\x01\x01";
    let at = log.windows(named.len()).position(|w| w == named);
    assert!(
        at.is_some(),
        "a build that does not know the cable refuses the log by this name"
    );
    assert!(log.ends_with(&[0x00, 0x80, 0x20, 0x00, 0x02, 0x09, 0x01]));
    assert_eq!(decode_replay(&log).unwrap(), (header, vec![record]));
}

/// The stereo headset has the number after the cable's. The phone that takes it takes the cable too, and its log names
/// both, in the names' order.
#[test]
fn a_stereo_headset_is_recorded_in_a_log_that_names_it() {
    use ngfxe_emu_proto::{PlugAction, PlugAt};

    let (mut header, _) = kept_log();
    let records = [PlugAction::In, PlugAction::Out].map(|action| ReplayRecord {
        epoch: 0,
        step: 4_096,
        entry: ReplayEntry::Command(Command::Plug {
            what: PlugAt::new("pop-port", "stereo-headset"),
            action,
        }),
    });
    header.options.board.usb_cable = true;
    header.options.board.stereo_headset = true;
    let log = log_of(&header, &records);
    assert_eq!(log[4..6], 23u16.to_le_bytes());
    let named = b"\x02\x14board.stereo-headset\x01\x01\x0fboard.usb-cable\x01\x01";
    assert!(
        log.windows(named.len()).any(|w| w == named),
        "a build that does not know the headset refuses the log by this name"
    );
    assert!(log.ends_with(&[
        0x00, 0x80, 0x20, 0x00, 0x02, 0x0A, 0x01, 0x00, 0x80, 0x20, 0x00, 0x02, 0x0A, 0x02
    ]));
    assert_eq!(decode_replay(&log).unwrap(), (header, records.to_vec()));
}

/// A session whose phone restarts by its own reset says so in its log, so a replay of it does too; a log from before
/// names nothing, and its replay halts where the session did.
#[test]
fn a_phone_that_restarts_is_recorded_in_a_log_that_names_it() {
    let (mut header, _) = kept_log();
    let before = log_of(&header, &[]);
    assert!(!decode_replay(&before).unwrap().0.options.run.restarts);
    header.options.run.restarts = true;
    let log = log_of(&header, &[]);
    assert_eq!(log[4..6], 23u16.to_le_bytes());
    assert!(log.ends_with(b"\x01\x0crun.restarts\x01\x01"));
    assert_eq!(decode_replay(&log).unwrap(), (header, Vec::new()));
}

/// The internet port's methods and failures and the relay's failures: each variant by its position in postcard and
/// by its name in JSON.
#[test]
fn the_net_words_are_kept_by_position_and_name() {
    fn pin<T: serde::Serialize>(words: &[(T, &str)]) {
        for (i, (w, name)) in words.iter().enumerate() {
            assert_eq!(postcard::to_allocvec(w).unwrap(), [u8::try_from(i).unwrap()], "{name}");
            assert_eq!(serde_json::to_string(w).unwrap(), format!("\"{name}\""));
        }
    }
    pin(&[
        (NetMethod::Get, "Get"),
        (NetMethod::Head, "Head"),
        (NetMethod::Post, "Post"),
    ]);
    pin(&[
        (NetFailure::NoSuchName, "NoSuchName"),
        (NetFailure::Refused, "Refused"),
        (NetFailure::Timeout, "Timeout"),
        (NetFailure::TooLarge, "TooLarge"),
        (NetFailure::Redirects, "Redirects"),
        (NetFailure::Blocked, "Blocked"),
        (NetFailure::Tls, "Tls"),
        (NetFailure::Busy, "Busy"),
        (NetFailure::Off, "Off"),
        (NetFailure::Other, "Other"),
    ]);
    pin(&[
        (RelayFailure::Refused, "Refused"),
        (RelayFailure::Timeout, "Timeout"),
        (RelayFailure::Blocked, "Blocked"),
        (RelayFailure::Limit, "Limit"),
        (RelayFailure::Off, "Off"),
        (RelayFailure::Gone, "Gone"),
        (RelayFailure::Other, "Other"),
    ]);
    let failed = NetOutcome::Failed {
        why: NetFailure::Busy,
        detail: "x".into(),
    };
    assert_eq!(postcard::to_allocvec(&failed).unwrap(), [2, 7, 1, b'x']);
    assert_eq!(
        serde_json::to_string(&failed).unwrap(),
        r#"{"Failed":{"why":"Busy","detail":"x"}}"#
    );
}
