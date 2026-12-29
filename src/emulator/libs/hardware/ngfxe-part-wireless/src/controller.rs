// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth controller behind a module's own host interface: what the phone's stack sends as commands and data is
//! done here, and the events and data for it wait here for the module to hand on. Every module's transport (registers
//! on a serial bus, a UART's framing) is its own; behind it all controllers do the same.
//!
//! What it is \[C:doc: the Bluetooth Core Specification 1.1, part H:1, for every command and event and their order\]:
//! searches, names, up to [`LINKS`] links with their data, authentication and pairing, sniff mode, the roles, and flow
//! control both ways. The other device is a station on the air ([`ngfxe_bluetooth::air`]), which reaches it as a stream
//! of frames ([`Controller::air_in`], [`Controller::air_out`]); with nobody there a search ends after its length and a
//! call after its timeout, as in an empty room.
//!
//! What it is not: a radio. There is no hopping and no lost packet, a packet takes its time on the air and is there
//! ([`air::air_us`]); a pairing crosses as its outcome (the two codes are compared, the key is a number the answering
//! side makes) with none of the radio's key mathematics, and encryption is a flag \[S\]. A voice link is up or down
//! ([`Controller::voice`]); its sound is the module's, whose voice pins it is on, and never here \[S\].
//!
//! The commands known are the ones a phone's stack was read to send \[C:fw: `bt.prt` of the 7610's 7.0642.0 and the
//! 6600's 5.53.0, and the 6230's 05.50\]. Any other is answered "Unknown HCI Command" and counted.
//!
//! Its state is saved with the module's, whose section it lies in. Time is the node's step.

mod links;
mod ring;

use ngfxe_bluetooth::air::{self, Address, Body, EVERYONE, FRAME_MAX, Frame};
use ngfxe_bluetooth::hci::{INQUIRY_UNIT_US, NAME_LEN, SCAN_INQUIRY, SCAN_PAGE, SLOT_US, error, event, kind, op};
use ngfxe_emu_state::Visit;

use links::Link;
pub use ring::Ring;

/// The links it keeps at once: a piconet's \[C:doc: part B, 1\].
pub const LINKS: usize = 7;

/// Nothing is taken from the air while the queue to the phone has less room than this: a packet of data, and the answer
/// to a command beside it.
const RESERVE: usize = 750;
/// The queue of the phone's data: the most packets any of the modules has room for.
const OUT: usize = 3456;
/// The queue to the phone, the reserve in it.
const TO_PHONE: usize = 1280;
/// The queue to the air.
const TO_AIR: usize = 768;
/// The phone's data waits while the queue to the air has less room than this: its frame, and what is said beside it.
const DATA_ROOM: usize = 600;
/// The devices one search tells apart.
const FOUND: usize = 16;
/// The most codes a search is listened for with.
const CODES: usize = 2;

/// What a module is: facts of its own, none the controller's to choose.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct ControllerConfig {
    /// The node's steps a second.
    pub step_hz: u64,
    /// The module's address, the LAP's low byte first.
    pub address: Address,
    /// Read Buffer Size's answer: ACL data length, SCO data length, ACL packets, SCO packets.
    pub buffers: (u16, u8, u16, u16),
    /// Read Local Version Information's answer.
    pub version: [u8; 8],
    /// Read Local Supported Features' answer.
    pub features: [u8; 8],
    /// Whether the end of a search carries the number of its answers after its status, as the event's older form does.
    /// The phone's stack is written for one form alone: the 6600's and the 7610's take a second byte for an error of the
    /// packet and drop what the search found \[C:fw: 5.53.0 `0x50484954`, 4.0421.4 `0x5082DA18`\], the 6230's overruns a
    /// heap block without it \[C:run: 05.50\].
    pub counts_answers: bool,
}

/// The settings a command writes and another reads back, and nothing else here looks at but those named below: the
/// reading command (the writing one is the next), and the default \[C:doc: part H:1, 4.7 and 6\].
const SETTINGS: [(u16, &[u8]); 14] = [
    (op::READ_ACCEPT_TIMEOUT, &[0xA0, 0x1F]),
    (op::READ_PAGE_TIMEOUT, &[0x00, 0x20]),
    (op::READ_CLASS_OF_DEVICE, &[0, 0, 0]),
    (op::READ_SCAN_ENABLE, &[0]),
    (op::READ_PIN_TYPE, &[0]),
    (op::READ_PAGE_SCAN_ACTIVITY, &[0x00, 0x08, 0x12, 0x00]),
    (op::READ_INQUIRY_SCAN_ACTIVITY, &[0x00, 0x08, 0x12, 0x00]),
    (op::READ_AUTHENTICATION, &[0]),
    (op::READ_ENCRYPTION_MODE, &[0]),
    (op::READ_VOICE_SETTING, &[0x60, 0x00]),
    (op::READ_BROADCASTS, &[1]),
    (op::READ_HOLD_ACTIVITY, &[0]),
    (op::READ_PAGE_SCAN_PERIOD, &[0]),
    (op::READ_PAGE_SCAN_MODE, &[0]),
];
/// The settings' bytes.
const SETTINGS_LEN: usize = 25;
/// Where the connection accept timeout lies among them.
const ACCEPT_TIMEOUT: usize = 0;
/// Where the page timeout does.
const PAGE_TIMEOUT: usize = 2;
/// Where the class of device does.
const CLASS: usize = 4;
/// Where the scans enabled do.
const SCAN: usize = 7;

/// The settings at their defaults.
const DEFAULTS: [u8; SETTINGS_LEN] = {
    let mut out = [0; SETTINGS_LEN];
    let (mut i, mut at) = (0, 0);
    while i < SETTINGS.len() {
        let mut k = 0;
        while k < SETTINGS[i].1.len() {
            out[at] = SETTINGS[i].1[k];
            at += 1;
            k += 1;
        }
        i += 1;
    }
    assert!(at == SETTINGS_LEN, "SETTINGS_LEN is the settings' length");
    out
};

/// The controller.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Controller {
    /// The node's steps a second.
    #[fact("the node's steps a second")]
    step_hz: u64,
    /// The module's address: its own, or the one the phone gave it.
    #[state]
    address: [u8; 6],
    /// Read Buffer Size's answer.
    #[skip(wiring)]
    buffers: (u16, u8, u16, u16),
    /// Read Local Version Information's.
    #[skip(wiring)]
    version: [u8; 8],
    /// Read Local Supported Features'.
    #[skip(wiring)]
    features: [u8; 8],
    /// A search's end carries the number of its answers.
    #[skip(wiring)]
    counts_answers: bool,
    /// The settings ([`SETTINGS`]).
    #[state]
    settings: [u8; SETTINGS_LEN],
    /// The phone's name, NUL-padded.
    #[state]
    name: [u8; NAME_LEN],
    /// The access codes it is listened for with, and how many.
    #[state]
    codes: [[u8; 3]; CODES],
    /// How many.
    #[state]
    codes_n: u8,
    /// The phone counts the ACL packets it takes, and how many it has room for.
    #[state]
    host_counts: bool,
    /// How many it has room for.
    #[state]
    host_room: u16,
    /// The search under way ends here; 0 when none is.
    #[state]
    inquiry_end: u64,
    /// It asks the air again here.
    #[state]
    inquiry_again: u64,
    /// Its access code.
    #[state]
    inquiry_code: [u8; 3],
    /// The answers it may still bring; 0: any number.
    #[state]
    inquiry_left: u8,
    /// The devices it has named.
    #[state]
    found: [[u8; 6]; FOUND],
    /// How many.
    #[state]
    found_n: u8,
    /// The question for a device's name ends here; 0 when none is under way.
    #[state]
    name_end: u64,
    /// Whose name.
    #[state]
    name_of: [u8; 6],
    /// The links.
    #[state]
    links: [Link; LINKS],
    /// The phone's data on its way to the air: handle, flag and bytes.
    #[state]
    out: Ring<OUT>,
    /// The packet at its front is on the air until here; 0 when none is.
    #[state]
    out_at: u64,
    /// The packets for the phone.
    #[state]
    to_phone: Ring<TO_PHONE>,
    /// The frames for the air, a stream.
    #[state]
    to_air: Ring<TO_AIR>,
    /// The frame that comes from the air.
    #[state]
    heard: [u8; FRAME_MAX],
    /// Its bytes so far.
    #[state]
    heard_n: u16,
    /// Keys made for pairings.
    #[state]
    keys: u32,
    /// Commands answered "Unknown HCI Command".
    #[state]
    pub n_unknown: u64,
    /// Packets dropped: cut short, of a type no phone sends, for a link that is not there, or with no room for them.
    #[state]
    pub n_dropped: u64,
}

impl Controller {
    /// The controller of the module `c` at power-on.
    ///
    /// # Panics
    ///
    /// When the module's buffers are more than the controller holds: a mistake in the module's own numbers.
    #[must_use]
    pub const fn new(c: ControllerConfig) -> Controller {
        assert!(c.buffers.0 as usize <= air::DATA_MAX, "an ACL packet is one frame");
        assert!(
            (c.buffers.0 as usize + 4) * c.buffers.2 as usize <= OUT,
            "they fit its queue"
        );
        Controller {
            step_hz: c.step_hz,
            address: c.address,
            buffers: c.buffers,
            version: c.version,
            features: c.features,
            counts_answers: c.counts_answers,
            settings: DEFAULTS,
            name: [0; NAME_LEN],
            codes: [[0x33, 0x8B, 0x9E], [0; 3]],
            codes_n: 1,
            host_counts: false,
            host_room: 0,
            inquiry_end: 0,
            inquiry_again: 0,
            inquiry_code: [0; 3],
            inquiry_left: 0,
            found: [[0; 6]; FOUND],
            found_n: 0,
            name_end: 0,
            name_of: [0; 6],
            links: [Link::NONE; LINKS],
            out: Ring::new(),
            out_at: 0,
            to_phone: Ring::new(),
            to_air: Ring::new(),
            heard: [0; FRAME_MAX],
            heard_n: 0,
            keys: 0,
            n_unknown: 0,
            n_dropped: 0,
        }
    }

    /// The module's address, the LAP's low byte first, for a module that learns it from the phone. A reset keeps it.
    pub const fn set_address(&mut self, address: Address) {
        self.address = address;
    }

    /// The class of device it answers a search with, low byte first, for a module that learns it from the phone by
    /// another way than the command. A reset puts it back to 0.
    pub const fn set_class(&mut self, class: [u8; 3]) {
        self.settings[CLASS] = class[0];
        self.settings[CLASS + 1] = class[1];
        self.settings[CLASS + 2] = class[2];
    }

    /// Everything afresh but the address, the counts and the frame that is coming from the air: the phone's reset, or the
    /// module's own. The stations its links were with hear of it.
    pub fn reset(&mut self) {
        let (unknown, dropped, keys) = (self.n_unknown, self.n_dropped, self.keys);
        let (heard, heard_n) = (self.heard, self.heard_n);
        let linked = self.links.iter().any(|l| !l.is_free());
        *self = Controller::new(ControllerConfig {
            step_hz: self.step_hz,
            address: self.address,
            buffers: self.buffers,
            version: self.version,
            features: self.features,
            counts_answers: self.counts_answers,
        });
        (self.n_unknown, self.n_dropped, self.keys) = (unknown, dropped, keys);
        (self.heard, self.heard_n) = (heard, heard_n);
        if linked {
            self.say(EVERYONE, Body::Hello);
        }
    }

    // --- what the module and the node ask ---------------------------------------------------------------------------

    /// The scans the phone last enabled: bit 0 seen by a search, bit 1 can be connected to.
    #[must_use]
    pub const fn scan_enable(&self) -> u8 {
        self.settings[SCAN]
    }

    /// The name the phone last wrote, to its first NUL.
    #[must_use]
    pub fn local_name(&self) -> &[u8] {
        let n = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        &self.name[..n]
    }

    /// Whether something is under way that the air's other side is part of: a search, a name asked for, a link.
    #[must_use]
    pub fn active(&self) -> bool {
        self.inquiry_end != 0 || self.name_end != 0 || self.links.iter().any(|l| !l.is_free())
    }

    /// Whether the phone is on the air: it can be found or connected to, looks for others, or has said something there
    /// that nobody has heard yet. Before that nobody else can know of it.
    #[must_use]
    pub fn on_air(&self) -> bool {
        self.scan_enable() != 0 || !self.to_air.is_empty() || self.active()
    }

    /// Whether a voice link is up: the module's voice pins carry its sound both ways.
    #[must_use]
    pub fn voice(&self) -> bool {
        self.links.iter().any(Link::has_voice)
    }

    /// The length of the next packet for the phone, its type counted; 0 when there is none.
    #[must_use]
    pub fn next_len(&self) -> usize {
        self.to_phone.packet_len()
    }

    /// The next packet for the phone into `out`, whole, as the UART transport has it: its type first. Returns its
    /// length, 0 when there is none.
    pub fn to_host(&mut self, out: &mut [u8]) -> usize {
        self.to_phone.take_packet(out)
    }

    /// A packet of the module's own for the phone, its type first, behind those that wait.
    pub fn tell(&mut self, packet: &[u8]) {
        self.hand(&[packet]);
    }

    /// Bytes from the air. Returns how many it took: at most to the end of one frame, and none while that frame waits
    /// for room; the rest is offered again.
    pub fn air_in(&mut self, bytes: &[u8]) -> usize {
        let mut took = 0;
        for &b in bytes {
            if self.heard_whole() {
                break;
            }
            self.heard_n = air::hear(&mut self.heard, usize::from(self.heard_n), b) as u16;
            took += 1;
        }
        took
    }

    /// Whether a frame from the air waits for room, and [`Controller::air_in`] takes nothing.
    #[must_use]
    pub fn air_waits(&self) -> bool {
        self.heard_whole()
    }

    /// Bytes for the air into `out`; how many. Who takes some takes them all, so nobody is left with half a frame.
    pub fn air_out(&mut self, out: &mut [u8]) -> usize {
        self.to_air.take(out)
    }

    /// The next step [`Controller::advance`] has work at: `u64::MAX` when only the phone or the air can move it on, 0
    /// when it has work at once.
    #[must_use]
    pub fn due(&self) -> u64 {
        if self.heard_whole() && self.may_hear() {
            return 0;
        }
        let out = if self.to_air.room() >= DATA_ROOM {
            self.out_at
        } else {
            0
        };
        let mut at = u64::MAX;
        for t in [self.inquiry_end, self.inquiry_again, self.name_end, out] {
            if t != 0 && t < at {
                at = t;
            }
        }
        (0..LINKS).fold(at, |at, i| at.min(self.link_due(i)))
    }

    /// The changes due by `now`.
    pub fn advance(&mut self, now: u64) {
        if self.heard_whole() && self.may_hear() {
            let (b, n) = (self.heard, usize::from(self.heard_n));
            self.heard_n = 0;
            if let Some(f) = air::read(&b[..n]) {
                self.hear(&f, now);
            }
        }
        if self.out_at != 0 && now >= self.out_at && self.to_air.room() >= DATA_ROOM {
            self.sent(now);
        }
        if self.inquiry_end != 0 && now >= self.inquiry_end {
            self.inquiry_over();
        } else if self.inquiry_again != 0 && now >= self.inquiry_again {
            self.inquiry_again = now + self.steps(air::INQUIRY_AGAIN_US);
            self.say(EVERYONE, Body::Inquiry(self.inquiry_code));
        }
        if self.name_end != 0 && now >= self.name_end {
            self.name_end = 0;
            let of = self.name_of;
            self.event(
                event::REMOTE_NAME_COMPLETE,
                &[&[error::PAGE_TIMEOUT], &of, &[0; NAME_LEN]],
            );
        }
        self.links_advance(now);
    }

    // --- small helpers ----------------------------------------------------------------------------------------------

    /// `us` microseconds in steps, at least one.
    const fn steps(&self, us: u64) -> u64 {
        crate::steps(us, self.step_hz)
    }

    /// The timeout kept at `at` among the settings, in steps; a zero is the longest.
    fn timeout(&self, at: usize) -> u64 {
        let slots = u16::from_le_bytes([self.settings[at], self.settings[at + 1]]);
        self.steps(if slots == 0 { 0x1_0000 } else { u64::from(slots) } * SLOT_US)
    }

    /// Whether a whole frame from the air is there.
    fn heard_whole(&self) -> bool {
        let n = usize::from(self.heard_n);
        air::length(&self.heard[..n]) == Some(n)
    }

    /// Whether a frame may be taken from the air: the phone's queue has room, and for data the phone has too.
    fn may_hear(&self) -> bool {
        let data = matches!(
            air::read(&self.heard[..usize::from(self.heard_n)]),
            Some(Frame {
                body: Body::Data { .. },
                ..
            })
        );
        let taken: u16 = self.links.iter().map(|l| l.with_phone).sum();
        self.to_phone.room() >= RESERVE && !(data && self.host_counts && taken >= self.host_room)
    }

    /// A frame for the air. Where nobody takes them they pile up: then the old ones go.
    fn say(&mut self, to: Address, body: Body<'_>) {
        let from = self.address;
        let bytes = Frame { to, from, body }.write();
        if !self.to_air.put(&bytes) {
            self.to_air.clear();
            self.to_air.put(&bytes);
            self.n_dropped += 1;
        }
    }

    /// A packet for the phone.
    fn hand(&mut self, parts: &[&[u8]]) {
        if !self.to_phone.put_packet(parts) {
            self.n_dropped += 1;
        }
    }

    /// The event `code` with `parts` as its parameters.
    fn event(&mut self, code: u8, parts: &[&[u8]]) {
        let n: usize = parts.iter().map(|p| p.len()).sum();
        let head = [kind::EVENT, code, n as u8];
        let mut all: [&[u8]; 6] = [&[]; 6];
        all[0] = &head;
        for (at, p) in all[1..].iter_mut().zip(parts) {
            *at = p;
        }
        self.hand(&all);
    }

    /// Command Complete for `opcode`, one more command allowed, with what it returns, the status first.
    fn complete(&mut self, opcode: u16, ret: &[&[u8]]) {
        let [l, h] = opcode.to_le_bytes();
        let head = [1, l, h];
        let mut all: [&[u8]; 5] = [&[]; 5];
        all[0] = &head;
        for (at, p) in all[1..].iter_mut().zip(ret) {
            *at = p;
        }
        self.event(event::COMMAND_COMPLETE, &all);
    }

    /// Command Status for `opcode`, one more command allowed.
    fn status(&mut self, opcode: u16, status: u8) {
        let [l, h] = opcode.to_le_bytes();
        self.event(event::COMMAND_STATUS, &[&[status, 1, l, h]]);
    }

    /// The search ends.
    fn inquiry_over(&mut self) {
        (self.inquiry_end, self.inquiry_again) = (0, 0);
        let all = [error::NONE, self.found_n];
        self.event(
            event::INQUIRY_COMPLETE,
            &[&all[..if self.counts_answers { 2 } else { 1 }]],
        );
    }

    // --- from the phone ---------------------------------------------------------------------------------------------

    /// One whole packet from the phone as the UART transport has it, its type first.
    pub fn from_host(&mut self, packet: &[u8], now: u64) {
        match *packet {
            [kind::COMMAND, l, h, n, ref params @ ..] if params.len() >= usize::from(n) => {
                self.command(u16::from_le_bytes([l, h]), &params[..usize::from(n)], now);
            }
            [kind::ACL, h0, h1, l0, l1, ref data @ ..] => {
                let n = usize::from(u16::from_le_bytes([l0, l1]));
                let handle = u16::from_le_bytes([h0, h1]);
                match data.get(..n) {
                    Some(data) if n <= usize::from(self.buffers.0) => self.data(handle, data, now),
                    _ => self.n_dropped += 1,
                }
            }
            _ => self.n_dropped += 1,
        }
    }

    /// The setting read by `opcode` (or written, `opcode` less one), as its place.
    fn setting(opcode: u16) -> Option<core::ops::Range<usize>> {
        let mut at = 0;
        for (read, default) in SETTINGS {
            if read == opcode {
                return Some(at..at + default.len());
            }
            at += default.len();
        }
        None
    }

    /// A command.
    fn command(&mut self, opcode: u16, params: &[u8], now: u64) {
        const OK: &[u8] = &[error::NONE];
        let at = |i: usize| params.get(i).copied().unwrap_or(0);
        let word = |i: usize| u16::from_le_bytes([at(i), at(i + 1)]);
        let address = core::array::from_fn(at);
        if let Some(r) = Controller::setting(opcode) {
            let v = self.settings;
            return self.complete(opcode, &[OK, &v[r]]);
        }
        if let Some(r) = Controller::setting(opcode.wrapping_sub(1)) {
            for (i, x) in self.settings[r].iter_mut().enumerate() {
                *x = at(i);
            }
            return self.complete(opcode, &[OK]);
        }
        match opcode {
            op::RESET => {
                self.reset();
                self.complete(opcode, &[OK]);
            }
            op::READ_BD_ADDR => {
                let a = self.address;
                self.complete(opcode, &[OK, &a]);
            }
            op::READ_BUFFER_SIZE => {
                let (acl, sco, acl_n, sco_n) = self.buffers;
                let n = [acl_n.to_le_bytes(), sco_n.to_le_bytes()];
                self.complete(opcode, &[OK, &acl.to_le_bytes(), &[sco], n.as_flattened()]);
            }
            op::READ_LOCAL_VERSION => {
                let v = self.version;
                self.complete(opcode, &[OK, &v]);
            }
            op::READ_LOCAL_FEATURES => {
                let v = self.features;
                self.complete(opcode, &[OK, &v]);
            }
            // North America, Europe and the rest: the 79 channels [C:doc: part H:1, 4.8.4]
            op::READ_COUNTRY_CODE => self.complete(opcode, &[OK, &[0]]),
            op::HOST_FLOW_CONTROL => {
                self.host_counts = at(0) & 1 != 0;
                self.complete(opcode, &[OK]);
            }
            op::HOST_BUFFER_SIZE => {
                self.host_room = word(3);
                self.complete(opcode, &[OK]);
            }
            op::HOST_COMPLETED => {
                for i in 0..usize::from(at(0)) {
                    let n = word(3 + 4 * i);
                    if let Some(l) = self.link_of(word(1 + 4 * i)) {
                        l.with_phone = l.with_phone.saturating_sub(n);
                    }
                }
            }
            op::WRITE_LOCAL_NAME => {
                let n = params.len().min(NAME_LEN);
                self.name = [0; NAME_LEN];
                self.name[..n].copy_from_slice(&params[..n]);
                self.complete(opcode, &[OK]);
            }
            op::READ_LOCAL_NAME => {
                let v = self.name;
                self.complete(opcode, &[OK, &v]);
            }
            op::READ_IAC_COUNT => self.complete(opcode, &[OK, &[CODES as u8]]),
            op::READ_CURRENT_IAC_LAP => {
                let c = self.codes;
                let n = usize::from(self.codes_n).min(CODES);
                self.complete(opcode, &[OK, &[n as u8], c[..n].as_flattened()]);
            }
            op::WRITE_CURRENT_IAC_LAP => {
                let n = usize::from(at(0)).min(CODES);
                self.codes_n = n as u8;
                for (i, c) in self.codes.iter_mut().enumerate().take(n) {
                    *c = core::array::from_fn(|k| at(1 + 3 * i + k));
                }
                self.complete(opcode, &[OK]);
            }
            op::INQUIRY => {
                if self.inquiry_end != 0 {
                    return self.status(opcode, error::DISALLOWED);
                }
                self.inquiry_code = [at(0), at(1), at(2)];
                self.inquiry_left = at(4);
                self.found_n = 0;
                self.inquiry_end = now + self.steps(u64::from(at(3).max(1)) * INQUIRY_UNIT_US);
                self.inquiry_again = now + self.steps(air::INQUIRY_AGAIN_US);
                self.status(opcode, error::NONE);
                self.say(EVERYONE, Body::Inquiry(self.inquiry_code));
            }
            op::INQUIRY_CANCEL => {
                (self.inquiry_end, self.inquiry_again) = (0, 0);
                self.complete(opcode, &[OK]);
            }
            op::REMOTE_NAME => {
                if self.name_end != 0 {
                    return self.status(opcode, error::DISALLOWED);
                }
                self.name_of = address;
                self.name_end = now + self.timeout(PAGE_TIMEOUT);
                self.status(opcode, error::NONE);
                self.say(address, Body::NameAsk);
            }
            _ => self.link_command(opcode, params, now),
        }
    }

    /// A command no controller here knows.
    fn unknown(&mut self, opcode: u16) {
        self.n_unknown += 1;
        self.complete(opcode, &[&[error::UNKNOWN_COMMAND]]);
    }

    // --- from the air -----------------------------------------------------------------------------------------------

    /// A frame from the air.
    fn hear(&mut self, f: &Frame<'_>, now: u64) {
        if (f.to != self.address && f.to != EVERYONE) || f.from == self.address {
            return;
        }
        match f.body {
            Body::Inquiry(code) => {
                let known = self.codes[..usize::from(self.codes_n).min(CODES)].contains(&code);
                if self.scan_enable() & SCAN_INQUIRY != 0 && known {
                    self.say(f.from, Body::Found(self.class()));
                }
            }
            Body::Found(class) => self.found(f.from, class),
            Body::NameAsk => {
                if self.scan_enable() & SCAN_PAGE != 0 || self.link_with(f.from).is_some() {
                    let name = self.name;
                    let n = self.local_name().len();
                    self.say(f.from, Body::Name(&name[..n]));
                }
            }
            Body::Name(name) => {
                if self.name_end != 0 && self.name_of == f.from {
                    self.name_end = 0;
                    let rest = [0; NAME_LEN];
                    let rest = &rest[name.len().min(NAME_LEN)..];
                    self.event(event::REMOTE_NAME_COMPLETE, &[&[error::NONE], &f.from, name, rest]);
                }
            }
            Body::Hello => {
                if self.name_end != 0 && self.name_of == f.from {
                    self.say(f.from, Body::NameAsk);
                }
                self.link_hears(f, now);
            }
            _ => self.link_hears(f, now),
        }
    }

    /// The phone's class of device, low byte first.
    #[must_use]
    pub const fn class(&self) -> [u8; 3] {
        [self.settings[CLASS], self.settings[CLASS + 1], self.settings[CLASS + 2]]
    }

    /// A device answers the search: named to the phone once.
    fn found(&mut self, from: Address, class: [u8; 3]) {
        let n = usize::from(self.found_n);
        if self.inquiry_end == 0 || n == FOUND || self.found[..n].contains(&from) {
            return;
        }
        self.found[n] = from;
        self.found_n += 1;
        // one answer: its page scan repetition mode R1, the mandatory page scan, no clock offset known [S]
        self.event(event::INQUIRY_RESULT, &[&[1], &from, &[1, 0, 0], &class, &[0, 0]]);
        if self.inquiry_left != 0 {
            self.inquiry_left -= 1;
            if self.inquiry_left == 0 {
                self.inquiry_over();
            }
        }
    }
}
