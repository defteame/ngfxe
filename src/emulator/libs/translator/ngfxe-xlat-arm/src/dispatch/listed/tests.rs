// SPDX-License-Identifier: MPL-2.0

//! A list's tests: when a key on it is made, what other code there does to it, which entries a full one keeps, and its
//! bytes.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_xlat::exec::{Caps, Ctx, Executor, Job, LATER, MAKINGS, Made, MadeBack, Safe};
use ngfxe_xlat::ir::Func;

use super::super::tests::{count_loop, dispatcher};
use super::super::{Block, DispatchOptions, Dispatcher, PATIENCE, hc_slot};
use super::{Entry, MOST, lists_bytes, lists_of, plain};
use crate::copies::Copied;
use crate::front::Window;
use crate::front::tests::{Code, thumb_code};
use crate::guest::Arm7;

/// The meetings of 0x2000 in Thumb until its block is there, at most 100.
fn met<E: Executor<Arm7>>(d: &mut Dispatcher<E>, c: &Code) -> usize {
    (1..=100).find(|_| d.find(0x2000, true, c).is_some()).unwrap_or(0)
}

/// The list of a session that made the count loop's block.
fn session() -> Vec<Entry> {
    let mut d = dispatcher(Safe::new(), 1);
    d.keep_list(&[]);
    assert_eq!(met(&mut d, &count_loop()), 1);
    d.list()
}

/// A block an earlier session made is made at its key's first meeting, one it did not at its hot count; a dispatcher
/// that keeps no list has none to give.
#[test]
fn a_key_on_the_list_is_made_at_its_first_meeting() {
    let list = session();
    assert_eq!((list.len(), list[0].key, list[0].age), (1, 0x2001, 0));
    let mut d = dispatcher(Safe::new(), 20);
    d.keep_list(&list);
    assert_eq!(met(&mut d, &count_loop()), 1);
    assert_eq!((d.stats.listed, d.stats.unlike), (1, 0));
    assert_eq!(d.list(), list);
    let mut without = dispatcher(Safe::new(), 20);
    assert_eq!(met(&mut without, &count_loop()), 20);
    assert_eq!((without.stats.listed, without.list().len()), (0, 0));
}

/// Other code at a listed key: its block comes at its hot count, as if the key had never been listed, and the list has
/// the new code after. Until then the entry is gone.
#[test]
fn other_code_at_a_listed_key_is_counted_as_any() {
    let list = session();
    let c = thumb_code(0x2000, &[0x3802, 0xD1FD, 0x4770]);
    let mut d = dispatcher(Safe::new(), 20);
    d.keep_list(&list);
    assert!(d.find(0x2000, true, &c).is_none());
    assert_eq!((d.stats.unlike, d.list().len()), (1, 0));
    assert_eq!(met(&mut d, &c), 19);
    assert_eq!((d.stats.listed, d.stats.unlike), (0, 1));
    let now = d.list();
    assert!(now.len() == 1 && now[0].key == list[0].key && now[0].head != list[0].head);
}

/// Every block dropped: the session's own keys and the list's are made at their next meeting again.
#[test]
fn a_flush_has_the_keys_ask_again() {
    let mut d = dispatcher(Safe::new(), 20);
    d.keep_list(&[]);
    assert_eq!(met(&mut d, &count_loop()), 20);
    d.flush();
    assert_eq!(met(&mut d, &count_loop()), 1);
    assert_eq!((d.stats.listed, d.stats.made, d.list().len()), (1, 2, 1));
}

/// A block whose code was written over is counted as any from then on, though its counter is another key's by then: no
/// write has a listed block made at once.
#[test]
fn a_block_written_over_is_counted_as_any() {
    let c = count_loop();
    let mut d = dispatcher(Safe::new(), 20);
    d.keep_list(&session());
    assert_eq!(met(&mut d, &c), 1);
    d.invalidate(0x2000, 0x2002);
    let other = (0x2003..).step_by(2).find(|&k| hc_slot(k) == hc_slot(0x2001)).unwrap();
    assert!(d.find(other & !1, true, &c).is_none());
    let passed_on = 2 + PATIENCE as usize;
    assert_eq!(met(&mut d, &c), passed_on + 20);
    assert_eq!((d.stats.listed, d.stats.made), (1, 2));
}

/// What a session does not make grows older by one and stays behind what it makes; named twice, a key has its later
/// session's place.
#[test]
fn an_entry_ages_with_each_session_that_leaves_it() {
    let far = |k: u32, age| Entry {
        key: 0x9001 + 2 * k,
        head: k,
        age,
    };
    let mut d = dispatcher(Safe::new(), 1);
    d.keep_list(&[far(0, 4), far(1, 0), far(2, 0), far(0, 2), far(1, 7), far(3, 255)]);
    assert_eq!(met(&mut d, &count_loop()), 1);
    let ages: Vec<(u32, u8)> = d.list().iter().map(|e| (e.key, e.age)).collect();
    assert_eq!(
        ages,
        [(0x2001, 0), (0x9003, 1), (0x9005, 1), (0x9001, 3), (0x9007, 255)]
    );
}

/// A full list keeps what this session made and, of the others, the latest sessions' and of the last of these the ones
/// made first.
#[test]
fn a_full_list_keeps_the_latest_sessions_first_blocks() {
    let old = |k: usize, age| Entry {
        key: 0x10_0001 + 2 * k as u32,
        head: 0,
        age,
    };
    let given: Vec<Entry> = (0..100)
        .map(|k| old(k, 5))
        .chain((100..100 + MOST).map(|k| old(k, 1)))
        .collect();
    let mut d = dispatcher(Safe::new(), 1);
    d.keep_list(&given);
    assert_eq!(met(&mut d, &count_loop()), 1);
    let list = d.list();
    assert_eq!((list.len(), list[0].key), (MOST, 0x2001));
    assert_eq!(d.listed_keys(), 101 + MOST, "with those it has no room for");
    let kept: Vec<u32> = list[1..].iter().map(|e| e.key).collect();
    let want: Vec<u32> = (100..99 + MOST).map(|k| old(k, 0).key).collect();
    assert!(kept == want);
}

/// The bytes read back, two files as one; a cut one is not read, nor one of another number of lists or other bytes.
#[test]
fn the_bytes_read_back_whole() {
    let e = |key, age| Entry { key, head: !key, age };
    let (a, b) = ([vec![e(1, 0), e(2, 3)], vec![e(5, 9)]], [vec![], vec![e(6, 1)]]);
    let mut bytes = lists_bytes(&a, 7);
    assert_eq!((&bytes[..4], &bytes[4..8]), (&b"XLM1"[..], &7u32.to_le_bytes()[..]));
    assert_eq!(lists_of::<2>(&bytes), a);
    assert!(lists_of::<3>(&bytes).iter().all(Vec::is_empty));
    bytes.extend(lists_bytes(&b, 1));
    assert_eq!(lists_of::<2>(&bytes), [a[0].clone(), vec![e(5, 9), e(6, 1)]]);
    for cut in 0..bytes.len() {
        let got = lists_of::<2>(&bytes[..cut]);
        let whole = cut >= lists_bytes(&a, 3).len();
        assert_eq!(
            got.iter().map(Vec::len).sum::<usize>(),
            if whole { 3 } else { 0 },
            "{cut}"
        );
    }
    assert!(lists_of::<2>(&[0xFF; 64]).iter().all(Vec::is_empty));
}

/// The safe executor with makings away, each done when the run next asks, and resume points.
#[derive(Default)]
struct Away {
    safe: Safe,
    /// The answers come late ([`Caps::answers_soon`]).
    late: bool,
    /// The makings go as their copies ([`Caps::makes_from_copies`]): taken, or not.
    copies: Option<bool>,
    jobs: Vec<(u64, Job<Block>)>,
    /// How often it was asked for its caps.
    asked: core::cell::Cell<u32>,
}

impl Executor<Arm7> for Away {
    type Code = <Safe as Executor<Arm7>>::Code;

    fn caps(&self) -> Caps {
        self.asked.set(self.asked.get() + 1);
        Caps {
            makes_away: true,
            resumes: true,
            answers_soon: !self.late,
            makes_from_copies: self.copies.is_some(),
            ..Caps::PLAIN
        }
    }

    fn compile(&mut self, f: &Func) -> Self::Code {
        Executor::<Arm7>::compile(&mut self.safe, f)
    }

    fn run(&mut self, code: &Self::Code, ctx: &mut Ctx<'_, Arm7>) -> u16 {
        self.safe.run(code, ctx)
    }

    fn make_away(&mut self, id: u64, job: Job<Block>) -> bool {
        assert!(self.copies.is_none(), "as its copies");
        self.jobs.push((id, job));
        true
    }

    fn make_copied(&mut self, id: u64, copied: &Copied, _: &dyn Fn() -> Made<Block>) -> bool {
        let taken = self.copies == Some(true);
        if taken {
            let copied = copied.clone();
            self.jobs.push((id, Box::new(move || copied.make())));
        }
        taken
    }

    fn made(&mut self, out: &mut Vec<MadeBack<Block, Self::Code>>) {
        out.extend(self.jobs.drain(..).map(|(id, job)| (id, job(), None)));
    }
}

/// A listed key just past one in the making waits for that block and no longer: where the block does not hold it, its next
/// meeting makes it.
#[test]
fn a_listed_key_past_one_in_the_making_asks_again() {
    // the loop, and past its BX lr a second one: no block of the first holds it
    let c = thumb_code(0x2000, &[0x3801, 0xD1FD, 0x4770, 0x3902, 0xD1FD, 0x4770]);
    let with = |hot| {
        let opts = DispatchOptions {
            hot,
            resumes: true,
            ..DispatchOptions::default()
        };
        Dispatcher::<_, Arm7>::new(Away::default(), opts)
    };
    let mut first = with(1);
    first.keep_list(&[]);
    for pc in [0x2000, 0x2006] {
        assert!(first.find(pc, true, &c).is_none());
        first.collect(&c);
        assert!(first.find(pc, true, &c).is_some());
    }
    let list = first.list();
    assert_eq!(list.len(), 2);
    let mut d = with(1_000);
    d.keep_list(&list);
    for _ in 0..3 {
        assert!(d.find(0x2000, true, &c).is_none() && d.find(0x2006, true, &c).is_none());
    }
    assert_eq!((d.stats.listed, d.stats.deferred, d.in_flight()), (1, 3, 1));
    d.collect(&c);
    assert!(d.find(0x2006, true, &c).is_none());
    assert_eq!((d.stats.listed, d.in_flight()), (2, 1), "made at once");
    d.collect(&c);
    assert!(d.find(0x2006, true, &c).is_some());
}

/// An executor that makes blocks from their copies is handed those, and the block is the one of a closure; where it takes
/// them not, the block is made at once.
#[test]
fn a_making_handed_over_as_its_copies_is_the_closure_s() {
    let c = thumb_code(0x2000, &[0x3801, 0xD1FD, 0x4770]);
    let of = |copies| {
        let opts = DispatchOptions {
            hot: 1,
            ..DispatchOptions::default()
        };
        let exec = Away {
            copies,
            ..Away::default()
        };
        let mut d = Dispatcher::<_, Arm7>::new(exec, opts);
        let at_once = d.find(0x2000, true, &c).is_some();
        d.collect(&c);
        let r = d.find(0x2000, true, &c).expect("a block");
        (at_once, d.stats.made_away, d.spans(r).to_vec())
    };
    let closure = of(None);
    assert_eq!((closure.0, closure.1), (false, 1));
    assert_eq!(of(Some(true)), closure);
    assert_eq!(of(Some(false)), (true, 0, closure.2));
}

/// No more makings are away at once than the option says ([`DispatchOptions::makings`]): a key just hot beyond them, by its
/// meetings or by the list, is asked for again [`LATER`] meetings on. Without the option, or where the answers come late,
/// each is made at once.
#[test]
fn a_key_waits_its_turn_while_enough_are_being_made() {
    const HOT: u32 = 100;
    // two loops, too far apart for one making to hold both
    let mut c = thumb_code(0x2000, &[0x3801, 0xD1FD, 0x4770]);
    c.lay(0x4000, &[0x3902, 0xD1FD, 0x4770].map(u16::to_be_bytes).concat());
    let of = |makings, late| {
        let opts = DispatchOptions {
            hot: HOT,
            makings,
            ..DispatchOptions::default()
        };
        Dispatcher::<_, Arm7>::new(
            Away {
                late,
                ..Away::default()
            },
            opts,
        )
    };
    let with = |makings| of(makings, false);
    let meet = |d: &mut Dispatcher<Away>, pc: u32, n: u32| {
        for _ in 0..n {
            assert!(d.find(pc, true, &c).is_none());
        }
        (d.in_flight(), d.stats.put_off)
    };
    for mut free in [with(0), of(1, true)] {
        meet(&mut free, 0x2000, HOT);
        assert_eq!(meet(&mut free, 0x4000, HOT), (2, 0), "no limit");
    }
    assert_eq!(DispatchOptions::default().makings, MAKINGS, "as built");

    let mut d = with(1);
    assert_eq!(meet(&mut d, 0x2000, HOT), (1, 0));
    assert_eq!(meet(&mut d, 0x4000, HOT), (1, 1), "put off");
    assert_eq!(meet(&mut d, 0x4000, LATER - 1), (1, 1), "asked for no sooner");
    assert_eq!(meet(&mut d, 0x4000, 1), (1, 2));
    d.collect(&c);
    assert!(d.find(0x2000, true, &c).is_some());
    assert_eq!(meet(&mut d, 0x4000, LATER), (1, 2), "its turn");
    // in a page each asking is some calls out of the module
    assert_eq!(
        d.exec.asked.get(),
        3,
        "asked when set and at each making, not for one put off"
    );

    // hot at once by an earlier session's list
    let mut first = with(0);
    first.keep_list(&[]);
    for pc in [0x2000, 0x4000] {
        meet(&mut first, pc, HOT);
        first.collect(&c);
    }
    let mut d = with(1);
    d.keep_list(&first.list());
    assert_eq!(meet(&mut d, 0x2000, 1), (1, 0));
    assert_eq!(meet(&mut d, 0x4000, 1), (1, 1));
    assert_eq!(d.stats.listed, 1, "one made by the list");
    d.collect(&c);
    assert_eq!(meet(&mut d, 0x4000, LATER - 1), (0, 1));
    assert_eq!(meet(&mut d, 0x4000, 1), (1, 1), "its turn");
}

/// A list's blocks made ahead: handed off in the list's order while fewer than so many makings are away, the run's own
/// among them, and there at their keys' first meetings. One whose code is other than its entry says is not made; one in no
/// window comes up again once the others had their turn; one the run made itself is passed over.
#[test]
fn a_lists_blocks_are_made_ahead_in_its_order() {
    // four loops, far enough apart that no making away holds two of them
    const AT: [u32; 4] = [0x2000, 0x4000, 0x6000, 0x8000];
    let code = |at: &[u32]| {
        let mut c = thumb_code(AT[0], &[]);
        for a in AT {
            let ops = [0x3801, 0xD1FD, 0x4770];
            c.lay(a, &ops.map(u16::to_be_bytes).concat());
        }
        c.windows = at
            .iter()
            .map(|&a| Window {
                base: a,
                end: a + 0x1000,
                ..c.windows[0]
            })
            .collect();
        c
    };
    let with = |hot| {
        let opts = DispatchOptions {
            hot,
            ..DispatchOptions::default()
        };
        Dispatcher::<_, Arm7>::new(Away::default(), opts)
    };
    let all = code(&AT);
    let mut first = with(1);
    first.keep_list(&[]);
    for pc in AT {
        assert!(first.find(pc, true, &all).is_none());
        first.collect(&all);
    }
    assert!(!first.ahead(&all, 9), "a list of none");
    assert_eq!(first.exec.asked.get(), 5, "asked when set and at each making");
    let mut list = first.list();
    assert_eq!(list.iter().map(|e| e.key & !1).collect::<Vec<_>>(), AT);
    // the third one's code is another by now
    list[2].head ^= 1;
    let mut d = with(1_000);
    d.keep_list(&list);
    assert!(!d.ahead(&all, 0), "none may be away");
    // the first window alone: its block goes, the others wait for theirs
    let one = code(&AT[..1]);
    assert!(d.ahead(&one, 2) && !d.ahead(&one, 2));
    assert_eq!((d.stats.ahead, d.in_flight()), (1, 1));
    // the run meets the last one itself: two are away
    assert!(d.find(AT[3], true, &all).is_none());
    assert!(!d.ahead(&all, 2), "two are away");
    d.collect(&all);
    assert!(d.ahead(&all, 2), "the second one's turn");
    d.collect(&all);
    assert!(
        !d.ahead(&all, 2),
        "the third one's code is another, the last one's block is there"
    );
    assert_eq!((d.stats.ahead, d.stats.listed, d.stats.unlike), (2, 3, 1));
    for (pc, there) in AT.into_iter().zip([true, true, false, true]) {
        assert_eq!(d.find(pc, true, &all).is_some(), there, "{pc:#x}");
    }
}

/// The plain form of a part is its entries alone, the count of keys known theirs; bytes behind it, another number of
/// lists and a cut part have none.
#[test]
fn a_part_written_again_is_its_entries_alone() {
    let e = |key, age| Entry {
        key,
        head: key * 3,
        age,
    };
    let lists = [vec![e(1, 0), e(2, 4)], vec![e(5, 9)]];
    let form = lists_bytes(&lists, 3);
    assert_eq!(plain::<2>(&lists_bytes(&lists, 700)), Some(form.clone()));
    assert_eq!(plain::<2>(&form), Some(form.clone()));
    assert_eq!(plain::<3>(&form), None);
    assert_eq!(plain::<2>(&form[..form.len() - 1]), None);
    assert_eq!(
        plain::<2>(&[&form[..], &form[..]].concat()),
        None,
        "a second one behind it"
    );
    assert_eq!(plain::<2>(&[&form[..], b"x"].concat()), None);
}
