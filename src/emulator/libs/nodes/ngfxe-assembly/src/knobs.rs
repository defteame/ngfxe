// SPDX-License-Identifier: MPL-2.0

//! Parts of the UPP node's options (`UppOptions`, re-exported in `crate::config`) built from the session's plain values
//! (`docs/architecture/overview.md#generic-machine-rule`), and the panel catalogue `--lcd` is judged against. Needs
//! `node-upp`.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::net_options::{Content, FarSpeech, Internet, PdchCoding, PdchSlots, SpeechCodec};
use ngfxe_mdi::mdit;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_part_mem::nor::NorJedec;
use ngfxe_pmic_uem::RtcState;
use ngfxe_vnet::{AirConfig, Codec, Cs, Speech, VnetCell};

/// The `--dsp replay:FILE` setup: the file's transcript (`ngfxe_mdi::mdit`), replayed into the mailbox.
///
/// # Errors
///
/// The file's refusal.
pub fn replay_setup(bytes: &[u8]) -> Result<DspSetup, String> {
    mdit::decode(bytes)
        .map(|(_, t)| DspSetup::Replay(t))
        .map_err(|e| format!("{e}"))
}

/// The cell fields a host sets (`--net`'s keys).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellFields<'a> {
    /// `arfcn`.
    pub arfcn: u16,
    /// `bsic`.
    pub bsic: u8,
    /// `plmn`'s MCC.
    pub mcc: u16,
    /// `plmn`'s MNC.
    pub mnc: u16,
    /// The MNC was written with three digits.
    pub mnc3: bool,
    /// `lac`.
    pub lac: u16,
    /// `ci`.
    pub ci: u16,
    /// `rxlev`, dBm.
    pub rxlev_dbm: i32,
    /// `name`.
    pub name: &'a str,
    /// `short`.
    pub short_name: &'a str,
    /// `answer`, ms.
    pub answer_ms: u32,
    /// `gprs`.
    pub gprs: bool,
    /// `rac`.
    pub rac: u8,
    /// `internet`: the internet through the operator.
    pub internet: Internet,
    /// `content`: what the operator's gateway does with a page.
    pub content: Content,
    /// `poc`: the operator's push-to-talk service (needs `internet`).
    pub poc: bool,
    /// `relay`: the phone's own internet connections, through the host (needs `internet`).
    pub relay: bool,
    /// `stream`: the operator's streaming server (needs `internet` on a GPRS cell).
    pub stream: bool,
    /// `services`: the subscriber's services (call divert, call waiting, call barring, service codes).
    pub services: bool,
    /// `broadcast`: cell broadcast.
    pub broadcast: bool,
    /// `mail`: the operator's mail service (needs `internet` on a GPRS cell).
    pub mail: bool,
    /// `sync`: the operator's Sync service (needs the same).
    pub sync: bool,
    /// `time`: MM INFORMATION carries the network's time.
    pub time: bool,
    /// `clock`: the network's clock as the run begins (a boot, or a snapshot restored), seconds after 2000-01-01 00:00
    /// UTC; none: the cell's epoch at tick 0.
    pub start: Option<u64>,
    /// `zone`: the network's local time zone, quarter hours east of UTC.
    pub zone_q: i8,
    /// `dst`: the hours of daylight saving the zone holds.
    pub dst: u8,
    /// `settings`: the operator sends its settings by itself after the phone first registers (needs `internet`).
    pub settings: bool,
}

/// The default cell with `--net`'s keys applied. Names are copied over the default's bytes as `strcpy` would: a name
/// given twice leaves the first's bytes past the second's NUL, which the options keep no trace of.
#[must_use]
pub fn vnet_cell(f: &CellFields<'_>) -> VnetCell {
    let mut c = VnetCell {
        arfcn: f.arfcn,
        bsic: f.bsic,
        mcc: f.mcc,
        mnc: f.mnc,
        mnc3: f.mnc3,
        lac: f.lac,
        ci: f.ci,
        rxlev_dbm: f.rxlev_dbm,
        answer_ms: f.answer_ms,
        gprs: f.gprs,
        rac: f.rac,
        internet: f.internet,
        content: f.content,
        poc: f.poc,
        relay: f.relay,
        stream: f.stream,
        services: f.services,
        broadcast: f.broadcast,
        mail: f.mail,
        sync: f.sync,
        time: f.time,
        zone_q: f.zone_q,
        dst: f.dst,
        settings: f.settings,
        ..VnetCell::default()
    };
    if let Some(s) = f.start {
        c.start = s;
        c.start_given = true;
    }
    c.set_names(f.name, f.short_name);
    c
}

/// The air between cell and handset (`--net ber= seed= speech= codec= cs= slots=`) for LLE mode's burst-level network
/// (`ngfxe_node_upp::lle::air::CellAir`), noise floor always on. HLE mode reads only `speech`.
#[must_use]
pub fn air_config(
    ber_ppm: u32,
    seed: u32,
    speech: FarSpeech,
    codec: SpeechCodec,
    cs: PdchCoding,
    slots: PdchSlots,
) -> AirConfig {
    AirConfig {
        ber_ppm,
        seed: u64::from(seed),
        speech: Speech::from(speech),
        codec: Codec::from(codec),
        noise_floor: true,
        cs: Cs::from(cs),
        pdchs: slots.number(),
    }
}

/// The RTC's backup domain from its four values.
#[must_use]
pub const fn rtc_state(seconds: u64, mar: u8, har: u8, cal: u8) -> RtcState {
    RtcState { seconds, mar, har, cal }
}

/// A JEDEC triple as the NOR answers it: the low 16 bits of each `--flash-id` value.
#[must_use]
pub const fn nor_jedec(mfr: u32, dev: u32, ext: u32) -> NorJedec {
    NorJedec {
        mfr: mfr as u16,
        dev: dev as u16,
        ext: ext as u16,
    }
}

/// The display model's panel catalogue, in its order: what `--lcd` takes and lists when it refuses.
pub fn panel_catalogue() -> impl Iterator<Item = &'static str> {
    ngfxe_part_display::panel::PANELS.iter().map(|p| p.name)
}

#[cfg(test)]
mod air_tests {
    use super::*;

    /// The bytes before the NUL.
    fn text(buf: &[u8]) -> &[u8] {
        &buf[..buf.iter().position(|&b| b == 0).unwrap_or(buf.len())]
    }

    /// Names go over the default's as `strcpy` would: the default's own names change nothing, a shorter name keeps the
    /// default's tail past its NUL, and a too-long name is cut to leave room for the NUL.
    #[test]
    fn a_cells_names_go_over_the_defaults() {
        fn fields<'a>(d: &VnetCell, name: &'a str, short_name: &'a str) -> CellFields<'a> {
            CellFields {
                arfcn: d.arfcn,
                bsic: d.bsic,
                mcc: d.mcc,
                mnc: d.mnc,
                mnc3: d.mnc3,
                lac: d.lac,
                ci: d.ci,
                rxlev_dbm: d.rxlev_dbm,
                name,
                short_name,
                answer_ms: d.answer_ms,
                gprs: d.gprs,
                rac: d.rac,
                internet: d.internet,
                content: d.content,
                poc: d.poc,
                relay: d.relay,
                stream: d.stream,
                mail: d.mail,
                sync: d.sync,
                settings: d.settings,
                services: d.services,
                broadcast: d.broadcast,
                time: d.time,
                start: None,
                zone_q: d.zone_q,
                dst: d.dst,
            }
        }
        let d = VnetCell::default();
        let (long, short) = (
            core::str::from_utf8(text(&d.name_long)).unwrap(),
            core::str::from_utf8(text(&d.name_short)).unwrap(),
        );
        assert_eq!(vnet_cell(&fields(&d, long, short)), d, "the default's own names");
        let far = vnet_cell(&fields(&d, "Far", "F"));
        assert_eq!((text(&far.name_long), text(&far.name_short)), (&b"Far"[..], &b"F"[..]));
        assert_eq!(
            far.name_long[4..],
            d.name_long[4..],
            "the tail past the NUL is the default's"
        );
        assert_eq!(far.name_short[2..], d.name_short[2..]);
        let cut = vnet_cell(&fields(
            &d,
            "a network whose name is longer than its buffer",
            "sixteen letters!",
        ));
        assert_eq!(text(&cut.name_long), &b"a network whose name is longer "[..]);
        assert_eq!(text(&cut.name_short), &b"sixteen letters"[..]);
    }

    /// `--net cs=`, `codec=`, `slots=` and `speech=` reach the air settings.
    #[test]
    fn the_coding_scheme_reaches_the_air() {
        for (n, cs) in [
            (PdchCoding::Cs1, Cs::Cs1),
            (PdchCoding::Cs2, Cs::Cs2),
            (PdchCoding::Cs3, Cs::Cs3),
            (PdchCoding::Cs4, Cs::Cs4),
        ] {
            assert_eq!(
                air_config(0, 0, FarSpeech::Idle, SpeechCodec::Fr, n, PdchSlots::One).cs,
                cs,
                "{n:?}"
            );
        }
        let a = air_config(
            46_000,
            7,
            FarSpeech::Echo,
            SpeechCodec::Efr,
            PdchCoding::Cs1,
            PdchSlots::Three,
        );
        assert_eq!(
            a,
            AirConfig {
                ber_ppm: 46_000,
                seed: 7,
                speech: Speech::Echo,
                codec: Codec::Efr,
                pdchs: 3,
                ..AirConfig::default()
            }
        );
        assert_eq!(
            air_config(
                0,
                0,
                FarSpeech::Idle,
                SpeechCodec::Amr5_9,
                PdchCoding::Cs3,
                PdchSlots::One
            )
            .cs,
            Cs::Cs3
        );
    }
}
