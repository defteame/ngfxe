// SPDX-License-Identifier: MPL-2.0

//! Thread placement: where LLE mode's machine thread and its translator's compiler threads run. The machine's thread
//! gets cores of its own and the compiler threads the others, never the machine thread's SMT sibling.
//!
//! Why: Windows put a busy thread on the machine thread's SMT sibling, where the two share one core's pipeline and
//! caches. Keeping them apart ran an AMR call ×1.17 faster, by the wall and by CPU, on a Ryzen 9 9900X (two six-core
//! CCDs, SMT).
//!
//! The frontend that starts compiler threads (the session's `Spawner`: `ngfxe run`, the desktop app's core, the bench)
//! makes one [`Placement`] per session, calls [`Placement::machine`] on the thread that runs the machine and
//! [`Placement::compiler`] first thing on each compiler thread. HLE mode and the interpreter alone start no compiler
//! thread and are not placed.
//!
//! The policy ([`Policy`]; `plan`, the same on every host): the machine keeps the core its thread runs on, so several
//! sessions start where the system spread them, unless that core is a slower one or the group's first (where the
//! system's interrupts land first). By default the cores are split in two ([`Hold::Split`]); holding the machine to its
//! one core ([`Hold::Core`]) lost by the wall where another process kept that core busy.
//!
//! The host holds the threads (the private `os` module): CPU sets and the ideal processor on Windows (the "soft"
//! affinity, which works with power management and across processor groups), the affinity on Linux, QoS classes and
//! affinity tags on macOS, nothing elsewhere. A host or a process limited to one core places nothing; a topology the
//! host does not give, or a call it refuses, leaves the thread where the system put it ([`Placement::said`] says what
//! was done). Placement is not state: it changes only when a block's compiled code comes back, which the machine never
//! reads.
//!
//! [`audio_thread`] raises the desktop's sound callback to time-critical priority on Windows, so a busy machine never
//! starves it.

mod os;

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// One logical processor as the host describes it ([`Topology`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cpu {
    /// The host's name for it: Windows' CPU set id, Linux's CPU number.
    pub(crate) id: u32,
    /// Its processor group (Windows; 0 elsewhere).
    pub(crate) group: u16,
    /// Its number inside the group (Linux: the CPU number).
    pub(crate) number: u32,
    /// Its physical core: logical CPUs with one core are SMT siblings.
    pub(crate) core: u32,
    /// The last-level cache it shares (an AMD CCD, a cluster).
    pub(crate) llc: u32,
    /// Its efficiency class: higher is faster (a hybrid host's performance cores); 0 on a host with one kind.
    pub(crate) class: u8,
    /// This process may run a thread here (its affinity, and no other process holds it for its own use).
    pub(crate) allowed: bool,
}

/// The host's logical processors ([`Cpu`]) as the calling thread sees them (its affinity: [`Cpu::allowed`]), read when
/// a machine is placed; a host that gives none (macOS, the web) places nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Topology {
    /// Every logical processor, the host's order.
    pub(crate) cpus: Vec<Cpu>,
}

/// How a thread is held to its CPUs ([`Policy::how`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Windows' CPU sets (Linux: its affinity), the ideal processor beside: the default.
    Sets,
    /// Hard affinity (Windows' group affinity; Linux: its affinity), the ideal processor beside.
    Hard,
    /// The ideal processor alone (Windows: a hint the scheduler may pass over; elsewhere nothing).
    Ideal,
}

/// Which of its core's logical CPUs the machine's thread is held to ([`Policy::hold`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The core's every logical CPU (its SMT siblings), none of them the compilers'.
    Core,
    /// The one logical CPU it runs on; the compiler threads on one logical CPU of each other core.
    Logical,
    /// Every logical CPU of its last-level cache, and the compiler threads to the other caches' (an AMD part's other
    /// CCDs): the machine moves among its cache's cores, its cache its own; a host with one cache as [`Hold::Core`].
    Cache,
    /// The cores split in two (the default): the machine's thread held to its own core and the cores beside it (its
    /// last-level cache's where the host has another cache for the compiler threads, such as an AMD part's other CCD;
    /// else half the cores), the compiler threads to the others, each given one as its ideal. The machine may move off
    /// a core something else keeps busy, but never shares one with a compiler thread.
    Split,
}

/// Where the compiler threads may run beside the machine's core ([`Policy::reach`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Every other core the process may use: the default.
    Any,
    /// The other cores of the machine's last-level cache (where it has any).
    Near,
    /// The cores of the other last-level caches (where the host has any).
    Far,
}

/// The placement policy: `apart` (the default) or `off`, and variants for measuring. Spelled as words joined by
/// commas ([`Policy::parse`]): `apart` or `off` first (`on` and `os` are read as the same two), then any of `sets`,
/// `hard`, `ideal` ([`How`]); `core`, `logical`, `cache`, `split` ([`Hold`]); `any`, `near`, `far` ([`Reach`]); `prio`
/// (the machine's thread at above-normal priority); `audio`, `noaudio` (the audio thread raised, [`audio_thread`]);
/// `show` (a frontend that reports says what was done).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The machine's thread and the compiler threads placed apart; off: where the system puts them.
    pub apart: bool,
    /// How a thread is held.
    pub how: How,
    /// The machine thread's logical CPUs.
    pub hold: Hold,
    /// The compiler threads' cores.
    pub reach: Reach,
    /// The machine's thread at above-normal priority (Windows; elsewhere nothing).
    pub priority: bool,
    /// The audio callback's thread raised ([`audio_thread`]).
    pub audio: bool,
    /// The frontend says what was done ([`Placement::said`]), where it reports anything.
    pub show: bool,
}

impl Policy {
    /// The default: the machine's thread on cores of its own, the compiler threads on the others ([`Hold::Split`]), by
    /// CPU sets; the audio thread raised.
    pub const APART: Policy = Policy {
        apart: true,
        how: How::Sets,
        hold: Hold::Split,
        reach: Reach::Any,
        priority: false,
        audio: true,
        show: false,
    };

    /// The opt-out: every thread where the system puts it, at the priority it starts with.
    pub const OFF: Policy = Policy {
        apart: false,
        how: How::Sets,
        hold: Hold::Core,
        reach: Reach::Any,
        priority: false,
        audio: false,
        show: false,
    };

    /// A policy from its words (`apart`, `off`, then its variants: the type's doc).
    ///
    /// # Errors
    /// A word that is not one, or a first word that is neither `apart` nor `off`.
    pub fn parse(s: &str) -> Result<Policy, String> {
        let mut words = s.split(',').map(str::trim);
        let mut p = match words.next() {
            Some("apart" | "on") => Policy::APART,
            Some("off" | "os") => Policy::OFF,
            _ => {
                return Err(format!(
                    "{s}: apart or off, then sets|hard|ideal, core|logical|cache|split, any|near|far, prio, audio|noaudio, show"
                ));
            }
        };
        for w in words {
            match w {
                "sets" => p.how = How::Sets,
                "hard" => p.how = How::Hard,
                "ideal" => p.how = How::Ideal,
                "core" => p.hold = Hold::Core,
                "logical" => p.hold = Hold::Logical,
                "cache" => p.hold = Hold::Cache,
                "split" => p.hold = Hold::Split,
                "any" => p.reach = Reach::Any,
                "near" => p.reach = Reach::Near,
                "far" => p.reach = Reach::Far,
                "prio" => p.priority = true,
                "audio" => p.audio = true,
                "noaudio" => p.audio = false,
                "show" => p.show = true,
                other => return Err(format!("{s}: {other} is not a placement word")),
            }
        }
        Ok(p)
    }

    /// The policy `NGFXE_PLACEMENT` names (a row of the host's table, `crate::roots`); `None` when it is unset. Each
    /// program decides whether a bad value is an error (`ngfxe run`) or ignored (the desktop, the bench).
    ///
    /// # Errors
    /// A value that names no policy: [`Policy::parse`]'s words after `NGFXE_PLACEMENT=`.
    pub fn from_env() -> Result<Option<Policy>, String> {
        crate::roots::read_env(ENV_VAR)
            .map(|v| Policy::parse(&v.to_string_lossy()).map_err(|e| format!("{ENV_VAR}={e}")))
            .transpose()
    }
}

/// The variable a policy is named by when no flag names one ([`Policy::from_env`]).
pub const ENV_VAR: &str = "NGFXE_PLACEMENT";

impl Default for Policy {
    fn default() -> Policy {
        Policy::APART
    }
}

impl core::str::FromStr for Policy {
    type Err = String;

    fn from_str(s: &str) -> Result<Policy, String> {
        Policy::parse(s)
    }
}

/// Where the threads go ([`plan`]): indices into the topology's CPUs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    /// How many cores it shares out.
    pub(crate) cores: usize,
    /// The machine thread's logical CPUs: one core's.
    pub(crate) machine: Vec<usize>,
    /// Its ideal processor (where it ran when placed, if that is one of them).
    pub(crate) ideal: usize,
    /// The compiler threads' logical CPUs: none of the machine's core.
    pub(crate) compilers: Vec<usize>,
    /// The compiler threads' ideal processors, one a core, taken in turn: the machine's last-level cache's cores first.
    pub(crate) ideals: Vec<usize>,
}

/// The policy over a topology (pure: the same on every host); `here` is the CPU the machine's thread runs on. `Err`
/// says why nothing is placed: a process limited to one core, a topology with nothing allowed.
///
/// # Errors
/// Why nothing is placed.
pub(crate) fn plan(t: &Topology, here: Option<usize>, p: &Policy) -> Result<Plan, &'static str> {
    if !p.apart {
        return Err("off");
    }
    let cpus = &t.cpus;
    // a thread runs in one processor group (Windows): the machine's, else the first allowed CPU's
    let group = here
        .and_then(|h| cpus.get(h))
        .or_else(|| cpus.iter().find(|c| c.allowed))
        .map(|c| c.group)
        .ok_or("no CPU this process may use")?;
    let ok: Vec<usize> = (0..cpus.len())
        .filter(|&i| cpus[i].allowed && cpus[i].group == group)
        .collect();
    let mut cores: Vec<u32> = ok.iter().map(|&i| cpus[i].core).collect();
    cores.sort_unstable();
    cores.dedup();
    if cores.len() < 2 {
        return Err("one core: nothing to place apart");
    }
    let top = ok.iter().map(|&i| cpus[i].class).max().unwrap_or(0);
    let here = here.filter(|h| ok.contains(h));
    // the machine's core: where its thread runs, if that is a fastest core and not the group's first (where the
    // system's own work lands first: Windows' interrupts and DPCs); else a fastest core of its last-level cache, else
    // the first fastest core; the first core last
    let llc_here = here.map(|h| cpus[h].llc);
    let first_core = cores[0];
    let core = match here {
        Some(h) if cpus[h].class == top && cpus[h].core != first_core => cpus[h].core,
        _ => ok
            .iter()
            .filter(|&&i| cpus[i].class == top)
            .min_by_key(|&&i| {
                (
                    cpus[i].core == first_core,
                    Some(cpus[i].llc) != llc_here,
                    cpus[i].core,
                    cpus[i].number,
                )
            })
            .map(|&i| cpus[i].core)
            .ok_or("no fastest core")?,
    };
    let mut mine: Vec<usize> = ok.iter().copied().filter(|&i| cpus[i].core == core).collect();
    mine.sort_by_key(|&i| cpus[i].number);
    let ideal = here.filter(|h| mine.contains(h)).unwrap_or(mine[0]);
    let llc = cpus[ideal].llc;
    let machine = match p.hold {
        Hold::Core | Hold::Cache | Hold::Split => mine,
        Hold::Logical => vec![ideal],
    };
    // every other core's CPUs (with `logical`, one of each: none shares a core with another of ours)
    let mut rest: Vec<usize> = ok.iter().copied().filter(|&i| cpus[i].core != core).collect();
    rest.sort_by_key(|&i| (cpus[i].llc != llc, cpus[i].core, cpus[i].number));
    if p.hold == Hold::Logical {
        let mut seen = Vec::new();
        rest.retain(|&i| {
            let first = !seen.contains(&cpus[i].core);
            seen.push(cpus[i].core);
            first
        });
    }
    let near: Vec<usize> = rest.iter().copied().filter(|&i| cpus[i].llc == llc).collect();
    let far: Vec<usize> = rest.iter().copied().filter(|&i| cpus[i].llc != llc).collect();
    // `cache` with another cache to give the compilers: the machine's cache whole is its own
    let (machine, compilers) = if matches!(p.hold, Hold::Cache | Hold::Split) && !far.is_empty() {
        let mut cache: Vec<usize> = ok.iter().copied().filter(|&i| cpus[i].llc == llc).collect();
        cache.sort_by_key(|&i| cpus[i].number);
        (cache, far)
    } else if p.hold == Hold::Split {
        // one cache: the machine's core and those after it (in the cores' order, round; the first core passed over),
        // half of them; the rest the compilers'
        let at = cores.iter().position(|&c| c == core).unwrap_or(0);
        let n = cores.len();
        let theirs: Vec<u32> = (0..n)
            .map(|j| cores[(at + j) % n])
            .filter(|&c| c != first_core || c == core)
            .take((n / 2).max(1))
            .collect();
        let mut m: Vec<usize> = ok.iter().copied().filter(|&i| theirs.contains(&cpus[i].core)).collect();
        m.sort_by_key(|&i| cpus[i].number);
        let c: Vec<usize> = rest
            .iter()
            .copied()
            .filter(|&i| !theirs.contains(&cpus[i].core))
            .collect();
        (m, c)
    } else {
        let compilers = match p.reach {
            Reach::Near if !near.is_empty() => near,
            Reach::Far if !far.is_empty() => far,
            _ => rest,
        };
        (machine, compilers)
    };
    let mut ideals = Vec::new();
    let mut seen = Vec::new();
    for &i in &compilers {
        if !seen.contains(&cpus[i].core) {
            seen.push(cpus[i].core);
            ideals.push(i);
        }
    }
    Ok(Plan {
        cores: cores.len(),
        machine,
        ideal,
        compilers,
        ideals,
    })
}

/// The CPUs of a thread that runs a part of the machine beside it, and its ideal, on another core than the machine's: the
/// machine's CPUs, or the fastest of the compiler threads' where the machine has one core alone (a host of three cores,
/// or with one fastest core). It isn't left to the system: on Linux a thread starts with the affinity of the one that
/// made it, here the machine's, so the two would share that one core. Each such thread, by its `turn`, has the machine's
/// next core as its ideal; one that finds none left there goes to the compiler threads' too. On two cores it does share
/// the machine's, with a logical CPU each where the core has two.
fn apart(t: &Topology, pl: &Plan, turn: usize) -> Option<(Vec<usize>, usize)> {
    let mut seen = vec![t.cpus[pl.ideal].core];
    let mut others = pl.machine.clone();
    others.retain(|&i| {
        let first = !seen.contains(&t.cpus[i].core);
        seen.push(t.cpus[i].core);
        first
    });
    if let Some(&other) = others.get(turn) {
        return Some((pl.machine.clone(), other));
    }
    // the app for Android leaves that thread where it starts: on a telephone with one fastest core nobody has measured
    // whether the next ones are fast enough for it
    if cfg!(target_os = "android") {
        return None;
    }
    // two cores: the other one is the compiler threads' alone. A part beside them there waited for them just when a call
    // begins, with much to translate: its slowest second took longer than with the whole machine on one thread.
    if pl.cores == 2 {
        let sibling = pl.machine.iter().copied().find(|&i| i != pl.ideal);
        return Some((pl.machine.clone(), sibling.unwrap_or(pl.ideal)));
    }
    let class = pl.compilers.iter().map(|&i| t.cpus[i].class).max()?;
    let fast = |&&i: &&usize| t.cpus[i].class == class;
    let theirs: Vec<usize> = pl.ideals.iter().rev().filter(fast).copied().collect();
    let other = *theirs.get((turn - others.len()) % theirs.len().max(1))?;
    Some((pl.compilers.iter().filter(fast).copied().collect(), other))
}

/// A session's placement: made by the frontend with its policy, shared by the machine's thread and its compiler
/// threads (a clone is the same placement).
#[derive(Clone, Debug)]
pub struct Placement(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    policy: Policy,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// The machine's thread, once placed.
    machine: Option<ThreadId>,
    /// The topology it was placed in, and the plan.
    placed: Option<(Topology, Plan)>,
    /// The threads that run a part of the machine beside it, in turn ([`Placement::beside`]).
    parts: Vec<ThreadId>,
    /// Compiler threads placed so far (each takes the next ideal).
    compilers: usize,
    /// Each thread placed (the machine's first) with what it had before, to place it again or undo it from another
    /// thread ([`Placement::switch`]).
    members: Vec<Member>,
    /// Whether the placement is on (it is once placed; [`Placement::switch`] turns it off and on again).
    on: bool,
    /// What was done.
    said: Vec<String>,
}

/// A thread placed: its handle (where the host gives one) and what it had before.
#[derive(Debug)]
struct Member {
    thread: Option<os::Thread>,
    before: os::Before,
    /// `None` the machine's; the compiler thread's turn.
    compiler: Option<usize>,
}

impl Placement {
    /// A placement under `policy`; nothing is read or done until [`Placement::machine`].
    #[must_use]
    pub fn new(policy: Policy) -> Placement {
        Placement(Arc::new(Inner {
            policy,
            state: Mutex::new(State::default()),
        }))
    }

    /// The policy.
    #[must_use]
    pub fn policy(&self) -> Policy {
        self.0.policy
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Called on the machine's thread before it starts a compiler thread: reads the host, makes the plan from the CPU
    /// this thread runs on and holds the thread to its cores. A second call on the same thread does nothing, nor does
    /// one on a thread that runs a part of the machine beside it: the compiler threads it starts go by this plan too.
    pub fn machine(&self) {
        let p = self.0.policy;
        let me = std::thread::current().id();
        let mut s = self.state();
        if s.machine == Some(me) || s.parts.contains(&me) {
            return;
        }
        s.machine = Some(me);
        s.compilers = 0;
        s.members.clear();
        if !p.apart {
            return;
        }
        os::role(os::Role::Machine);
        let mut m = Member {
            thread: os::current(),
            before: os::Before::default(),
            compiler: None,
        };
        if p.priority && os::priority(m.thread.as_ref(), os::Priority::AboveNormal) {
            s.said.push(String::from("the machine's thread above normal priority"));
        }
        let Some(t) = os::topology() else {
            s.said
                .push(String::from("no CPU topology from this host: QoS classes only"));
            return;
        };
        let here = os::here(&t);
        match plan(&t, here, &p) {
            Ok(pl) => {
                let (held, ideal) = place(&t, &pl, &mut m, p.how);
                s.said.push(format!(
                    "the machine's thread on core {} ({}; {}{}), the compiler threads on {} CPUs of {} cores ({})",
                    t.cpus[pl.ideal].core,
                    names(&t, &pl.machine),
                    if held { "held" } else { "NOT held" },
                    if ideal { ", ideal" } else { "" },
                    pl.compilers.len(),
                    pl.ideals.len(),
                    names(&t, &pl.compilers),
                ));
                s.members.push(m);
                s.placed = Some((t, pl));
                s.on = true;
            }
            Err(why) => s.said.push(format!("nothing placed: {why}")),
        }
    }

    /// Called first thing on a compiler thread: holds it to the plan's CPUs off the machine's core, its ideal the next
    /// core in turn. Does nothing before the machine is placed, or when nothing was.
    pub fn compiler(&self) {
        let p = self.0.policy;
        if !p.apart {
            return;
        }
        let mut s = self.state();
        let k = s.compilers;
        s.compilers += 1;
        os::role(os::Role::Compiler(k));
        let mut m = Member {
            thread: os::current(),
            before: os::Before::default(),
            compiler: Some(k),
        };
        let (held, ideal) = match &s.placed {
            Some((t, pl)) if s.on => place(t, pl, &mut m, p.how),
            Some(_) => (true, true),
            None => return,
        };
        if !held || !ideal {
            let line = format!(
                "compiler thread {k}: {}{}",
                if held { "held" } else { "NOT held" },
                if ideal { "" } else { ", no ideal" }
            );
            s.said.push(line);
        }
        s.members.push(m);
    }

    /// Called first thing on a thread that runs a part of the machine beside it: the machine's class, and held where
    /// `apart` says, its ideal on another core than the machine's if the host has three.
    pub fn beside(&self) {
        let p = self.0.policy;
        if !p.apart {
            return;
        }
        os::role(os::Role::Machine);
        let mut s = self.state();
        let turn = s.parts.len();
        s.parts.push(std::thread::current().id());
        let Some((t, pl)) = s.placed.as_ref().filter(|_| s.on) else {
            return;
        };
        let Some((cpus, other)) = apart(t, pl, turn) else {
            return;
        };
        let (thread, mut before) = (os::current(), os::Before::default());
        let _ = p.how == How::Ideal || os::hold(thread.as_ref(), t, &cpus, p.how, &mut before);
        let _ = os::prefer(thread.as_ref(), t, other, &mut before);
    }

    /// Turns the placement off, or on again, while its threads run (the bench's in-process A/B), from any thread. Each
    /// thread placed so far (the machine's, and the compiler threads' by the handles they left) gets back what it had
    /// before (CPU sets cleared, affinity and ideal processor restored, normal priority), or is placed by the plan
    /// again. A thread that runs a part of the machine beside it stays where it was placed. Returns whether every
    /// thread took it (`false` where nothing was placed or the host gives no handle).
    pub fn switch(&self, on: bool) -> bool {
        let p = self.0.policy;
        let mut s = self.state();
        let s = &mut *s;
        let Some((t, pl)) = &s.placed else { return false };
        s.on = on;
        let mut all = true;
        for m in &mut s.members {
            if m.thread.is_none() {
                all = false;
                continue;
            }
            if on {
                let (held, ideal) = place(t, pl, m, p.how);
                all &= held && ideal;
                if p.priority && m.compiler.is_none() {
                    all &= os::priority(m.thread.as_ref(), os::Priority::AboveNormal);
                }
            } else {
                all &= os::release(m.thread.as_ref(), &m.before);
                if p.priority && m.compiler.is_none() {
                    all &= os::priority(m.thread.as_ref(), os::Priority::Normal);
                }
            }
        }
        all
    }

    /// What was done, in one line; empty where nothing was asked.
    #[must_use]
    pub fn said(&self) -> String {
        let s = self.state();
        if !self.0.policy.apart {
            return String::from("placement off");
        }
        let mut out = s.said.join("; ");
        // where the system had meant them to run: a compiler thread's ideal on the machine's SMT sibling is the case
        // placement is for
        let ideals: Vec<String> = s
            .members
            .iter()
            .filter_map(|m| {
                let (g, n) = m.before.ideal()?;
                let g = if g == 0 { String::new() } else { format!("{g}:") };
                Some(match m.compiler {
                    None => format!("the machine's {g}{n}"),
                    Some(k) => format!("compiler {k}'s {g}{n}"),
                })
            })
            .collect();
        if !ideals.is_empty() {
            out.push_str("; the ideal processors the system had given them: ");
            out.push_str(&ideals.join(", "));
        }
        out
    }
}

/// `m`'s thread placed by the plan (the machine's CPUs and ideal, or the compilers' and the next ideal): whether it was
/// held, and given its ideal.
fn place(t: &Topology, pl: &Plan, m: &mut Member, how: How) -> (bool, bool) {
    let (cpus, ideal) = match m.compiler {
        None => (&pl.machine, Some(pl.ideal)),
        Some(k) => (&pl.compilers, pl.ideals.get(k % pl.ideals.len().max(1)).copied()),
    };
    let held = how == How::Ideal || os::hold(m.thread.as_ref(), t, cpus, how, &mut m.before);
    let ideal = ideal.is_some_and(|i| os::prefer(m.thread.as_ref(), t, i, &mut m.before));
    (held, ideal)
}

/// Raises the calling thread (the desktop's audio callback) to time-critical priority on Windows, as cpal does when its
/// `realtime` feature is on (it is off in this build, so the callback would run at normal priority beside a busy
/// machine). Elsewhere nothing: macOS's audio threads are already real-time, and Linux's need a privilege. Call it once
/// on that thread; returns whether it took.
#[must_use]
pub fn audio_thread() -> bool {
    os::priority(None, os::Priority::TimeCritical)
}

/// The logical CPUs `cpus` by their numbers (`g:n` past group 0), ranges joined.
fn names(t: &Topology, cpus: &[usize]) -> String {
    let mut n: Vec<(u16, u32)> = cpus.iter().map(|&i| (t.cpus[i].group, t.cpus[i].number)).collect();
    n.sort_unstable();
    let mut out: Vec<String> = Vec::new();
    let mut k = 0;
    while k < n.len() {
        let (g, a) = n[k];
        let mut b = a;
        while k + 1 < n.len() && n[k + 1] == (g, b + 1) {
            k += 1;
            b += 1;
        }
        let g = if g == 0 { String::new() } else { format!("{g}:") };
        out.push(if a == b {
            format!("{g}{a}")
        } else {
            format!("{g}{a}-{b}")
        });
        k += 1;
    }
    format!("CPUs {}", out.join(","))
}

/// Linux's CPU lists (`0-3,8,10-11`), as sysfs writes them: the numbers, in order; `None` if not one.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn cpu_list(s: &str) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    for part in s.trim().split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
                if b < a || b - a > 65_536 {
                    return None;
                }
                out.extend(a..=b);
            }
            None => out.push(part.trim().parse().ok()?),
        }
    }
    Some(out)
}

/// Windows' `SYSTEM_CPU_SET_INFORMATION` records, each `Size` bytes (`Type` 0, `CpuSetInformation`): at 8 `Id`,
/// 12 `Group`, 14 `LogicalProcessorIndex`, 15 `CoreIndex`, 16 `LastLevelCacheIndex`, 18 `EfficiencyClass`, 19 the
/// flags (`Allocated` 2, `AllocatedToTargetProcess` 4); a set allowed where the thread's group affinity `aff` lets it
/// run and no other process holds it for its own use. A core and a cache are named inside their group. Pure: the
/// Windows topology's bytes, read here so its test runs on every host.
#[cfg(any(windows, test))]
fn cpu_sets(b: &[u8], aff: Option<(u16, usize)>) -> Topology {
    let u32_at = |r: &[u8], at: usize| {
        r.get(at..at + 4)
            .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let mut cpus = Vec::new();
    let mut at = 0usize;
    while let Some(r) = b.get(at..) {
        let size = u32_at(r, 0) as usize;
        if size < 20 || size > r.len() {
            break;
        }
        let r = &r[..size];
        if u32_at(r, 4) == 0 {
            let group = u16::from_le_bytes([r[12], r[13]]);
            let (number, core, llc, class, flags) = (r[14], r[15], r[16], r[18], r[19]);
            let reserved = flags & 2 != 0 && flags & 4 == 0;
            let mine = aff.is_none_or(|(g, m)| g == group && u32::from(number) < usize::BITS && (m >> number) & 1 == 1);
            cpus.push(Cpu {
                id: u32_at(r, 8),
                group,
                number: u32::from(number),
                core: (u32::from(group) << 8) | u32::from(core),
                llc: (u32::from(group) << 8) | u32::from(llc),
                class,
                allowed: mine && !reserved,
            });
        }
        at += size;
    }
    Topology { cpus }
}

/// Whether the computer's processors have time to spare, by how long they idled between two questions. Linux counts those
/// the process may use, Windows all of them; no other system says.
#[derive(Debug)]
pub struct Spare {
    cpus: Vec<u32>,
    from: Instant,
    /// How long they had idled at the last question, in seconds of all of them, and when that was.
    seen: Mutex<Option<(f64, Duration)>>,
}

/// The time between two questions that says something: shorter, a processor's turn is not over; longer, it is long ago.
const SAYS: core::ops::RangeInclusive<Duration> = Duration::from_millis(100)..=Duration::from_secs(8);

impl Spare {
    /// For the processors this thread may run on now.
    #[must_use]
    pub fn new() -> Spare {
        let cpus = os::topology().unwrap_or_default().cpus;
        Spare {
            cpus: cpus.iter().filter(|c| c.allowed).map(|c| c.number).collect(),
            from: Instant::now(),
            seen: Mutex::new(None),
        }
    }

    /// Whether `processors` of them idled since the last question; none where that was just now, long ago or never, and
    /// has to be asked again. No on a system that does not say.
    #[must_use]
    pub fn room(&self, processors: f64) -> Option<bool> {
        match os::idle(&self.cpus) {
            Some(idle) => self.idled(processors, idle, self.from.elapsed()),
            None => Some(false),
        }
    }

    fn idled(&self, processors: f64, idle: f64, now: Duration) -> Option<bool> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let since = seen.map(|(was, at)| (idle - was, now.saturating_sub(at)));
        if since.is_some_and(|(_, long)| long < *SAYS.start()) {
            return None;
        }
        *seen = Some((idle, now));
        since
            .filter(|(_, long)| SAYS.contains(long))
            .map(|(idled, long)| idled >= processors * long.as_secs_f64())
    }
}

impl Default for Spare {
    fn default() -> Spare {
        Spare::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_has_room_by_what_its_processors_idled() {
        let ms = Duration::from_millis;
        let s = Spare::new();
        assert_eq!(s.idled(1.5, 10.0, ms(0)), None, "nothing to compare with");
        assert_eq!(s.idled(1.5, 10.1, ms(50)), None, "too soon, and the first one stays");
        assert_eq!(s.idled(1.5, 10.7, ms(400)), Some(true));
        assert_eq!(s.idled(1.5, 11.0, ms(800)), Some(false));
        assert_eq!(s.idled(1.5, 90.0, ms(20_000)), None, "long ago");
        assert_eq!(s.idled(1.5, 91.5, ms(21_000)), Some(true));
        // whatever this computer says, it is no fault
        let _ = s.room(1.5);
    }

    /// A host of `llcs` caches of `cores` cores each, `smt` logical CPUs a core, numbered as Windows and Linux number
    /// an AMD part (a core's siblings adjacent: 0-1 core 0).
    fn host(llcs: u32, cores: u32, smt: u32) -> Topology {
        let mut cpus = Vec::new();
        for l in 0..llcs {
            for c in 0..cores {
                for s in 0..smt {
                    let core = l * cores + c;
                    let n = core * smt + s;
                    cpus.push(Cpu {
                        id: 256 + n,
                        group: 0,
                        number: n,
                        core,
                        llc: l,
                        class: 0,
                        allowed: true,
                    });
                }
            }
        }
        Topology { cpus }
    }

    fn nums(t: &Topology, v: &[usize]) -> Vec<u32> {
        v.iter().map(|&i| t.cpus[i].number).collect()
    }

    /// The machine held to its one core (`apart,core`).
    const CORE: Policy = Policy {
        hold: Hold::Core,
        ..Policy::APART
    };

    #[test]
    fn the_machine_keeps_its_core_and_the_compilers_take_every_other_one() {
        // the reference host: two CCDs of six cores, SMT
        let t = host(2, 6, 2);
        let pl = plan(&t, Some(7), &CORE).unwrap();
        assert_eq!(nums(&t, &pl.machine), vec![6, 7]);
        assert_eq!(pl.ideal, 7);
        let c = nums(&t, &pl.compilers);
        assert_eq!(c.len(), 22);
        assert!(
            !c.contains(&6) && !c.contains(&7),
            "never the machine's core or its sibling"
        );
        // the ideals one a core, the machine's CCD first
        assert_eq!(nums(&t, &pl.ideals), vec![0, 2, 4, 8, 10, 12, 14, 16, 18, 20, 22]);
    }

    #[test]
    fn the_logical_variant_is_one_cpu_a_core_and_near_and_far_split_by_the_cache() {
        let t = host(2, 6, 2);
        let p = Policy::parse("apart,logical,near").unwrap();
        let pl = plan(&t, Some(3), &p).unwrap();
        assert_eq!(nums(&t, &pl.machine), vec![3]);
        assert_eq!(nums(&t, &pl.compilers), vec![0, 4, 6, 8, 10]);
        let far = plan(&t, Some(3), &Policy::parse("apart,far").unwrap()).unwrap();
        assert!(nums(&t, &far.compilers).iter().all(|&n| n >= 12));
        // `cache`: the machine's CCD whole, the compilers the other's
        let c = plan(&t, Some(3), &Policy::parse("apart,cache").unwrap()).unwrap();
        assert_eq!((nums(&t, &c.machine), c.ideal), ((0..12).collect(), 3));
        assert_eq!(nums(&t, &c.compilers), (12..24).collect::<Vec<u32>>());
        // one cache: near and far are every other core, `cache` is `core`
        let c = plan(&host(1, 4, 2), Some(3), &Policy::parse("apart,cache").unwrap()).unwrap();
        assert_eq!(nums(&host(1, 4, 2), &c.machine), vec![2, 3]);
        let one = host(1, 4, 2);
        let f = plan(&one, Some(0), &Policy::parse("apart,core,far").unwrap()).unwrap();
        assert_eq!(nums(&one, &f.compilers), vec![0, 1, 4, 5, 6, 7]);
    }

    #[test]
    fn split_gives_the_machine_its_cache_or_half_the_cores_and_the_compilers_the_rest() {
        let p = Policy::parse("apart,split").unwrap();
        // two caches: the machine's whole, the compilers the other
        let t = host(2, 6, 2);
        let s = plan(&t, Some(15), &p).unwrap();
        assert_eq!((nums(&t, &s.machine), s.ideal), ((12..24).collect(), 15));
        assert_eq!(nums(&t, &s.compilers), (0..12).collect::<Vec<u32>>());
        // one cache of eight cores: four the machine's from its own on (round, the first core passed over), four the
        // compilers'
        let t = host(1, 8, 2);
        let s = plan(&t, Some(13), &p).unwrap();
        assert_eq!(nums(&t, &s.machine), vec![2, 3, 4, 5, 12, 13, 14, 15]);
        assert_eq!(nums(&t, &s.compilers), vec![0, 1, 6, 7, 8, 9, 10, 11]);
        assert_eq!(nums(&t, &s.ideals), vec![0, 6, 8, 10]);
        // two cores alone: one each
        let t = host(1, 2, 1);
        let s = plan(&t, Some(1), &p).unwrap();
        assert_eq!((nums(&t, &s.machine), nums(&t, &s.compilers)), (vec![1], vec![0]));
    }

    #[test]
    fn a_part_of_the_machine_runs_on_another_core_than_the_machine() {
        let held = |t: &Topology, here: usize| {
            let pl = plan(t, Some(here), &Policy::APART).unwrap();
            let (cpus, other) = apart(t, &pl, 0).unwrap();
            assert_ne!(t.cpus[other].core, t.cpus[pl.ideal].core);
            assert!(cpus.contains(&other));
            let mut cpus = nums(t, &cpus);
            cpus.sort_unstable();
            (cpus, t.cpus[other].number)
        };
        // the machine's own cores, where it has more than one
        assert_eq!(held(&host(1, 4, 2), 2), (vec![2, 3, 4, 5], 4));
        assert_eq!(held(&host(1, 4, 1), 1), (vec![1, 2], 2));
        // three cores: the machine has one, the part's thread the compilers'
        assert_eq!(held(&host(1, 3, 2), 2), (vec![0, 1, 4, 5], 4));
        assert_eq!(held(&host(1, 3, 1), 1), (vec![0, 2], 2));
        // one fastest core, three fast and four slow ones, each with a cache of its own
        let mut t = host(8, 1, 1);
        for (i, c) in t.cpus.iter_mut().enumerate() {
            c.class = [0, 0, 0, 0, 1, 1, 1, 2][i];
        }
        assert_eq!(held(&t, 7), (vec![4, 5, 6], 6));
        // where the machine has a second core, its own CPUs are the part's too, on every host
        for (llcs, cores, smt) in [(1, 4, 1), (1, 4, 2), (1, 8, 2), (2, 2, 1), (2, 6, 2), (4, 8, 2)] {
            let t = host(llcs, cores, smt);
            for here in 0..t.cpus.len() {
                let pl = plan(&t, Some(here), &Policy::APART).unwrap();
                assert_eq!(apart(&t, &pl, 0).unwrap().0, pl.machine, "{llcs} {cores} {smt} {here}");
            }
        }
    }

    /// With two cores a part of the machine shares the machine's core, on its other logical CPU where it has one, and the
    /// compiler threads have the other core for themselves.
    #[test]
    fn on_two_cores_a_part_shares_the_machine_s() {
        let shared = |t: &Topology, here: usize| {
            let pl = plan(t, Some(here), &Policy::APART).unwrap();
            let (cpus, other) = apart(t, &pl, 0).unwrap();
            assert_eq!(cpus, pl.machine);
            assert_eq!(apart(t, &pl, 1), Some((cpus, other)), "a second part too");
            let n = |i: usize| t.cpus[i].number;
            (nums(t, &pl.machine), n(pl.ideal), n(other), nums(t, &pl.compilers))
        };
        let t = host(1, 2, 2);
        assert_eq!(shared(&t, 2), (vec![2, 3], 2, 3, vec![0, 1]));
        assert_eq!(shared(&t, 3), (vec![2, 3], 3, 2, vec![0, 1]));
        assert_eq!(shared(&t, 0), (vec![2, 3], 2, 3, vec![0, 1]), "the first core is left");
        // one logical CPU a core; a cache for each core
        assert_eq!(shared(&host(1, 2, 1), 1), (vec![1], 1, 1, vec![0]));
        assert_eq!(shared(&host(2, 1, 2), 2), (vec![2, 3], 2, 3, vec![0, 1]));
        // a process held to two cores of four
        let mut t = host(1, 4, 2);
        for c in &mut t.cpus {
            c.allowed = [1, 3].contains(&c.core);
        }
        assert_eq!(shared(&t, 7), (vec![6, 7], 7, 6, vec![2, 3]));
        // a fast core and a slow one: the two threads have the fast one, wherever they start
        let mut t = host(1, 2, 2);
        for c in &mut t.cpus {
            c.class = u8::from(c.core == 0);
        }
        assert_eq!(shared(&t, 3), (vec![0, 1], 0, 1, vec![2, 3]));
    }

    /// On this host, where it holds its threads: the thread of a part of the machine leaves the core of the one that
    /// started it, whose affinity it starts with, unless there are two cores alone.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_part_s_thread_leaves_the_core_it_was_started_on() {
        let p = Placement::new(Policy::APART);
        let machine = std::thread::spawn({
            let p = p.clone();
            move || {
                p.machine();
                let part = std::thread::spawn(move || {
                    p.beside();
                    os::topology()
                });
                part.join().unwrap()
            }
        });
        let part = machine.join().unwrap();
        let s = p.state();
        let Some((t, pl)) = s.placed.as_ref().filter(|_| !s.said.concat().contains("NOT held")) else {
            return;
        };
        let core = t.cpus[pl.ideal].core;
        let mine = part.unwrap().cpus;
        let left = mine.iter().any(|c| c.allowed && c.core != core);
        assert_eq!(left, pl.cores > 2, "{core}: {mine:?}");
    }

    /// The hosts most people have, one cache and two, 2 to 16 cores, one thread a core and two.
    fn hosts() -> impl Iterator<Item = Topology> {
        let one = [2, 3, 4, 6, 8, 16].map(|cores| (1, cores));
        let two = [1, 2, 3, 4, 6, 8].map(|cores| (2, cores));
        one.into_iter()
            .chain(two)
            .flat_map(|(llcs, cores)| [1, 2].map(|smt| host(llcs, cores, smt)))
    }

    /// Two parts of the machine and every compiler thread, wherever the machine's thread was: no compiler thread may run
    /// on its core, and where there are three cores the two parts have one each as the ideal, neither the machine's.
    #[test]
    fn the_parts_and_the_compilers_leave_the_machine_its_core() {
        for t in hosts() {
            for here in 0..t.cpus.len() {
                let pl = plan(&t, Some(here), &Policy::APART).unwrap();
                let core = |i: usize| t.cpus[i].core;
                let mine = core(pl.ideal);
                assert!(pl.compilers.iter().all(|&i| core(i) != mine), "{here}: {pl:?}");
                let parts = [0, 1].map(|turn| apart(&t, &pl, turn).unwrap());
                let cores = t.cpus.iter().map(|c| c.core).max().unwrap() + 1;
                let apart = |(cpus, i): &(Vec<usize>, usize)| cpus.contains(i) && (core(*i) != mine) == (cores > 2);
                assert!(parts.iter().all(apart), "{here}: {parts:?} {pl:?}");
                assert_eq!(core(parts[0].1) != core(parts[1].1), cores > 2, "{here}: {pl:?}");
            }
        }
    }

    /// A part's thread asks for a place before each compiler thread it starts, as the machine's does: the machine's
    /// plan stays, whatever processors this thread may use, and its compiler threads take the next ones' turns.
    #[test]
    fn a_part_s_compiler_threads_go_by_the_machine_s_plan() {
        for t in hosts() {
            let here = t.cpus.len() / 2;
            let pl = plan(&t, Some(here), &Policy::APART).unwrap();
            let p = Placement::new(Policy::APART);
            let me = std::thread::current().id();
            {
                let mut s = p.state();
                (s.machine, s.placed, s.on) = (Some(me), Some((t.clone(), pl.clone())), true);
            }
            for part in 1..=2 {
                let q = p.clone();
                let run = move || {
                    q.beside();
                    for _ in 0..2 {
                        q.machine();
                        let c = q.clone();
                        std::thread::spawn(move || c.compiler()).join().unwrap();
                    }
                };
                std::thread::spawn(run).join().unwrap();
                let s = p.state();
                assert_eq!(s.machine, Some(me));
                assert_eq!(s.placed.as_ref(), Some(&(t.clone(), pl.clone())));
                let turns: Vec<_> = s.members.iter().map(|m| m.compiler).collect();
                assert_eq!(turns, (0..2 * part).map(Some).collect::<Vec<_>>());
            }
            // the machine moved to another thread is placed there
            let q = p.clone();
            let moved = std::thread::spawn(move || {
                q.machine();
                std::thread::current().id()
            });
            let moved = moved.join().unwrap();
            assert!(moved != me && p.state().machine == Some(moved));
        }
    }

    /// On this host, where it holds its threads: a part's thread keeps the processors it was given as it starts its
    /// compiler threads, and none of these may run on the machine's core.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_part_s_compiler_threads_stay_off_the_machine_s_core() {
        // a thread's processors are read once for good, so another one it starts reads them, which has the same
        fn allowed() -> Vec<Cpu> {
            let read = || os::topology().unwrap_or_default().cpus;
            let cpus = std::thread::spawn(read).join().unwrap();
            cpus.into_iter().filter(|c| c.allowed).collect()
        }
        let p = Placement::new(Policy::APART);
        let q = p.clone();
        let part = move || {
            q.beside();
            let given = allowed();
            let compilers = [(); 2].map(|()| {
                q.machine();
                let c = q.clone();
                let run = move || {
                    c.compiler();
                    allowed()
                };
                std::thread::spawn(run).join().unwrap()
            });
            (given, allowed(), compilers)
        };
        let q = p.clone();
        let machine = move || {
            q.machine();
            let core = q.state().placed.as_ref().map(|(t, pl)| t.cpus[pl.ideal].core);
            (core, std::thread::spawn(part).join().unwrap())
        };
        let (core, (given, kept, compilers)) = std::thread::spawn(machine).join().unwrap();
        let Some(core) = core.filter(|_| !p.said().contains("NOT held")) else {
            return;
        };
        assert_eq!(given, kept);
        for c in compilers {
            assert!(!c.is_empty() && c.iter().all(|c| c.core != core), "{core}: {c:?}");
        }
    }

    /// A thread of a part of a machine that was never placed (a host that gives no topology, one core) is left where
    /// the system put it.
    #[test]
    fn a_part_of_a_machine_that_is_not_placed_stays_where_it_is() {
        let p = Placement::new(Policy::APART);
        p.beside();
        assert!(p.state().placed.is_none() && p.state().members.is_empty());
        let one = host(1, 1, 2);
        assert!(plan(&one, Some(0), &Policy::APART).is_err());
    }

    #[test]
    fn the_first_core_is_the_machines_last() {
        // placed while running on core 0 (where the system's interrupts land first): the next core
        let t = host(2, 6, 2);
        let pl = plan(&t, Some(1), &CORE).unwrap();
        assert_eq!((nums(&t, &pl.machine), pl.ideal), (vec![2, 3], 2));
        // two cores: the other one
        let t = host(1, 2, 2);
        let pl = plan(&t, Some(0), &CORE).unwrap();
        assert_eq!(nums(&t, &pl.machine), vec![2, 3]);
    }

    #[test]
    fn small_hosts_and_limited_processes_fall_back() {
        // one core with two threads, or one CPU: nothing to place
        assert_eq!(
            plan(&host(1, 1, 2), Some(0), &Policy::APART),
            Err("one core: nothing to place apart")
        );
        let mut t = host(1, 4, 2);
        for c in &mut t.cpus {
            c.allowed = c.number < 2;
        }
        assert!(
            plan(&t, Some(1), &Policy::APART).is_err(),
            "a process held to one core's two CPUs"
        );
        // two cores alone (the mask 0x5): the machine on one, the compilers on the other
        for c in &mut t.cpus {
            c.allowed = c.number == 0 || c.number == 2;
        }
        let pl = plan(&t, Some(2), &Policy::APART).unwrap();
        assert_eq!((nums(&t, &pl.machine), nums(&t, &pl.compilers)), (vec![2], vec![0]));
        // off places nothing
        assert_eq!(plan(&t, Some(2), &Policy::OFF), Err("off"));
    }

    #[test]
    fn a_hybrid_host_keeps_the_machine_on_a_performance_core() {
        // four performance cores with SMT (class 1), eight efficiency cores (class 0) sharing another cache
        let mut t = host(1, 4, 2);
        for n in 0..8 {
            t.cpus.push(Cpu {
                id: 300 + n,
                group: 0,
                number: 8 + n,
                core: 4 + n,
                llc: 1,
                class: 0,
                allowed: true,
            });
        }
        for c in &mut t.cpus[..8] {
            c.class = 1;
        }
        // placed while running on an efficiency core: a performance core (not the first)
        let pl = plan(&t, Some(12), &CORE).unwrap();
        assert_eq!(nums(&t, &pl.machine), vec![2, 3]);
        assert_eq!(pl.compilers.len(), 14);
        let pl = plan(&t, Some(5), &CORE).unwrap();
        assert_eq!(nums(&t, &pl.machine), vec![4, 5]);
        // the default splits by the caches: the performance cores the machine's, the efficiency cores the compilers'
        let pl = plan(&t, Some(5), &Policy::APART).unwrap();
        assert_eq!(nums(&t, &pl.machine), (0..8).collect::<Vec<u32>>());
        assert_eq!(nums(&t, &pl.compilers), (8..16).collect::<Vec<u32>>());
    }

    #[test]
    fn a_thread_stays_in_its_processor_group() {
        let mut t = host(1, 4, 2);
        for c in &mut t.cpus[4..] {
            c.group = 1;
            c.number -= 4;
        }
        let pl = plan(&t, Some(5), &Policy::APART).unwrap();
        assert!(pl.machine.iter().chain(&pl.compilers).all(|&i| t.cpus[i].group == 1));
        // its group's first core is the machine's last
        assert_eq!(names(&t, &pl.machine), "CPUs 1:2-3");
        assert_eq!(names(&t, &pl.compilers), "CPUs 1:0-1");
    }

    #[test]
    fn the_policy_reads_its_words() {
        assert_eq!(Policy::parse("apart").unwrap(), Policy::APART);
        assert_eq!(Policy::parse("off").unwrap(), Policy::OFF);
        let p = Policy::parse("apart, hard, logical, far, prio, noaudio, show").unwrap();
        assert_eq!(
            (p.how, p.hold, p.reach, p.priority, p.audio, p.show),
            (How::Hard, Hold::Logical, Reach::Far, true, false, true)
        );
        assert!(Policy::parse("off,audio").unwrap().audio);
        assert!(Policy::parse("sets").is_err());
        assert!(Policy::parse("apart,sideways").is_err());
    }

    #[test]
    fn cpu_lists_read_as_sysfs_writes_them() {
        assert_eq!(cpu_list("0-3,8,10-11\n"), Some(vec![0, 1, 2, 3, 8, 10, 11]));
        assert_eq!(cpu_list("5"), Some(vec![5]));
        assert_eq!(cpu_list(""), Some(vec![]));
        assert_eq!(cpu_list("3-1"), None);
        assert_eq!(cpu_list("x"), None);
    }

    /// A `SYSTEM_CPU_SET_INFORMATION` record of 32 bytes.
    fn record(id: u32, group: u16, number: u8, core: u8, llc: u8, class: u8, flags: u8) -> Vec<u8> {
        let mut r = vec![0u8; 32];
        r[0..4].copy_from_slice(&32u32.to_le_bytes());
        r[8..12].copy_from_slice(&id.to_le_bytes());
        r[12..14].copy_from_slice(&group.to_le_bytes());
        (r[14], r[15], r[16], r[18], r[19]) = (number, core, llc, class, flags);
        r
    }

    #[test]
    fn cpu_set_records_read_with_the_threads_affinity_and_the_reserved_sets() {
        let mut b = record(256, 0, 0, 0, 0, 1, 0);
        b.extend(record(257, 0, 1, 0, 0, 1, 0));
        b.extend(record(258, 0, 2, 1, 0, 1, 2)); // allocated to another process
        b.extend(record(259, 0, 3, 1, 0, 1, 2 | 4)); // allocated to this one
        b.extend(record(260, 1, 0, 0, 0, 0, 0)); // another group
        let t = cpu_sets(&b, Some((0, 0b1011)));
        let allowed: Vec<(u32, bool)> = t.cpus.iter().map(|c| (c.id, c.allowed)).collect();
        assert_eq!(
            allowed,
            vec![(256, true), (257, true), (258, false), (259, true), (260, false)]
        );
        assert_eq!(t.cpus[4].core, 1 << 8, "a core is named inside its group");
        // a record shorter than its size field says: the list ends there
        assert_eq!(cpu_sets(&b[..40], None).cpus.len(), 1);
    }

    #[test]
    fn a_placement_off_does_nothing_and_says_so() {
        let p = Placement::new(Policy::OFF);
        p.machine();
        p.compiler();
        assert_eq!(p.said(), "placement off");
    }

    /// On this host: an app's machine thread runs one session after the other, and each has as many cores to share out
    /// as the first one had.
    #[test]
    fn a_later_session_on_the_thread_has_the_cores_the_first_one_had() {
        let shared_out = std::thread::spawn(|| {
            [(); 3].map(|()| {
                let p = Placement::new(Policy::APART);
                p.machine();
                let s = p.state();
                s.placed
                    .as_ref()
                    .map(|(_, plan)| (plan.machine.len() + plan.compilers.len(), s.said.clone()))
            })
        });
        let [first, second, third] = shared_out.join().unwrap();
        let cores = |s: &Option<(usize, Vec<String>)>| s.as_ref().map(|s| s.0);
        assert_eq!(cores(&second), cores(&first), "{first:?} {second:?}");
        assert_eq!(cores(&third), cores(&first), "{first:?} {third:?}");
    }

    /// On this host: a machine's thread and a compiler thread placed, switched off and on again by their handles.
    #[cfg(windows)]
    #[test]
    fn a_placement_places_its_threads_and_switches_them() {
        let p = Placement::new(Policy::APART);
        let machine = std::thread::spawn({
            let p = p.clone();
            move || {
                p.machine();
                let c = std::thread::spawn({
                    let p = p.clone();
                    move || p.compiler()
                });
                c.join().unwrap();
                // off and on again, from this thread, by the threads' handles
                (p.switch(false), p.switch(true))
            }
        });
        let switched = machine.join().unwrap();
        let said = p.said();
        if os::topology().is_some_and(|t| plan(&t, None, &Policy::APART).is_ok()) {
            assert!(said.contains("held, ideal"), "{said}");
            assert!(!said.contains("NOT held"), "{said}");
            assert_eq!(switched, (true, true), "{said}");
        } else {
            assert!(said.contains("nothing placed"), "{said}");
        }
    }
}
