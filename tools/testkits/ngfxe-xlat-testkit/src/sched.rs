// SPDX-License-Identifier: MPL-2.0

//! **A compile queue whose schedule a test decides**, over any guest. The machine's translator hands
//! each block it makes to its executor ([`Executor::compile`]) and enters the block only once the executor says its
//! code is there ([`Executor::ready`]): natively the desktop executor compiles on its own thread, so *when* a
//! block's code comes back is the host's scheduler's, and the interpreter runs those bundles meanwhile. [`Scheduled`]
//! puts that moment in a test's hands — over any executor, its code compiled at once underneath — so that a run can be
//! repeated with the compiles delayed, reordered, starved, never done or instant, each schedule a pure function of the
//! run (the same schedule twice is the same run), and the machine's state compared across them: **it must not depend on
//! when a block's compile finishes**.
//!
//! **The clock** is the dispatcher's own: each [`Executor::ready`] query is one tick (the dispatcher asks it each time
//! it would enter a block from the outside). A block asked for at tick `t` is released by its [`Schedule`]:
//!
//! | Schedule | Spec | A block's code ready |
//! |---|---|---|
//! | [`Schedule::Instant`] | `instant` | at once (the machine's thread's compile) |
//! | [`Schedule::Delay`] | `delay:N` | `N` ticks after it was asked for |
//! | [`Schedule::Jitter`] | `jitter:SEED:MAX` | a pseudo-random `0..=MAX` ticks after (seeded): the queue's order shuffled |
//! | [`Schedule::Queue`] | `queue:PER:fifo`, `queue:PER:lifo`, `queue:PER:random:SEED` | one compiler working the queue, a block every `PER` ticks — the oldest first, the newest first, or a pseudo-random one: a compiler slower than the machine, its backlog |
//! | [`Schedule::Starve`] | `starve:N` | nothing before tick `N`, then everything asked for so far at once (a starved thread's burst), and every later one at once |
//! | [`Schedule::Never`] | `never` | never: the interpreter runs every bundle, the translator still makes its blocks |
//!
//! A link in the blocks' code ([`Executor::set_link`]) is set only to a block whose code is released, so no block runs
//! before its schedule lets it — through the dispatcher or through a link.
//!
//! **Blocks made off the machine's thread** ([`Executor::make_away`]): a making is run at once on the caller's thread —
//! from its copies, as the compiler's thread would — and what it came to is held, released on the same schedule (each
//! [`Executor::made`] query one tick too), the block's code compiled underneath as it is released: the machine's own
//! path (the dispatcher hands a making off whenever its executor takes one), with *when* a block comes back the test's.
//! `no_std`; deterministic; nothing here is state, and nothing is the host's.
//!
//! **Through the wire** ([`Scheduled::through_wire`]): the makings as the browser's second worker makes them — the
//! copies as bytes ([`Wire::put_copied`]), made again from them by the guest's maker (the C55x's: each bundle decoded
//! again), the block back as bytes ([`ngfxe_xlat::wire::put_made`]) — and the machine runs what came back through the
//! bytes; the closure's making from the core's own bundles beside it, compared ([`ngfxe_xlat::wire::same`]):
//! [`SchedStats::wire_differ`] counts the makings that came to anything else (none may).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_xlat::exec::{Caps, Ctx, Executor, Job, Link, Made, MadeBack};
use ngfxe_xlat::guest::Block as _;
use ngfxe_xlat::ir::Func;
use ngfxe_xlat::wire::{Make, Reasons, Wire};

/// The order a [`Schedule::Queue`]'s compiler takes the blocks waiting in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// The oldest first (a compiler thread's channel).
    Fifo,
    /// The newest first.
    Lifo,
    /// A pseudo-random one (the schedule's seed).
    Random,
}

/// When a block's code comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Schedule {
    /// At once.
    Instant,
    /// `n` ticks after it was asked for.
    Delay(u64),
    /// A pseudo-random `0..=max` ticks after it was asked for.
    Jitter {
        /// The generator's seed.
        seed: u64,
        /// The longest delay, in ticks.
        max: u64,
    },
    /// One compiler working the queue: a block every `per` ticks, in `order`.
    Queue {
        /// Ticks a block.
        per: u64,
        /// Which block it takes next.
        order: Order,
        /// The generator's seed ([`Order::Random`]).
        seed: u64,
    },
    /// Nothing before tick `n`, then everything.
    Starve(u64),
    /// Never.
    Never,
}

impl Schedule {
    /// The schedule a spec names (module docs' table), or why not.
    ///
    /// # Errors
    /// A spec no schedule has, or a count that does not parse.
    pub fn parse(spec: &str) -> Result<Schedule, String> {
        let bad = || {
            alloc::format!(
                "`{spec}`: instant, delay:N, jitter:SEED:MAX, queue:PER:fifo|lifo|random:SEED, starve:N or never"
            )
        };
        let num = |s: Option<&str>| s.and_then(|v| v.parse::<u64>().ok()).ok_or_else(bad);
        let mut it = spec.split(':');
        let s = match it.next() {
            Some("instant") => Schedule::Instant,
            Some("never") => Schedule::Never,
            Some("delay") => Schedule::Delay(num(it.next())?),
            Some("starve") => Schedule::Starve(num(it.next())?),
            Some("jitter") => Schedule::Jitter {
                seed: num(it.next())?,
                max: num(it.next())?,
            },
            Some("queue") => {
                let per = num(it.next())?.max(1);
                let (order, seed) = match it.next() {
                    Some("fifo") => (Order::Fifo, 0),
                    Some("lifo") => (Order::Lifo, 0),
                    Some("random") => (Order::Random, num(it.next())?),
                    _ => return Err(bad()),
                };
                Schedule::Queue { per, order, seed }
            }
            _ => return Err(bad()),
        };
        if it.next().is_some() {
            return Err(bad());
        }
        Ok(s)
    }
}

impl core::fmt::Display for Schedule {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Schedule::Instant => write!(f, "instant"),
            Schedule::Delay(n) => write!(f, "delay:{n}"),
            Schedule::Jitter { seed, max } => write!(f, "jitter:{seed}:{max}"),
            Schedule::Queue { per, order, seed } => match order {
                Order::Fifo => write!(f, "queue:{per}:fifo"),
                Order::Lifo => write!(f, "queue:{per}:lifo"),
                Order::Random => write!(f, "queue:{per}:random:{seed}"),
            },
            Schedule::Starve(n) => write!(f, "starve:{n}"),
            Schedule::Never => write!(f, "never"),
        }
    }
}

/// A block's code as [`Scheduled`] holds it: the inner executor's, and the block's number in the order it was asked
/// for.
#[derive(Clone, Debug)]
pub struct Held<C> {
    n: u32,
    code: C,
}

/// What [`Scheduled`] did (its report's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchedStats {
    /// Blocks asked for.
    pub asked: u64,
    /// Blocks released by now.
    pub released: u64,
    /// Ticks: the dispatcher's queries.
    pub ticks: u64,
    /// Queries answered "not yet".
    pub refused: u64,
    /// Links in the code refused because their target was not released yet.
    pub links_refused: u64,
    /// Makings made through the wire ([`Scheduled::through_wire`]).
    pub wire: u64,
    /// … of them, those whose bytes came to anything else than the closure's making (none may).
    pub wire_differ: u64,
}

/// The maker a making through the wire goes to ([`Scheduled::through_wire`]).
pub type WireMaker<G> = Box<dyn Make<G> + Send>;

/// An executor of guest `G`'s blocks whose code comes back on a [`Schedule`].
pub struct Scheduled<G: Wire, E: Executor<G>> {
    inner: E,
    sched: Schedule,
    /// Each block's tick of release (`u64::MAX`: not yet), by its number.
    at: Vec<u64>,
    /// [`Schedule::Queue`]'s waiting blocks, in the order asked for, and the tick its compiler next finishes one.
    queue: Vec<u32>,
    next: u64,
    rng: u64,
    stats: SchedStats,
    /// Makings held for their release ([`Executor::make_away`]): each its number, its id, what it came to.
    held: Vec<(u32, u64, Made<G::Block>)>,
    /// The makings through the wire: the maker, the reasons read back.
    wire: Option<(WireMaker<G>, Reasons)>,
    /// One round a making ([`Caps::rounds_away`] false), as the browser's second worker makes them.
    one_round: bool,
}

impl<G: Wire, E: Executor<G>> Scheduled<G, E> {
    /// `inner`, its blocks' code released on `sched`.
    pub fn new(inner: E, sched: Schedule) -> Scheduled<G, E> {
        let seed = match sched {
            Schedule::Jitter { seed, .. } | Schedule::Queue { seed, .. } => seed,
            _ => 0,
        };
        Scheduled {
            inner,
            sched,
            at: Vec::new(),
            queue: Vec::new(),
            next: 0,
            // xorshift64*: a zero seed would stay zero
            rng: seed ^ 0x9E37_79B9_7F4A_7C15,
            stats: SchedStats::default(),
            held: Vec::new(),
            wire: None,
            one_round: false,
        }
    }

    /// One round a making ([`Caps::rounds_away`] false: a block ends before a bundle its copies lack), as the
    /// browser's second worker makes them.
    #[must_use]
    pub fn one_round(mut self) -> Scheduled<G, E> {
        self.one_round = true;
        self
    }

    /// The makings through the wire, as the browser's second worker makes them, by `maker` — the guest's
    /// (the C55x's `wire::Maker` for the machine's bus: its decode and frontend the machine's own instantiation, as in
    /// the browser).
    #[must_use]
    pub fn through_wire(mut self, maker: WireMaker<G>) -> Scheduled<G, E> {
        self.wire = Some((maker, Reasons::default()));
        self
    }

    /// The schedule.
    pub const fn schedule(&self) -> Schedule {
        self.sched
    }

    /// The counts.
    pub fn stats(&self) -> SchedStats {
        let now = self.stats.ticks;
        SchedStats {
            released: self.at.iter().filter(|&&t| t <= now).count() as u64,
            ..self.stats
        }
    }

    /// The executor underneath.
    pub fn inner(&self) -> &E {
        &self.inner
    }

    fn draw(&mut self) -> u64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn release(&mut self, n: u32) {
        if let Some(a) = self.at.get_mut(n as usize)
            && *a == u64::MAX
        {
            *a = self.stats.ticks;
        }
    }

    /// One tick: a queue's compiler finishes what it has had time for.
    fn tick(&mut self) {
        self.stats.ticks += 1;
        let now = self.stats.ticks;
        match self.sched {
            Schedule::Queue { per, order, .. } => {
                while !self.queue.is_empty() && now >= self.next {
                    let i = match order {
                        Order::Fifo => 0,
                        Order::Lifo => self.queue.len() - 1,
                        Order::Random => (self.draw() % self.queue.len() as u64) as usize,
                    };
                    let n = self.queue.remove(i);
                    self.release(n);
                    self.next = self.next.saturating_add(per);
                }
            }
            Schedule::Starve(until) if now == until => {
                for n in 0..self.at.len() {
                    self.release(n as u32);
                }
            }
            _ => {}
        }
    }

    /// A block asked for now: its number, its release's tick set by the schedule (a queue's, a starved one's when its
    /// compiler gets to it, [`Scheduled::tick`]).
    fn ask(&mut self) -> u32 {
        let n = u32::try_from(self.at.len()).unwrap_or(u32::MAX);
        let now = self.stats.ticks;
        self.stats.asked += 1;
        let at = match self.sched {
            Schedule::Instant => now,
            Schedule::Delay(d) => now.saturating_add(d),
            Schedule::Jitter { max, .. } => {
                let d = self.draw() % max.saturating_add(1).max(1);
                now.saturating_add(d)
            }
            Schedule::Starve(until) if now >= until => now,
            Schedule::Queue { per, .. } => {
                if self.queue.is_empty() {
                    self.next = now.saturating_add(per);
                }
                self.queue.push(n);
                u64::MAX
            }
            Schedule::Starve(_) | Schedule::Never => u64::MAX,
        };
        self.at.push(at);
        n
    }

    /// Whether block `n` is released at this tick (a timed release falls due here).
    fn released(&self, n: u32) -> bool {
        let now = self.stats.ticks;
        match self.at.get(n as usize).copied() {
            Some(u64::MAX) | None => false,
            Some(t) if t <= now => true,
            // a timed release ([`Scheduled::compile`] set its tick ahead)
            Some(_) => false,
        }
    }
}

impl<G: Wire, E: Executor<G>> Executor<G> for Scheduled<G, E> {
    type Code = Held<E::Code>;

    fn compile(&mut self, f: &Func) -> Held<E::Code> {
        let code = self.inner.compile(f);
        // a release at once or timed: its tick; a queue's, a starved one's: when its compiler gets to it
        // ([`Scheduled::tick`])
        let n = self.ask();
        Held { n, code }
    }

    /// The executor underneath's, but for its makings: made "away" here — at once, held until the schedule releases
    /// them — from their copies through the wire when asked ([`Scheduled::through_wire`]), in one
    /// round when asked ([`Scheduled::one_round`]).
    fn caps(&self) -> Caps {
        Caps {
            makes_away: true,
            makes_from_copies: self.wire.is_some(),
            rounds_away: !self.one_round,
            ..self.inner.caps()
        }
    }

    fn make_away(&mut self, id: u64, job: Job<G::Block>) -> bool {
        let made = job();
        let n = self.ask();
        self.held.push((n, id, made));
        true
    }

    /// Through the wire: the copies to bytes and back, made, the answer to bytes and back — what the
    /// machine gets — and the closure's making beside it, compared.
    fn make_copied(&mut self, id: u64, copied: G::Copied, job: Job<G::Block>) -> bool {
        let Some((maker, reasons)) = self.wire.as_mut() else {
            return self.make_away(id, job);
        };
        let mut bytes = Vec::new();
        G::put_copied(&copied, &mut bytes);
        let made = match G::get_copied(&bytes) {
            Ok((c, _)) => maker.make(&c),
            Err(why) => Made::Failed(why),
        };
        let mut answer = Vec::new();
        ngfxe_xlat::wire::put_made::<G>(&made, &mut answer);
        let back = match ngfxe_xlat::wire::get_made::<G>(&answer, reasons) {
            Ok((m, _)) => m,
            Err(why) => Made::Failed(why),
        };
        let direct = job();
        self.stats.wire += 1;
        if !ngfxe_xlat::wire::same::<G>(&back, &direct) {
            self.stats.wire_differ += 1;
        }
        let n = self.ask();
        self.held.push((n, id, back));
        true
    }

    /// One tick; the makings the schedule releases now handed back in the order asked for, a block's code compiled
    /// underneath.
    fn made(&mut self, out: &mut Vec<MadeBack<G::Block, Held<E::Code>>>) {
        self.tick();
        let mut i = 0;
        while i < self.held.len() {
            if !self.released(self.held[i].0) {
                i += 1;
                continue;
            }
            let (n, id, m) = self.held.remove(i);
            let code = match &m {
                Made::Block(b, _) => Some(Held {
                    n,
                    code: self.inner.compile(b.func()),
                }),
                _ => None,
            };
            out.push((id, m, code));
        }
    }

    fn ready(&mut self, code: &Held<E::Code>) -> bool {
        self.tick();
        if !self.released(code.n) {
            self.stats.refused += 1;
            return false;
        }
        self.inner.ready(&code.code)
    }

    fn run(&mut self, code: &Held<E::Code>, ctx: &mut Ctx<'_, G>) -> u16 {
        assert!(
            self.at.get(code.n as usize).is_some_and(|&t| t <= self.stats.ticks),
            "a block run before its schedule released it"
        );
        self.inner.run(&code.code, ctx)
    }

    /// The inner executor's (a lookup's block is one the dispatcher ran: released).
    fn handle(&self, code: &Held<E::Code>) -> u64 {
        self.inner.handle(&code.code)
    }

    fn set_link(&mut self, code: &Held<E::Code>, point: usize, way: usize, link: Option<Link<'_, Held<E::Code>>>) {
        let now = self.stats.ticks;
        let link = match link {
            Some(l) if self.at.get(l.to.n as usize).is_some_and(|&t| t <= now) => Some(Link {
                to: &l.to.code,
                entry: l.entry,
                need: l.need,
                delta: l.delta,
                generation: l.generation,
                edge_need: l.edge_need,
                token: l.token,
                target: l.target,
                checks: l.checks,
                fetched: l.fetched,
                instr: l.instr,
            }),
            Some(_) => {
                self.stats.links_refused += 1;
                None
            }
            None => None,
        };
        self.inner.set_link(&code.code, point, way, link);
    }

    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let s = &self.stats();
        writeln!(
            out,
            "xlat      the compile queue's schedule `{}` (a test's): {} block(s) asked for, {} released, {} tick(s), {} \
             refused, {} link(s) held back",
            self.sched, s.asked, s.released, s.ticks, s.refused, s.links_refused
        )?;
        if self.wire.is_some() {
            writeln!(
                out,
                "xlat      through the wire (the browser's second worker's makings{}): {} making(s), {} came to \
                 anything else than the closure's",
                if self.one_round { ", one round each" } else { "" },
                s.wire,
                s.wire_differ
            )?;
        }
        self.inner.report(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toy::Toy;
    use ngfxe_xlat::exec::Safe;

    /// The safe executor on a schedule, over the toy guest (the clock is any guest's).
    fn safe(sched: Schedule) -> Scheduled<Toy, Safe> {
        Scheduled::new(Safe::new(), sched)
    }

    fn func() -> Func {
        Func::default()
    }

    #[test]
    fn the_specs_parse_and_print_back() {
        for s in [
            "instant",
            "never",
            "delay:5",
            "starve:100",
            "jitter:7:300",
            "queue:3:fifo",
            "queue:3:lifo",
            "queue:9:random:42",
        ] {
            let p = Schedule::parse(s).unwrap();
            assert_eq!(alloc::format!("{p}"), s);
        }
        for s in ["", "delay", "delay:x", "queue:3", "queue:3:random", "instant:1", "soon"] {
            assert!(Schedule::parse(s).is_err(), "{s}");
        }
    }

    /// Each schedule releases a block at the tick it says, and never one before.
    #[test]
    fn each_schedule_releases_when_it_says() {
        let f = func();
        // instant: at once
        let mut x = safe(Schedule::Instant);
        let a = x.compile(&f);
        assert!(x.ready(&a));
        // delay: the n-th tick after
        let mut x = safe(Schedule::Delay(3));
        let a = x.compile(&f);
        assert_eq!(
            [x.ready(&a), x.ready(&a), x.ready(&a), x.ready(&a)],
            [false, false, true, true]
        );
        // never
        let mut x = safe(Schedule::Never);
        let a = x.compile(&f);
        assert!((0..1000).all(|_| !x.ready(&a)));
        // starve: nothing before tick 10, then everything, and every later one at once
        let mut x = safe(Schedule::Starve(10));
        let a = x.compile(&f);
        let b = x.compile(&f);
        assert!((1..10).all(|_| !x.ready(&a)));
        assert!(x.ready(&b) && x.ready(&a));
        let c = x.compile(&f);
        assert!(x.ready(&c));
        // a queue, the newest first: one block every 2 ticks
        let mut x = safe(Schedule::Queue {
            per: 2,
            order: Order::Lifo,
            seed: 0,
        });
        let (a, b, c) = (x.compile(&f), x.compile(&f), x.compile(&f));
        assert!(!x.ready(&c)); // tick 1
        assert!(x.ready(&c)); // tick 2: c done
        assert!(!x.ready(&a) && !x.ready(&a)); // ticks 3, 4: b done at 4
        assert!(x.ready(&b));
        assert!(x.ready(&a)); // tick 6: a
        assert_eq!(x.stats().released, 3);
        // jitter: each within its bound, the same seed the same release
        let order = |seed| {
            let mut x = safe(Schedule::Jitter { seed, max: 50 });
            let v: Vec<_> = (0..20).map(|_| x.compile(&f)).collect();
            let mut when = alloc::vec![0u64; 20];
            for t in 1..=60u64 {
                for (i, h) in v.iter().enumerate() {
                    if when[i] == 0 && x.released(h.n) {
                        when[i] = t;
                    }
                }
                x.tick();
            }
            when
        };
        let w = order(7);
        assert!(w.iter().all(|&t| (1..=51).contains(&t)), "{w:?}");
        assert_eq!(w, order(7));
        assert_ne!(w, order(8));
    }
}
