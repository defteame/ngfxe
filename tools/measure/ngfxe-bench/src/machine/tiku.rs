// SPDX-License-Identifier: MPL-2.0

//! The TIKU machine a class runs (the feature `tiku`): the machine `ngfxe run --flash DIE` opens, the session's own
//! (its options and their defaults, its world, the board's other media from the files beside the die, its `--keys`,
//! its restore, its identity), taken out of the session to run on the bench's runner, which answers its built-in
//! sounds as the command line does (`crate::sounds`): from the same presses the bench and the command line reach the
//! same state. Its DSP is resolved as the command line resolves it (`--dsp lle` stands; `--dsp hle` is judged against
//! the program; none given, the build's default); it camps on the default cell, or on the one `--net` names in the command
//! line's words ([`cell`]). The camera's scene is the test card, and the UPP's own speed switches name nothing on it.

use ngfxe_assembly::{AnyNode, Assembled};
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{
    CellOptions, DspChoice, ImageSource, Internet, MicOptions, NetHost, NetHostEvent, SessionOptions,
};
use ngfxe_emu_session::dsp::DspRequest;
use ngfxe_emu_session::open::{media, tiku};
use ngfxe_emu_session::{Input, InputError, Session, SessionInputs};

use super::Opts;

/// Whether `die` is a TIKU image (the TIKU opener's reading).
#[must_use]
pub(crate) fn reads_as(die: &[u8]) -> bool {
    tiku::reads_as(die)
}

/// A file beside the die, read as `ngfxe run` reads one (the host link's `file_beside`): one that is not there is
/// [`ngfxe_emu_session::InputWhy::Missing`], which the session judges (a SIM or memory card's: a new card, an empty
/// slot); one that is there and cannot be read, the session's refusal.
fn file_beside(path: &str) -> Input<Vec<u8>> {
    std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => InputError::missing(BlobKind::Image, path),
        _ => InputError::cannot_open(BlobKind::Image, path),
    })
}

/// `--call-in STEP:FROM` each, as `ngfxe run` takes it: a call for the phone from FROM at step STEP (a count: `420M`).
///
/// # Errors
///
/// One that is not `STEP:FROM`.
fn calls(given: &[String]) -> Result<Vec<NetHostEvent>, String> {
    given
        .iter()
        .map(|c| {
            let (at, from) = c
                .split_once(':')
                .filter(|(_, f)| !f.is_empty())
                .ok_or_else(|| format!("--call-in {c}: STEP:FROM"))?;
            let at = ngfxe_emu_spec::count::parse_count_all(at).ok_or_else(|| format!("--call-in {c}: STEP:FROM"))?;
            Ok(NetHostEvent {
                at,
                what: NetHost::Call { from: from.to_owned() },
            })
        })
        .collect()
}

/// `--net off|KEY=VAL,…` as `ngfxe run` takes it (`ngfxe_args::values::net_cell`, with its rule for the streaming
/// server); none given, the default cell. The bench fetches nothing for the phone, so the internet through this computer
/// (`internet=host`) and the relay over it are refused: the operator's own pages (`internet=operator`) come from the
/// machine's network.
///
/// # Errors
///
/// A key or a value the command line does not take, or one of those two.
fn cell(spec: Option<&str>) -> Result<CellOptions, String> {
    let mut c = CellOptions::default();
    let Some(spec) = spec else {
        return Ok(c);
    };
    if !ngfxe_args::values::net_cell(&mut c, spec) {
        return Err(format!("--net {spec}: off or KEY=VAL,…, as `ngfxe run` takes it"));
    }
    if c.internet == Internet::Host || c.relay {
        return Err(format!(
            "--net {spec}: the bench has no internet to fetch from; internet=operator has the operator's own pages"
        ));
    }
    if c.stream && !c.stream_possible() {
        return Err(format!("--net {spec}: stream=on needs gprs=1,internet=operator"));
    }
    Ok(c)
}

/// The TIKU node's own speed switches `--tiku-on` names, turned on, then those `--tiku-off` names, turned off. The bench
/// sets them last, after the switches it sets on every node by name (`super::finish`): a name the TIKU node shares
/// with the UPP's (`quiet-ports`, `mcu-lead`) is then as asked, not as the bench's own `--quiet-ports` or `--mcu-lead`
/// left it.
///
/// # Errors
///
/// A name the TIKU node does not know.
pub(crate) fn turn_off(a: &mut Assembled, o: &Opts) -> Result<(), String> {
    if !matches!(a.machine.step_node_mut(), AnyNode::Tiku(_)) {
        return Ok(());
    }
    for (name, on) in o
        .tiku
        .iter()
        .filter(|(_, on)| *on)
        .chain(o.tiku.iter().filter(|(_, on)| !*on))
    {
        if !a.machine.step_node_mut().set_speed(name, *on) {
            return Err(format!(
                "{} {name}: one of {}, {}, {}, {}, {}",
                if *on { "--tiku-on" } else { "--tiku-off" },
                ngfxe_node_tiku::levers::ALL.join(", "),
                ngfxe_node_tiku::levers::MCU_LEAD_XLAT,
                ngfxe_node_tiku::levers::MCU_LEAD_BACK,
                ngfxe_node_tiku::levers::DSPS_APART_BACK,
                ngfxe_node_tiku::levers::DSPS_APART_FALL_BACK
            ));
        }
    }
    Ok(())
}

/// The TIKU machine `o` asks for on `die`: the one `ngfxe run --flash DIE` opens, taken out of the session to run on
/// the bench's runner (`Session::into_assembled`), so a class runs the machine a person's session runs: the session's
/// options and their defaults (the microphone's built-in sample unless `--mic none`), its world (the default cell or
/// `--net`'s, `--call-in`'s calls), the board's other media from the files beside the die, its `--keys` queued, `snapshot`
/// restored (the die hashed where a snapshot is read or written), its identity; the bench's own placement of the
/// translators' threads. The MCU's translator is then made as `--mcu-xlat` asks. The bench answers the machine's
/// built-in sounds as the command line does (`crate::sounds`).
///
/// # Errors
///
/// An option the TIKU node does not take here, a `--call-in` not `STEP:FROM`, the session's refusal.
#[inline(never)]
pub(crate) fn open_tiku(die: &[u8], o: &Opts, snapshot: Option<&[u8]>) -> Result<Box<Assembled>, String> {
    if o.camera.is_some() {
        return Err(String::from("--camera: a TIKU machine here has the camera's test card"));
    }
    // boxed, as the session boxes them: the options are large
    let mut so = Box::new(SessionOptions::default());
    so.net.cell = cell(o.net.as_deref())?;
    // the die's file as `run` resolved the build (a file, or the build's die in the cache): the session's `--flash`
    // image, beside which the board's other media lie
    let path = o
        .build
        .as_deref()
        .and_then(|b| ngfxe_testkit::corpus::die_or_file(b).ok())
        .map_or_else(|| String::from("final.nor"), |p| p.display().to_string());
    so.media.image = Some(ImageSource::Flash(HostPath(path)));
    so.outputs.quiet = true;
    if o.lle {
        so.machine.dsp = DspChoice::Lle;
    }
    so.scripts.keys = o.keys.clone();
    let asks = o.asks.as_deref();
    so.net.host = calls(asks.map_or(&[][..], |a| &a.call_in))?;
    so.mic = asks.and_then(|a| a.mic.as_ref()).map(|m| MicOptions {
        wav: HostPath(m.clone()),
    });
    so.run.steps = o.steps.unwrap_or(0);
    if snapshot.is_some() {
        so.snapshots.restore = Some(HostPath(
            o.snap_in.clone().unwrap_or_else(|| String::from("the snapshot")),
        ));
    }
    so.snapshots.out = o.snap_out.clone().map(HostPath);
    // the MCU's blocks compiled on their own threads, placed as `ngfxe run`'s
    let place = o.place.clone().unwrap_or_else(super::placement);
    let beside = place.clone();
    let mut inputs = SessionInputs {
        image: Some(Ok(die.to_vec())),
        restore: snapshot.map(|b| Ok(b.to_vec())),
        // the host answers the built-in sounds (`crate::sounds`) unless the run says `--sounds none`
        sounds: o.hears(),
        spawn: Some(super::Spawner::new(move |job| super::placed(&place, job))),
        core: Some(super::Spawner::new(move |job| super::beside(&beside, job))),
        ..SessionInputs::default()
    };
    // the files the session reads beside its image (the board's other media, the SIM card's, a memory card's), by the
    // names it gives them (`tiku.nand`), each read as `ngfxe run` reads them
    for (slot, at) in media::media_beside(&so, &inputs) {
        inputs.media.push((slot, file_beside(&at)));
    }
    // the DSP as `ngfxe run` resolves it at the edge: `--dsp lle` stands; `--dsp hle` is judged against the program;
    // none given, each slot runs its build's default
    if !o.lle {
        let request = if o.dsp_named {
            DspRequest::All(DspChoice::Hle)
        } else {
            DspRequest::Default
        };
        if let Some(edge) =
            ngfxe_emu_session::dsp::at_the_edge(&so, &inputs, &request).map_err(|why| format!("--dsp: {why}"))?
        {
            so.machine.dsp = edge.choice;
        }
    }
    let s = Session::open(*so, inputs).map_err(|e| {
        e.lines.join(
            "
",
        )
    })?;
    let mut a = s.into_assembled();
    // the MCU's translator, made as its schedule says
    if let AnyNode::Tiku(n) = a.machine.step_node_mut()
        && (o.mcu_xlat.is_some() || o.mcu_sched.is_some())
    {
        use ngfxe_node_tiku::mcu_xlat::{McuXlatMode, McuXlatSetup};
        use ngfxe_node_upp::mcu_xlat::McuXlatMode as Asked;
        let mode = match o.mcu_xlat {
            Some(Asked::Off) => McuXlatMode::Off,
            Some(Asked::On) => McuXlatMode::On,
            Some(Asked::Check) => McuXlatMode::Check,
            None => n.mcu_xlat_mode(),
        };
        let s = super::mcu_setup(o.mcu_sched.as_deref())?;
        let setup = McuXlatSetup {
            hot: s.hot,
            here: s.here,
            follow: s.follow,
            resumes: s.resumes,
            decline: s.decline,
            ..McuXlatSetup::default()
        };
        n.set_mcu_xlat_with(mode, setup)
            .map_err(|e| format!("--mcu-xlat: {e}"))?;
    }
    Ok(a)
}

/// `run`'s lines of a TIKU machine: its DSPs' runs and its MCU's translator (in a function of their own, so `run`'s frame
/// stays small).
#[inline(never)]
pub(crate) fn say_run(a: &Assembled) {
    for rep in [
        dsp_report(a),
        xlat_reports(a),
        wait_report(a),
        lead_report(a),
        phase_report(a),
        apart_report(a),
        packet_report(a),
    ]
    .into_iter()
    .flatten()
    {
        println!("{rep}");
    }
}

/// A TIKU machine's translators' reports as `--carry` put them in, before its run (each line under `carried`): the
/// run's own counts are the end's less these.
#[inline(never)]
pub(crate) fn say_carried(a: &Assembled) {
    for l in xlat_reports(a).iter().flat_map(|r| r.lines()) {
        println!("carried   {l}");
    }
}

/// `exact`'s lines of class `name`'s TIKU machine: its MCU's translator. Whether its lockstep, where it checks, found no
/// difference.
#[inline(never)]
#[must_use]
pub(crate) fn say_exact(name: &str, a: &Assembled) -> bool {
    for l in [
        xlat_reports(a),
        wait_report(a),
        lead_report(a),
        phase_report(a),
        apart_report(a),
        packet_report(a),
    ]
    .iter()
    .flatten()
    .flat_map(|r| r.lines())
    {
        println!("exact     {name}: {l}");
    }
    mcu_checks(a).is_none_or(|(_, differ)| differ == 0)
}

/// How a TIKU machine's DSPs ran in this process: each one's runs, its idles and the wakes from them (a run ahead counts
/// once, however many steps it crossed).
#[must_use]
fn dsp_report(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let s = n.dsp_agents()?.each_ref().map(|d| *d.agent.stats());
    let m = a.machine.stats();
    Some(format!(
        "tikudsp   C-DSP {} run(s), {} idle(s), {} wake(s); A-DSP {} run(s), {} idle(s), {} wake(s); {} step(s) in {} \n         DSP batch(es)",
        s[0].runs, s[0].idles, s[0].wakes, s[1].runs, s[1].idles, s[1].wakes, m.dsp_batch_steps, m.dsp_batches
    ))
}

/// A TIKU machine's translators' lines, where it has any: the MCU's, then each DSP's under its name.
#[must_use]
fn xlat_reports(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let mut out = n.mcu_xlat_report().unwrap_or_default();
    for (k, who) in ["C-DSP", "A-DSP"].into_iter().enumerate() {
        if let Some(r) = n.dsp_xlat_report(k) {
            out.push_str(&format!(
                "{who}
{r}"
            ));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// A TIKU machine's MCU waiting loops: the passes recorded and passed over, the counting loops (`mcuwait`).
#[must_use]
fn wait_report(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    Some(n.mcu_wait_stats().line())
}

/// A TIKU machine's MCU leads over an awake DSP (`mcu-lead`), where any was taken.
#[must_use]
fn lead_report(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let s = n.mcu_lead_stats();
    (s.leads != 0).then(|| {
        n.mcu_lead_lines().join(
            "
",
        )
    })
}

/// A TIKU machine's device phases (`phases`): how many ran and what touched their steps, the MCU's device accesses that
/// touched nothing, and the quiet window's weighings from the blocks' kept dues (with `kept-dues.check`, the kept ones
/// found wrong).
#[must_use]
fn phase_report(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let f = n.fab();
    let mut lines: Vec<String> = f
        .ends
        .lines()
        .into_iter()
        .filter(|l| {
            l.contains("device phases")
                || l.contains("the MCU's device accesses")
                || l.contains("the memory both reach")
                || l.contains(" run(s):")
        })
        .collect();
    lines.push(f.dues.line());
    Some(
        lines
            .iter()
            .map(|l| l.replacen("dsp-runs  ", "phases    ", 1))
            .collect::<Vec<_>>()
            .join(
                "
",
            ),
    )
}

/// A TIKU machine's windows with its two DSPs apart (`dsps-apart`), where any was taken.
#[must_use]
fn apart_report(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let s = n.dsps_apart_stats();
    let two = n.two_cores_lines();
    (s.windows != 0 || !two.is_empty()).then(|| {
        let mut l = s.lines();
        l.push(n.dsps_apart_ports());
        l.extend(two);
        l.join(
            "
",
        )
    })
}

/// The packets a TIKU machine and its network exchanged (`vnet: sndcp`, both ways), where there were any: what says that
/// a scene on a cell with GPRS moved data at all.
#[must_use]
fn packet_report(a: &Assembled) -> Option<String> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let mut net = String::new();
    n.fab().d.net.report(&mut net).ok()?;
    net.lines()
        .find(|l| l.starts_with("vnet: sndcp ") && !l.contains(" npdus=0  dl npdus=0 "))
        .map(String::from)
}

/// The lockstep's verdict of a TIKU machine whose MCU translator checks: the runs checked, differing.
#[must_use]
fn mcu_checks(a: &Assembled) -> Option<(u64, u64)> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    n.mcu_xlat_checks()
}

/// A TIKU machine's own counts as they stand (the core's and the cores' since power-on): the MCU's instructions, each
/// DSP's instructions retired, and the bus accesses of the MCU's space (read, written, faulting) — `None` for any other
/// node.
#[must_use]
pub(crate) fn counts(a: &Assembled) -> Option<([u64; 3], [u64; 3])> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let mcu = n.core().counts().steps;
    let dsp = n
        .dsp_agents()
        .map_or([0, 0], |g| [g[0].agent.core().instret(), g[1].agent.core().instret()]);
    let v = n.fab().view.counters();
    Some(([mcu, dsp[0], dsp[1]], [v.n_reads, v.n_writes, v.n_unmapped]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--net` names the cell in the command line's words: the operator's pages over GPRS, no cell, the default cell.
    #[test]
    fn a_cell_is_named_in_the_command_line_s_words() {
        assert_eq!(cell(None).unwrap(), CellOptions::default());
        assert!(!cell(Some("off")).unwrap().on);
        let web = cell(Some("gprs=1,internet=operator")).unwrap();
        assert!(web.on && web.gprs && web.internet == Internet::Operator);
        assert!(cell(Some("gprs=1,internet=operator,stream=on")).unwrap().stream);
    }

    /// A key, a value or a pair the command line refuses is refused, and so is what the bench cannot serve; the machine
    /// is not built with any of them, nor with a camera's scene.
    #[test]
    fn a_wrong_cell_is_refused() {
        for spec in [
            "on",
            "gprs",
            "gprs=2",
            "gprs=1,internet=wap",
            "gprs=1,web=on",
            "gprs=1,internet=host",
            "gprs=1,internet=host,relay=on",
            "stream=on",
            "internet=operator,stream=on",
        ] {
            let why = cell(Some(spec)).expect_err(spec);
            assert!(why.starts_with(&format!("--net {spec}: ")), "{why}");
            let args = ["b", "--net", spec].map(String::from);
            let o = crate::machine::opts(&args).unwrap();
            assert_eq!(open_tiku(&[], &o, None).err(), Some(why));
        }
        let args = ["b", "--camera", "pattern"].map(String::from);
        let o = crate::machine::opts(&args).unwrap();
        assert!(open_tiku(&[], &o, None).err().unwrap().starts_with("--camera: "));
    }
}
