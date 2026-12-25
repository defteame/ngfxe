// SPDX-License-Identifier: MPL-2.0

//! **What a call's far end plays**: the dial plan, by the call's number (the called party of the phone's SETUP, or the
//! caller of a call to it, `Call::peer`), and the built-in sounds the plan names, given by the host (never state).
//!
//! | The number | The far end |
//! |---|---|
//! | its digits end [`ECHO_NUMBER`] | **the echo test**: [`ECHO_CUE`] (two rising tones, one second), then the phone's own speech back [`ECHO_DELAY`] traffic blocks (160 ms) later, as [`ngfxe_bts::speech::Speech::Echo`] returns it |
//! | its digits end [`HOLD_NUMBER`] | **music on hold**: "Scheming Weasel (faster version)", over and over |
//! | the phone's call to [`BUSY_NUMBER`], with the subscriber's services | none: it is busy (cause 17) |
//! | the phone's call to [`MAILBOX_NUMBER`](crate::mailbox::MAILBOX_NUMBER), with the subscriber's services | **the voice mailbox** (`mailbox.rs`), with the frames alone: silence in HLE mode |
//! | an emergency call, or a number with no digit | silence |
//! | any other: its last digit 4 or 9, 5 or 0, 6 or 1, 7 or 2, 8 or 3 | a contact's tune, then [`TUNE_PAUSE_FRAMES`] of quiet, over and over: the project's test patterns "Arpeggio" (9 s), "Glide" (10.5 s), "Keypad tones" (6 s) and "Counting pips" (6.5 s), and "Monkeys Spinning Monkeys" (40 s of it) |
//!
//! **When**: by time alone from the call's activation (`Call::active_at`, saved), at [`FRAMES_PER_S`] frames a second,
//! so a restore resumes the far end with no far-end state saved. Outside an active call, or with `--net speech=idle`,
//! `echo` or `seq`, the plan plays nothing.
//!
//! **Its sounds are asked for ahead** ([`Vnet::far_wants`]), as soon as the call has a number. The host answers at its
//! next stop (the command line's run slice, 2²² steps); asked only at activation, the sound would come later in a
//! continuous run than in one restored at activation.
//!
//! **What reaches the phone**: in LLE mode the burst front end codes the item's **frames** for the call's codec
//! ([`Engine::far_frame`](ngfxe_bts::Engine::far_frame): the full rate's d(0..259); for the enhanced full rate, the
//! preliminary coding of AMR 12.2's 244 bits; AMR 12.2's s(1..244)). Only those three have stored frames; AMR's other
//! modes are silent, with one line a call. In HLE mode the node plays the item's **samples** to the earpiece itself, as
//! the stand-in has no decoder ([`Vnet::far_wants`] with [`FarForm::Pcm`]).

use alloc::vec::Vec;

use ngfxe_emu_core::surface::SoundContent;
use ngfxe_gsm::coding::bits_of_octets;
use ngfxe_gsm::coding::tch_afs::Mode;
use ngfxe_gsm::coding::tch_fs::efr;
use ngfxe_sounds::{Codec as Stored, Item};

use crate::{Call, CallState, Effects, Vnet, vout};
use ngfxe_bts::FarFrame;
use ngfxe_bts::speech::{
    Codec, ECHO_CUE, ECHO_CUE_FRAMES, ECHO_DELAY, FRAME_BITS, FRAMES_PER_S, FarForm, IDLE, Plan, Speech,
};

/// The quiet after a contact's tune before it comes again: 2 s.
pub const TUNE_PAUSE_FRAMES: u32 = 100;

/// **\[S\]** The echo test's number: a call whose number's digits end so (`5550100`, `+15550100`) is the echo test. A
/// number reserved for fiction (NANP 555-01xx). The app's *From the phone* names it (`gen ts`).
pub const ECHO_NUMBER: &str = "5550100";

/// **\[S\]** Music on hold's number, matched as [`ECHO_NUMBER`] is.
pub const HOLD_NUMBER: &str = "5550102";

/// **\[S\]** A number that is always busy, matched as [`ECHO_NUMBER`] is, with the subscriber's services: what a phone's
/// automatic redial needs.
pub const BUSY_NUMBER: &str = "5550104";

/// Whether the digits of `peer` (NUL-terminated, as in `Call::peer`) end with `number`.
pub(crate) fn is_number(peer: &[u8], number: &str) -> bool {
    let digits: Vec<u8> = ngfxe_gsm::ie::cstr(peer)
        .iter()
        .copied()
        .filter(u8::is_ascii_digit)
        .collect();
    digits.ends_with(number.as_bytes())
}

/// What the far end of a call to or from `peer` (NUL-terminated, as in `Call::peer`) plays.
#[must_use]
pub fn plan(peer: &[u8]) -> Plan {
    let peer = ngfxe_gsm::ie::cstr(peer);
    if peer == b"emergency" {
        return Plan::Silent;
    }
    let digits: Vec<u8> = peer.iter().copied().filter(u8::is_ascii_digit).collect();
    let Some(&last) = digits.last() else {
        return Plan::Silent;
    };
    if digits.ends_with(ECHO_NUMBER.as_bytes()) {
        return Plan::Echo;
    }
    if digits.ends_with(HOLD_NUMBER.as_bytes()) {
        return Plan::Item {
            item: &ngfxe_sounds::CALLS_SCHEMING_WEASEL_FASTER,
            pause: 0,
        };
    }
    let item = match last {
        b'4' | b'9' => &ngfxe_sounds::CALLS_ARPEGGIO,
        b'5' | b'0' => &ngfxe_sounds::CALLS_GLIDE,
        b'6' | b'1' => &ngfxe_sounds::CALLS_KEYPAD_TONES,
        b'7' | b'2' => &ngfxe_sounds::CALLS_COUNTING_PIPS,
        _ => &ngfxe_sounds::CALLS_MONKEYS_SPINNING_MONKEYS,
    };
    Plan::Item {
        item,
        pause: TUNE_PAUSE_FRAMES,
    }
}

/// The stored frames a call's codec takes: the full rate's own; AMR 12.2's for the enhanced full rate and for AMR 12.2;
/// none for AMR's other modes.
#[must_use]
pub const fn stored(codec: Codec) -> Option<Stored> {
    match codec {
        Codec::Fr => Some(Stored::Fr),
        Codec::Efr | Codec::Amr(Mode::Afs12_2) => Some(Stored::Amr12_2),
        Codec::Amr(_) => None,
    }
}

/// The SHA-256 of `item` in `form`.
fn sha_of(item: &Item, form: FarForm) -> Option<[u8; 32]> {
    match form {
        FarForm::Frames(c) => item.frames_of(stored(c)?).map(|f| f.sha256),
        FarForm::Pcm => item.form(8_000, 1).map(|f| f.sha256),
    }
}

/// The far end's sounds as the host gave them (never state).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FarSounds {
    /// The far end's source (`--net speech=`): a build fact.
    pub speech: Speech,
    given: Vec<([u8; 32], SoundContent)>,
    /// The call (by `active_at`) already told its codec has no frames: once a call.
    said_for: Option<u64>,
}

impl FarSounds {
    /// The far end set to `speech`, given nothing.
    #[must_use]
    pub const fn new(speech: Speech) -> FarSounds {
        FarSounds {
            speech,
            given: Vec::new(),
            said_for: None,
        }
    }

    fn content(&self, sha: &[u8; 32]) -> Option<&SoundContent> {
        self.given.iter().find(|(s, _)| s == sha).map(|(_, c)| c)
    }

    /// Pushes onto `out` the sounds given.
    pub(crate) fn names(&self, out: &mut Vec<[u8; 32]>) {
        out.extend(self.given.iter().map(|(s, _)| *s));
    }
}

impl Vnet {
    /// The far end's plan now: the number's while the call is active and the far end goes by the number
    /// (`--net speech=number`, the default); `None` otherwise, and while the phone has the call on hold.
    #[must_use]
    pub fn far_plan(&self) -> Option<Plan> {
        (self.far.speech == Speech::Number && self.call.state == CallState::Active && !self.call_held()).then(|| {
            match self.mailbox_on(&self.call) {
                Some(_) => Plan::Silent, // its messages, by `Vnet::far_frame`
                None => plan(&self.call.peer),
            }
        })
    }

    /// The far end's plan for asking its sounds ahead: the number's from the page or the phone's SETUP on, while the
    /// far end goes by the number; `None` with no call, one with no number, or one being cleared.
    #[must_use]
    fn far_plan_ahead(&self, call: &Call) -> Option<Plan> {
        let set_up = matches!(
            call.state,
            CallState::MtPaging
                | CallState::MtPresent
                | CallState::MtConfirmed
                | CallState::MtReceived
                | CallState::MoProceeding
                | CallState::MoDelivered
                | CallState::ConnectInd
                | CallState::Active
        );
        (self.far.speech == Speech::Number && set_up).then(|| plan(&call.peer))
    }

    /// The far end's frame index: frames since the call became active, at the network's clock.
    #[must_use]
    pub(crate) fn far_index(&self) -> u64 {
        let ticks = self.now.saturating_sub(self.call.active_at);
        u64::try_from(u128::from(ticks) * u128::from(FRAMES_PER_S) / u128::from(self.machine_hz.max(1)))
            .unwrap_or(u64::MAX)
    }

    /// Pushes onto `out` the built-in sounds the far end's plan needs in `form` (the item, or the echo's cue) that the
    /// host has not given, then those the streaming server's clip lacks once the phone has asked the server anything
    /// (its frames in the mode the PDCH's scheme carries, whatever `form`: `crate::stream`).
    pub fn far_wants(&self, form: FarForm, out: &mut Vec<[u8; 32]>) {
        let mut want = |item: &Item| {
            if let Some(sha) = sha_of(item, form)
                && self.far.content(&sha).is_none()
                && !out.contains(&sha)
            {
                out.push(sha);
            }
        };
        for call in core::iter::once(&self.call).chain(self.other_call()) {
            match (self.far_plan_ahead(call), self.mailbox_on(call)) {
                (Some(_), Some(mailbox)) => mailbox.sounds().for_each(&mut want),
                (Some(Plan::Item { item, .. }), None) => want(item),
                (Some(Plan::Echo), None) => want(ECHO_CUE),
                _ => {}
            }
        }
        if let Some(st) = self.user_plane.ip.stream()
            && st.wanted()
        {
            for (k, sha) in crate::stream::wants(self.pdch_cs).into_iter().enumerate() {
                if let Some(sha) = sha
                    && !st.clip.given(k)
                    && !out.contains(&sha)
                {
                    out.push(sha);
                }
            }
        }
    }

    /// The host's answer to a want of [`Vnet::far_wants`]: `content` is the sound `sha256`. A pattern of the streaming
    /// server's clip goes to the server too, its bits in the server's order.
    pub fn far_give(&mut self, sha256: [u8; 32], content: &SoundContent) {
        if self.far.content(&sha256).is_none() {
            self.far.given.push((sha256, content.clone()));
        }
        let (_, stored, afs) = crate::stream::mode_for(self.pdch_cs);
        if let SoundContent::Frames(bytes) = content
            && let Some(k) = crate::stream::wants(self.pdch_cs)
                .iter()
                .position(|w| *w == Some(sha256))
            && let Some(st) = self.user_plane.ip.stream_mut()
            && !st.clip.given(k)
            && let Some(frames) = crate::stream::rtp_frames(bytes, stored, afs)
        {
            st.clip.give(k, frames);
        }
    }

    /// The content given as `sha256`, if it was.
    #[must_use]
    pub fn far_content(&self, sha256: &[u8; 32]) -> Option<&SoundContent> {
        self.far.content(sha256)
    }

    /// Prints, as the call becomes active, what the far end plays (nothing for a silent one).
    pub(crate) fn far_say(&self, fx: &mut Effects) {
        if let Some(mailbox) = self.mailbox_on(&self.call) {
            return vout!(self, fx, "NET  the far end: the voice mailbox, {}", mailbox.words());
        }
        match self.far_plan() {
            Some(Plan::Echo) => vout!(
                self,
                fx,
                "NET  the far end: the echo test -- a cue, then the phone's own sound back {} ms later",
                u64::from(ECHO_DELAY) * 1000 / FRAMES_PER_S
            ),
            Some(Plan::Item { item, pause }) => vout!(
                self,
                fx,
                "NET  the far end plays \"{}\" ({}), over and over{}",
                item.title,
                item.author,
                Apart(pause)
            ),
            Some(Plan::Silent) | None => {}
        }
    }

    /// The far end's next downlink speech frame in LLE mode for `codec`: the item's frame in its loop, the echo test's
    /// cue then the echo, or the idle frame (also before the host gives the sound). A codec with no stored frames gets
    /// one host line a call.
    pub(crate) fn far_frame(&mut self, fx: &mut Effects, codec: Codec) -> FarFrame {
        let Some(plan) = self.far_plan() else {
            return FarFrame::Idle;
        };
        let k = self.far_index();
        let mailbox = self.mailbox_on(&self.call).map(|m| m.plays(k));
        let (item, at) = match plan {
            _ if let Some(now) = mailbox => match now {
                Some(now) => now,
                None => return FarFrame::Idle,
            },
            Plan::Silent => return FarFrame::Idle,
            Plan::Echo if k >= u64::from(ECHO_CUE_FRAMES) => return FarFrame::Echo,
            Plan::Echo => (ECHO_CUE, k),
            Plan::Item { item, pause } => {
                let n = item.frames.first().map_or(0, |f| f.count);
                let period = u64::from(n) + u64::from(pause);
                (item, if period == 0 { 0 } else { k % period })
            }
        };
        let Some(s) = stored(codec) else {
            if self.far.said_for != Some(self.call.active_at) {
                self.far.said_for = Some(self.call.active_at);
                vout!(
                    self,
                    fx,
                    "NET  the far end: no built-in frames for this codec (the full rate, EFR and AMR 12.2 have them): \
                     it is silent"
                );
            }
            return FarFrame::Idle;
        };
        let Some(sha) = item.frames_of(s).map(|f| f.sha256) else {
            return FarFrame::Idle;
        };
        let Some(SoundContent::Frames(bytes)) = self.far.content(&sha) else {
            return FarFrame::Idle;
        };
        let oct = s.octets();
        let Some(raw) = usize::try_from(at).ok().and_then(|i| bytes.get(i * oct..(i + 1) * oct)) else {
            return FarFrame::Idle;
        };
        let mut f = IDLE;
        match codec {
            Codec::Fr => bits_of_octets(raw, &mut f),
            Codec::Efr => {
                let mut sbits = [0u8; efr::S_BITS];
                bits_of_octets(raw, &mut sbits);
                f = efr::d_of_w(&efr::w_of_s(&sbits));
            }
            Codec::Amr(_) => bits_of_octets(raw, &mut f[..s.bits()]),
        }
        debug_assert_eq!(f.len(), FRAME_BITS);
        FarFrame::Frame(f)
    }
}

/// The quiet between an item's plays as text (`, 2 s apart`; nothing for none).
struct Apart(u32);

impl core::fmt::Display for Apart {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 == 0 {
            return Ok(());
        }
        let ms = u64::from(self.0) * 1000 / FRAMES_PER_S;
        if ms.is_multiple_of(1000) {
            write!(f, ", {} s apart", ms / 1000)
        } else {
            write!(f, ", {ms} ms apart")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NetConfig;

    fn number(s: &str) -> [u8; 34] {
        let mut b = [0u8; 34];
        b[..s.len()].copy_from_slice(s.as_bytes());
        b
    }

    #[test]
    fn the_dial_plan_goes_by_the_special_numbers_then_the_last_digit() {
        assert_eq!(plan(&number("5550100")), Plan::Echo);
        assert_eq!(plan(&number("+15550100")), Plan::Echo);
        assert!(matches!(plan(&number("5550102")), Plan::Item { pause: 0, .. }));
        assert_eq!(plan(&number("emergency")), Plan::Silent);
        assert_eq!(plan(&number("")), Plan::Silent);
        let tune = |s: &str| match plan(&number(s)) {
            Plan::Item { item, pause } => {
                assert_eq!(pause, TUNE_PAUSE_FRAMES);
                item.id
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(tune("5551234"), "calls/arpeggio");
        assert_eq!(tune("5550199"), "calls/arpeggio");
        assert_eq!(tune("+15550123"), "calls/monkeys-spinning-monkeys");
        assert_eq!(tune("5550101"), "calls/keypad-tones");
        assert_eq!(tune("5550105"), "calls/glide");
        assert_eq!(tune("5550107"), "calls/counting-pips");
        match plan(&number("5550102")) {
            Plan::Item { item, .. } => assert_eq!(item.id, "calls/scheming-weasel-faster"),
            other => panic!("{other:?}"),
        }
        // every number's far end is one of the set's call items, with the frames LLE mode sends
        for d in b'0'..=b'9' {
            let n = [b'5', b'5', b'5', b'1', b'2', b'3', d];
            match plan(&number(core::str::from_utf8(&n).unwrap())) {
                Plan::Item { item, .. } => {
                    assert!(item.id.starts_with("calls/"), "{}", item.id);
                    assert!(item.frames_of(Stored::Fr).is_some() && item.frames_of(Stored::Amr12_2).is_some());
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// The far end's sounds are asked for as soon as the call has a number, so a continuous run hears the far end as
    /// one restored at activation does. Nothing is asked with no call, no number or a call being cleared; the plan
    /// plays only once the call is active.
    #[test]
    fn the_far_end_s_sounds_are_asked_for_as_soon_as_the_call_has_a_number() {
        use crate::{Call, VnetCell};
        let peer = |s: &str| {
            let mut b = [0u8; ngfxe_gsm::sms::ADDR_MAX + 2];
            b[..s.len()].copy_from_slice(s.as_bytes());
            b
        };
        let mut v = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
        let monkeys = match plan(&number("+15550123")) {
            Plan::Item { item, .. } => item,
            other => panic!("{other:?}"),
        };
        let pcm = sha_of(monkeys, FarForm::Pcm).expect("the item's 8 kHz samples");
        let frames = sha_of(monkeys, FarForm::Frames(Codec::Fr)).expect("the item's full-rate frames");
        let wants = |v: &Vnet, form| {
            let mut out = Vec::new();
            v.far_wants(form, &mut out);
            out
        };
        for (state, mt) in [
            (CallState::MtPaging, true),
            (CallState::MtPresent, true),
            (CallState::MtConfirmed, true),
            (CallState::MtReceived, true),
            (CallState::MoProceeding, false),
            (CallState::MoDelivered, false),
            (CallState::ConnectInd, true),
            (CallState::Active, true),
        ] {
            v.call = Call {
                state,
                mt,
                peer: peer("+15550123"),
                ..Call::default()
            };
            assert_eq!(wants(&v, FarForm::Pcm), [pcm], "{state:?}: the stand-in's samples");
            assert_eq!(
                wants(&v, FarForm::Frames(Codec::Fr)),
                [frames],
                "{state:?}: LLE mode's frames"
            );
            assert_eq!(
                v.far_plan().is_some(),
                state == CallState::Active,
                "{state:?}: it plays once active"
            );
        }
        // the echo test asks for its cue ahead too
        v.call.state = CallState::MtReceived;
        v.call.peer = peer("5550100");
        assert_eq!(
            wants(&v, FarForm::Pcm),
            [sha_of(ECHO_CUE, FarForm::Pcm).expect("the cue")]
        );
        // no call, a call with no number yet, a call being cleared, an emergency call: nothing
        for (state, who) in [
            (CallState::Null, "+15550123"),
            (CallState::MoInitiated, ""),
            (CallState::Disconnect, "+15550123"),
            (CallState::Release, "+15550123"),
            (CallState::MoProceeding, "emergency"),
        ] {
            v.call.state = state;
            v.call.peer = peer(who);
            assert!(wants(&v, FarForm::Pcm).is_empty(), "{state:?} {who}");
        }
        // given once, asked no more
        v.call.state = CallState::MtReceived;
        v.call.peer = peer("+15550123");
        v.far_give(pcm, &SoundContent::Pcm(alloc::vec![0i16; 8].into()));
        assert!(wants(&v, FarForm::Pcm).is_empty(), "given: asked no more");
        // with the far end set otherwise, nothing
        let mut idle = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
        idle.far.speech = Speech::Idle;
        idle.call = v.call;
        assert!(wants(&idle, FarForm::Frames(Codec::Fr)).is_empty());
    }

    #[test]
    fn the_codecs_take_the_stored_frames_they_can() {
        assert_eq!(stored(Codec::Fr), Some(Stored::Fr));
        assert_eq!(stored(Codec::Efr), Some(Stored::Amr12_2));
        assert_eq!(stored(Codec::Amr(Mode::Afs12_2)), Some(Stored::Amr12_2));
        assert_eq!(stored(Codec::Amr(Mode::Afs5_9)), None);
    }
}
