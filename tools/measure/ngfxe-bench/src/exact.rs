// SPDX-License-Identifier: MPL-2.0

//! `exact`: **a speed lever's exactness on the classes**. Each class (LLE mode's, or those `--only` names) runs from
//! its held state with its keys, as `classes` runs it, in two machines of this process: the reference, with the
//! switches `--against` names (default `--mcu-wait off`: the MCU's waiting loops interpreted instruction by
//! instruction, the machine without the wait-loop skip), and the machine as built. Both run to `--points` points over
//! the class's stretch (default 5: four inside it and its end); at each their D4SN snapshots must be byte-identical and
//! the stops equal, and at the end the sound each rendered and the lines each reported, folded (`run --hashes`' folds).
//!
//! Each point is the end of both runs up to it ([`run_both`]), so a sleeping machine stops there too: a sleep skip is
//! taken whole past a slice's end but never past the run's, and its length depends on the switches. Where the two still
//! stand at different steps, that is the difference reported: snapshots of two steps differ in every clock.
//!
//! The speed bench measures a lever; this checks whether it moved anything where the lever acts (the games' idle spin,
//! a call, the boot), on the dies and held states the classes keep. Differences of the kind it catches: a DMA's accesses
//! through the MCU's view inside a recorded pass multiplied into the view's counts; the I-bit observer's last set and
//! clear stale where a run ends with the MCU virtual.
//!
//! The two take their stretches by turns, the first to go changing at each point, and each stretch's cost is the machine
//! thread's CPU cycles: the `cost` line gives both sides' totals and the machine's cost over the reference's, pair by
//! pair (their median). The pairs lie within a second or two of each other, so a loaded host slows both alike: a ratio
//! for choosing what to measure, never a speed.
//!
//! Exit 1 when a step, a snapshot, a stop or a fold differs (the first differing section named), 0 when every one is
//! the same.

use std::path::PathBuf;

use ngfxe_emu_machine::RunStop;
use ngfxe_testkit::cpu;

use crate::class_file::Classes;
use crate::machine::{self, BenchRunner};
use crate::prep;
use ngfxe_trial_builds::held;

/// What `exact` is asked.
pub(crate) struct Ask {
    /// The classes' file.
    pub(crate) file: PathBuf,
    /// The classes to run (empty: every LLE class).
    pub(crate) only: Vec<String>,
    /// The points a class's stretch is compared at.
    pub(crate) points: u64,
    /// The reference's switches, `run`'s spelling.
    pub(crate) against: Vec<String>,
    /// The machine's own (a lever off as built, on here: `--mcu-blocks on`; or a way of making a lever's work:
    /// `--mcu-xlat-sched`, its lockstep `--mcu-xlat check`).
    pub(crate) with: Vec<String>,
    /// The built `ngfxe` that makes the held states the cache lacks (`--ngfxe`; [`crate::prep`]).
    pub(crate) ngfxe: Option<PathBuf>,
}

/// The DSP's poll wait in class `name`'s machine `m`, as `run`'s line ([`crate::run::poll_line`]); a separate
/// function, to keep it out of [`exact`]'s stack frame.
#[inline(never)]
fn poll_line(name: &str, m: &ngfxe_assembly::Assembled) {
    if let Some(l) = m
        .machine
        .nodes()
        .first()
        .and_then(ngfxe_assembly::AnyNode::upp)
        .and_then(ngfxe_node_upp::UppNode::lle)
    {
        crate::run::poll_line(name, l);
    }
}

/// The held state `name`'s start for a class on the die at `die`: its snapshot's path, bytes and step, and the state's
/// options (`prep::start`). Apart from [`exact`], whose frame would pass the stack-size lint's 16 KiB with it.
///
/// # Errors
///
/// As `prep::start`; the snapshot unreadable or not a D4SN.
fn held_start(
    all: &Classes,
    name: &str,
    die: &std::path::Path,
    cache: &std::path::Path,
    scene: &std::path::Path,
    ngfxe: Option<&std::path::Path>,
) -> Result<(PathBuf, Vec<u8>, u64, Vec<String>), String> {
    let s = prep::start(all, name, die, cache, scene, ngfxe, |l| println!("  {l}"))?;
    let bytes = std::fs::read(&s.snap).map_err(|e| format!("{}: {e}", s.snap.display()))?;
    let info = ngfxe_emu_state::d4sn::read_header(&bytes, "the held snapshot")
        .map_err(|e| format!("{}: {}", s.snap.display(), e.why))?;
    Ok((s.snap, bytes, info.steps, s.args))
}

/// The two machines' answers to their built-in sounds, where they are the session's (a TIKU machine's,
/// `crate::sounds`), each from step `s0` where its options let it hear them (`hears`), those a restored state calls for
/// answered now; boxed and apart from [`exact`], whose frame would pass the stack-size lint's 16 KiB with them.
#[inline(never)]
fn sounds_of(
    a: &mut ngfxe_assembly::Assembled,
    b: &mut ngfxe_assembly::Assembled,
    s0: u64,
    restored: bool,
    hears: (bool, bool),
) -> Option<Box<(crate::sounds::Answers, crate::sounds::Answers)>> {
    if !crate::sounds::sessions(b) {
        return None;
    }
    let mut pair = Box::new((
        crate::sounds::Answers::new(s0, hears.0),
        crate::sounds::Answers::new(s0, hears.1),
    ));
    if restored {
        pair.0.after_load(a);
        pair.1.after_load(b);
    }
    Some(pair)
}

/// What the two machines' runs cost, the machine thread's CPU cycles by point: the reference's, the machine's.
#[derive(Default)]
struct Costs(Vec<(u64, u64)>);

impl Costs {
    /// The `cost` line for class `name`; none where the host has no such clock.
    fn line(&self, name: &str) -> Option<String> {
        let (a, b) = self.0.iter().fold((0, 0), |s, c| (s.0 + c.0, s.1 + c.1));
        if a == 0 || b == 0 {
            return None;
        }
        let ratios: Vec<f64> = self.0.iter().map(|c| c.1 as f64 / c.0.max(1) as f64).collect();
        Some(format!(
            "exact     {name}: cost {:.3} G cycles the reference, {:.3} the machine: {:.4} of it, median {:.4}; by point {}",
            a as f64 / 1e9,
            b as f64 / 1e9,
            b as f64 / a as f64,
            crate::ab::median(&ratios),
            ratios.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(" ")
        ))
    }
}

/// Both machines run to step `at` (in the command line's slices, their sounds answered, where `sounds` has them), the
/// end of each run (`Machine::set_run_end`; the session's is the class's last step, and a skip up to it would pass the
/// point), the reference first at every other point: their stops, what each took added to `costs`. Apart from
/// [`exact`], as [`sounds_of`].
#[inline(never)]
fn run_both(
    a: &mut ngfxe_assembly::Assembled,
    b: &mut ngfxe_assembly::Assembled,
    (ra, rb): (&mut BenchRunner<()>, &mut BenchRunner<()>),
    sounds: Option<&mut (crate::sounds::Answers, crate::sounds::Answers)>,
    at: u64,
    costs: &mut Costs,
) -> (RunStop, RunStop) {
    a.machine.set_run_end(Some(at));
    b.machine.set_run_end(Some(at));
    let (x, y) = match sounds {
        Some((x, y)) => (Some(x), Some(y)),
        None => (None, None),
    };
    fn one(
        m: &mut ngfxe_assembly::Assembled,
        r: &mut BenchRunner<()>,
        sounds: Option<&mut crate::sounds::Answers>,
        at: u64,
    ) -> (RunStop, u64) {
        let c = cpu::thread_cycles().unwrap_or(0);
        let stop = match sounds {
            Some(s) => s.run_to(m, r, at),
            None => m.machine.run(r, at),
        };
        (stop, cpu::thread_cycles().unwrap_or(0).saturating_sub(c))
    }
    let (sa, sb) = if costs.0.len().is_multiple_of(2) {
        let sa = one(a, ra, x, at);
        (sa, one(b, rb, y, at))
    } else {
        let sb = one(b, rb, y, at);
        (one(a, ra, x, at), sb)
    };
    costs.0.push((sa.1, sb.1));
    (sa.0, sb.0)
}

/// What differs at point `at` between the reference and the machine, in that order: the steps they stand at, else the
/// first section of their snapshots that differs; `None` where the two files are the same bytes.
///
/// # Errors
///
/// A snapshot that is not a well-framed D4SN.
fn differs_at(at: u64, steps: (u64, u64), snaps: (&[u8], &[u8])) -> Result<Option<String>, String> {
    if steps.0 != steps.1 {
        return Ok(Some(format!(
            "at step {at}: the reference stands at step {}, the machine at step {}",
            steps.0, steps.1
        )));
    }
    if snaps.0 == snaps.1 {
        return Ok(None);
    }
    let d = held::differ(snaps.0, snaps.1)?.unwrap_or_else(|| String::from("the header"));
    Ok(Some(format!("at step {at}: {d}")))
}

/// What the compared machine's own parts say of class `name`: the DSP's poll wait, the MCU's translator's counts and its
/// lockstep. `false` where a lockstep differs.
fn parts_say(name: &str, b: &ngfxe_assembly::Assembled) -> bool {
    let mut all_same = true;
    // the DSP's poll wait: the loops it took, the reads it passed, the gate's idles, a class
    poll_line(name, b);
    // the MCU's translator: its counts, and the lockstep's verdict where it checks
    if let Some(n) = b.machine.nodes().first().and_then(ngfxe_assembly::AnyNode::upp) {
        if let Some(rep) = n.mcu_xlat_report() {
            // its counts, why runs were not tried, the lockstep's line (its hops among it) and its first differences
            for (i, l) in rep.lines().enumerate() {
                if i < 3 || l.starts_with("mcuxlat     ") {
                    println!("exact     {name}: {l}");
                }
            }
        }
        if let Some((checked, differ, stale)) = n.mcu_xlat_checks() {
            println!(
                "exact     {name}: the MCU translator's lockstep {checked} run(s) checked, {differ} differ, {stale} stale"
            );
            all_same &= differ == 0;
        }
    }
    // a TIKU machine's MCU translator
    #[cfg(feature = "tiku")]
    {
        all_same &= machine::tiku::say_exact(name, b);
    }
    all_same
}

/// `exact`: `Ok(true)` when every class's every point is the same.
///
/// # Errors
///
/// A classes file that does not parse, a class that is not there, a die, held state or scene that cannot be had, the
/// machine's refusal.
pub(crate) fn exact(ask: &Ask) -> Result<bool, String> {
    let text = std::fs::read_to_string(&ask.file).map_err(|e| format!("{}: {e}", ask.file.display()))?;
    let all = Classes::parse(&text)?;
    let chosen: Vec<_> = all
        .classes
        .iter()
        .filter(|c| {
            if ask.only.is_empty() {
                c.lle
            } else {
                ask.only.contains(&c.name)
            }
        })
        .collect();
    if chosen.is_empty() {
        return Err(format!("no class named {}", ask.only.join(", ")));
    }
    let cache = ngfxe_testkit::corpus::cache_root()
        .map_err(|e| e.to_string())?
        .join("bench");
    std::fs::create_dir_all(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let scene = cache.join("scene.ppm");
    crate::scene::write(&scene)?;
    println!(
        "exact: the reference `{}` against the machine as built{}, {} point(s) a class; the held states {}'s",
        ask.against.join(" "),
        if ask.with.is_empty() {
            String::new()
        } else {
            format!(" with `{}`", ask.with.join(" "))
        },
        ask.points,
        prep::maker()
    );
    let mut all_same = true;
    for c in chosen {
        let die_path = ngfxe_testkit::corpus::die_or_why(&c.build).map_err(|e| e.to_string())?;
        let die = std::fs::read(&die_path).map_err(|e| format!("{}: {e}", die_path.display()))?;
        let mut args = c.args.clone();
        let mut start: Option<(PathBuf, Vec<u8>, u64)> = None;
        if let Some(h) = &c.held {
            let (snap, bytes, steps, held_args) = held_start(&all, h, &die_path, &cache, &scene, ask.ngfxe.as_deref())?;
            args.extend(held_args);
            start = Some((snap, bytes, steps));
        }
        let args = held::expand(&args, &scene);
        let keys = c.keys_spec(start.as_ref().map_or(0, |s| s.2));
        // `run`'s arguments for the class, as `classes` hands them to `run`
        let mut run = vec![c.build.clone(), String::from("--steps"), c.steps.to_string()];
        if let Some((path, ..)) = &start {
            run.extend([String::from("--snapshot-in"), path.display().to_string()]);
        }
        run.extend(args.iter().cloned());
        if !keys.is_empty() {
            run.extend([String::from("--keys"), keys]);
        }
        let mut built = run.clone();
        built.extend(ask.with.iter().cloned());
        let ob = machine::opts(&built)?;
        let mut reference = run.clone();
        reference.extend(ask.against.iter().cloned());
        let oa = machine::opts(&reference)?;
        let ppm = match ob.camera.as_deref() {
            Some(f) if f != "pattern" && f != "none" => Some(std::fs::read(f).map_err(|e| format!("{f}: {e}"))?),
            _ => None,
        };
        let snapshot = start.as_ref().map(|s| s.1.as_slice());
        let mut a = machine::build(&die, &oa, snapshot, ppm.as_deref())?;
        let mut b = machine::build(&die, &ob, snapshot, ppm.as_deref())?;
        machine::warm_in(&mut a, &oa)?;
        machine::warm_in(&mut b, &ob)?;
        let (mut ra, mut rb) = (BenchRunner::new(()), BenchRunner::new(()));
        ra.fold();
        rb.fold();
        let s0 = b.machine.steps();
        let mut sounds = sounds_of(&mut a, &mut b, s0, snapshot.is_some(), (oa.hears(), ob.hears()));
        let mut same = 0u64;
        let mut costs = Costs::default();
        let mut why: Option<String> = None;
        for i in 1..=ask.points {
            let at = s0 + c.steps * i / ask.points;
            let (sa, sb) = run_both(
                &mut a,
                &mut b,
                (&mut ra, &mut rb),
                sounds.as_deref_mut(),
                at,
                &mut costs,
            );
            if sa != sb {
                why = Some(format!(
                    "at step {at}: the reference stopped {sa:?}, the machine {sb:?}"
                ));
                break;
            }
            let xa = a.machine.snapshot(a.id).map_err(|e| format!("{}: {e:?}", c.name))?;
            let xb = b.machine.snapshot(b.id).map_err(|e| format!("{}: {e:?}", c.name))?;
            match differs_at(at, (a.machine.steps(), b.machine.steps()), (&xa, &xb))? {
                None => same += 1,
                Some(d) => why = why.or(Some(d)),
            }
            if sa != RunStop::Reached {
                break;
            }
        }
        if why.is_none() && ra.folds != rb.folds {
            why = Some(String::from("the sound rendered or the lines reported"));
        }
        let wait = |m: &ngfxe_assembly::Assembled| {
            m.machine
                .nodes()
                .first()
                .and_then(ngfxe_assembly::AnyNode::upp)
                .map(ngfxe_node_upp::UppNode::mcu_wait_stats)
                .unwrap_or_default()
        };
        let (w, wa) = (wait(&b), wait(&a));
        println!(
            "exact     {}: {same} of {} snapshot(s) byte-identical{}; the MCU's waiting loops: {} confirmed ({} with a \
             device phase inside, {} changing bytes and putting them back), {} recorded, {} parked and virtual again unrecorded, the MCU virtual in {} of {} step(s) (the \
             reference's {})",
            c.name,
            ask.points,
            why.as_deref().map_or_else(String::new, |d| format!(" -- DIFFERS {d}")),
            w.confirmed,
            w.moved,
            w.changed,
            w.recorded,
            w.resumed,
            w.steps,
            c.steps,
            wa.steps
        );
        if let Some(l) = costs.line(&c.name) {
            println!("{l}");
        }
        all_same &= parts_say(&c.name, &b);
        all_same &= why.is_none();
    }
    Ok(all_same)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_state::d4sn::{SnapInfo, write};

    /// A snapshot at step `steps` of two sections, `clock` and `ram`.
    fn snapshot(steps: u64, clock: &[u8], ram: &[u8]) -> Vec<u8> {
        let mut p = 2u32.to_le_bytes().to_vec();
        for (name, bytes) in [("clock", clock), ("ram", ram)] {
            p.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
            p.extend_from_slice(name.as_bytes());
            p.extend_from_slice(&1u32.to_le_bytes());
            p.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            p.extend_from_slice(bytes);
        }
        let info = SnapInfo {
            steps,
            tick: steps,
            ..SnapInfo::default()
        };
        write(&info, &p)
    }

    /// One byte changed is reported by its section and place, one step more by the two steps (not by the clock it
    /// moved), and the same file twice by nothing.
    #[test]
    fn a_byte_and_a_step_that_differ_are_each_reported() {
        let a = snapshot(500, &[5, 0, 0], &[7; 16]);
        assert_eq!(differs_at(500, (500, 500), (&a, &a)), Ok(None));

        let mut ram = [7; 16];
        ram[9] ^= 1;
        let byte = snapshot(500, &[5, 0, 0], &ram);
        assert_eq!(
            differs_at(500, (500, 500), (&a, &byte)),
            Ok(Some(String::from("at step 500: section ram from byte 9")))
        );

        let step = snapshot(501, &[6, 0, 0], &[7; 16]);
        assert_eq!(
            differs_at(500, (500, 501), (&a, &step)),
            Ok(Some(String::from(
                "at step 500: the reference stands at step 500, the machine at step 501"
            )))
        );
    }
}
