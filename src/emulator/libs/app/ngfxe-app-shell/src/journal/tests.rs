// SPDX-License-Identifier: MPL-2.0

//! The journal over the tests' own files that fail where a test says: at every operation of a commit, a write landing
//! half its bytes first, then the folder reopened: the die is the last state kept or the new one, never a mix.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::{
    COMMITTED_TRIES, Commit, FILES, FolderReads, Journal, JournalFile, encode, newest, overlay, parse, read_committed,
    recover,
};

/// Where a run's operations fail: the one counted `at` (across every file), and whether a write fails torn (half its
/// bytes landed). The run stops there: every later operation fails too and changes nothing.
#[derive(Default)]
struct Faults {
    ops: Cell<usize>,
    at: Cell<Option<usize>>,
    torn: Cell<bool>,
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
            Some(a) if n > a => Fault::After,
            _ => Fault::None,
        }
    }

    /// No fault from now on: the folder reopened.
    fn clear(&self) {
        self.at.set(None);
        self.torn.set(false);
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

    fn write_at(&self, at: u64, bytes: &[u8]) -> Result<(), String> {
        let at = usize::try_from(at).unwrap();
        let fault = self.faults.tick();
        let n = match fault {
            Fault::None => bytes.len(),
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
        let s = i * B..((i + 1) * B).min(LEN);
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

    /// A commit of `now` over the state `kept` the session last committed.
    fn commit(&self, j: &mut Journal, kept: &[u8], now: &[u8]) -> Commit {
        j.commit(&self.die, self.files(), now, B, &diff(kept, now))
    }

    /// The folder reopened: no fault, the newest whole record written into the die; the die then.
    fn reopened(&self) -> Vec<u8> {
        self.faults.clear();
        recover(&self.die, &self.files()).unwrap();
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
    overlay(&p, &mut image);
    assert_eq!(image, with(&state(0), &now, &[0, 2, 5]));
}

#[test]
fn the_newest_whole_record_is_taken_and_one_for_another_die_never() {
    let now = state(9);
    let a = encode(3, &now, B, &[1]);
    let b = encode(4, &now, B, &[2]);
    assert_eq!(
        newest(&[&a[..], &b[..]], LEN as u64).map(|(s, r)| (s, r.seq)),
        Some((1, 4))
    );
    assert_eq!(
        newest(&[&b[..], &a[..]], LEN as u64).map(|(s, r)| (s, r.seq)),
        Some((0, 4))
    );
    assert_eq!(
        newest(&[&a[..], &b[..b.len() - 1]], LEN as u64).map(|(s, r)| (s, r.seq)),
        Some((0, 3))
    );
    assert!(
        newest(&[&a[..], &b[..]], LEN as u64 + 1).is_none(),
        "a die of another length"
    );
    assert!(newest(&[&[][..], &[][..]], LEN as u64).is_none());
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
        }
    }
}

impl FolderReads for Committing {
    async fn journal(&self) -> Vec<Vec<u8>> {
        vec![self.f.journal[0].bytes(), self.f.journal[1].bytes()]
    }

    async fn die(&self) -> Result<Option<Vec<u8>>, String> {
        let at = self.at.get();
        if let Some(next) = self.states.get(at + 1) {
            // the record's three operations and the die's first block, then cut
            self.f.faults.clear();
            self.f.faults.at.set(Some(self.f.faults.ops.get() + 4));
            let c = self.f.commit(&mut self.j.borrow_mut(), &self.states[at], next);
            assert!(matches!(c, Commit::KeptBehind(_)), "{c:?}");
            self.at.set(at + 1);
        }
        Ok(Some(self.f.die.bytes()))
    }
}

/// Export's read before [`read_committed`]: the journal, then the die, with the journal's newest record laid over it,
/// never read again.
async fn read_once<F: FolderReads>(folder: &F) -> Option<Vec<u8>> {
    let journal = folder.journal().await;
    let mut die = folder.die().await.ok()??;
    let views: Vec<&[u8]> = journal.iter().map(Vec::as_slice).collect();
    if let Some((_, r)) = newest(&views, die.len() as u64) {
        overlay(&r, &mut die);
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
            let (_, r) = newest(&[&contents[0][..], &contents[1][..]], LEN as u64).expect("a whole record");
            overlay(&r, &mut die);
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
    assert_eq!(read.as_ref(), Some(&s2));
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
