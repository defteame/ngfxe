// SPDX-License-Identifier: MPL-2.0

//! **The `--net` options' words**: the cell's choices that the machine's network takes as they are, and the
//! provisioning format of `--settings-in`, each with its spelling and the table a refusal lists. The protocol carries
//! them (`ngfxe-emu-proto`'s options; serde behind the `serde` feature); the network's models take them typed through
//! `ngfxe-emu-core`, each mapping a choice to its own model type by an exhaustive match where it keeps one.
//!
//! **Order and defaults are part of a saved format**: the options are written by variant index and the network's
//! sections keep some of them, so a variant is only ever appended and a default never changes.

/// The internet through the operator (`--net internet=`), per phone. When on, the operator sends the phone its
/// settings over the air after registration and on demand, and runs its own network for the phone's browser.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Internet {
    /// `off` (the default): no settings over the air; the SGSN refuses a PDP context.
    #[default]
    Off,
    /// `operator`: the operator's network only (settings over the air, its gateway and built-in pages); no fetch
    /// leaves the machine.
    Operator,
    /// `host`: the operator's network, and the internet fetched through this computer.
    Host,
}

impl Internet {
    /// Every choice, in refusal order.
    pub const ALL: [Internet; 3] = [Internet::Off, Internet::Operator, Internet::Host];

    /// Its name in `--net internet=`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Internet::Off => "off",
            Internet::Operator => "operator",
            Internet::Host => "host",
        }
    }

    /// The choice a `--net internet=` value names.
    #[must_use]
    pub fn from_name(s: &str) -> Option<Internet> {
        Internet::ALL.into_iter().find(|i| i.name() == s)
    }
}

/// What the operator's gateway does with a page not its own (`--net content=`), per phone, when the internet is
/// `operator` or `host`. Only the gateway (`ngfxe-ipnet`) reads it; no section keeps it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Content {
    /// `adapted` (the default): HTML rebuilt as markup the phone's browser reads, long pages split, pictures converted
    /// and shrunk.
    #[default]
    Adapted,
    /// `served`: the body and content type as the site served them; the gateway does only what an operator's gateway
    /// did in the phones' day (the WAP protocol itself, such as a WML deck compiled for a WAP 1.x browser).
    Served,
}

impl Content {
    /// Both, in refusal order.
    pub const ALL: [Content; 2] = [Content::Adapted, Content::Served];

    /// Its name in `--net content=`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Content::Adapted => "adapted",
            Content::Served => "served",
        }
    }

    /// The setting a `--net content=` value names.
    #[must_use]
    pub fn from_name(s: &str) -> Option<Content> {
        Content::ALL.into_iter().find(|c| c.name() == s)
    }
}

/// The coding scheme of the PDCH's data blocks (`--net cs=`, 3GPP TS 45.003 §5.1): CS-1 to CS-4.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PdchCoding {
    /// `1`: CS-1 (20 octets of data in a 23-octet block).
    #[default]
    Cs1,
    /// `2`: CS-2 (30 octets of data).
    Cs2,
    /// `3`: CS-3 (36).
    Cs3,
    /// `4`: CS-4 (50, no convolutional code).
    Cs4,
}

impl PdchCoding {
    /// Every scheme, in order.
    pub const ALL: [PdchCoding; 4] = [PdchCoding::Cs1, PdchCoding::Cs2, PdchCoding::Cs3, PdchCoding::Cs4];

    /// Its number in `--net cs=` (1 to 4).
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            PdchCoding::Cs1 => 1,
            PdchCoding::Cs2 => 2,
            PdchCoding::Cs3 => 3,
            PdchCoding::Cs4 => 4,
        }
    }

    /// The scheme `--net cs=` names, 1 to 4.
    #[must_use]
    pub fn from_number(n: i64) -> Option<PdchCoding> {
        PdchCoding::ALL.into_iter().find(|c| i64::from(c.number()) == n)
    }
}

/// How many of the cell's timeslots carry packet data (`--net slots=`), 1 to 4. A phone gets as many of them for its
/// downlink as its multislot class receives on (3GPP TS 45.002 annex B).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PdchSlots {
    /// `1`: one.
    #[default]
    One,
    /// `2`: two.
    Two,
    /// `3`: three.
    Three,
    /// `4`: four.
    Four,
}

impl PdchSlots {
    /// Every count, in order.
    pub const ALL: [PdchSlots; 4] = [PdchSlots::One, PdchSlots::Two, PdchSlots::Three, PdchSlots::Four];

    /// The count (1 to 4).
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            PdchSlots::One => 1,
            PdchSlots::Two => 2,
            PdchSlots::Three => 3,
            PdchSlots::Four => 4,
        }
    }

    /// The count `--net slots=` names, 1 to 4.
    #[must_use]
    pub fn from_number(n: i64) -> Option<PdchSlots> {
        PdchSlots::ALL.into_iter().find(|c| i64::from(c.number()) == n)
    }
}

/// The speech codec the network assigns a call's TCH/F (`--net codec=`; the channel mode, 44.018 §10.5.2.6): full rate
/// (speech full rate version 1, the default), enhanced full rate (version 2) or adaptive multi-rate (version 3) in one
/// codec mode, the only one the assignment's MultiRate configuration names.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SpeechCodec {
    /// `fr`: speech full rate version 1.
    #[default]
    Fr,
    /// `efr`: speech full rate version 2, the enhanced full rate.
    Efr,
    /// `amr12.2`.
    Amr12_2,
    /// `amr10.2`.
    Amr10_2,
    /// `amr7.95`.
    Amr7_95,
    /// `amr7.4`.
    Amr7_4,
    /// `amr6.7`.
    Amr6_7,
    /// `amr5.9`.
    Amr5_9,
    /// `amr5.15`.
    Amr5_15,
    /// `amr4.75`.
    Amr4_75,
}

impl SpeechCodec {
    /// Every codec, in refusal order.
    pub const ALL: [SpeechCodec; 10] = [
        SpeechCodec::Fr,
        SpeechCodec::Efr,
        SpeechCodec::Amr12_2,
        SpeechCodec::Amr10_2,
        SpeechCodec::Amr7_95,
        SpeechCodec::Amr7_4,
        SpeechCodec::Amr6_7,
        SpeechCodec::Amr5_9,
        SpeechCodec::Amr5_15,
        SpeechCodec::Amr4_75,
    ];

    /// Its name in `--net codec=`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            SpeechCodec::Fr => "fr",
            SpeechCodec::Efr => "efr",
            SpeechCodec::Amr12_2 => "amr12.2",
            SpeechCodec::Amr10_2 => "amr10.2",
            SpeechCodec::Amr7_95 => "amr7.95",
            SpeechCodec::Amr7_4 => "amr7.4",
            SpeechCodec::Amr6_7 => "amr6.7",
            SpeechCodec::Amr5_9 => "amr5.9",
            SpeechCodec::Amr5_15 => "amr5.15",
            SpeechCodec::Amr4_75 => "amr4.75",
        }
    }

    /// The codec a `--net codec=` value names.
    #[must_use]
    pub fn from_name(s: &str) -> Option<SpeechCodec> {
        SpeechCodec::ALL.into_iter().find(|c| c.name() == s)
    }
}

/// What the far end says on a call (`--net speech=`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FarSpeech {
    /// `idle`: nothing (the idle speech frame).
    Idle,
    /// `echo`: the phone's own speech, back eight speech frames (160 ms) later.
    Echo,
    /// `seq`: the host's speech frames in order (the 3GPP test sequences as downlink speech), a logged input.
    Sequence,
    /// `number` (the default): what the call's number plays, from the built-in sounds the host gives: 555 0100 the echo
    /// test, 555 0102 music on hold, an emergency call nothing, any other number a contact's tune by its last digit.
    #[default]
    Number,
}

impl FarSpeech {
    /// Every source, in refusal order.
    pub const ALL: [FarSpeech; 4] = [FarSpeech::Number, FarSpeech::Idle, FarSpeech::Echo, FarSpeech::Sequence];

    /// Its name in `--net speech=`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            FarSpeech::Idle => "idle",
            FarSpeech::Echo => "echo",
            FarSpeech::Sequence => "seq",
            FarSpeech::Number => "number",
        }
    }

    /// The source a `--net speech=` value names.
    #[must_use]
    pub fn from_name(s: &str) -> Option<FarSpeech> {
        FarSpeech::ALL.into_iter().find(|f| f.name() == s)
    }
}

/// The provisioning format of `--settings-in STEP:FORMAT`: the network's own, or one named.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SettingsFormat {
    /// The network's own (no FORMAT).
    #[default]
    Network,
    /// `ota`: the Nokia/Ericsson OTA settings format, to port 49999.
    Ota,
    /// `oma`: OMA client provisioning, unauthenticated.
    Oma,
    /// `oma-netwpin`: OMA client provisioning, its MAC keyed by the subscriber's IMSI.
    OmaNetwpin,
    /// `oma-userpin`: OMA client provisioning, its MAC keyed by a PIN the user types.
    OmaUserpin,
    /// `cp-netwpin`: OMA client provisioning in the form phones take (the `oma` forms are the bare document, which no
    /// phone reads), its MAC keyed by the subscriber's IMSI.
    CpNetwpin,
    /// `cp-userpin`: as `cp-netwpin`, its MAC keyed by a PIN the user types.
    CpUserpin,
    /// `cp-mms`: the `cp-netwpin` document plus the MMS application for the operator's MMSC (what the 6220, 3220 and
    /// 5140 save as their multimedia settings).
    CpMms,
    /// `ota-mms`: MMS settings in the OTA settings format, with the operator's MMSC address (what the 6610i and 7250i
    /// save as their multimedia settings).
    OtaMms,
    /// `internet`: the internet settings, in the form the phone takes (the network knows its type).
    Internet,
    /// `mms`: the MMS settings, in the form the phone takes.
    Mms,
    /// `ptt`: the push-to-talk client's settings (a phone with the client, on a network with the service).
    Ptt,
    /// `all`: all the settings the phone takes, as the operator sends them after the first registration.
    All,
    /// `mail`: the settings of the phone's mail program (a phone that takes them, on a network with the mail service).
    Mail,
    /// `sync`: the settings of the phone's Sync program, likewise (on a network with the Sync service).
    Sync,
    /// `ota-sync`: the Sync program's settings in the OTA settings format, to port 49996.
    OtaSync,
}

impl SettingsFormat {
    /// Every format named on the command line, in refusal order.
    pub const NAMED: [SettingsFormat; 15] = [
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

    /// Its name after `--settings-in STEP:` (empty: the network's).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            SettingsFormat::Network => "",
            SettingsFormat::Ota => "ota",
            SettingsFormat::Oma => "oma",
            SettingsFormat::OmaNetwpin => "oma-netwpin",
            SettingsFormat::OmaUserpin => "oma-userpin",
            SettingsFormat::CpNetwpin => "cp-netwpin",
            SettingsFormat::CpUserpin => "cp-userpin",
            SettingsFormat::CpMms => "cp-mms",
            SettingsFormat::OtaMms => "ota-mms",
            SettingsFormat::Internet => "internet",
            SettingsFormat::Mms => "mms",
            SettingsFormat::Ptt => "ptt",
            SettingsFormat::All => "all",
            SettingsFormat::Mail => "mail",
            SettingsFormat::Sync => "sync",
            SettingsFormat::OtaSync => "ota-sync",
        }
    }

    /// Whether it names what the settings carry rather than a form, the network choosing the form
    /// ([`SettingsFormat::Internet`] and the five after it).
    #[must_use]
    pub const fn by_content(self) -> bool {
        matches!(
            self,
            SettingsFormat::Internet
                | SettingsFormat::Mms
                | SettingsFormat::Ptt
                | SettingsFormat::All
                | SettingsFormat::Mail
                | SettingsFormat::Sync
        )
    }

    /// The format a name names; `None` for the empty name (the network's own has no name).
    #[must_use]
    pub fn from_name(s: &str) -> Option<SettingsFormat> {
        SettingsFormat::NAMED.into_iter().find(|f| f.name() == s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name reads back to its choice; only the network's own format has an empty name.
    #[test]
    fn every_name_reads_back() {
        for i in Internet::ALL {
            assert_eq!(Internet::from_name(i.name()), Some(i));
        }
        for c in Content::ALL {
            assert_eq!(Content::from_name(c.name()), Some(c));
        }
        for c in PdchCoding::ALL {
            assert_eq!(PdchCoding::from_number(i64::from(c.number())), Some(c));
        }
        for s in PdchSlots::ALL {
            assert_eq!(PdchSlots::from_number(i64::from(s.number())), Some(s));
        }
        for c in SpeechCodec::ALL {
            assert_eq!(SpeechCodec::from_name(c.name()), Some(c));
        }
        for f in FarSpeech::ALL {
            assert_eq!(FarSpeech::from_name(f.name()), Some(f));
        }
        for f in SettingsFormat::NAMED {
            assert!(!f.name().is_empty());
            assert_eq!(SettingsFormat::from_name(f.name()), Some(f));
        }
        assert_eq!(SettingsFormat::from_name(""), None);
    }
}
