// SPDX-License-Identifier: MPL-2.0

//! The journal over the tests' own files that fail where a test says: at every operation of a commit, a write landing
//! half its bytes first, then the folder reopened: the die is the last state kept or the new one, never a mix.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::{
    Added, COMMITTED_TRIES, Commit, Committed, FILES, FolderReads, HEAD, Holds, Journal, JournalFile, Media, MediaRead,
    Recovered, State, With, committed, digest, let_go_order, newest, overlay, parse, read_committed, recover,
};

/// The record of commit `seq` of `blocks` of `image`, as a commit with no files makes it.
fn encode(seq: u64, image: &[u8], block: usize, blocks: &[usize]) -> Vec<u8> {
    let s = State {
        image,
        nand: &[],
        block,
        changed: blocks,
        with: &[],
        added: &[],
    };
    super::encode(seq, &s, Holds::There)
}

/// No die to compare with: the records of one die alone are none.
fn none(_len: u64) -> Option<[u8; 32]> {
    None
}

/// Nor a file one of them needs.
fn no_file(_: &Added) -> bool {
    false
}

/// Where a run's operations fail: the one counted `at` (across every file), and whether a write fails torn (half its
/// bytes landed). The run stops there: every later operation fails too and changes nothing.
#[derive(Default)]
struct Faults {
    ops: Cell<usize>,
    at: Cell<Option<usize>>,
    torn: Cell<bool>,
    /// The write fails though all its bytes landed, and the run goes on after it.
    landed: Cell<bool>,
}

/// What an operation meets ([`Faults::tick`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// It is made.
    None,
    /// It is the one that fails.
    Now,
    /// The run stopped before it.
    After,
}

impl Faults {
    /// What this operation meets.
    fn tick(&self) -> Fault {
        let n = self.ops.get();
        self.ops.set(n + 1);
        match self.at.get() {
            Some(a) if n == a => Fault::Now,
            Some(a) if n > a && !self.landed.get() => Fault::After,
            _ => Fault::None,
        }
    }

    /// No fault from now on: the folder reopened.
    fn clear(&self) {
        self.at.set(None);
        self.torn.set(false);
        self.landed.set(false);
    }
}

/// A file in memory, its operations counted against the run's faults.
struct Fake {
    data: RefCell<Vec<u8>>,
    faults: Rc<Faults>,
}

impl Fake {
    fn new(bytes: &[u8], faults: &Rc<Faults>) -> Fake {
        Fake {
            data: RefCell::new(bytes.to_vec()),
            faults: Rc::clone(faults),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        self.data.borrow().clone()
    }
}

/// The error a fault makes.
fn failed() -> Result<(), String> {
    Err("refused (the test's fault)".to_owned())
}

impl JournalFile for Fake {
    fn size(&self) -> Result<u64, String> {
        Ok(self.data.borrow().len() as u64)
    }

    fn read_all(&self) -> Result<Vec<u8>, String> {
        Ok(self.bytes())
    }

    fn read_at(&self, at: u64, n: usize) -> Result<Vec<u8>, String> {
        let all = self.data.borrow();
        let rest = all.get(at as usize..).unwrap_or_default();
        Ok(rest[..n.min(rest.len())].to_vec())
    }

    fn write_at(&self, at: u64, bytes: &[u8]) -> Result<(), String> {
        let at = usize::try_from(at).unwrap();
        let fault = self.faults.tick();
        let n = match fault {
            Fault::None => bytes.len(),
            Fault::Now if self.faults.landed.get() => bytes.len(),
            Fault::Now if self.faults.torn.get() => bytes.len() / 2,
            Fault::Now | Fault::After => 0,
        };
        let mut d = self.data.borrow_mut();
        if d.len() < at + n {
            d.resize(at + n, 0);
        }
        d[at..at + n].copy_from_slice(&bytes[..n]);
        if fault == Fault::None { Ok(()) } else { failed() }
    }

    fn truncate(&self, n: u64) -> Result<(), String> {
        if self.faults.tick() != Fault::None {
            return failed();
        }
        self.data.borrow_mut().truncate(usize::try_from(n).unwrap());
        Ok(())
    }

    fn flush(&self) -> Result<(), String> {
        if self.faults.tick() == Fault::None {
            Ok(())
        } else {
            failed()
        }
    }
}

/// The block's size in these tests, and a die of five whole blocks and a short last one.
const B: usize = 16;
const LEN: usize = 5 * B + 7;

/// A die whose every byte is `seed` plus its offset: each state's bytes its own.
fn state(seed: u8) -> Vec<u8> {
    (0..LEN).map(|i| seed.wrapping_add(i as u8)).collect()
}

/// `base` with blocks `blocks` taken from `from`.
fn with(base: &[u8], from: &[u8], blocks: &[usize]) -> Vec<u8> {
    let mut d = base.to_vec();
    for &i in blocks {
        let s = i * B..((i + 1) * B).min(d.len());
        d[s.clone()].copy_from_slice(&from[s]);
    }
    d
}

/// The blocks where `a` and `b` differ.
fn diff(a: &[u8], b: &[u8]) -> Vec<usize> {
    a.chunks(B)
        .zip(b.chunks(B))
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| i)
        .collect()
}

/// Whether a folder reopened after commit `c` of `new` over `old` holds what it may: a kept commit, the new state; one
/// not kept, the state before, or the new one where its record was whole in its file though the flush that would commit
/// it failed (a later opening writes it); never anything else.
fn after(c: &Commit, die: &[u8], old: &[u8], new: &[u8]) -> bool {
    match c {
        Commit::Kept | Commit::KeptBehind(_) => die == new,
        Commit::NotKept(_) => die == old || die == new,
    }
}

/// A phone folder's kept die and journal files, and the run's faults.
struct Folder {
    faults: Rc<Faults>,
    die: Fake,
    journal: [Fake; 2],
}

impl Folder {
    fn new(die: &[u8]) -> Folder {
        let faults = Rc::new(Faults::default());
        Folder {
            die: Fake::new(die, &faults),
            journal: [Fake::new(&[], &faults), Fake::new(&[], &faults)],
            faults,
        }
    }

    fn files(&self) -> [&Fake; 2] {
        [&self.journal[0], &self.journal[1]]
    }

    fn media(&self) -> Media<'_, Fake> {
        Media {
            die: &self.die,
            nand: None,
            ends: &[],
        }
    }

    /// A commit of `now` over the state `kept` the session last committed.
    fn commit(&self, j: &mut Journal, kept: &[u8], now: &[u8]) -> Commit {
        self.commit_with(j, kept, now, &[])
    }

    /// The same, with the files `with` kept beside the die.
    fn commit_with(&self, j: &mut Journal, kept: &[u8], now: &[u8], with: &[With]) -> Commit {
        let s = State {
            image: now,
            nand: &[],
            block: B,
            changed: &diff(kept, now),
            with,
            added: &[],
        };
        j.commit(self.media(), self.files(), &s)
    }

    /// The folder reopened: no fault, the newest whole record written into the die; the die then.
    fn reopened(&self) -> Vec<u8> {
        self.faults.clear();
        recover(self.media(), &self.files()).unwrap();
        self.die.bytes()
    }

    /// The operations a commit of `now` over `kept` makes when nothing fails.
    fn ops_of(die: &[u8], kept: &[u8], now: &[u8], before: impl Fn(&Folder, &mut Journal)) -> usize {
        let f = Folder::new(die);
        let mut j = Journal::new();
        before(&f, &mut j);
        let start = f.faults.ops.get();
        assert_eq!(f.commit(&mut j, kept, now), Commit::Kept);
        f.faults.ops.get() - start
    }
}

#[test]
fn a_record_reads_back_whole_and_nothing_else_reads_as_one() {
    let now = state(40);
    let r = encode(7, &now, B, &[0, 2, 5]);
    let p = parse(&r).expect("a whole record");
    assert_eq!(p.seq, 7);
    assert_eq!(p.die_len, LEN as u64);
    assert_eq!(p.blocks.len(), 3);
    // the short last block as long as the die
    assert_eq!(p.blocks[2], ((5 * B) as u64, &now[5 * B..]));
    // cut short anywhere, or a byte changed anywhere: no record
    for n in 0..r.len() {
        assert!(parse(&r[..n]).is_none(), "cut at {n}");
        let mut t = r.clone();
        t[n] ^= 0x40;
        assert!(parse(&t).is_none(), "byte {n} changed");
    }
    assert!(parse(&[r.clone(), vec![0]].concat()).is_none(), "a byte past its end");
    // indices not rising, or past the die: no record (made whole by their own digest)
    assert!(parse(&encode(1, &now, B, &[2, 2])).is_none());
    assert!(parse(&encode(1, &now, B, &[3, 1])).is_none());
    assert!(parse(&encode(1, &now, 0, &[])).is_none(), "no block size");
    let mut image = state(0);
    overlay(&p, &mut image, &mut []);
    assert_eq!(image, with(&state(0), &now, &[0, 2, 5]));
}

#[test]
fn the_newest_whole_record_is_taken_and_one_for_another_die_never() {
    let now = state(9);
    let a = encode(3, &now, B, &[1]);
    let b = encode(4, &now, B, &[2]);
    assert_eq!(
        newest(&[&a[..], &b[..]], &[LEN as u64], none, no_file).map(|(s, r)| (s, r.seq)),
        Some((1, 4))
    );
    assert_eq!(
        newest(&[&b[..], &a[..]], &[LEN as u64], none, no_file).map(|(s, r)| (s, r.seq)),
        Some((0, 4))
    );
    assert_eq!(
        newest(&[&a[..], &b[..b.len() - 1]], &[LEN as u64], none, no_file).map(|(s, r)| (s, r.seq)),
        Some((0, 3))
    );
    assert!(
        newest(&[&a[..], &b[..]], &[LEN as u64 + 1], none, no_file).is_none(),
        "a die of another length"
    );
    assert!(newest(&[&[][..], &[][..]], &[LEN as u64], none, no_file).is_none());
    assert_eq!(FILES, ["die.j0", "die.j1"]);
}

#[test]
fn a_commit_cut_at_any_step_leaves_the_state_before_or_the_new_one() {
    let (s0, s1) = (state(0), with(&state(0), &state(100), &[0, 3, 5]));
    let n = Folder::ops_of(&s0, &s0, &s1, |_, _| {});
    for torn in [false, true] {
        for at in 0..n {
            let f = Folder::new(&s0);
            f.faults.at.set(Some(at));
            f.faults.torn.set(torn);
            let mut j = Journal::new();
            let c = f.commit(&mut j, &s0, &s1);
            let die = f.reopened();
            assert!(after(&c, &die, &s0, &s1), "cut at {at} (torn: {torn}): {c:?}");
            // replayed again: the same
            assert_eq!(f.reopened(), die, "replayed twice, cut at {at}");
        }
    }
}

#[test]
fn two_commits_in_a_row_cut_anywhere_leave_the_newest_state_committed() {
    // n: blocks 0, 3 and 5; n+1: block 1, and block 3 changed back as it was before n — the die must not keep n's
    let s0 = state(0);
    let s1 = with(&s0, &state(100), &[0, 3, 5]);
    let s2 = with(&with(&s1, &state(200), &[1]), &s0, &[3]);
    // n whole, or n's application to the die cut short (kept, the die behind)
    for n_behind_at in [None, Some(1), Some(2)] {
        let first = |f: &Folder, j: &mut Journal| {
            let start = f.faults.ops.get();
            if let Some(k) = n_behind_at {
                // the record's three operations, then the die's blocks: cut at its k-th block
                f.faults.at.set(Some(start + 3 + k));
            }
            let c = f.commit(j, &s0, &s1);
            assert!(matches!(c, Commit::Kept | Commit::KeptBehind(_)), "n kept: {c:?}");
            f.faults.clear();
        };
        let n = Folder::ops_of(&s0, &s1, &s2, first);
        for torn in [false, true] {
            for at in 0..n {
                let f = Folder::new(&s0);
                let mut j = Journal::new();
                first(&f, &mut j);
                f.faults.at.set(Some(f.faults.ops.get() + at));
                f.faults.torn.set(torn);
                let c = f.commit(&mut j, &s1, &s2);
                let die = f.reopened();
                assert!(
                    after(&c, &die, &s1, &s2),
                    "n behind at {n_behind_at:?}, n+1 cut at {at} (torn: {torn}): {c:?}"
                );
                assert_eq!(f.reopened(), die, "replayed twice");
            }
        }
    }
}

#[test]
fn a_replay_never_takes_the_die_back_to_an_older_state() {
    let s0 = state(0);
    let s1 = with(&s0, &state(50), &[2]);
    let s2 = with(&s1, &state(150), &[2, 4]);
    let s3 = with(&s2, &state(250), &[0]);
    let f = Folder::new(&s0);
    let mut j = Journal::new();
    assert_eq!(f.commit(&mut j, &s0, &s1), Commit::Kept);
    assert_eq!(f.commit(&mut j, &s1, &s2), Commit::Kept);
    // the third's record torn in the file the first's was in: the second's still whole beside it
    let start = f.faults.ops.get();
    f.faults.at.set(Some(start + 1));
    f.faults.torn.set(true);
    assert!(matches!(f.commit(&mut j, &s2, &s3), Commit::NotKept(_)));
    assert_eq!(f.reopened(), s2);
    assert_eq!(f.reopened(), s2);
}

#[test]
fn a_journal_let_go_in_part_leaves_the_state_last_kept() {
    // the newest record in the one file or in the other, and none beside it
    for commits in 1..=4 {
        let f = Folder::new(&state(0));
        let mut j = Journal::new();
        let mut kept = state(0);
        for n in 1..=commits {
            let now = with(&kept, &state(n * 40), &[usize::from(n), 5]);
            assert_eq!(f.commit(&mut j, &kept, &now), Commit::Kept);
            kept = now;
        }
        // an opening finds the same file the newest
        let found = recover(f.media(), &f.files()).unwrap().unwrap();
        assert_eq!(
            let_go_order(Some(found.newest.1)),
            j.let_go_order(),
            "{commits} commits"
        );
        for i in j.let_go_order() {
            f.journal[i].truncate(0).unwrap();
            assert_eq!(f.reopened(), kept, "{commits} commits, file {i} emptied");
        }
    }
}

#[test]
fn a_session_goes_on_after_a_commit_that_was_not_kept() {
    let s0 = state(0);
    let s1 = with(&s0, &state(60), &[1, 2]);
    let s2 = with(&s1, &state(160), &[2, 5]);
    let f = Folder::new(&s0);
    let mut j = Journal::new();
    // the first refused at its record: nothing kept, the next commit over the same last state kept
    f.faults.at.set(Some(f.faults.ops.get()));
    assert!(matches!(f.commit(&mut j, &s0, &s1), Commit::NotKept(_)));
    f.faults.clear();
    assert_eq!(f.commit(&mut j, &s0, &s2), Commit::Kept);
    assert_eq!(f.reopened(), s2);
    // a die that refuses its blocks: kept behind, the next record carries them, and the die catches up
    let s3 = with(&s2, &state(70), &[0]);
    let s4 = with(&s3, &state(170), &[4]);
    f.faults.at.set(Some(f.faults.ops.get() + 3));
    assert!(matches!(f.commit(&mut j, &s2, &s3), Commit::KeptBehind(_)));
    assert!(j.behind());
    f.faults.clear();
    assert_eq!(f.commit(&mut j, &s3, &s4), Commit::Kept);
    assert!(!j.behind());
    assert_eq!(f.die.bytes(), s4);
    assert_eq!(f.reopened(), s4);
}

#[test]
fn a_record_whole_but_not_committed_gives_way_to_the_next_commit() {
    let s0 = state(0);
    let x = with(&s0, &state(30), &[1]);
    let y = with(&s0, &state(90), &[3]);
    let f = Folder::new(&s0);
    let mut j = Journal::new();
    // x's record written whole, its flush refused: not kept (though a reopening now would take it)
    f.faults.at.set(Some(f.faults.ops.get() + 2));
    assert!(matches!(f.commit(&mut j, &s0, &x), Commit::NotKept(_)));
    f.faults.clear();
    // the next commit, of another state over the same last one kept, goes where x's record is: y, never x
    assert_eq!(f.commit(&mut j, &s0, &y), Commit::Kept);
    assert_eq!(f.reopened(), y);
}

/// Runs `f` to its end: the tests' files answer at once, so it never waits.
fn now<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the tests' files never wait"),
    }
}

/// A folder whose phone commits while it is read ([`FolderReads`]): before each read of its die, the next of `states`
/// committed over the previous, cut after its first block into the die (its record whole, the die part-way).
struct Committing {
    f: Folder,
    j: RefCell<Journal>,
    states: Vec<Vec<u8>>,
    /// The last of `states` committed.
    at: Cell<usize>,
    /// The read of the journal that is refused, counted from 1; none where 0.
    refused: Cell<usize>,
    /// The journal's reads so far.
    reads: Cell<usize>,
}

impl Committing {
    /// A folder at `states[0]` with `states[1]` committed whole, the rest committed one at each read of its die.
    fn new(states: &[Vec<u8>]) -> Committing {
        let f = Folder::new(&states[0]);
        let mut j = Journal::new();
        assert_eq!(f.commit(&mut j, &states[0], &states[1]), Commit::Kept);
        Committing {
            f,
            j: RefCell::new(j),
            states: states.to_vec(),
            at: Cell::new(1),
            refused: Cell::new(0),
            reads: Cell::new(0),
        }
    }
}

impl FolderReads for Committing {
    async fn journal(&self) -> Result<Vec<Vec<u8>>, String> {
        self.reads.set(self.reads.get() + 1);
        if self.reads.get() == self.refused.get() {
            return Err("the journal: refused".to_owned());
        }
        Ok(vec![self.f.journal[0].bytes(), self.f.journal[1].bytes()])
    }

    async fn media(&self) -> Result<Option<MediaRead>, String> {
        let at = self.at.get();
        if let Some(next) = self.states.get(at + 1) {
            // the record's three operations and the die's first block, then cut
            self.f.faults.clear();
            self.f.faults.at.set(Some(self.f.faults.ops.get() + 4));
            let c = self.f.commit(&mut self.j.borrow_mut(), &self.states[at], next);
            assert!(matches!(c, Commit::KeptBehind(_)), "{c:?}");
            self.at.set(at + 1);
        }
        Ok(Some((self.f.die.bytes(), Vec::new())))
    }
}

/// Export's read before [`read_committed`]: the journal, then the die, with the journal's newest record laid over it,
/// never read again.
async fn read_once<F: FolderReads>(folder: &F) -> Option<Vec<u8>> {
    let journal = folder.journal().await.ok()?;
    let (mut die, _) = folder.media().await.ok()??;
    let views: Vec<&[u8]> = journal.iter().map(Vec::as_slice).collect();
    if let Some((_, r)) = newest(&views, &[die.len() as u64], none, no_file) {
        overlay(&r, &mut die, &mut []);
    }
    Some(die)
}

#[test]
fn a_die_read_mid_application_with_the_newest_record_laid_over_it_is_the_committed_state() {
    // what another tab reads of a folder a running phone holds (its die as it stands, no handle): the die may be
    // part-way through a commit's blocks, even part-way through a block, but a block reaches the die only after its
    // record is committed, so the newest whole record laid over the die gives the committed state
    let s0 = state(0);
    let s1 = with(&s0, &state(120), &[0, 2, 4, 5]);
    let n = Folder::ops_of(&s0, &s0, &s1, |_, _| {});
    // cut at each of the die's writes (the record's three operations first), plain and torn
    for at in 3..n {
        for torn in [false, true] {
            let f = Folder::new(&s0);
            let mut j = Journal::new();
            f.faults.at.set(Some(at));
            f.faults.torn.set(torn);
            assert!(
                matches!(f.commit(&mut j, &s0, &s1), Commit::KeptBehind(_)),
                "cut at {at}"
            );
            // read as it stands: the die and the journal's files, nothing written back
            let mut die = f.die.bytes();
            let contents = [f.journal[0].bytes(), f.journal[1].bytes()];
            let (_, r) =
                newest(&[&contents[0][..], &contents[1][..]], &[LEN as u64], none, no_file).expect("a whole record");
            overlay(&r, &mut die, &mut []);
            assert_eq!(die, s1, "read mid-application at {at} (torn: {torn})");
        }
    }
}

#[test]
fn a_die_read_across_a_commit_is_read_again_never_laid_over_with_the_older_record() {
    // Export's reader over a folder whose phone commits s2 between its journal's read and its die's (the record, then
    // the die's first block of it): a whole state, the last committed
    let s0 = state(0);
    let s1 = with(&s0, &state(120), &[0, 2, 4, 5]);
    let s2 = with(&s1, &state(200), &[1, 3]);
    let states = [s0, s1.clone(), s2.clone()];
    let read = now(read_committed(&Committing::new(&states))).expect("read");
    let want = Committed {
        die: s2.clone(),
        nand: Vec::new(),
        with: Vec::new(),
        added: Vec::new(),
    };
    assert_eq!(read, Some(want));
    // the same folder read in Export's order before it (the journal, then the die, never again): neither state
    let mixed = now(read_once(&Committing::new(&states))).expect("a die");
    assert!(
        mixed != s1 && mixed != s2,
        "the older record over a die part-way into the newer: a mix"
    );
}

#[test]
fn a_folder_committed_at_every_read_is_given_up_never_mixed() {
    // a commit between the journal's reads every time: given up after the tries, with why — never a die returned
    let s0 = state(0);
    let s1 = with(&s0, &state(120), &[0, 2, 4, 5]);
    let s2 = with(&s1, &state(200), &[1, 3]);
    let states: Vec<Vec<u8>> = [s0]
        .into_iter()
        .chain((0..=COMMITTED_TRIES).flat_map(|_| [s1.clone(), s2.clone()]))
        .collect();
    let c = Committing::new(&states);
    let r = now(read_committed(&c));
    assert!(r.as_ref().is_err_and(|why| why.contains("committed again")), "{r:?}");
    assert_eq!(c.at.get(), 1 + COMMITTED_TRIES as usize, "one commit at each try");
}

#[test]
fn a_journal_that_does_not_read_is_an_error_never_the_die_without_it() {
    // the die part-way into `s2`, its record whole in the journal: the die alone is no state the phone was in
    let s0 = state(0);
    let s1 = with(&s0, &state(120), &[0, 2, 4, 5]);
    let s2 = with(&s1, &state(200), &[1, 3]);
    for refused in [1, 2] {
        let c = Committing::new(&[s0.clone(), s1.clone(), s2.clone()]);
        c.refused.set(refused);
        let r = now(read_committed(&c));
        assert_eq!(r, Err("the journal: refused".to_owned()), "its read {refused}");
    }
}

/// What is kept with the die at moment `n`: a card and a clock.
fn card_and_clock(n: u8) -> Vec<With> {
    vec![
        ("media/card.sim".to_owned(), vec![n; 40]),
        ("rtc.txt".to_owned(), format!("clock {n}\n").into_bytes()),
    ]
}

/// The folder reopened as an opening leaves it: its die, and the files the journal has for it.
fn opened(f: &Folder) -> (Vec<u8>, Vec<With>) {
    f.faults.clear();
    let with = recover(f.media(), &f.files())
        .unwrap()
        .map(|r| r.with)
        .unwrap_or_default();
    (f.die.bytes(), with)
}

/// The card and the clock are of the die's own moment, wherever a commit is cut, and a commit of them alone (the phone
/// wrote no flash) is one like any other.
#[test]
fn the_card_and_the_clock_are_never_of_another_moment_than_the_die() {
    let s0 = state(0);
    let s1 = with(&s0, &state(100), &[0, 3]);
    for s2 in [with(&s1, &state(200), &[1, 3]), s1.clone()] {
        let run = |at: Option<usize>, torn: bool| {
            let f = Folder::new(&s0);
            let mut j = Journal::new();
            assert_eq!(f.commit_with(&mut j, &s0, &s1, &card_and_clock(1)), Commit::Kept);
            let start = f.faults.ops.get();
            f.faults.at.set(at.map(|n| start + n));
            f.faults.torn.set(torn);
            let c = f.commit_with(&mut j, &s1, &s2, &card_and_clock(2));
            let n = f.faults.ops.get() - start;
            (c, opened(&f), n)
        };
        let (c, now, n) = run(None, false);
        assert_eq!((c, &now), (Commit::Kept, &(s2.clone(), card_and_clock(2))));
        for torn in [false, true] {
            for at in 0..n {
                let (c, now, _) = run(Some(at), torn);
                let old = (s1.clone(), card_and_clock(1));
                let new = (s2.clone(), card_and_clock(2));
                let kept = matches!(c, Commit::Kept | Commit::KeptBehind(_));
                assert!(now == new || (!kept && now == old), "cut at {at} (torn: {torn}): {c:?}");
            }
        }
    }
    // the same state again writes nothing
    let f = Folder::new(&s0);
    let mut j = Journal::new();
    assert_eq!(f.commit_with(&mut j, &s0, &s1, &card_and_clock(1)), Commit::Kept);
    let ops = f.faults.ops.get();
    assert_eq!(f.commit_with(&mut j, &s1, &s1, &card_and_clock(1)), Commit::Kept);
    assert_eq!(f.faults.ops.get(), ops);
    assert_eq!(j.with(), card_and_clock(1));
}

/// A phone started from a snapshot: its die goes over the folder's whole, and its card and clock with it, at the moment
/// the die is there. Until then the folder is as it was, a journal it still held included.
#[test]
fn a_die_written_whole_brings_its_files_with_it() {
    let (old, new) = (state(0), state(77));
    let kept = with(&old, &state(100), &[2]);
    for journal_held in [false, true] {
        for at in [None, Some(0), Some(1), Some(2)] {
            let f = Folder::new(&old);
            let mut j = Journal::new();
            if journal_held {
                assert_eq!(f.commit_with(&mut j, &old, &kept, &card_and_clock(1)), Commit::Kept);
            }
            let before = if journal_held {
                (kept.clone(), card_and_clock(1))
            } else {
                (old.clone(), Vec::new())
            };
            let start = f.faults.ops.get();
            f.faults.at.set(at.map(|n| start + n));
            f.faults.torn.set(true);
            let r = j.begin(f.files(), (&new, &[]), card_and_clock(2));
            assert_eq!(r.is_ok(), at.is_none());
            // the die not there yet: the state before, whole
            assert_eq!(opened(&f), before, "held: {journal_held}, cut at {at:?}");
            if r.is_ok() {
                *f.die.data.borrow_mut() = new.clone();
                assert_eq!(opened(&f), (new.clone(), card_and_clock(2)));
                // and the session goes on from there, its first record cut short or not
                let next = with(&new, &state(5), &[1]);
                assert_eq!(f.commit_with(&mut j, &new, &next, &card_and_clock(3)), Commit::Kept);
                assert_eq!(opened(&f), (next, card_and_clock(3)));
            }
        }
    }
}

/// A folder that took the record's blocks and not its files (the storage was full) goes on with the journal as it is.
#[test]
fn a_journal_whose_files_the_folder_did_not_take_goes_on() {
    let s0 = state(0);
    let s1 = with(&s0, &state(100), &[0]);
    let f = Folder::new(&s0);
    assert_eq!(
        f.commit_with(&mut Journal::new(), &s0, &s1, &card_and_clock(1)),
        Commit::Kept
    );
    let r = recover(f.media(), &f.files()).unwrap().expect("a record");
    assert_eq!((r.newest, r.with.clone()), ((1, 0), card_and_clock(1)));
    let mut j = Journal::resumed(r);
    // the next record goes into the other file: the first stays until it is whole
    f.faults.at.set(Some(f.faults.ops.get() + 1));
    assert!(matches!(
        f.commit_with(&mut j, &s1, &s1, &card_and_clock(2)),
        Commit::NotKept(_)
    ));
    assert_eq!(opened(&f), (s1.clone(), card_and_clock(1)));
    assert_eq!(f.commit_with(&mut j, &s1, &s1, &card_and_clock(2)), Commit::Kept);
    assert_eq!(opened(&f), (s1, card_and_clock(2)));
    assert_eq!(Recovered::default().newest, (0, 0));
}

/// A record 0.3.1 left behind (a page closed, then updated) still reaches its die.
#[test]
fn a_record_of_blocks_alone_is_still_read() {
    let now = state(40);
    let two = encode(7, &now, B, &[0, 2]);
    let mut one = two[..HEAD].to_vec();
    one[..4].copy_from_slice(b"NGJ1");
    one.extend_from_slice(&two[super::HEAD_2..two.len() - 32]);
    let sum = digest(&one);
    one.extend_from_slice(&sum);
    let (a, b) = (parse(&one).expect("an old record"), parse(&two).expect("a new one"));
    assert_eq!((a.seq, &a.blocks, a.with.len()), (b.seq, &b.blocks, 0));
    for n in 0..one.len() {
        assert!(parse(&one[..n]).is_none(), "cut at {n}");
    }
}

/// The NAND's length in these tests: a short last block, as a die's may be.
const NAND: usize = 3 * B + 5;

/// A folder of a phone with a NAND beside its die, both as `die` and `nand` are.
fn folder_of_two(die: &[u8], nand: &[u8]) -> (Folder, Fake) {
    let f = Folder::new(die);
    let n = Fake::new(nand, &f.faults);
    (f, n)
}

/// A commit of the die and the NAND of `now` over those of `kept`, with the card and the clock of the moment `n`.
fn commit_two((f, nand): (&Folder, &Fake), j: &mut Journal, kept: &[Vec<u8>; 2], now: &[Vec<u8>; 2], n: u8) -> Commit {
    let of_die = now[0].len() / B;
    let mut changed = diff(&kept[0], &now[0]);
    changed.extend(diff(&kept[1], &now[1]).iter().map(|b| of_die + b));
    let with = card_and_clock(n);
    let s = State {
        image: &now[0],
        nand: &now[1],
        block: B,
        changed: &changed,
        with: &with,
        added: &[],
    };
    let media = Media {
        die: &f.die,
        nand: Some(nand),
        ends: &[],
    };
    j.commit(media, f.files(), &s)
}

/// The folder reopened as an opening leaves it: its die, its NAND, and the files the journal has for it.
fn opened_two(f: &Folder, nand: &Fake) -> ([Vec<u8>; 2], Vec<With>) {
    f.faults.clear();
    let media = Media {
        die: &f.die,
        nand: Some(nand),
        ends: &[],
    };
    let with = recover(media, &f.files()).unwrap().map(|r| r.with).unwrap_or_default();
    ([f.die.bytes(), nand.bytes()], with)
}

/// A NAND is of the die's own moment, wherever a commit is cut, with a change in both, in the NAND alone or in the die
/// alone.
#[test]
fn a_nand_is_never_of_another_moment_than_the_die() {
    let die = |n: u8| state(n)[..4 * B].to_vec();
    let nand = |n: u8| state(n)[..NAND].to_vec();
    let s0 = [die(0), nand(10)];
    let s1 = [with(&s0[0], &die(100), &[1]), with(&s0[1], &nand(110), &[0, 3])];
    let both = [with(&s1[0], &die(200), &[1, 3]), with(&s1[1], &nand(210), &[2, 3])];
    for s2 in [
        both.clone(),
        [s1[0].clone(), both[1].clone()],
        [both[0].clone(), s1[1].clone()],
    ] {
        let run = |at: Option<usize>, torn: bool| {
            let (f, n) = folder_of_two(&s0[0], &s0[1]);
            let mut j = Journal::new();
            assert_eq!(commit_two((&f, &n), &mut j, &s0, &s1, 1), Commit::Kept);
            let start = f.faults.ops.get();
            f.faults.at.set(at.map(|n| start + n));
            f.faults.torn.set(torn);
            let c = commit_two((&f, &n), &mut j, &s1, &s2, 2);
            let ops = f.faults.ops.get() - start;
            // as a reader finds it that writes nothing: the same state
            let (mut d, mut m) = (f.die.bytes(), n.bytes());
            let journal = [f.journal[0].bytes(), f.journal[1].bytes()];
            let views: Vec<&[u8]> = journal.iter().map(Vec::as_slice).collect();
            let read = committed(&views, &mut d, &mut m, &views)
                .expect("no commit between the reads")
                .0;
            let now = opened_two(&f, &n);
            assert_eq!(([d, m], read), now, "read and opened, cut at {at:?} (torn: {torn})");
            (c, now, ops)
        };
        let (c, now, ops) = run(None, false);
        assert_eq!((c, &now), (Commit::Kept, &(s2.clone(), card_and_clock(2))));
        for torn in [false, true] {
            for at in 0..ops {
                let (c, now, _) = run(Some(at), torn);
                let old = (s1.clone(), card_and_clock(1));
                let new = (s2.clone(), card_and_clock(2));
                let kept = matches!(c, Commit::Kept | Commit::KeptBehind(_));
                assert!(now == new || (!kept && now == old), "cut at {at} (torn: {torn}): {c:?}");
            }
        }
    }
}

/// A phone with a NAND started for the first time: the NAND is there first, then the record of the files, and the die
/// last.
#[test]
fn a_first_state_with_a_nand_is_whole_once_its_die_is_there() {
    let (die, nand) = (state(7)[..4 * B].to_vec(), state(90)[..NAND].to_vec());
    let (f, n) = folder_of_two(&die, &nand);
    let mut j = Journal::new();
    j.begin(f.files(), (&die, &nand), card_and_clock(1)).unwrap();
    assert_eq!(opened_two(&f, &n), ([die.clone(), nand.clone()], card_and_clock(1)));
    // with another NAND beside the die, or another die, the record is none
    n.data.borrow_mut()[0] ^= 1;
    assert_eq!(opened_two(&f, &n).1, Vec::new());
}

/// A record of the die alone, left by a build that kept the NAND beside the journal, still reaches its die.
#[test]
fn a_record_of_the_die_alone_is_taken_beside_a_nand() {
    let die = state(0)[..4 * B].to_vec();
    let next = with(&die, &state(100)[..4 * B], &[2]);
    let (f, n) = folder_of_two(&die, &state(50)[..NAND]);
    f.faults.at.set(Some(f.faults.ops.get() + 3));
    assert!(matches!(
        f.commit_with(&mut Journal::new(), &die, &next, &card_and_clock(1)),
        Commit::KeptBehind(_)
    ));
    assert_eq!(
        opened_two(&f, &n),
        ([next, state(50)[..NAND].to_vec()], card_and_clock(1))
    );
    // a die that is no whole number of blocks long has no place for a NAND after it
    let odd = [die[..B + 1].to_vec(), n.bytes()];
    assert!(matches!(
        commit_two((&f, &n), &mut Journal::new(), &odd, &odd, 2),
        Commit::NotKept(_)
    ));
}

/// A card's file as these tests have one: every piece ends in eight bytes that say which it is.
fn piece(n: u8) -> Vec<u8> {
    let mut b = vec![n; 11];
    b.extend_from_slice(&u64::from(n).to_le_bytes());
    b
}

/// The piece `n` added to a card's file of the pieces before it.
fn adds(n: u8) -> Added {
    adds_to("media/card.mmc", n)
}

/// The same, to the file `path`.
fn adds_to(path: &str, n: u8) -> Added {
    Added {
        path: path.to_owned(),
        at: piece(0).len() as u64 * u64::from(n),
        after: u64::from(n - 1),
        bytes: piece(n),
    }
}

fn card_of(pieces: u8) -> Vec<u8> {
    (0..=pieces).flat_map(piece).collect()
}

/// A memory card's file, and a DiskOnChip's beside it, is of the die's own moment, wherever a commit is cut, once and
/// twice, and one that is another by then is left as it is.
#[test]
fn a_file_that_is_added_to_is_never_of_another_moment_than_the_die() {
    const PATHS: [&str; 2] = ["media/card.mmc", "media/main.nand"];
    let s: Vec<Vec<u8>> = vec![
        state(0),
        with(&state(0), &state(100), &[1]),
        with(&with(&state(0), &state(100), &[1]), &state(200), &[2]),
    ];
    let ends = |f: &Folder, held: [&[u8]; 2]| -> [(String, Fake); 2] {
        core::array::from_fn(|k| (PATHS[k].to_owned(), Fake::new(held[k], &f.faults)))
    };
    let commit = |f: &Folder, ends: &[(String, Fake)], j: &mut Journal, n: usize| {
        let files = card_and_clock(n as u8);
        // the second file is added to first at the second commit
        let added: Vec<Added> = PATHS[..n]
            .iter()
            .map(|p| adds_to(p, if *p == PATHS[1] { 1 } else { n as u8 }))
            .collect();
        let state = State {
            image: &s[n],
            nand: &[],
            block: B,
            changed: &diff(&s[n - 1], &s[n]),
            with: &files,
            added: &added,
        };
        let media = Media { ends, ..f.media() };
        j.commit(media, f.files(), &state)
    };
    let opened = |f: &Folder, ends: &[(String, Fake)]| {
        f.faults.clear();
        let mut read: Vec<Vec<u8>> = ends.iter().map(|(_, f)| f.bytes()).collect();
        let journal = [f.journal[0].bytes(), f.journal[1].bytes()];
        let views: Vec<&[u8]> = journal.iter().map(Vec::as_slice).collect();
        let (_, added) = committed(&views, &mut f.die.bytes(), &mut [], &views).expect("no commit between the reads");
        for a in &added {
            let k = PATHS.iter().position(|p| *p == a.path).expect("one of them");
            a.lay_on(&mut read[k]);
        }
        let media = Media { ends, ..f.media() };
        recover(media, &f.files()).unwrap();
        let held: Vec<Vec<u8>> = ends.iter().map(|(_, f)| f.bytes()).collect();
        assert_eq!(read, held, "read as it is opened");
        (f.die.bytes(), held)
    };
    let ops = |cuts: &[usize], torn: bool| {
        let f = Folder::new(&s[0]);
        let ends = ends(&f, [&card_of(0), &card_of(0)]);
        let mut j = Journal::new();
        let mut kept = 0;
        let mut ops = 0;
        for n in 1..=2 {
            f.faults.clear();
            let start = f.faults.ops.get();
            f.faults.at.set(cuts.get(n - 1).map(|c| start + c));
            f.faults.torn.set(torn);
            // a state that is not kept is given again with the next: here the session ends with it
            if matches!(commit(&f, &ends, &mut j, n), Commit::NotKept(_)) {
                break;
            }
            kept = n;
            ops = f.faults.ops.get() - start;
        }
        let now = opened(&f, &ends);
        let whole = |n: usize| (s[n].clone(), vec![card_of(n as u8), card_of(u8::from(n == 2))]);
        assert!(
            now == whole(kept) || (kept < 2 && now == whole(kept + 1)),
            "cut at {cuts:?} (torn: {torn}), {kept} kept"
        );
        assert_eq!(opened(&f, &ends), now, "opened twice");
        ops
    };
    let n = ops(&[], false);
    for torn in [false, true] {
        for a in 0..=n {
            for b in 0..=n + 3 {
                ops(&[a, b], torn);
            }
        }
    }
    // another card in the slot: the other file has what it is given all the same
    let f = Folder::new(&s[0]);
    let other = ends(&f, [&[9; 40], &card_of(0)]);
    let mut j = Journal::new();
    assert!(matches!(commit(&f, &other, &mut j, 1), Commit::KeptBehind(_)));
    assert!(matches!(commit(&f, &other, &mut j, 2), Commit::KeptBehind(_)));
    assert!(j.behind() && j.end_behind(PATHS[0]) && !j.end_behind(PATHS[1]));
    assert_eq!(opened(&f, &other), (s[2].clone(), vec![vec![9; 40], card_of(1)]));
    j.end_anew(PATHS[0]);
    assert!(!j.behind());
}

/// A record with additions reads back whole, and nothing else reads as one; without, it is written as it always was.
#[test]
fn a_record_s_additions_read_back() {
    let now = state(40);
    let files = card_and_clock(3);
    let s = State {
        image: &now,
        nand: &[],
        block: B,
        changed: &[1],
        with: &files,
        added: &[adds(1), adds(2)],
    };
    let r = super::encode(9, &s, Holds::There);
    let p = parse(&r).expect("a whole record");
    assert_eq!((p.seq, p.with.len()), (9, 2));
    assert_eq!(p.added, [adds(1), adds(2)]);
    for n in 0..r.len() {
        assert!(parse(&r[..n]).is_none(), "cut at {n}");
    }
    assert_eq!(
        super::encode(9, &State { added: &[], ..s }, Holds::There)[..4],
        *b"NGJ2"
    );
}

/// A record that needs a file reads back whole with it, and holds nowhere else.
#[test]
fn a_record_that_needs_a_file_holds_with_that_alone() {
    let now = state(40);
    let disk = card_of(3);
    let needs = Added::needed("media/main.nand".to_owned(), &disk);
    assert_eq!((needs.at, needs.after), (disk.len() as u64, 3));
    for added in [&[][..], &[adds(1)][..]] {
        let s = State {
            image: &now,
            nand: &[],
            block: B,
            changed: &[1],
            with: &card_and_clock(3),
            added,
        };
        let r = super::encode(9, &s, Holds::With(&needs));
        let p = parse(&r).expect("a whole record");
        assert_eq!((p.needs.as_ref(), &p.added[..]), (Some(&needs), added));
        for n in 0..r.len() {
            assert!(parse(&r[..n]).is_none(), "cut at {n}");
        }
        let there = |has: bool| newest(&[&r[..]], &[LEN as u64], none, |a| has && *a == needs).is_some();
        assert!(there(true) && !there(false));
        // as a reader of the folder has it: what was added to that file since is no other file
        for (file, holds) in [
            (card_of(3), true),
            (card_of(4), true),
            (card_of(2), false),
            (Vec::new(), false),
        ] {
            let mut die = state(0);
            committed(&[&r[..]], &mut die, &mut file.clone(), &[&r[..]]).expect("no commit between the reads");
            assert_eq!(die == with(&state(0), &now, &[1]), holds, "{} bytes", file.len());
        }
    }
}

/// The states of [`a_disk_written_whole_is_never_of_another_moment_than_the_die`]: the die and the disk's file. The first
/// adds to the file, the second has it written whole, the third adds to that.
fn with_a_disk() -> [(Vec<u8>, Vec<u8>); 4] {
    let s1 = with(&state(0), &state(100), &[1, 4]);
    let s2 = with(&s1, &state(200), &[1, 2, 5]);
    let s3 = with(&s2, &state(50), &[3]);
    [
        (state(0), card_of(0)),
        (s1, card_of(1)),
        (s2, piece(50)),
        (s3, [piece(50), piece(51)].concat()),
    ]
}

/// A DiskOnChip's file is of the die's own moment, and the small files too, where it is written whole: wherever the state
/// before, that one or the one after it is cut, whether the die took the one before or not, and where the opening after
/// it is cut too.
#[test]
fn a_disk_written_whole_is_never_of_another_moment_than_the_die() {
    const PATH: &str = "media/main.nand";
    let s = with_a_disk();
    let run = |cuts: &[usize], opening: Option<usize>, torn: bool| -> usize {
        let f = Folder::new(&s[0].0);
        let ends = [(PATH.to_owned(), Fake::new(&s[0].1, &f.faults))];
        let media = Media {
            ends: &ends,
            ..f.media()
        };
        let mut j = Journal::new();
        let (mut kept, mut ops) = (0, 0);
        // where the opening is cut, the session ended with the last of `cuts`
        let steps = if opening.is_some() { cuts.len() } else { 3 };
        for n in 1..=steps {
            f.faults.clear();
            let start = f.faults.ops.get();
            f.faults.at.set(cuts.get(n - 1).map(|c| start + c));
            f.faults.torn.set(torn);
            let files = card_and_clock(n as u8);
            let added = Added {
                path: PATH.to_owned(),
                at: s[n - 1].1.len() as u64,
                after: if n == 1 { 0 } else { 50 },
                bytes: if n == 1 { piece(1) } else { piece(51) },
            };
            let mut now = State {
                image: &s[n].0,
                nand: &[],
                block: B,
                changed: &diff(&s[n - 1].0, &s[n].0),
                with: &files,
                added: &[added],
            };
            let done = if n == 2 {
                now.added = &[];
                let needs = Added::needed(PATH.to_owned(), &s[n].1);
                j.commit_with(needs, f.files(), &now).and_then(|()| {
                    assert_eq!(j.waits_for(), Some(PATH));
                    // nothing is committed before it is there
                    assert!(matches!(j.commit(media, f.files(), &now), Commit::NotKept(_)));
                    if f.faults.tick() == Fault::None {
                        ends[0].1.data.borrow_mut().clone_from(&s[n].1);
                    }
                    j.arrived(media, f.files())
                })
            } else {
                match j.commit(media, f.files(), &now) {
                    Commit::NotKept(e) => Err(e),
                    c => Ok(c),
                }
            };
            // a state that is not kept is given again with the next: here the session ends with it
            if done.is_err() {
                break;
            }
            assert_eq!(j.waits_for(), None);
            kept = n;
            ops = ops.max(f.faults.ops.get() - start);
        }
        f.faults.clear();
        if let Some(cut) = opening {
            f.faults.at.set(Some(f.faults.ops.get() + cut));
            f.faults.torn.set(torn);
            let _ = recover(media, &f.files());
            f.faults.clear();
        }
        // read as it stands, then opened, twice
        let (mut die, mut disk) = (f.die.bytes(), ends[0].1.bytes());
        let journal = [f.journal[0].bytes(), f.journal[1].bytes()];
        let views: Vec<&[u8]> = journal.iter().map(Vec::as_slice).collect();
        let (small, added) = committed(&views, &mut die, &mut disk, &views).expect("no commit between the reads");
        for a in &added {
            a.lay_on(&mut disk);
        }
        for _ in 0..2 {
            let r = recover(media, &f.files()).unwrap();
            assert_eq!(r.map(|r| r.with).unwrap_or_default(), small, "cut at {cuts:?}");
            assert_eq!(
                (f.die.bytes(), ends[0].1.bytes()),
                (die.clone(), disk.clone()),
                "cut at {cuts:?}"
            );
        }
        let is = |n: usize| s.get(n).is_some_and(|s| (&s.0, &s.1) == (&die, &disk));
        let n = if is(kept) { kept } else { kept + 1 };
        assert!(is(n), "cut at {cuts:?} (torn: {torn}), {kept} kept: another moment's");
        let files = if n == 0 { Vec::new() } else { card_and_clock(n as u8) };
        assert_eq!(small, files, "cut at {cuts:?} (torn: {torn}): the small files");
        ops
    };
    let n = run(&[], None, false);
    assert!(n >= 8, "each step's operations are cut: {n}");
    for torn in [false, true] {
        for a in 0..=n {
            for b in 0..=n {
                for c in 0..=n {
                    run(&[a, b, c], None, torn);
                }
                run(&[n, a], Some(b), torn);
                run(&[n, n, a], Some(b), torn);
            }
        }
    }
}

/// A piece whose write failed though it landed is written again, and the ones after it only then: laid before, they would be
/// cut off with it.
#[test]
fn what_comes_after_a_failed_piece_waits_for_it() {
    let f = Folder::new(&state(0));
    let ends = [("media/card.mmc".to_owned(), Fake::new(&card_of(0), &f.faults))];
    let media = Media {
        ends: &ends,
        ..f.media()
    };
    let commit = |j: &mut Journal, added: &[Added]| {
        let s = State {
            image: &state(0),
            nand: &[],
            block: B,
            changed: &[],
            with: &[],
            added,
        };
        j.commit(media, f.files(), &s)
    };
    let mut j = Journal::new();
    // the record's three operations, the file cut to its end, then the piece's write
    f.faults.at.set(Some(4));
    f.faults.landed.set(true);
    assert!(matches!(commit(&mut j, &[adds(1), adds(2)]), Commit::KeptBehind(_)));
    assert_eq!(ends[0].1.bytes(), card_of(1), "it landed, and nothing after it");
    f.faults.clear();
    assert_eq!(commit(&mut j, &[adds(3)]), Commit::Kept);
    assert_eq!(ends[0].1.bytes(), card_of(3));
    assert!(!j.behind());
}
