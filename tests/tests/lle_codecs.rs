// SPDX-License-Identifier: MPL-2.0

//! A call's speech through the DSP's own decoders, held bit for bit to the standards' test sequences (firmware trials
//! on the tested builds' dies; each a loud skip without its die or its oracle). The default tier plays each codec's
//! first sequence on one build of each DSP program, RM-37 03.10 and RH-20 04.08 (the AMR only in MR122, on RH-20
//! 04.08); `--ignored` plays every sequence on the tested builds.
//!
//! The machine is `lle_ladder`'s (`Rig::on_air`, LLE mode's timing `UPP8M`), with the host's frames as the far end's
//! speech (`--net speech=seq`): a call for the phone, answered with Send ([`CALL_AT`], [`ANSWER_AT`]). Once the call is
//! active, the sequence's frames go into the far end ([`ngfxe_bts::speech::FarEnd::push`]) a few at a time. The network
//! codes each as a TCH/FS frame (45.003 §3.1) on the TCH/F downlink, where the DSP decodes it.
//!
//! The decoder's output is read through `DebugPort` at two breakpoints where the DSP's 06.10 decoder has finished a
//! frame \[C: the image's code, read\]: the end of the post-processing loop (de-emphasis by 28180, the 13-bit mask, 160
//! words stored through a circular pointer at BSA23) and the end of the decoder homing frame's output (160 words of
//! `0x0008` through AR2). A breakpoint is not state, so the machine's run is unchanged.
//!
//! `NGFXE_ORACLE_FR`: the folder of the 46.010 (ex-06.10) test sequences (`SeqNNh.cod`, `SeqNNh.out`), read at run
//! time and never copied. The decoder answers the homing frames (every word `0x0008`), then puts out every frame as the
//! reference decoder does, bit for bit: `Seq01h` (586 frames), with `--ignored` also `Seq03h` and `Seq04h` (1,783 in
//! all).
//!
//! Not `Seq02h` and `Seq05h` \[C\]: the phone checks each frame before decoding it and hands a failing one to 06.11's
//! substitution and muting or 06.31's comfort noise. B 03.10's `0x850F13` refuses a frame whose channel flag says bad,
//! whose class 1a fails its CRC, whose second log-area ratio is under 15 or one of whose four LTP lags is outside
//! 40–120; `0x850F7D` classifies it by the ones in the SID code word (06.31: fewer than 2 a SID, fewer than 16 an
//! invalid one). 55 of `Seq05h`'s 66 frames have a lag outside 40–120; 49 of `Seq02h`'s have the second log-area ratio
//! under 15, and its frames 19–28 and 30 read as invalid SIDs (806 of its 947 frames equal on RH-20 04.08). The other
//! three sequences have no such frame.
//!
//! `NGFXE_ORACLE_EFR`: the folder of the 46.054 (enhanced full rate) sequences. The network assigns speech full rate
//! version 2 and sends `TEST21`'s homing frame, then the sequence's `.DEC` speech frames, each through 45.003 §3.1.1's
//! preliminary coding and TCH/FS. The decoder synthesises a subframe at a time into 40 words and copies each into the
//! downlink's ring (B 03.10 `0x84676E`–`0x8467AB`, A 04.08 the same code to `0x82AE9D`); one breakpoint after the
//! fourth copy takes the 160 words ending at AR1, the homing answer like any frame \[C\]. After it every frame is the
//! reference's `.OUT`, bit for bit: `TEST0` (285 frames), with `--ignored` `TEST0`–`TEST20` (7,481).
//!
//! `NGFXE_ORACLE_AMR`: the folder of the 26.074 (adaptive multi-rate) sequences, run on family A only (family B's
//! bearer offers no AMR on the TCH/F). The network assigns speech full rate version 3 with a MultiRate configuration of
//! one mode and sends `T<nn>_<mode>.COD`'s speech frames as TCH/AFS. The decode driver masks its 160 samples to 13 bits
//! before the downlink takes them (`RPT #9Fh; AND #0FFF8h, *AR1+`, A 04.08 `0x43640F`), as the encode driver masks the
//! microphone's \[C\]. One breakpoint at the mask's `RET` takes the 160 words ending at AR1; the decoder's frames are
//! told from the encoder's by their buffer (`amr_start`). From there every frame is the reference's `.OUT`, bit for
//! bit: `T00`, with `--ignored` `T00`–`T02` in all eight modes on RH-20 04.08 and 06.34 and RH-37 06.22 (06.22's later
//! program has the same drivers, and the FR's, at other addresses).
//!
//! The AMR trials also hold that no uplink frame fails the network's check once the call is active \[C:run\]. While
//! the phone rings, its MIDI synthesiser overwrites the DSP RAM holding the AMR codec's overlay (words
//! `0x8D1C`–`0xA469` on 06.22), and the TCH/F carries all-zero blocks, which fail the complemented CRC (45.003
//! §3.9.4.3). That is the firmware's behaviour on both program generations (164 blocks on 04.08, 171 on 06.22); at
//! the answer the overlays are loaded again. 06.22 has no EFR trial (`efr_copied` 0): its EFR runs through the AMR
//! drivers, whose output tracks the 26.073 reference's MR122 decoding, not 46.054's.
//!
//! The echo, a smoke test \[S\] (`echo`): the microphone hears a synthesised speech-like signal and the far end echoes
//! the phone's frames (`--net speech=echo`). It holds the earpiece sounding, the microphone's sound begun no
//! earlier than the answer, the echo a network's round trip after the sidetone, and the echo's normalised correlation
//! with the microphone at least [`ECHO_FLOOR`]. RM-37 03.10 by default, the tested builds with `--ignored`.
//!
//! It prints only steps, counts, frame numbers and correlations; no firmware byte, no sample.

use std::path::{Path, PathBuf};

use ngfxe_assembly::Assembled;
use ngfxe_bts::AirConfig;
use ngfxe_bts::speech::Speech;
use ngfxe_emu_core::surface::{HostEvent, HostKind};
use ngfxe_emu_core::{Processor, RunExit};
use ngfxe_emu_machine::RunStop;
use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
use ngfxe_gsm::coding::tch_afs::Mode;
use ngfxe_gsm::coding::tch_fs::{efr, fr};
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::{Codecs, ProgramFamily};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Keeping, Rig, press, reg_index, upp};

/// A build and where its decoders finish a frame (its row's `Codecs` pins).
type Build = ngfxe_tests::With<Codecs>;

/// The tested `upp` LLE builds whose decoders' ends were read. `NGFXE_BUILDS` and `NGFXE_CODEC_BUILDS` narrow them
/// (default: all).
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .selected()
        .named_by("NGFXE_CODEC_BUILDS")
        .having(|f| f.codecs.as_ref())
}

/// Whether the default tier samples `build`: the first of each DSP program.
fn sampled(build: &str) -> bool {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .first_per_program()
        .has(build)
}

/// The echo's build in the default tier: family B's first (the echo makes two long calls).
fn echo_sampled(build: &str) -> bool {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp_where(|f| f.program == Some(ProgramFamily::B))
        .first_per_program()
        .has(build)
}

/// The instruction before each halt, as the disassembler prints it: the full rate's post-processing loop end and
/// homing store, the EFR's fourth subframe copy, the AMR's mask. A build with other code there fails.
const DECODED_TEXT: &str = "MOV *AR2+ << #16, AC0 :: MOV HI(AC0 << T2), *(AR3 + T0)";
const HOMED_TEXT: &str = "MOV AC1, *AR2+";
const EFR_COPIED_TEXT: &str = "MOV *AR7+, *AR1+";
const AMR_MASKED_TEXT: &str = "AND #0FFF8h, *AR1+";

/// A frame's speech words.
const FRAME: usize = 160;
/// The decoder homing frame's answer (06.10's and 06.60's homing: every word `0x0008`).
const EHF: [u16; FRAME] = [0x0008; FRAME];
/// A 46.054 `.DEC` frame: the bad-frame flag, the 244 bits, the SID flag, the TAF.
const DEC_WORDS: usize = 247;
/// A 26.074 `.COD` frame: the TX type, 244 bit words, the mode, four more.
const COD_WORDS: usize = 250;

/// The network's call for the phone, Send, and the step by which the call must be active.
const CALL_AT: u64 = 250_000_000;
const ANSWER_AT: u64 = 400_000_000;
const ACTIVE_BY: u64 = 700_000_000;
/// A TDMA frame in steps, and a speech frame's 20 ms (the run's chunk).
const TDMA_FRAME: u64 = 120_000;
const CHUNK: u64 = 520_000;
/// The host's frames kept waiting in the far end (below `SEQ_MAX`).
const AHEAD: usize = 16;

/// The codec a trial holds to its standard's test sequences.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// The full rate, against 46.010.
    Fr,
    /// The enhanced full rate, against 46.054.
    Efr,
    /// The adaptive multi-rate in one codec mode, against 26.074 (family A).
    Amr(Mode),
}

impl Kind {
    fn name(self) -> String {
        match self {
            Kind::Fr => "fr".into(),
            Kind::Efr => "efr".into(),
            Kind::Amr(m) => format!("amr{}", amr_dir(m)),
        }
    }

    /// Its oracle's variable.
    const fn root(self) -> &'static str {
        match self {
            Kind::Fr => "NGFXE_ORACLE_FR",
            Kind::Efr => "NGFXE_ORACLE_EFR",
            Kind::Amr(_) => "NGFXE_ORACLE_AMR",
        }
    }

    /// The codec the network assigns.
    const fn codec(self) -> ngfxe_bts::speech::Codec {
        match self {
            Kind::Fr => ngfxe_bts::speech::Codec::Fr,
            Kind::Efr => ngfxe_bts::speech::Codec::Efr,
            Kind::Amr(m) => ngfxe_bts::speech::Codec::Amr(m),
        }
    }

    /// The sequences of the default tier and of `--ignored`.
    fn sequences(self, long: bool) -> Vec<String> {
        match (self, long) {
            (Kind::Fr, false) => vec!["Seq01h".into()],
            (Kind::Fr, true) => vec!["Seq01h".into(), "Seq03h".into(), "Seq04h".into()],
            (Kind::Efr, false) => vec!["TEST0".into()],
            (Kind::Efr, true) => (0..=20).map(|i| format!("TEST{i}")).collect(),
            (Kind::Amr(_), false) => vec!["T00".into()],
            (Kind::Amr(_), true) => vec!["T00".into(), "T01".into(), "T02".into()],
        }
    }

    /// The oracle's folder, when it holds the first sequence.
    fn oracle(self) -> Option<PathBuf> {
        let (a, b) = match self {
            Kind::Fr => ("Seq01h.cod".to_owned(), "Seq01h.out".to_owned()),
            Kind::Efr => ("TEST0.DEC".to_owned(), "TEST0.OUT".to_owned()),
            Kind::Amr(m) => {
                let d = amr_dir(m);
                (format!("T_{d}/T00_{d}.COD"), format!("T_{d}/T00_{d}.OUT"))
            }
        };
        ngfxe_host::roots::env_path(self.root()).filter(|p| p.join(a).is_file() && p.join(b).is_file())
    }
}

fn read_words(path: &Path) -> Result<Vec<u16>, Failed> {
    let d = std::fs::read(path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    Ok(d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

/// A sequence: the frames the network sends (TCH/FS's d(0..259)) and the reference decoder's speech.
struct Sequence {
    name: String,
    frames: Vec<[u8; 260]>,
    out: Vec<[u16; FRAME]>,
}

/// A 46.010 sequence: `.cod`'s 76 parameters a frame into d(0..259) (46.010 Table 1.1 to 45.003 Table 2).
fn sequence_fr(dir: &Path, name: &str) -> Result<Sequence, Failed> {
    let cod = read_words(&dir.join(format!("{name}.cod")))?;
    let out = read_words(&dir.join(format!("{name}.out")))?;
    let frames: Vec<[u8; 260]> = cod
        .chunks_exact(fr::PARAMS)
        .map(|c| fr::d_of_params(&c.try_into().unwrap()))
        .collect();
    let out: Vec<[u16; FRAME]> = out.chunks_exact(FRAME).map(|c| c.try_into().unwrap()).collect();
    if frames.len() != out.len() || frames.is_empty() {
        return Err(fail(format!("{name}: {} frames in, {} out", frames.len(), out.len())));
    }
    Ok(Sequence {
        name: name.to_owned(),
        frames,
        out,
    })
}

/// A 46.054 frame's 244 bits into d(0..259): 45.003 §3.1.1's preliminary coding, then Table 6.
fn efr_d(frame: &[u16]) -> Result<[u8; 260], Failed> {
    if frame[0] != 0 || frame[DEC_WORDS - 2] != 0 {
        return Err(fail(
            "a frame with the bad-frame or the SID flag: the trial plays speech frames",
        ));
    }
    let s: [u8; efr::S_BITS] = core::array::from_fn(|k| (frame[1 + k] & 1) as u8);
    Ok(efr::d_of_w(&efr::w_of_s(&s)))
}

/// A 46.054 sequence: `TEST21`'s decoder homing frame first (so the decoder answers it and resets whatever it held),
/// then the sequence's `.DEC` frames.
fn sequence_efr(dir: &Path, name: &str) -> Result<Sequence, Failed> {
    let mut dec = read_words(&dir.join("TEST21.DEC"))?;
    let lead = dec.len() / DEC_WORDS;
    dec.extend(read_words(&dir.join(format!("{name}.DEC")))?);
    let out = read_words(&dir.join(format!("{name}.OUT")))?;
    let frames: Vec<[u8; 260]> = dec.chunks_exact(DEC_WORDS).map(efr_d).collect::<Result<_, _>>()?;
    let out: Vec<[u16; FRAME]> = out.chunks_exact(FRAME).map(|c| c.try_into().unwrap()).collect();
    if frames.len() != out.len() + lead || out.is_empty() {
        return Err(fail(format!("{name}: {} frames in, {} out", frames.len(), out.len())));
    }
    Ok(Sequence {
        name: name.to_owned(),
        frames,
        out,
    })
}

/// A mode's name in 26.074's folders (`T_122`, …, `T_475`).
fn amr_dir(m: Mode) -> &'static str {
    match m {
        Mode::Afs12_2 => "122",
        Mode::Afs10_2 => "102",
        Mode::Afs7_95 => "795",
        Mode::Afs7_4 => "74",
        Mode::Afs6_7 => "67",
        Mode::Afs5_9 => "59",
        Mode::Afs5_15 => "515",
        Mode::Afs4_75 => "475",
    }
}

/// A 26.074 sequence in mode `m`: `.COD`'s frames (the TX type, the mode's bits s(1..Kd) in 26.090's order, which the
/// network sorts and codes as TCH/AFS) and `.OUT`'s speech.
fn sequence_amr(dir: &Path, name: &str, m: Mode) -> Result<Sequence, Failed> {
    let d = amr_dir(m);
    let cod = read_words(&dir.join(format!("T_{d}")).join(format!("{name}_{d}.COD")))?;
    let out = read_words(&dir.join(format!("T_{d}")).join(format!("{name}_{d}.OUT")))?;
    let frames: Vec<[u8; 260]> = cod
        .chunks_exact(COD_WORDS)
        .map(|f| {
            if f[0] != 0 {
                return Err(fail("a frame not SPEECH_GOOD: the trial plays speech frames"));
            }
            let mut x = [0u8; 260];
            for (k, b) in x.iter_mut().enumerate().take(m.bits()) {
                *b = (f[1 + k] & 1) as u8;
            }
            Ok(x)
        })
        .collect::<Result<_, _>>()?;
    let out: Vec<[u16; FRAME]> = out.chunks_exact(FRAME).map(|c| c.try_into().unwrap()).collect();
    if frames.len() != out.len() || out.is_empty() {
        return Err(fail(format!("{name}: {} frames in, {} out", frames.len(), out.len())));
    }
    Ok(Sequence {
        name: format!("{name}_{d}"),
        frames,
        out,
    })
}

fn sequence(kind: Kind, dir: &Path, name: &str) -> Result<Sequence, Failed> {
    match kind {
        Kind::Fr => sequence_fr(dir, name),
        Kind::Efr => sequence_efr(dir, name),
        Kind::Amr(m) => sequence_amr(dir, name, m),
    }
}

/// The instruction before `at` in the image, disassembled.
fn text_before(image: &[u8], at: u32, len: u32) -> Result<String, Failed> {
    let d = dsp_image(image).map_err(|e| fail(format!("{e}")))?;
    let program = Program::new(Flash::of(image).map_err(fail)?, &d.boot.sections);
    let pc = at - len;
    let code = program
        .code(pc)
        .ok_or_else(|| fail(format!("{pc:06X} is not mapped")))?;
    let insn = ngfxe_isa_c55x::decode(code);
    let modes = Modes {
        c54cm: false,
        arms: true,
        cpl: true,
    };
    Ok(format!("{}", Disasm::new(&insn, pc, modes)))
}

/// A data word through the fabric's debugger read (the DSP's word address `w`, its program bytes `2w`, `2w + 1`).
fn data_word(n: &UppNode, w: u32) -> u16 {
    let mut b = [0u8; 2];
    let _ = n.fab().dsp_peek_program(w * 2, &mut b);
    u16::from_be_bytes(b)
}

/// The decoder's frames as the breakpoints read them: the frame, and whether it was the homing answer's.
#[derive(Default)]
struct Taken {
    frames: Vec<(bool, [u16; FRAME])>,
    /// Each frame's first word's address.
    bases: Vec<u32>,
    /// The speech frames the network had sent down when each frame was taken, and the step.
    sent: Vec<(u32, u64)>,
    /// The last halt: its address, `SP`, `SSP`, the frame's address and the step.
    last: Option<(u64, u32, u32, u32, u64)>,
    /// Halts reached again within a TDMA frame at the address just resumed from, stacks and frame address unchanged
    /// (an interrupt taken before the halted instruction ran), and how many of them left the halt's address as the
    /// interrupt's return address below the stacks (`SP` − 3, `SSP` − 3: two status pushes, then the return's).
    again: (usize, usize),
}

/// [`call_on`] with the network assigning `kind`'s codec, and the breakpoints armed.
fn call(b: Build, image: &[u8], kind: Kind) -> Result<(Box<Assembled>, Keeping, u64), Failed> {
    let air = AirConfig {
        speech: Speech::Sequence,
        codec: kind.codec(),
        ..AirConfig::default()
    };
    let a = Rig::on_air(air, DspTiming::UPP8M).machine(image)?;
    let (mut a, r, t) = call_on(a, b)?;
    let n = upp(&mut a);
    let core = n.lle_mut().ok_or_else(|| fail("no LLE agent"))?.agent.core_mut();
    let pcs: &[u32] = match kind {
        Kind::Fr => &[b.decoded, b.homed],
        Kind::Efr => &[b.efr_copied],
        Kind::Amr(_) => &[b.amr_masked],
    };
    for &pc in pcs {
        if !core.debug().add_breakpoint(u64::from(pc), false) {
            return Err(fail("a breakpoint"));
        }
    }
    Ok((a, r, t))
}

/// The cell's counts on machine `a`.
fn cell_stats(a: &mut Assembled) -> Result<ngfxe_bts::AirStats, Failed> {
    upp(a)
        .fab()
        .devs()
        .lle()
        .and_then(|l| l.cell.as_deref())
        .map(|c| *c.bts.stats())
        .ok_or_else(|| fail("no cell"))
}

/// The network's call for the phone on machine `a`, answered with Send, run until the network has it active.
fn call_on(mut a: Box<Assembled>, b: Build) -> Result<(Box<Assembled>, Keeping, u64), Failed> {
    let e = HostEvent {
        at: CALL_AT,
        kind: HostKind::Call,
        from: "+15551234",
        text: "",
    };
    if !a.machine.node_mut(0).world().host_event(&e) {
        return Err(fail("the host's script is full"));
    }
    press(&mut a, "send", ANSWER_AT, 3_000_000)?;
    let mut r = Keeping::default();
    let mut t = ANSWER_AT;
    loop {
        t += 10 * CHUNK;
        let s = a.machine.run(&mut r, t);
        if !matches!(s, RunStop::Reached) {
            return Err(fail(format!("{}: the run stopped before the call: {s:?}", b.name)));
        }
        if upp(&mut a).network().call_active_at() != 0 {
            break;
        }
        if t >= ACTIVE_BY {
            return Err(fail(format!("{}: no active call by {ACTIVE_BY} steps", b.name)));
        }
    }
    Ok((a, r, t))
}

/// Plays `seq` into the far end from step `t`, taking the decoder's frames at the breakpoints, until the frames after
/// its homing answer number the sequence's or its time is up. Returns the step reached.
fn play(
    b: Build,
    kind: Kind,
    a: &mut Assembled,
    r: &mut Keeping,
    mut t: u64,
    seq: &Sequence,
    got: &mut Taken,
) -> Result<u64, Failed> {
    let (bsa23, ar1, ar2, stacks) = {
        let n = upp(a);
        (
            reg_index(n, "BSA23").ok_or_else(|| fail("no BSA23"))?,
            reg_index(n, "AR1").ok_or_else(|| fail("no AR1"))?,
            reg_index(n, "AR2").ok_or_else(|| fail("no AR2"))?,
            [
                reg_index(n, "SP").ok_or_else(|| fail("no SP"))?,
                reg_index(n, "SSP").ok_or_else(|| fail("no SSP"))?,
                reg_index(n, "SPH").ok_or_else(|| fail("no SPH"))?,
            ],
        )
    };
    let start = got.frames.len();
    let mut next = 0usize;
    // the time the sequence takes, and as long again for the queue and the decoder's delay
    let until = t + (seq.frames.len() as u64 + 2 * AHEAD as u64 + 8) * CHUNK;
    while t < until {
        {
            let n = upp(a);
            let far = n
                .fab_mut()
                .devs_mut()
                .lle_mut()
                .and_then(|l| l.cell.as_deref_mut())
                .ok_or_else(|| fail("no cell"))?
                .bts
                .far_end();
            while far.waiting() < AHEAD && next < seq.frames.len() {
                if !far.push(&seq.frames[next]) {
                    break;
                }
                next += 1;
            }
        }
        t += CHUNK;
        loop {
            let s = a.machine.run(r, t);
            match s {
                RunStop::Reached => break,
                RunStop::AgentHalted {
                    exit: RunExit::Breakpoint { pc },
                    ..
                } => {
                    let now = a.machine.steps();
                    let n = upp(a);
                    let d = n
                        .lle_mut()
                        .ok_or_else(|| fail("no LLE agent"))?
                        .agent
                        .core_mut()
                        .debug();
                    let [sp, ssp, sph] = stacks.map(|i| d.reg(i).unwrap_or(0) as u32);
                    let (homing, base) = match kind {
                        Kind::Fr if pc == u64::from(b.homed) => {
                            (Some(true), d.reg(ar2).unwrap_or(0) as u32 - FRAME as u32)
                        }
                        Kind::Fr => (Some(false), d.reg(bsa23).unwrap_or(0) as u32),
                        // the four subframes' copies end at AR1; a homing answer is copied as any frame
                        Kind::Efr => (None, d.reg(ar1).unwrap_or(0) as u32 - FRAME as u32),
                        // the mask ends at AR1: the decoder's output and the encoder's input, told apart by where
                        // (`compare_amr`); the homing answer does not pass it
                        Kind::Amr(_) => (Some(false), d.reg(ar1).unwrap_or(0) as u32 - FRAME as u32),
                    };
                    let same = got.last.is_some_and(|(p, s0, s1, b0, t0)| {
                        p == pc && s0 == sp && s1 == ssp && b0 == base && now - t0 < TDMA_FRAME
                    });
                    got.last = Some((pc, sp, ssp, base, now));
                    if same {
                        let slot = |p: u32| sph << 16 | (p.wrapping_sub(3) & 0xFFFF);
                        let ret = (u32::from(data_word(n, slot(ssp))) & 0xFF) << 16 | u32::from(data_word(n, slot(sp)));
                        got.again.0 += 1;
                        got.again.1 += usize::from(u64::from(ret) == pc);
                        continue;
                    }
                    let mut w = [0u16; FRAME];
                    for (i, x) in w.iter_mut().enumerate() {
                        *x = data_word(n, base + i as u32);
                    }
                    got.frames.push((homing.unwrap_or(w == EHF), w));
                    got.bases.push(base);
                    let dl = n
                        .fab()
                        .devs()
                        .lle()
                        .and_then(|l| l.cell.as_deref())
                        .map_or(0, |c| c.bts.stats().dl_speech);
                    got.sent.push((dl, now));
                }
                s => {
                    let why = upp(a).lle().and_then(|l| l.last_stop.clone()).unwrap_or_default();
                    return Err(fail(format!("{}: the run stopped: {s:?} {why}", b.name)));
                }
            }
        }
        // done when the sequence after its last homing answer has come out whole (the AMR's: from its first frame)
        let want = seq.out.len() - seq.out.iter().take_while(|o| **o == EHF).count();
        let out = if matches!(kind, Kind::Amr(_)) {
            amr_start(seq, got, start).map(|(i, base)| got.bases[i..].iter().filter(|&&b| b == base).count())
        } else {
            got.frames[start..]
                .iter()
                .rposition(|(h, _)| *h)
                .map(|i| got.frames.len() - start - i - 1)
        };
        if next == seq.frames.len() && out.is_some_and(|k| k >= want) {
            break;
        }
    }
    Ok(t)
}

/// The AMR's first decoder frame of `seq` (from `start` in `got`): the first frame equal to the reference's first after
/// its homing answers, and its address (the decoder's output buffer; the encoder's input is masked elsewhere).
fn amr_start(seq: &Sequence, got: &Taken, start: usize) -> Option<(usize, u32)> {
    let lead = seq.out.iter().take_while(|o| **o == EHF).count();
    let first = seq.out.get(lead)?;
    (start..got.frames.len())
        .find(|&i| got.frames[i].1 == *first)
        .map(|i| (i, got.bases[i]))
}

/// [`compare`] for the AMR: the decoder's frames at the address of its first reference frame, from that frame on.
fn compare_amr(seq: &Sequence, got: &Taken, start: usize) -> (usize, usize, Option<usize>, Vec<usize>) {
    let lead = seq.out.iter().take_while(|o| **o == EHF).count();
    let Some((i, base)) = amr_start(seq, got, start) else {
        return (0, 0, Some(lead), Vec::new());
    };
    let frames: Vec<&[u16; FRAME]> = (i..got.frames.len())
        .filter(|&k| got.bases[k] == base)
        .map(|k| &got.frames[k].1)
        .collect();
    let mut differing = Vec::new();
    let (mut compared, mut equal, mut first_bad) = (0, 0, None);
    for (k, want) in seq.out[lead..].iter().enumerate() {
        let Some(w) = frames.get(k) else { break };
        compared += 1;
        if *w == want {
            equal += 1;
        } else {
            differing.push(lead + k);
            first_bad.get_or_insert(lead + k);
        }
    }
    if compared < seq.out.len() - lead && first_bad.is_none() {
        first_bad = Some(lead + compared);
    }
    (compared, equal, first_bad, differing)
}

/// The frames the decoder put out for `seq` (from `start` in `got`) against the reference's: (compared, equal, the
/// first differing frame of the sequence, the differing frames' numbers).
fn compare(seq: &Sequence, got: &Taken, start: usize) -> (usize, usize, Option<usize>, Vec<usize>) {
    let frames = &got.frames[start..];
    // the reference's frames after its homing answers; the decoder's after its last homing answer
    let lead = seq.out.iter().take_while(|o| **o == EHF).count();
    let Some(h) = frames.iter().rposition(|(h, _)| *h) else {
        return (0, 0, Some(0), Vec::new());
    };
    let mut differing = Vec::new();
    let mut equal = 0;
    let mut first_bad = None;
    let mut compared = 0;
    for (k, want) in seq.out[lead..].iter().enumerate() {
        let Some((_, w)) = frames.get(h + 1 + k) else { break };
        compared += 1;
        if w == want {
            equal += 1;
        } else {
            differing.push(lead + k);
            if first_bad.is_none() {
                first_bad = Some(lead + k);
            }
        }
    }
    if compared < seq.out.len() - lead && first_bad.is_none() {
        first_bad = Some(lead + compared);
    }
    (compared, equal, first_bad, differing)
}

/// The decoder's frames of `seq` (from `start` in `got`) in the reference's order after its homing answers, as
/// indices into `got`: after the last homing answer, or for the AMR at its first frame's address.
fn aligned(kind: Kind, seq: &Sequence, got: &Taken, start: usize) -> Vec<usize> {
    if matches!(kind, Kind::Amr(_)) {
        let Some((i, base)) = amr_start(seq, got, start) else {
            return Vec::new();
        };
        (i..got.frames.len()).filter(|&k| got.bases[k] == base).collect()
    } else {
        let Some(h) = got.frames[start..].iter().rposition(|(h, _)| *h) else {
            return Vec::new();
        };
        (start + h + 1..got.frames.len()).collect()
    }
}

/// Where the decoder's frames first leave the reference's (`first`, a frame of `seq`): whether that frame repeats the
/// one before; how many reference frames from it on match one frame later (one inserted) or earlier (one dropped);
/// and the speech frames the network had sent around it.
fn first_departure(kind: Kind, seq: &Sequence, got: &Taken, start: usize, first: usize) -> Option<String> {
    let lead = seq.out.iter().take_while(|o| **o == EHF).count();
    let idx = aligned(kind, seq, got, start);
    let k = first.checked_sub(lead)?;
    let at = |i: usize| idx.get(i).map(|&j| got.frames[j].1);
    let repeat = at(k).is_some_and(|w| k > 0 && at(k - 1) == Some(w));
    let rest = &seq.out[first..];
    let later = rest
        .iter()
        .enumerate()
        .filter(|&(i, want)| at(k + 1 + i).as_ref() == Some(want))
        .count();
    let earlier = rest
        .iter()
        .enumerate()
        .skip(1)
        .filter(|&(i, want)| at(k + i - 1).as_ref() == Some(want))
        .count();
    let around: Vec<(u32, u64)> = (k.saturating_sub(3)..(k + 4).min(idx.len()))
        .map(|i| got.sent[idx[i]])
        .collect();
    Some(format!(
        "the frame repeats the one before: {repeat}; of the {} after it {later} are the reference's one later, \
         {earlier} one earlier; the speech frames sent at frames {}.. (and the step): {around:?}",
        rest.len(),
        k.saturating_sub(3) + lead
    ))
}

fn one_build(b: Build, kind: Kind, long: bool, c: &mut Checks) -> Result<(), Failed> {
    let dir = kind
        .oracle()
        .ok_or_else(|| fail(format!("{} is not set", kind.root())))?;
    let seqs: Vec<Sequence> = kind
        .sequences(long)
        .iter()
        .map(|n| sequence(kind, &dir, n))
        .collect::<Result<_, _>>()?;
    let image = read_image(b.name)?;
    match kind {
        Kind::Fr => {
            c.eq(
                "the post-processing loop's last instruction before the decoded frame's halt",
                text_before(&image, b.decoded, 4)?,
                DECODED_TEXT.to_owned(),
            )?;
            c.eq(
                "the homing answer's store before its halt",
                text_before(&image, b.homed, 2)?,
                HOMED_TEXT.to_owned(),
            )?;
        }
        Kind::Efr => {
            c.eq(
                "the fourth subframe's copy into the downlink's ring before the halt",
                text_before(&image, b.efr_copied, 3)?,
                EFR_COPIED_TEXT.to_owned(),
            )?;
        }
        Kind::Amr(_) => {
            c.eq(
                "the drivers' 13-bit mask before the halt",
                text_before(&image, b.amr_masked, 4)?,
                AMR_MASKED_TEXT.to_owned(),
            )?;
        }
    }
    let t0 = std::time::Instant::now();
    let (mut a, mut r, mut t) = call(b, &image, kind)?;
    say(&format!("{}: {}: the call active by step {t}", b.name, kind.name()));
    let failed_by_answer = cell_stats(&mut a)?.ul_speech_bad;
    let mut got = Taken::default();
    let mut all_equal = true;
    let mut total = (0usize, 0usize);
    for seq in &seqs {
        let start = got.frames.len();
        t = play(b, kind, &mut a, &mut r, t, seq, &mut got)?;
        let (compared, equal, bad, differing) = if matches!(kind, Kind::Amr(_)) {
            compare_amr(seq, &got, start)
        } else {
            compare(seq, &got, start)
        };
        if !differing.is_empty() {
            say(&format!(
                "{}: {}: differing frames {:?}",
                b.name,
                seq.name,
                &differing[..differing.len().min(80)]
            ));
            if let Some(why) = first_departure(kind, seq, &got, start, differing[0]) {
                say(&format!("{}: {}: at frame {}: {why}", b.name, seq.name, differing[0]));
            }
        }
        let homing = got.frames[start..].iter().filter(|(h, _)| *h).count();
        say(&format!(
            "{}: {}: {} frame(s) played, {} taken at the decoder ({homing} homing answer(s)); after the homing answer \
             {equal} of {compared} equal to the reference decoder's (of {}), first differing {bad:?}; to step {t}",
            b.name,
            seq.name,
            seq.frames.len(),
            got.frames.len() - start,
            seq.out.len() - seq.out.iter().take_while(|o| **o == EHF).count(),
        ));
        // the AMR's homing answer does not pass the mask
        c.ok(
            &format!("{}: the decoder homed (the homing answer)", seq.name),
            homing != 0 || matches!(kind, Kind::Amr(_)),
        )?;
        all_equal &= bad.is_none() && equal == compared;
        total = (total.0 + compared, total.1 + equal);
    }
    let st = cell_stats(&mut a)?;
    say(&format!(
        "{}: {}: {} of {} frame(s) equal; the TCH/F: {} speech frame(s) and {} FACCH block(s) down, {} speech frame(s) \
         up taken, {} failed ({failed_by_answer} before the call was active); {:.0} s",
        b.name,
        kind.name(),
        total.1,
        total.0,
        st.dl_speech,
        st.dl_facch,
        st.ul_speech,
        st.ul_speech_bad,
        t0.elapsed().as_secs_f64()
    ));
    say(&format!(
        "{}: {}: {} halt(s) reached again after an interrupt, not taken again; {} of them with the halt's own address \
         as the interrupt's return address",
        b.name,
        kind.name(),
        got.again.0,
        got.again.1
    ));
    c.ok(
        "every halt reached again left the halt's own address as an interrupt's return address",
        got.again.0 == got.again.1,
    )?;
    if matches!(kind, Kind::Amr(_)) {
        // the all-zero blocks come only before the call is active
        c.eq(
            "the uplink's speech frames that fail the network's check once the call is active",
            st.ul_speech_bad - failed_by_answer,
            0,
        )?;
    }
    c.ok(
        "every frame of every sequence after its homing answer is the reference decoder's, bit for bit",
        all_equal,
    )
}

// ---- the echo (a smoke test) ------------------------------------------------------------------------------------

/// The echo's microphone rate, and its length (enough for the whole run).
const MIC_HZ: u32 = 8_000;
const ECHO_SECS: usize = 12;
/// The echo run's length after the call is active, in 20 ms chunks.
const ECHO_CHUNKS: u64 = 500;
/// The mixer's rate (`ngfxe_part_audio::AUDIO_RATE`), twice the microphone's.
const MIX_HZ: usize = 16_000;
/// The window compared: two seconds of the microphone's sound, from two seconds into what the phone heard
/// (`earpiece`'s third value plus [`WINDOW_AT`]).
const WINDOW: usize = 2 * MIC_HZ as usize;
/// The window's place in the recording.
const WINDOW_AT: usize = 2 * MIC_HZ as usize;
/// The speech-like signal's near-period: its five vowels' 1.4 s (its pitch glide's 1/0.7 s is close to it). A search
/// wider than this finds the signal's own repeat.
const PERIOD: usize = 7 * MIC_HZ as usize / 5;
/// The smoke test's floor \[S\], a regression guard below the lowest echo measured \[C:run\] in the telephone band
/// ([`BAND_HZ`]): the sidetone (no codec or network in its path) 0.763 (RM-37 03.10), 0.611 (RH-20 04.08) and 0.834
/// (the 3220); the echo 0.627, 0.602 (06.34 0.617) and 0.600. The echo moves with what the phone heard earlier, as the
/// uplink hears the downlink through the phone's echo control (87 samples heard differently at the answer moved RH-20
/// 04.08's from 0.720 to 0.602).
const ECHO_FLOOR: f64 = 0.55;
/// The echo's lateness after the sidetone: the far end's [`ngfxe_bts::speech::ECHO_DELAY`] (160 ms) and the
/// codec's and the TDMA's buffering \[S: a window around the measured 246 ms\].
const ECHO_LATE_MS: core::ops::Range<f64> = 160.0..400.0;

/// The echo's microphone signal, synthesised: syllables of 200 ms voiced and 80 ms silent, each a vowel (/a/, /e/,
/// /i/, /o/, /u/ in turn, three second-order resonators) on a glottal pulse train whose pitch glides between 100 and
/// 160 Hz, with 10 ms fades. It has the source-filter shape the speech codecs model; peak about −12 dBFS.
#[allow(
    clippy::disallowed_methods,
    reason = "a speech-like test signal, synthesised: a test's analysis in floating point, never the machine's"
)]
fn speechlike() -> Vec<i16> {
    const VOWELS: [[f64; 3]; 5] = [
        [730.0, 1090.0, 2440.0],
        [530.0, 1840.0, 2480.0],
        [270.0, 2290.0, 3010.0],
        [570.0, 840.0, 2410.0],
        [300.0, 870.0, 2240.0],
    ];
    const BANDWIDTHS: [f64; 3] = [90.0, 110.0, 170.0];
    let fs = f64::from(MIC_HZ);
    let (voiced, gap) = (MIC_HZ as usize / 5, MIC_HZ as usize * 8 / 100);
    let fade = MIC_HZ as usize / 100;
    let n = MIC_HZ as usize * ECHO_SECS;
    let mut out = vec![0.0f64; n];
    let (mut phase, mut glottis) = (0.0f64, 0.0f64);
    let mut state = [[0.0f64; 2]; 3];
    for (i, o) in out.iter_mut().enumerate() {
        let (k, j) = (i / (voiced + gap), i % (voiced + gap));
        let t = i as f64 / fs;
        phase += (130.0 + 30.0 * (2.0 * std::f64::consts::PI * 0.7 * t).sin()) / fs;
        let pulse = if phase >= 1.0 {
            phase -= 1.0;
            1.0
        } else {
            0.0
        };
        glottis = 0.9 * glottis + pulse;
        let env = if j < voiced {
            let edge = j.min(voiced - 1 - j);
            if edge < fade {
                0.5 - 0.5 * (std::f64::consts::PI * edge as f64 / fade as f64).cos()
            } else {
                1.0
            }
        } else {
            0.0
        };
        let mut x = glottis * env;
        for (s, (&fc, &bw)) in state.iter_mut().zip(VOWELS[k % VOWELS.len()].iter().zip(&BANDWIDTHS)) {
            let r = (-std::f64::consts::PI * bw / fs).exp();
            let y = x + 2.0 * r * (2.0 * std::f64::consts::PI * fc / fs).cos() * s[0] - r * r * s[1];
            s[1] = s[0];
            s[0] = y;
            x = y * (1.0 - r);
        }
        *o = x;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    out.iter().map(|v| (v / peak * 8000.0) as i16).collect()
}

/// The best normalised correlation of the window `x` with `y` over the offsets `within` (those that fit in `y`), and
/// its offset.
fn best_correlation(x: &[f64], y: &[f64], within: core::ops::Range<usize>) -> (f64, usize) {
    let ex: f64 = x.iter().map(|v| v * v).sum();
    let mut best = (0.0f64, within.start);
    if y.len() < x.len() || ex == 0.0 {
        return best;
    }
    let last = within.end.min(y.len() - x.len() + 1);
    if within.start >= last {
        return best;
    }
    // the running energy of y's window
    let mut ey: f64 = y[within.start..within.start + x.len()].iter().map(|v| v * v).sum();
    for o in within.start..last {
        if o > within.start {
            let (i, j) = (y[o + x.len() - 1], y[o - 1]);
            ey += i * i - j * j;
        }
        if ey > 1e-9 {
            let dot: f64 = x.iter().zip(&y[o..]).map(|(a, b)| a * b).sum();
            let r = dot / (ex * ey).sqrt();
            if r > best.0 {
                best = (r, o);
            }
        }
    }
    best
}

/// The earpiece's sound (the mixer's, item 17c) for [`ECHO_CHUNKS`] after the call is active, with the far end
/// `speech` and the microphone hearing `mic`; the TCH/F's counts; the sample of `mic` the codec interface's next frame
/// holds as the recording starts (`UifCodec::mic_sample`); and the frames since Send.
fn earpiece(
    b: Build,
    image: &[u8],
    speech: Speech,
    mic: &[i16],
) -> Result<(Vec<i16>, ngfxe_bts::AirStats, u64, u64), Failed> {
    let air = AirConfig {
        speech,
        ..AirConfig::default()
    };
    let a = Rig {
        mic: Some((mic.to_vec(), MIC_HZ)),
        ..Rig::on_air(air, DspTiming::UPP8M)
    }
    .machine(image)?;
    let (mut a, mut r, mut t) = call_on(a, b)?;
    r.inner.pcm.clear();
    r.inner.keep_pcm = true;
    let (heard_from, since_answer) = upp(&mut a)
        .fab()
        .devs()
        .lle()
        .map(|l| {
            let c = &l.codec;
            (c.mic_sample(), (t - ANSWER_AT) / c.frame_ticks.max(1))
        })
        .ok_or_else(|| fail("no LLE devices"))?;
    for _ in 0..ECHO_CHUNKS {
        t += CHUNK;
        let s = a.machine.run(&mut r, t);
        if !matches!(s, RunStop::Reached) {
            let why = upp(&mut a).lle().and_then(|l| l.last_stop.clone()).unwrap_or_default();
            return Err(fail(format!("{}: the run stopped: {s:?} {why}", b.name)));
        }
    }
    let st = upp(&mut a)
        .fab()
        .devs()
        .lle()
        .and_then(|l| l.cell.as_deref())
        .map(|c| *c.bts.stats())
        .ok_or_else(|| fail("no cell"))?;
    let pcm = std::mem::take(&mut r.inner.pcm);
    Ok((pcm, st, heard_from, since_answer))
}

/// The mixer's 16 kHz brought to the microphone's 8 kHz: each pair's mean.
fn at_mic_rate(pcm: &[i16]) -> Vec<f64> {
    pcm.chunks_exact(MIX_HZ / MIC_HZ as usize)
        .map(|p| (f64::from(p[0]) + f64::from(p[1])) / 2.0)
        .collect()
}

/// The telephone band's lower edge \[S\]: the phone's paths pass nothing below it, so the microphone and the earpiece
/// are compared above it (the earpiece also carries a DC offset, about −300 on RM-37 03.10).
const BAND_HZ: f64 = 300.0;

/// `x` high-passed at [`BAND_HZ`]: two second-order Butterworth sections (the audio cookbook's high-pass), the same
/// filter on every signal compared.
#[allow(
    clippy::disallowed_methods,
    reason = "a band-pass filter: a test's analysis in floating point, never the machine's"
)]
fn in_band(x: &[f64]) -> Vec<f64> {
    let w0 = 2.0 * std::f64::consts::PI * BAND_HZ / f64::from(MIC_HZ);
    let mut y: Vec<f64> = x.to_vec();
    for q in [0.541_196_1, 1.306_563] {
        let alpha = w0.sin() / (2.0 * q);
        let c = w0.cos();
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = ((1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0);
        let (a1, a2) = (-2.0 * c / a0, (1.0 - alpha) / a0);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in &mut y {
            let x0 = *v;
            let o = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x0, y1, o);
            *v = o;
        }
    }
    y
}

/// The echo on `b`'s die. The earpiece also carries the phone's sidetone, so the machine runs twice: with the idle far
/// end the earpiece holds the sidetone alone \[C: it correlates with the microphone with no network in its path\], and
/// the echo is the echo run's earpiece less the idle run's (the machine is deterministic, so the runs agree until the
/// far ends differ). The sidetone is searched within half a [`PERIOD`] of the [`WINDOW`]'s place, the echo within a
/// period after the sidetone.
fn echo(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mic = speechlike();
    let t0 = std::time::Instant::now();
    let (idle, _, idle_from, _) = earpiece(b, &image, Speech::Idle, &mic)?;
    let (heard, st, heard_from, since_answer) = earpiece(b, &image, Speech::Echo, &mic)?;
    if idle_from != heard_from {
        return Err(fail(format!(
            "{}: the two runs' microphones stand apart as the recordings start: sample {idle_from} and {heard_from}",
            b.name
        )));
    }
    let side = in_band(&at_mic_rate(&idle));
    let heard_band = in_band(&at_mic_rate(&heard));
    let echoed: Vec<f64> = heard_band.iter().zip(&side).map(|(e, i)| e - i).collect();
    let peak = heard.iter().map(|v| i32::from(*v).abs()).max().unwrap_or(0);
    let from = usize::try_from(heard_from)
        .unwrap_or(usize::MAX)
        .saturating_add(WINDOW_AT);
    if from.saturating_add(WINDOW) > mic.len() {
        return Err(fail(format!(
            "{}: the microphone's sound ends before the window: the machine at its sample {heard_from} as the \
             recording starts",
            b.name
        )));
    }
    let mic_band = in_band(&mic.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
    let x: Vec<f64> = mic_band[from..from + WINDOW].to_vec();
    let (rho_side, at_side) = best_correlation(&x, &side, WINDOW_AT - PERIOD / 2..WINDOW_AT + PERIOD / 2);
    let (rho, at) = best_correlation(&x, &echoed, at_side..at_side + PERIOD);
    let delay_ms = (at as f64 - at_side as f64) * 1000.0 / f64::from(MIC_HZ);
    say(&format!(
        "{}: the echo: {} sample(s) at 8 kHz, peak {peak}; the microphone's sound at its sample {heard_from} as the \
         recording starts ({since_answer} frame(s) after Send); the sidetone (the idle far end's run) best at sample \
         {at_side}, {} after the window's place, normalised correlation {rho_side:.3}; the echo (the echo run less it) \
         best at sample {at}, {delay_ms:.1} ms after the sidetone, normalised correlation {rho:.3}; the TCH/F {} speech \
         frame(s) up taken, {} failed, {} down; {:.0} s",
        b.name,
        echoed.len(),
        at_side as i64 - WINDOW_AT as i64,
        st.ul_speech,
        st.ul_speech_bad,
        st.dl_speech,
        t0.elapsed().as_secs_f64()
    ));
    c.ok("the earpiece sounds", peak > 0)?;
    c.ok(
        "the microphone's sound began no earlier than the answer (the phone powers the microphone's path there)",
        heard_from <= since_answer,
    )?;
    c.ok(
        &format!("the echo arrives the network's round trip after the sidetone ({ECHO_LATE_MS:?} ms)"),
        ECHO_LATE_MS.contains(&delay_ms),
    )?;
    c.ok(
        &format!("the echo's normalised correlation with the microphone at least {ECHO_FLOOR} [S]"),
        rho >= ECHO_FLOOR,
    )
}

fn main() {
    let mut trials = Vec::new();
    let kinds = [Kind::Fr, Kind::Efr]
        .into_iter()
        .chain(Mode::ALL.into_iter().map(Kind::Amr));
    for kind in kinds {
        for b in builds() {
            // the AMR on family A only; the EFR not on 06.22 (it runs through the AMR drivers)
            if matches!(kind, Kind::Amr(_)) && b.amr_masked == 0 {
                continue;
            }
            if matches!(kind, Kind::Efr) && b.efr_copied == 0 {
                continue;
            }
            for long in [false, true] {
                // the default tier: one build of each DSP program; the AMR in MR122 only
                if !long && !sampled(b.name) {
                    continue;
                }
                if !long && matches!(kind, Kind::Amr(m) if m != Mode::Afs12_2) {
                    continue;
                }
                let (standard, what) = match kind {
                    Kind::Fr => ("46.010", if long { "Seq01h, Seq03h, Seq04h" } else { "Seq01h" }),
                    Kind::Efr => ("46.054", if long { "TEST0-TEST20" } else { "TEST0" }),
                    Kind::Amr(_) => ("26.074", if long { "T00-T02" } else { "T00" }),
                };
                let name = format!(
                    "lle_codecs {}{} {}: a call's downlink speech through the DSP's decoder against 3GPP TS {standard} \
                     ({what})",
                    kind.name(),
                    if long { " all" } else { "" },
                    b.name,
                );
                if ngfxe_tests::die(b.name).is_some() && kind.oracle().is_none() {
                    trials.push(trial::absent(
                        &name,
                        &format!("{} (the test sequences' folder) is not set", kind.root()),
                    ));
                } else {
                    trials.push(trial::on_die(&name, b.name, long, move |c| one_build(b, kind, long, c)));
                }
            }
        }
    }
    // the echo, a smoke test [S]
    for b in builds() {
        let name = format!(
            "lle_codecs echo {}: the microphone through the uplink, the network's echo and the earpiece, correlated",
            b.name
        );
        // two calls per build: one build in the default tier
        trials.push(trial::on_die(&name, b.name, !echo_sampled(b.name), move |c| echo(b, c)));
    }
    trial::run_within_jobs(trials);
}
