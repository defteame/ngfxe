// SPDX-License-Identifier: MPL-2.0

//! The internet's answers in the browser's core ([`Answers`]): each page is fetched beside the running phone, and its
//! answer waits here for the phone's next slice. A phone's network numbers its requests from where it stands itself, so
//! the answer to a phone that was stopped, or that went back to a snapshot, would pass for the answer to a request of
//! the next one. So each request holds the queue of the run that made it ([`Asked`]), and another run has another
//! queue. Portable, so tested natively.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use ngfxe_emu_proto::payload::NetAnswer;

/// The answers that have come to what this run of the phone asked, oldest first.
#[derive(Default)]
pub(crate) struct Answers(Rc<RefCell<VecDeque<NetAnswer>>>);

/// A request under way: where its answer goes.
pub(crate) struct Asked(Rc<RefCell<VecDeque<NetAnswer>>>);

impl Answers {
    /// A request of this run.
    pub(crate) fn asked(&self) -> Asked {
        Asked(Rc::clone(&self.0))
    }

    /// Appends the answers that have come since the last call to `out`.
    pub(crate) fn take(&self, out: &mut Vec<NetAnswer>) {
        out.extend(self.0.borrow_mut().drain(..));
    }

    /// Another run: what has come and what is still to come was asked by the one before, and goes nowhere.
    pub(crate) fn flush(&mut self) {
        self.0 = Rc::default();
    }
}

impl Asked {
    /// Its answer came.
    pub(crate) fn came(self, a: NetAnswer) {
        self.0.borrow_mut().push_back(a);
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_proto::payload::NetOutcome;

    use super::*;

    fn answer(id: u32) -> NetAnswer {
        NetAnswer {
            id,
            outcome: NetOutcome::Resolved,
        }
    }

    fn taken(q: &Answers) -> Vec<u32> {
        let mut out = Vec::new();
        q.take(&mut out);
        out.iter().map(|a| a.id).collect()
    }

    #[test]
    fn an_answer_reaches_the_run_that_asked_and_no_later_one() {
        let mut q = Answers::default();
        let (first, second, late) = (q.asked(), q.asked(), q.asked());
        second.came(answer(2));
        first.came(answer(1));
        assert_eq!(taken(&q), [2, 1], "as they came");
        assert!(taken(&q).is_empty(), "each once");

        // one that has come and is not taken yet, and one that comes after the change
        q.asked().came(answer(4));
        q.flush();
        let own = q.asked();
        late.came(answer(3));
        assert!(taken(&q).is_empty(), "the run before asked for both");
        own.came(answer(3));
        assert_eq!(taken(&q), [3], "its own, under the same number");
    }
}
