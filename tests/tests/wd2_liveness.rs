// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' (the 7610's and the 6600's, [`PHONES`]) DSP goes on answering their cellular software past the band
//! scans it is asked for, with no network on the air, with no SIM card in and with one. Needs `--features wd2` and each
//! one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud
//! skip of the phone without it.
//!
//! The die its build pins, started again as a session runs it, the DSP's own code running (LLE mode), the power key
//! pressed as the factory's procedure presses it, the MDI's transcript recorded. The cellular software asks its DSP for
//! a scan of every channel (`F0/55`), about 18 s after power-on with no SIM card in and 15 to 17 s with one \[C:run\]:
//! of EGSM900 and DCS1800 together, and with a card in also of the bands the phone has beside them, GSM 850 and PCS1900
//! on the 7610 and PCS1900 on the 6600 ([`Kind`]).
//! The receiver hears noise alone, so the DSP has to measure every channel, report, and take the next request, as the
//! DCT-4 phones' DSPs do without a network \[C: six builds over 30 minutes each, 27 to 31 scans, every level reported
//! below -104 dBm, every question whether the DSP is alive answered\].
//!
//! The software looks at its DSP every 32 s \[C:fw: `0x528B2D90`\]. Where it has heard nothing since its last look it
//! asks (`PN_ALIVE`, `DA/00`); where it has heard nothing since it asked it resets the chip (reason `0x09`,
//! `DSP_NO_RESPONSE`), which ends the run. The run goes on until four looks have passed since the first scan was asked
//! for and a question asked since then is answered, and holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - every scan reported (`3C/8B`, the forty strongest channels, the strongest first) with nothing found: its strongest
//!   channel below -104 dBm, where the software's own reading of the report ends \[C:fw: `0x529C08F2`\]; the last one
//!   asked for may still be running;
//! - the levels of the receiver's noise, for each kind of scan a phone's software asks for ([`Phone::kinds`]): the
//!   7610's worked out beforehand, for EGSM900 and DCS1800 in the mean -113.8 dBm over GSM 900's channels and -118.8
//!   over GSM 1800's, none above -108, so that all forty reported are GSM 900's; for GSM 850 and PCS1900 likewise, with
//!   39 or 40 of the forty GSM 850's. The 6600's upper bands read the same noise higher than its lower one, so its
//!   forty are theirs. With no receive tuning in the phone the DSP's code would read the same noise at about +20 dBm
//!   \[D\];
//! - the scan's table in the DSP's RAM: every channel of the bands asked for, each band's mean within 1 dB;
//! - every question since the first scan answered by the DSP's code within a look, and at least one asked;
//! - the current gauge measuring: its interrupt waited for with the mask's bit 6 clear, then served, which the 7610's
//!   driver shows by the mask and the 6600's by the status it clears ([`Phone::gauge_masks`]); its periods ended; at
//!   least [`GAUGE_READS`] reads of it in the last look; and its driver's failure flag clear ([`Phone::gauge_failed`]),
//!   which it sets where its wait for the interrupt ends with none, and then measures no more.
//!
//! It prints the scans with their levels, the questions and layer 1's other messages by their times and counts, never a
//! message's bytes. `NGFXE_LIVENESS_BUDGET` (steps) takes the run at least so far, for a look by hand. No firmware byte
//! is kept.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::RangeInclusive;

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{l1, res};
use ngfxe_mdi::transcript::{Dir, Transcript};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::steady;
use ngfxe_tests::soak::{SECOND, probes, secs};
use ngfxe_tests::{fail, knob, read_image, wd2};

/// The time between two of the software's looks at its DSP \[C:fw: `0x528B2D90`, called at every eighth turn of the
/// software watchdog's timer, `0x528B47C0`; C:run: 832.0 M steps apart\].
const LOOK: u64 = 32 * SECOND;
/// The looks to pass since the first scan was asked for: where the DSP stayed in its scan, the third reset the chip
/// \[C:run\].
const LOOKS: u64 = 4;
/// The weakest level the software takes for a cell's, in dBm: it reads a report down to the first level below it
/// \[C:fw: `0x529C08F2`\].
const WEAKEST: i8 = -104;
/// The run's end where what it waits for has not come: eleven looks past the first scan.
const LONGEST: u64 = 12_000_000_000;
/// Steps between two readings of the transcript.
const CHUNK: u64 = 100_000_000;

/// A phone the trial runs, and where its software keeps what the trial reads.
#[derive(Clone, Copy, Debug)]
struct Phone {
    build: &'static str,
    name: &'static str,
    /// The cellular software's current-gauge driver's failure flag, a byte of its state: set where its wait for the
    /// gauge's interrupt ends with none, beside its message `0x1A0015`, after which no timer starts its next
    /// measurement.
    gauge_failed: u32,
    /// Whether that driver masks the gauge's interrupt at each measurement's end, until the next one's set-up; one that
    /// doesn't takes the mask away once, as it starts.
    gauge_masks: bool,
    /// The scan's table in the DSP's RAM, a data word: every channel the scan measured with its level, a word each, the
    /// strongest first \[C:fw\].
    table: usize,
    /// The kinds of scan its software asks for.
    kinds: &'static [Kind],
}

/// The 7610 (the gauge driver's state at `0x8001D860`; its wait's end at `0x529A4C04`, which masks the interrupt, its
/// set-up at `0x529A4BA8`, which takes the mask away \[C:fw\]) and the 6600 (its state at `0x8001A9F4`; the same two at
/// `0x195810` and `0x1957C8` of the core, neither of which writes the mask: only its start does, at `0x195710`
/// \[C:fw\]; its table where the report's forty levels lie in the DSP's RAM \[C:run\]).
const PHONES: [Phone; 2] = [
    Phone {
        build: wd2::PHONES[0].0,
        name: wd2::PHONES[0].1,
        gauge_failed: 0x8001_D870,
        gauge_masks: true,
        table: 0x8AE1,
        kinds: &KINDS_7610,
    },
    Phone {
        build: wd2::PHONES[1].0,
        name: wd2::PHONES[1].1,
        gauge_failed: 0x8001_AA04,
        gauge_masks: false,
        table: 0x89A9,
        kinds: &KINDS_6600,
    },
];
/// The gauge's status bit its interrupt reports, and the mask's that holds it: bit 6 \[C:fw: the driver's handles
/// `0x00010040` and `0x00020040`\].
const GAUGE_BIT: u16 = 0x0040;
/// The gauge's reads in the last look at least: once S60 has started its driver measures about every 11 s, with some
/// 25 reads of the part each time, and two or three measurements fall in a look \[C:run: behaviour 29, ten
/// measurements and 249 reads from 1,100 M to 3,700 M steps\]; where it waited in vain nothing read the gauge again
/// \[C:run: 56 reads, none after 82.3 M steps, behaviour 28\]. The 6600's measures for 4 s in every 14 s, with some 180
/// reads \[C:run\].
const GAUGE_READS: u64 = 30;

/// The channels a report names \[C:fw: the DSP's `0x046D08`\].
const REPORTED: usize = 40;
/// The table's room, in channels: the widest scan's, EGSM900's and DCS1800's.
const TABLE_CHANNELS: usize = 548;

/// A kind of scan, by the band word the software asks for: the request's first word, its second the passes \[C:fw: the
/// DSP's reader at `0x80973E` keeps the word's four bits (`0x87A2`) and the passes' five (`0x90FA`)\]. The scan
/// measures its low band's channels with the word's bit 0 or 3 (`0x046AD6`), then its high band's with bit 1 or 2
/// (`0x046B7E`), and reads a level through a band's gain table: EGSM900's for bits 0 and 3, DCS1800's for bit 1,
/// PCS1900's for bit 2 (`0x019C09`). The receiver's model gives the same noise at every gain, so a band's level is set
/// by its table: the 7610's upper bands' LNA has 5 dB more gain, and they read the same noise 5 dB lower; the 6600's
/// upper bands' chain has less gain than its lower one's, and they read it higher.
#[derive(Debug)]
struct Kind {
    /// The band word.
    word: u8,
    /// Its bands, one or two.
    bands: &'static [Band],
    /// Whether a channel the scan measured is the first band's; the others are the second's.
    first: fn(u16) -> bool,
    /// The strongest channel reported, dBm.
    strongest: RangeInclusive<i8>,
    /// ... the last channel reported, held to 1 dB.
    last: i8,
    /// Which band's channels fill the report, by its place in `bands`, and how many of the forty are its at least.
    fills: (usize, usize),
}

impl Kind {
    /// How many channels the scan measures.
    fn channels(&self) -> usize {
        self.bands.iter().map(|band| band.channels).sum()
    }
}

/// A band of a scan: its name, how many channels of it the scan measures \[C:fw\], and the mean level the scan reads on
/// them with noise alone, dBm, held to 1 dB.
#[derive(Debug)]
struct Band {
    name: &'static str,
    channels: usize,
    noise: f64,
}

/// A [`Band`].
const fn band(name: &'static str, channels: usize, noise: f64) -> Band {
    Band { name, channels, noise }
}

/// The 7610's. EGSM900 (0 to 124, 975 to 1023) and DCS1800 (512 to 885), five passes: the scan asked for with no SIM
/// card in, and first with one \[C:run\]. Worked out before any run, as are the other kind's \[D: the arithmetic of the
/// DSP's code (its filter, its choice of a gain step, its logarithm, the scan's mean over its passes and rounding) on
/// the noise the receiver's model gives, with the tuning the factory writes, over 400 scans\]; RM-37 reads the same
/// noise at -108 to -117 dBm on its first band \[C: its runs\].
///
/// GSM 850 (128 to 251) and PCS1900 (512 to 810), six passes: asked for with a SIM card in, after the first scan of the
/// other kind and again later \[C:run: two of seven scans in 142 s\]. Measured first: their reports name forty GSM 850
/// channels at -111 to -113 dBm, and the table after one holds the 124 GSM 850 channels with a mean of -113.69 dBm,
/// then the 299 PCS1900 channels with -118.88 \[C:run, 16 December\]. Worked out beside it, as for the other kind
/// \[D: GSM 850 read through EGSM900's table, PCS1900 through its own, six passes: -113.77 and -118.77 in the mean,
/// the strongest reported -112 to -109, the last -114 to -113, and 39 or 40 of the forty GSM 850's\].
const KINDS_7610: [Kind; 2] = [
    Kind {
        word: 0x3,
        bands: &[band("GSM 900", 174, -113.8), band("GSM 1800", 374, -118.8)],
        first: is_gsm900,
        strongest: -112..=-108,
        last: -113,
        fills: (0, REPORTED),
    },
    Kind {
        word: 0xC,
        bands: &[band("GSM 850", 124, -113.8), band("PCS1900", 299, -118.8)],
        first: is_gsm850,
        strongest: -112..=-109,
        last: -113,
        fills: (0, REPORTED - 1),
    },
];

/// The 6600's. EGSM900 and DCS1800 as the 7610's; with a SIM card in also PCS1900 alone, eight passes, after the first
/// scan and again later \[C:run: three of eight scans in 219 s\]. Its receiver's chain has, with the tuning the
/// factory writes, 4 dB less gain in DCS1800 than in EGSM900 and 5 dB less in PCS1900
/// (`ngfxe_parts::rx_tuning::mjoelner`), so the same noise reads that much higher there \[D\], and the forty reported
/// are the upper band's. The level itself is the runs': EGSM900 -112.7 to -112.9 dBm in the mean over five scans,
/// DCS1800 -108.8 to -109.0, the strongest reported -106 or -105 and the last -108 or -107, PCS1900's strongest and
/// last like DCS1800's \[C:run\].
const KINDS_6600: [Kind; 2] = [
    Kind {
        word: 0x3,
        bands: &[band("GSM 900", 174, -112.9), band("GSM 1800", 374, -108.9)],
        first: is_gsm900,
        strongest: -107..=-105,
        last: -108,
        fills: (1, REPORTED),
    },
    Kind {
        word: 0x4,
        bands: &[band("PCS1900", 299, -107.9)],
        first: |_| true,
        strongest: -107..=-105,
        last: -107,
        fills: (0, REPORTED),
    },
];

/// The kind of scan a request's band word asks for, if the trial knows it.
fn kind_of(kinds: &'static [Kind], word: u8) -> Option<&'static Kind> {
    kinds.iter().find(|k| k.word == word)
}

/// A channel with the level measured on it, in dBm.
type Level = (u16, i8);

/// The levels in `pairs`: a channel and its level, a word each, the level's low byte read signed, as the software reads
/// it \[C:fw: `0x529C0880`\].
fn levels(pairs: &[u8]) -> Vec<Level> {
    pairs
        .chunks_exact(4)
        .map(|p| (u16::from_be_bytes([p[0], p[1]]), p[3].cast_signed()))
        .collect()
}

/// Whether a channel is EGSM900's.
fn is_gsm900(channel: u16) -> bool {
    matches!(channel, 0..=124 | 975..=1023)
}

/// Whether a channel is GSM 850's.
fn is_gsm850(channel: u16) -> bool {
    matches!(channel, 128..=251)
}

/// How many of `levels` are each band's of `kind`, with their mean in dBm.
fn by_band(kind: &Kind, levels: &[Level]) -> Vec<(usize, f64)> {
    let of = |k: usize| {
        let of: Vec<f64> = levels
            .iter()
            .filter(|(channel, _)| usize::from(!(kind.first)(*channel)) == k)
            .map(|(_, dbm)| f64::from(*dbm))
            .collect();
        (of.len(), of.iter().sum::<f64>() / of.len() as f64)
    };
    (0..kind.bands.len()).map(of).collect()
}

/// A scan of every channel the software asked for, its kind (`None`: a band word the trial doesn't know), and the DSP's
/// report of it, if one came before the next request.
struct Scan {
    at: u64,
    kind: Option<&'static Kind>,
    report: Option<Report>,
}

/// The DSP's report of a scan: its step, and the levels of the channels it names, the strongest first.
struct Report {
    at: u64,
    levels: Vec<Level>,
}

impl Report {
    /// The strongest channel's level.
    fn strongest(&self) -> Option<i8> {
        self.levels.first().map(|(_, dbm)| *dbm)
    }

    /// Whether its levels are those worked out for the receiver's noise in a scan of `kind`.
    fn is_noise(&self, kind: &Kind) -> bool {
        self.levels.len() == REPORTED
            && by_band(kind, &self.levels)[kind.fills.0].0 >= kind.fills.1
            && self.strongest().is_some_and(|dbm| kind.strongest.contains(&dbm))
            && self.levels.last().is_some_and(|(_, dbm)| dbm.abs_diff(kind.last) <= 1)
    }
}

/// The scans in the transcript, each with its report: 172 bytes \[C:fw: the DSP's `0x046D08`\], the header, the bands'
/// word, then the channels it names with their levels.
fn scans_in(t: &Transcript, kinds: &'static [Kind]) -> Vec<Scan> {
    let mut out: Vec<Scan> = Vec::new();
    for r in t.records() {
        let e = r.as_entry();
        match (r.dir, e.resource(), e.msg_id()) {
            (Dir::M2d, res::GSM_DSP_CS, l1::SCAN_CHANNELS) => out.push(Scan {
                at: r.at,
                kind: r.bytes.get(10).and_then(|w| kind_of(kinds, w & 0xF)),
                report: None,
            }),
            (Dir::D2m, res::L1_DSP, l1::ALL_RSSI_RESULTS) => {
                if let Some(s) = out.last_mut() {
                    s.report.get_or_insert_with(|| Report {
                        at: r.at,
                        levels: levels(r.bytes.get(12..).unwrap_or_default()),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// The scan's table as the DSP's RAM holds it now, its whole room: after a scan every channel of the two bands it was
/// asked for, the strongest first \[C:fw\], until the memory's next use.
fn table_of(s: &Session, table: usize) -> Vec<Level> {
    let Some(AnyNode::Wd2(n)) = s.assembled().machine.nodes().first() else {
        return Vec::new();
    };
    let fab = n.fab();
    let words = 2 * table..2 * table + 4 * TABLE_CHANNELS;
    fab.dsp
        .as_deref()
        .and_then(|d| fab.mem.stores.bytes(d.iram).get(words))
        .map_or_else(Vec::new, levels)
}

/// The current gauge as a chunk's end leaves it: its reads, its status, its mask, its periods ended, and its driver's
/// failure flag where the core's tables map it.
#[derive(Clone, Copy, Debug)]
struct Gauge {
    at: u64,
    reads: u64,
    status: u16,
    mask: u16,
    ended: u64,
    failed: Option<u8>,
}

/// The current gauge as the session stands, where the board fits one.
#[inline(never)]
fn gauge_of(s: &Session, failed: u32) -> Option<Gauge> {
    let Some(AnyNode::Wd2(n)) = s.assembled().machine.nodes().first() else {
        return None;
    };
    let fab = n.fab();
    let z = fab.d.zocus.as_ref()?;
    let failed = n
        .core()
        .mmu()
        .peek_pa(failed, |at| fab.word(at))
        .and_then(|pa| fab.peek(pa, 1))
        .and_then(|b| b.first().copied());
    Some(Gauge {
        at: s.steps(),
        reads: z.reads(),
        status: z.status(),
        mask: z.mask(),
        ended: n.gauge_periods().map_or(0, |p| p.ended()),
        failed,
    })
}

/// What the gauge's samples show: the sample its interrupt was first seen waited for at, the first after it with the
/// interrupt served, its periods ended, its reads in all and in the last look, its driver's failure flag where read.
struct Gauged {
    waited: Option<u64>,
    served: Option<u64>,
    ended: Option<u64>,
    reads: u64,
    lately: u64,
    failed: Option<u8>,
}

impl Gauged {
    /// From the samples, the run ended at `steps`. Its driver `masks` the interrupt once it is served
    /// ([`Phone::gauge_masks`]), or only clears the status's bit, which each period's end sets again: clear after a
    /// further period's end, somebody served it.
    #[inline(never)]
    fn of(gauges: &[Gauge], masks: bool, steps: u64) -> Gauged {
        let waited = gauges.iter().position(|g| g.ended > 0 && g.mask & GAUGE_BIT == 0);
        let served = waited.and_then(|w| {
            gauges[w..].iter().find(|g| {
                if masks {
                    g.mask & GAUGE_BIT != 0
                } else {
                    g.ended > gauges[w].ended && g.status & GAUGE_BIT == 0
                }
            })
        });
        let last = gauges.last();
        let look_ago = gauges.iter().rev().find(|g| g.at + LOOK <= steps);
        Gauged {
            waited: waited.map(|w| gauges[w].at),
            served: served.map(|g| g.at),
            ended: last.map(|g| g.ended),
            reads: last.map_or(0, |g| g.reads),
            lately: match (last, look_ago) {
                (Some(l), Some(a)) => l.reads - a.reads,
                _ => 0,
            },
            failed: gauges.iter().rev().find_map(|g| g.failed),
        }
    }

    /// Its line in the trial's report.
    #[inline(never)]
    fn line(&self, out: &mut String) {
        let at = |x: Option<u64>| x.map_or_else(|| String::from("-"), |a| a.to_string());
        let _ = write!(
            out,
            "\n  the current gauge: {} period(s) ended; its interrupt waited for @{}, served by @{}; {} read(s), {} in \
             the last look; its driver's failure flag {}",
            at(self.ended),
            at(self.waited),
            at(self.served),
            self.reads,
            self.lately,
            self.failed.map_or_else(|| String::from("unread"), |f| f.to_string()),
        );
    }

    /// The trial's checks of it.
    #[inline(never)]
    fn check(&self, c: &mut Checks) -> Result<(), Failed> {
        c.ok("the board's current gauge", self.ended.is_some())?;
        c.ok("the current gauge's periods ended", self.ended.is_some_and(|n| n > 0))?;
        c.ok(
            "the current gauge's interrupt waited for (the mask's bit 6 clear) and served (then set, or the status's \
             bit 6 clear after a further period)",
            self.served.is_some(),
        )?;
        c.ok(
            &format!(
                "at least {GAUGE_READS} reads of the current gauge in the last look ({})",
                self.lately
            ),
            self.lately >= GAUGE_READS,
        )?;
        c.eq("its driver's failure flag clear", self.failed, Some(0))
    }
}

/// The session of `die` with the holder `sim`, no cell on the air, its MDI transcript recorded; in a frame of its own
/// (a session's options are large).
#[inline(never)]
fn started(die: Vec<u8>, sim: &str) -> Result<Session, Failed> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(sim);
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
    s.record_mdi_transcript();
    Ok(s)
}

/// The die started again with the holder `sim` (as `--sim` spells it), run past its first scan (the module's text).
fn silence(c: &mut Checks, phone: Phone, sim: &str) -> Result<(), Failed> {
    let die = read_image(phone.build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(phone.build)
        .ok_or_else(|| fail(format!("{}: not registered", phone.build)))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let mut s = started(die, sim)?;
    let at_least = knob::budget("NGFXE_LIVENESS_BUDGET", 0);
    let (mut bytes, mut events) = (Vec::new(), Vec::new());
    // the tables of the scans read whole, by the step the scan was asked for at
    let mut tables: BTreeMap<u64, Vec<Level>> = BTreeMap::new();
    // the current gauge at each chunk's end
    let mut gauges: Vec<Gauge> = Vec::new();
    let t0 = std::time::Instant::now();
    let (stop, steps, t, scans, asked) = loop {
        let stop = s.run(GuestDuration::Steps(CHUNK));
        s.drain_mdi_transcript(&mut bytes);
        s.drain_events(&mut events);
        events.clear();
        gauges.extend(gauge_of(&s, phone.gauge_failed));
        let (_, t) = mdit::decode(&bytes).map_err(fail)?;
        let (steps, scans) = (s.steps(), scans_in(&t, phone.kinds));
        // the DSP's RAM still holds the last scan's table where it begins with what the DSP reported
        if let Some(Scan {
            at,
            report: Some(report),
            ..
        }) = scans.last()
            && !report.levels.is_empty()
            && !tables.contains_key(at)
        {
            let table = table_of(&s, phone.table);
            if table.starts_with(&report.levels) {
                tables.insert(*at, table);
            }
        }
        // the software's questions since it asked for its first scan, each with the DSP's answer
        let first = scans.first().map_or(u64::MAX, |scan| scan.at);
        let asked: Vec<(u64, Option<u64>)> = probes(&t).into_iter().filter(|(at, _)| *at > first).collect();
        let past = steps >= first.saturating_add(LOOKS * LOOK);
        let answered = asked.last().is_some_and(|(_, answer)| answer.is_some());
        let over = !matches!(stop, RunStop::Budget);
        if over || steps >= LONGEST.max(at_least) || (past && answered && steps >= at_least) {
            break (stop, steps, t, scans, asked);
        }
    };
    let looks = scans.first().map_or(0, |scan| (steps - scan.at) / LOOK);
    let mut out = format!(
        "wd2_liveness {}, --sim {sim}: the run ended at step {steps} ({}; {stop:?}) after {:.0} s of host time: \
         {} scan(s); {looks} look(s) of the software at its DSP since the first was asked for, {} of them with a \
         question, {} answered",
        phone.build,
        secs(steps),
        t0.elapsed().as_secs_f64(),
        scans.len(),
        asked.len(),
        asked.iter().filter(|(_, answer)| answer.is_some()).count(),
    );
    for scan in &scans {
        let Some(kind) = scan.kind else {
            let _ = write!(
                out,
                "\n  scan of a band word the trial doesn't know asked for @{}",
                scan.at
            );
            continue;
        };
        // each band's figure with its name, in the kind's order
        let each = |figures: Vec<String>| {
            let named: Vec<String> = figures
                .into_iter()
                .zip(kind.bands)
                .map(|(figure, band)| format!("{figure} {}", band.name))
                .collect();
            named.join(" and ")
        };
        let names: Vec<&str> = kind.bands.iter().map(|band| band.name).collect();
        let _ = write!(
            out,
            "\n  scan of {} asked for @{} ({}): ",
            names.join(" and "),
            scan.at,
            secs(scan.at)
        );
        let Some(report) = &scan.report else {
            out.push_str("no report");
            continue;
        };
        let _ = write!(out, "reported {} later", secs(report.at - scan.at));
        if let (Some((_, first)), Some((_, last))) = (report.levels.first(), report.levels.last()) {
            let named = by_band(kind, &report.levels);
            let named = each(named.iter().map(|(n, _)| format!("{n} channel(s) of")).collect());
            let _ = write!(out, ": {named}, {first} to {last} dBm");
        }
        if let Some(table) = tables.get(&scan.at) {
            let measured = table.get(..kind.channels()).unwrap_or_default();
            let means = by_band(kind, measured);
            let means = each(means.iter().map(|(_, dbm)| format!("{dbm:.2} dBm on")).collect());
            let _ = write!(out, "; in the mean of every channel {means}");
        }
    }
    for (at, answer) in &asked {
        let answer = answer.map_or_else(
            || String::from("no answer"),
            |x| format!("answered {} steps later", x - at),
        );
        let _ = write!(out, "\n  question @{at} ({}): {answer}", secs(*at));
    }
    // layer 1's messages by direction, resource and message: how many, and the first
    let mut l1_messages: BTreeMap<(&str, u8, u8), (u64, u64)> = BTreeMap::new();
    for r in t.records() {
        let e = r.as_entry();
        if matches!(e.resource(), res::GSM_DSP_CS | res::L1_DSP) {
            let n = l1_messages
                .entry((r.dir.name(), e.resource(), e.msg_id()))
                .or_insert((0, r.at));
            n.0 += 1;
        }
    }
    for ((dir, resource, message), (n, first)) in &l1_messages {
        let _ = write!(out, "\n  {dir} {resource:02X}/{message:02X} x{n}, the first @{first}");
    }
    let gauge = Gauged::of(&gauges, phone.gauge_masks, steps);
    gauge.line(&mut out);
    say(&out);
    gauge.check(c)?;
    c.eq(
        "no stop on the way",
        format!("{stop:?}"),
        format!("{:?}", RunStop::Budget),
    )?;
    steady(&s)?;
    c.ok("a scan asked for", !scans.is_empty())?;
    c.eq(
        "every scan of a band word the trial knows: the scans (their steps) of another",
        scans
            .iter()
            .filter(|scan| scan.kind.is_none())
            .map(|scan| scan.at)
            .collect::<Vec<_>>(),
        Vec::new(),
    )?;
    let reports: Vec<&Report> = scans.iter().filter_map(|scan| scan.report.as_ref()).collect();
    c.ok("a scan reported", !reports.is_empty())?;
    c.ok(
        "every scan reported, but for the last where it was asked for within the last look's time",
        scans
            .iter()
            .enumerate()
            .all(|(i, scan)| scan.report.is_some() || (i + 1 == scans.len() && steps - scan.at < LOOK)),
    )?;
    c.eq(
        "nothing found: the reports (their steps) whose strongest channel the software would take for a cell's",
        reports
            .iter()
            .filter(|report| report.strongest().is_none_or(|dbm| dbm >= WEAKEST))
            .map(|report| report.at)
            .collect::<Vec<_>>(),
        Vec::new(),
    )?;
    c.eq(
        "each report's levels the ones worked out for noise alone: the reports (their steps) where they are not",
        scans
            .iter()
            .filter_map(|scan| Some((scan.kind?, scan.report.as_ref()?)))
            .filter(|(kind, report)| !report.is_noise(kind))
            .map(|(_, report)| report.at)
            .collect::<Vec<_>>(),
        Vec::new(),
    )?;
    c.ok("a scan's table read whole from the DSP's RAM", !tables.is_empty())?;
    for (at, table) in &tables {
        let Some(kind) = scans.iter().find(|scan| scan.at == *at).and_then(|scan| scan.kind) else {
            continue;
        };
        let bands = by_band(kind, table.get(..kind.channels()).unwrap_or_default());
        let names: Vec<&str> = kind.bands.iter().map(|band| band.name).collect();
        c.eq(
            &format!("the scan @{at}: every channel of its bands measured, {names:?}"),
            bands.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            kind.bands.iter().map(|band| band.channels).collect::<Vec<_>>(),
        )?;
        let noise: Vec<f64> = kind.bands.iter().map(|band| band.noise).collect();
        c.ok(
            &format!("the scan @{at}: each band's mean within 1 dB of {noise:?} ({bands:.2?})"),
            bands
                .iter()
                .zip(&noise)
                .all(|((_, dbm), want)| (dbm - want).abs() <= 1.0),
        )?;
    }
    c.ok(
        &format!("at least {LOOKS} looks since the first scan was asked for ({looks})"),
        looks >= LOOKS,
    )?;
    c.ok("a question asked since", !asked.is_empty())?;
    c.ok(
        "every question since answered by the DSP's code within a look",
        asked.iter().all(|(at, answer)| answer.is_some_and(|x| x - at < LOOK)),
    )
}

fn main() {
    let leg = |phone: Phone, sim: &'static str, holder: &str| {
        let name = format!(
            "wd2: the {}'s DSP answers its cellular software past its band scans with no network on the air, \
             {holder}: each scan reported with nothing found, each question whether it is alive answered, no reset \
             of the chip",
            phone.name
        );
        trial::on_die(&name, phone.build, false, move |c| silence(c, phone, sim))
    };
    trial::run(
        PHONES
            .into_iter()
            .flat_map(|phone| {
                [
                    leg(phone, "none", "no SIM card in"),
                    leg(phone, dct4_wd2::SIM, "the built-in SIM card in"),
                ]
            })
            .collect(),
    );
}
