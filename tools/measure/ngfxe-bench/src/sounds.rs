// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds a machine asks for, answered as `ngfxe run` answers them (its `sounds_after`): from the folder
//! of the built-in sounds (`ngfxe_host::sounds::Sounds`: beside the program, else the repository's), each checked as
//! the session checks a frontend's answer (`ngfxe_emu_session::sound_content`) and given to the first node that waits
//! for it, after each of the command line's slices of [`SLICE`] steps from the run's start, and those a restored state
//! calls for before its first step. So a class's machine hears what the command line's hears (the microphone's
//! built-in sample, a call's far end, the FM station), from the same steps: the same presses reach the same state.

use ngfxe_assembly::Assembled;
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_machine::{RunStop, Runner};
use ngfxe_emu_proto::payload::{SoundAnswer, SoundData};
use ngfxe_host::sounds::{Data, Sounds};

/// The command line's slice (`ngfxe-cli`'s `run::SLICE`): its sounds are answered after each.
pub(crate) const SLICE: u64 = 1 << 22;

/// Whether `a` is a machine the session opened (a TIKU machine, `machine/tiku.rs`), whose built-in sounds a run answers
/// as the command line does; the UPP's machine here is the bench's own, which hears none.
pub(crate) fn sessions(a: &Assembled) -> bool {
    #[cfg(feature = "tiku")]
    {
        matches!(a.machine.nodes().first(), Some(ngfxe_assembly::AnyNode::Tiku(_)))
    }
    #[cfg(not(feature = "tiku"))]
    {
        let _ = a;
        false
    }
}

/// The folder's answers and the run's slices.
pub(crate) struct Answers {
    /// The built-in sounds' folder; none found, or the run's `--sounds none`: every sound silent, as the command line's
    /// without the folder.
    folder: Option<Sounds>,
    /// The step the command line's slices count from.
    start: u64,
    /// The sounds reported silent, each once.
    said: Vec<[u8; 32]>,
}

impl Answers {
    /// Answers for a run from step `start`, from the folder `ngfxe run` finds where the run `hears` (no `--sounds
    /// none`), else none: its slices the same, its sounds silent.
    pub(crate) fn new(start: u64, hears: bool) -> Answers {
        Answers {
            folder: if hears { Sounds::find(None) } else { None },
            start,
            said: Vec::new(),
        }
    }

    /// The sounds a restored machine's state calls for, answered before its first step, as the session asks for them
    /// after a load (`PhoneIo::sounds_waiting`).
    pub(crate) fn after_load(&mut self, a: &mut Assembled) {
        self.answer(a, true);
    }

    /// Runs `a` on `r` to step `until` in the command line's slices, the sounds the machine asked for answered after
    /// each: the machine's stop, else [`RunStop::Reached`].
    pub(crate) fn run_to<R: Runner<ngfxe_assembly::AnyNode>>(
        &mut self,
        a: &mut Assembled,
        r: &mut R,
        until: u64,
    ) -> RunStop {
        loop {
            let now = a.machine.steps();
            if now >= until {
                return RunStop::Reached;
            }
            let next = self.start + (now.saturating_sub(self.start) / SLICE + 1) * SLICE;
            let stop = a.machine.run(r, next.min(until));
            if stop != RunStop::Reached {
                return stop;
            }
            if a.machine.steps() == next {
                self.answer(a, false);
            }
        }
    }

    /// Each sound the nodes ask for (with `waiting`, every one a state calls for now), answered from the folder and
    /// given to the first node that waits for it; one the folder cannot answer is reported once and stays silent.
    fn answer(&mut self, a: &mut Assembled, waiting: bool) {
        let mut wants = Vec::new();
        for n in a.machine.nodes_mut() {
            if waiting {
                n.sounds_waiting(&mut wants);
            } else {
                n.sound_wants(&mut wants);
            }
        }
        let Some(folder) = self.folder.as_mut() else {
            return;
        };
        for w in wants {
            let given = folder.answer(&w).and_then(|d| {
                let answer = SoundAnswer {
                    sha256: w,
                    data: match d {
                        Data::Pcm(p) => SoundData::Pcm(p),
                        Data::Frames(f) => SoundData::Frames(f),
                    },
                };
                ngfxe_emu_session::sound_content(&answer).map_err(String::from)
            });
            match given {
                Ok(content) => {
                    let _ = a.machine.nodes_mut().iter_mut().any(|n| n.sound_supply(w, &content));
                }
                Err(why) if !self.said.contains(&w) => {
                    self.said.push(w);
                    eprintln!("ngfxe-bench: a built-in sound is silent: {why}");
                }
                Err(_) => {}
            }
        }
    }
}
