// SPDX-License-Identifier: MPL-2.0

//! Commands, events and the replay log survive encoding and decoding unchanged for seeded values of every type and
//! variant (`testing`); no input makes a decoder panic; the PCM header keeps its fixed layout; the options' names and
//! numbers read back as the command line spells them.

use std::collections::BTreeSet;

use ngfxe_emu_proto::api::{Command, Event, ReplayRecord};
use ngfxe_emu_proto::options::{DspChoice, PdchCoding, PdchSlots, SpeechCodec};
use ngfxe_emu_proto::testing::{
    COMMAND_VARIANTS, EVENT_VARIANTS, G, command, command_variant, event, event_variant, header, options, record,
};
use ngfxe_emu_proto::{
    HostPath, PcmHeader, ProtoError, REPLAY_FORMAT, REPLAY_MAGIC, ReplayHeader, SessionOptions, decode_replay,
    decode_value, encode_replay_header, encode_replay_record, encode_value,
};
use proptest::prelude::*;

/// Every variant of [`Command`] and [`Event`] is drawn within 512 seeds, as many as a proptest run sees. A new
/// variant must be numbered in the generator to compile, and drawn there to pass.
#[test]
fn every_variant_is_drawn() {
    let mut commands = BTreeSet::new();
    let mut events = BTreeSet::new();
    for seed in 0..512 {
        let mut g = G::new(seed);
        commands.insert(command_variant(&command(&mut g)));
        events.insert(event_variant(&event(&mut g)));
    }
    assert_eq!(commands, (0..COMMAND_VARIANTS).collect(), "the commands drawn");
    assert_eq!(events, (0..EVENT_VARIANTS).collect(), "the events drawn");
}

/// A replay log's header holding `options` and nothing else.
fn holding(options: SessionOptions) -> ReplayHeader {
    ReplayHeader {
        headset_jack: false,
        options,
        start_media: Vec::new(),
        rtc: None,
        blobs: Vec::new(),
        machine_behaviour: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn values_round_trip(seed in any::<u64>()) {
        let mut g = G::new(seed);
        let c = command(&mut g);
        prop_assert_eq!(decode_value::<Command>(&encode_value(&c).unwrap()).unwrap(), c);
        let e = event(&mut g);
        prop_assert_eq!(decode_value::<Event>(&encode_value(&e).unwrap()).unwrap(), e);
    }

    #[test]
    fn options_are_canonical(seed in any::<u64>()) {
        let o = options(&mut G::new(seed));
        let a = encode_replay_header(&holding(o.clone())).unwrap();
        prop_assert_eq!(decode_replay(&a).unwrap().0.options, o.clone());
        // one option set, one header: the same value encodes the same, a changed value differently
        prop_assert_eq!(&encode_replay_header(&holding(o.clone())).unwrap(), &a);
        let mut p = o;
        p.run.steps = p.run.steps.wrapping_add(1);
        prop_assert_ne!(encode_replay_header(&holding(p)).unwrap(), a);
    }

    #[test]
    fn the_replay_log_round_trips(seed in any::<u64>()) {
        let mut g = G::new(seed);
        let h = header(&mut g);
        let recs: Vec<ReplayRecord> = g.vec(6, record);
        let mut log = encode_replay_header(&h).unwrap();
        for r in &recs {
            log.extend(encode_replay_record(r).unwrap());
        }
        let (h2, r2) = decode_replay(&log).unwrap();
        prop_assert_eq!(h2, h);
        prop_assert_eq!(&r2, &recs);
        // a log cut inside its last record is refused, never shortened silently
        if !recs.is_empty() {
            let last = encode_replay_record(recs.last().unwrap()).unwrap();
            if last.len() > 1 {
                prop_assert!(decode_replay(&log[..log.len() - 1]).is_err());
            }
        }
    }

    #[test]
    fn decoders_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = decode_value::<Command>(&bytes);
        let _ = decode_value::<Event>(&bytes);
        let _ = decode_replay(&bytes);
        let _ = PcmHeader::parse(&bytes);
        let mut tagged = vec![0x11];
        tagged.extend_from_slice(&bytes);
        let _ = PcmHeader::parse(&tagged);
        let mut log = REPLAY_MAGIC.to_vec();
        log.extend_from_slice(&REPLAY_FORMAT.to_le_bytes());
        log.extend_from_slice(&bytes);
        let _ = decode_replay(&log);
    }

    #[test]
    fn pcm_round_trips(seed in any::<u64>()) {
        let mut g = G::new(seed);
        let p = PcmHeader { channels: 1 + g.n(2) as u8, rate: 1 + g.u() as u32 % 96_000, first: g.u() };
        let n = g.n(40) as usize * usize::from(p.channels);
        let samples: Vec<i16> = (0..n).map(|_| g.u() as i16).collect();
        let m = p.message(&samples);
        let (back, s) = PcmHeader::parse(&m).unwrap();
        prop_assert_eq!(back, p);
        prop_assert_eq!(s.iter().collect::<Vec<_>>(), samples);
    }
}

#[test]
fn the_pcm_header_layout_is_fixed() {
    let h = PcmHeader {
        channels: 1,
        rate: 16_000,
        first: 48_000,
    };
    let m = h.message(&[0, 1, -1, i16::MAX, i16::MIN]);
    assert_eq!(m.len(), 16 + 10);
    assert_eq!(
        &m[..16],
        &[0x11, 1, 0, 0, 0x80, 0x3E, 0, 0, 0x80, 0xBB, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(PcmHeader::parse(&m[..m.len() - 1]).unwrap_err(), ProtoError::Truncated);
    let stereo = PcmHeader { channels: 2, ..h };
    assert_eq!(
        PcmHeader::parse(&stereo.message(&[1, 2, 3])).unwrap_err(),
        ProtoError::Truncated,
        "a partial frame of channels"
    );
}

/// `--dsp`'s default is the HLE, and each choice names itself as the command line spells it.
#[test]
fn the_dsp_choice_defaults_to_the_hle() {
    assert_eq!(SessionOptions::default().machine.dsp, DspChoice::Hle);
    let names: Vec<&str> = [
        DspChoice::Hle,
        DspChoice::Lle,
        DspChoice::Shadow,
        DspChoice::Null,
        DspChoice::Replay(HostPath(String::from("t.mdit"))),
    ]
    .iter()
    .map(DspChoice::name)
    .collect();
    assert_eq!(names, ["hle", "lle", "shadow", "null", "replay"]);
}

/// Every codec's name reads back as itself; an unknown one reads as none; the default is the full rate.
#[test]
fn the_codecs_names() {
    for c in SpeechCodec::ALL {
        assert_eq!(SpeechCodec::from_name(c.name()), Some(c));
    }
    assert_eq!(SpeechCodec::default(), SpeechCodec::Fr);
    assert_eq!(SpeechCodec::from_name("amr"), None);
    assert_eq!(SpeechCodec::from_name("EFR"), None);
}

/// Every scheme's number reads back as itself; 0, 5 and a negative number read as none; the default is CS-1.
#[test]
fn the_schemes_numbers() {
    for (i, c) in PdchCoding::ALL.into_iter().enumerate() {
        assert_eq!(usize::from(c.number()), i + 1);
        assert_eq!(PdchCoding::from_number(i64::from(c.number())), Some(c));
    }
    assert_eq!(PdchCoding::default(), PdchCoding::Cs1);
    for n in [0, 5, -1, 256 + 1] {
        assert_eq!(PdchCoding::from_number(n), None, "{n}");
    }
}

/// Every count of timeslots reads back as itself; 0, 5 and a negative number read as none; the default is one.
#[test]
fn the_timeslots_numbers() {
    for (i, c) in PdchSlots::ALL.into_iter().enumerate() {
        assert_eq!(usize::from(c.number()), i + 1);
        assert_eq!(PdchSlots::from_number(i64::from(c.number())), Some(c));
    }
    assert_eq!(PdchSlots::default(), PdchSlots::One);
    for n in [0, 5, -1, 256 + 1] {
        assert_eq!(PdchSlots::from_number(n), None, "{n}");
    }
}
