// SPDX-License-Identifier: MPL-2.0

//! A phone in the apps' own driver (`ngfxe_app_driver::driver::Phone`) with their PC near it or not, and what its run
//! leaves: the state and the record. The PC is there from the phone's start and opens a link by itself once the phone
//! can be met on it, so a phone whose infrared and Bluetooth are off has the same run with it and without.

use std::time::Duration;

use ngfxe_app_driver::driver::{
    FrameHeader, Given, Host, Job, Launch, Next, PageEvent, PcIn, PcOut, Persist, Phone, Ports,
};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::common::{HostPath, LinkId, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions, SnapshotPoint};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::trial::{Checks, Failed};

use crate::fail;

/// What a phone runs from: its die, the memories beside it by their slots, and the DSP it runs on.
#[derive(Clone)]
pub struct Media {
    /// The die.
    pub die: Vec<u8>,
    /// The other memories.
    pub beside: Vec<(MediaSlot, Vec<u8>)>,
    /// The DSP: an image's own where the stand-in does not run it.
    pub dsp: DspChoice,
}

impl From<Vec<u8>> for Media {
    /// A phone with nothing beside its die, on the DSP it starts with by itself.
    fn from(die: Vec<u8>) -> Media {
        Media {
            die,
            beside: Vec::new(),
            dsp: DspChoice::default(),
        }
    }
}

/// The driver's host: a wall clock, the PC's module if one is near, and what the phone's run leaves.
#[derive(Default)]
pub struct Desk {
    wall: u64,
    pc: Option<PcModule>,
    /// The links the PC said it is there on.
    pub there: Vec<bool>,
    /// The run's record: its options and commands.
    pub record: Vec<u8>,
    /// The state at its end.
    pub snapshot: Vec<u8>,
}

impl Host for Desk {
    fn wall_us(&self) -> u64 {
        self.wall
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _: PageEvent) {}
    fn frame(&mut self, _: &FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16], _: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        match job {
            Job::ReplayOpen { header: b, .. } | Job::Replay(b) => self.record.extend(b),
            Job::Write { bytes, .. } => self.snapshot = bytes,
            _ => {}
        }
    }
    fn download(&mut self, _: &str, _: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
    fn pc(&mut self, x: &PcIn) -> Option<PcOut> {
        let pc = self.pc.as_mut()?;
        if let Some(s) = &x.service {
            pc.lent(s);
        }
        let exchanged = pc.exchange(Duration::from_nanos(x.guest_ns), x.steps, &x.links, x.card);
        self.there = exchanged.there.to_vec();
        let busy = pc.busy();
        Some(PcOut {
            exchanged,
            busy,
            late: false,
        })
    }
}

/// How the driver is to open the phone on `media`: from its start, to be saved at the step `steps`, or from the state
/// `from`.
fn launch(media: Media, from: Option<Vec<u8>>, steps: u64) -> Box<Launch> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    options.machine.dsp = media.dsp;
    if from.is_some() {
        options.snapshots.restore = Some(HostPath(String::from("on.snap")));
    } else {
        options.snapshots.at = vec![SnapshotPoint { event: None, at: steps }];
        options.snapshots.out = Some(HostPath(String::from("end.snap")));
    }
    Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(media.die)),
            media: media.beside.into_iter().map(|(slot, b)| (slot, Ok(b))).collect(),
            restore: from.map(Ok),
            ..SessionInputs::default()
        },
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
        as_kept: true,
        replay: Some(String::from("run.replay")),
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: Ports::default(),
    })
}

/// The driver's phone, open.
fn opened(launch: Box<Launch>, h: &mut Desk) -> Result<Box<Phone<TcpEndpoint>>, Failed> {
    Phone::open(*launch, h)
        .map(Box::new)
        .map_err(|e| fail(format!("the driver's phone: {e:?}")))
}

/// The phone on `media` run for `steps`, with the PC near or not: from its start, and saved at the last of them, or from
/// the state `from`. What it leaves, and which of its infrared and Bluetooth links are open.
///
/// # Errors
///
/// It does not open, or stops.
pub fn run(media: Media, from: Option<Vec<u8>>, near: bool, steps: u64) -> Result<(Box<Desk>, [bool; 2]), Failed> {
    let mut h = Box::<Desk>::default();
    let mut p = opened(launch(media, from, steps), &mut h)?;
    p.command(PhoneCmd::FullSpeed(true), &mut *h);
    if near {
        h.pc = Some(PcModule::new(&p.pc_ident()));
        p.pc_wake();
    }
    let end = p.session().steps() + steps;
    while p.session().steps() <= end {
        match p.step(&mut *h) {
            Next::Sleep(us) => h.wall += us,
            Next::Yield => h.wall += 1_000,
            Next::Wait => return Err(fail("the driver's phone stopped")),
        }
    }
    let open = [LinkId::IR, LinkId::BT].map(|l| p.session().link_open(l));
    Ok((h, open))
}

/// Holds that a start of the phone on `media`, `steps` long, is the same with the PC near and without it, byte for byte,
/// its state and its record alike, with the PC `there` by its cable, its infrared, its Bluetooth and its USB cable and no link
/// open.
///
/// # Errors
///
/// It is not, or one of the two runs does not come to its end.
pub fn nothing_moves(c: &mut Checks, media: &Media, there: [bool; 4], steps: u64) -> Result<(), Failed> {
    let (with, open) = run(media.clone(), None, true, steps)?;
    let (without, _) = run(media.clone(), None, false, steps)?;
    c.eq("the PC is there, by its links", &with.there[..], &there[..])?;
    c.eq("neither link is open", open, [false, false])?;
    let of = |d: &Desk| (sha256_hex(&d.snapshot).to_string(), sha256_hex(&d.record).to_string());
    c.ok(
        &format!(
            "a state of {} bytes, a record of {}",
            with.snapshot.len(),
            with.record.len()
        ),
        !with.record.is_empty() && !with.snapshot.is_empty(),
    )?;
    c.eq(
        "the same state and the same record with it and without",
        of(&with),
        of(&without),
    )
}
