// SPDX-License-Identifier: MPL-2.0

//! An open camera's handle on Windows: the thread its DirectShow graph runs on (built and run by [`super::dshow`],
//! whose COM calls are the `unsafe` ones), what that thread shares with the handle, a frame asked for and taken, and
//! the thread stopped when the handle goes. Nothing here touches COM: the graph never leaves its thread.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::Frame;
use super::dshow::run;

/// What the capture thread shares with the handle.
#[derive(Default)]
pub(super) struct Shared {
    /// The newest frame taken and not yet handed out.
    pub(super) frame: Mutex<Option<Frame>>,
    /// A frame is wanted.
    pub(super) wanted: AtomicBool,
    /// Stop and let go of the device.
    pub(super) stop: AtomicBool,
    /// Why the device stopped giving frames, once it did.
    pub(super) failed: Mutex<Option<String>>,
}

/// What the camera's thread tells its opener while the camera starts.
pub(super) enum Start {
    /// The next step begun, and how long it may take.
    Step(&'static str, Duration),
    /// Running: a description of the device and its format.
    Started(String),
    /// Refused: why.
    Failed(String),
}

/// How long a step of a start may take unless it says otherwise. A step that hangs (a driver that never answers) fails,
/// named; a start that keeps moving is waited for, however loaded the host.
pub(super) const STEP_BOUND: Duration = Duration::from_secs(10);

/// A start's steps, in order, and how long each took.
type Steps = Vec<(&'static str, Duration)>;

/// Why a start did not end with the camera running.
#[derive(Debug, PartialEq)]
enum NotStarted {
    /// The thread said why, and has ended.
    Refused(String),
    /// A step took over its bound; the thread may still be in it.
    Stalled(String),
    /// The thread ended without a word.
    Gone(String),
}

/// An open camera: its graph runs on its thread until the handle is dropped.
pub(super) struct DshowCamera {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    description: String,
    steps: Steps,
}

/// Opens the camera DirectShow names `name`, its format chosen to cover `want`.
pub(super) fn open(name: &str, want: (u32, u32)) -> Result<DshowCamera, String> {
    let shared = Arc::new(Shared::default());
    let (tx, rx) = channel::<Start>();
    let (name_t, shared_t) = (name.to_owned(), Arc::clone(&shared));
    let thread = std::thread::Builder::new()
        .name("ngfxe-camera".to_owned())
        .spawn(move || run(&name_t, want, &shared_t, &tx))
        .map_err(|e| format!("cannot start the camera's thread: {e}"))?;
    match wait_start(&rx, name, STEP_BOUND) {
        Ok((description, steps)) => Ok(DshowCamera {
            shared,
            thread: Some(thread),
            description,
            steps,
        }),
        Err(NotStarted::Stalled(why)) => {
            shared.stop.store(true, Relaxed);
            Err(why)
        }
        Err(NotStarted::Refused(why) | NotStarted::Gone(why)) => {
            let _ = thread.join();
            Err(why)
        }
    }
}

/// What the camera's thread says of its start, waited for step by step, each within its own bound (`first` the thread's
/// own start's): its description and steps once it runs.
fn wait_start(rx: &Receiver<Start>, name: &str, first: Duration) -> Result<(String, Steps), NotStarted> {
    let mut steps = Vec::new();
    let (mut step, mut bound, mut since) = ("starting its thread", first, Instant::now());
    loop {
        match rx.recv_timeout(bound) {
            Ok(Start::Step(next, next_bound)) => {
                steps.push((step, since.elapsed()));
                (step, bound, since) = (next, next_bound, Instant::now());
            }
            Ok(Start::Started(description)) => {
                steps.push((step, since.elapsed()));
                return Ok((description, steps));
            }
            Ok(Start::Failed(why)) => return Err(NotStarted::Refused(why)),
            Err(RecvTimeoutError::Timeout) => {
                let over = if bound.subsec_nanos() == 0 {
                    format!("{} s", bound.as_secs())
                } else {
                    format!("{} ms", bound.as_millis())
                };
                return Err(NotStarted::Stalled(format!(
                    "{name}: the camera did not start: {step} took over {over}"
                )));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(NotStarted::Gone(format!(
                    "{name}: the camera's thread ended while {step}"
                )));
            }
        }
    }
}

impl DshowCamera {
    /// Asks for a frame (the thread takes one, at most 15 a second).
    pub(super) fn request(&self) {
        self.shared.wanted.store(true, Relaxed);
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    /// The newest frame taken since the last call.
    pub(super) fn take(&self) -> Option<Frame> {
        self.shared.frame.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Why the camera stopped, once it did.
    pub(super) fn failed(&self) -> Option<String> {
        self.shared
            .failed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// A description of the device and its format.
    pub(super) fn description(&self) -> &str {
        &self.description
    }

    /// The start's steps, in order, and how long each took.
    pub(super) fn start_steps(&self) -> &[(&'static str, Duration)] {
        &self.steps
    }
}

impl Drop for DshowCamera {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::{NotStarted, Start, wait_start};

    /// A start whose every step comes within its bound is waited for, though the whole takes longer than any bound;
    /// its steps are said in order, the time each took with them.
    #[test]
    fn a_start_that_keeps_moving_is_waited_for_past_the_bound() {
        let bound = Duration::from_secs(2);
        let (tx, rx) = channel();
        let steps = [
            "listing the cameras",
            "opening the device",
            "building its graph",
            "connecting its graph",
            "running it",
        ];
        let feeder = std::thread::spawn(move || {
            for s in steps {
                std::thread::sleep(Duration::from_millis(500));
                tx.send(Start::Step(s, bound)).unwrap();
            }
            tx.send(Start::Started("a camera".to_owned())).unwrap();
        });
        let (description, took) = wait_start(&rx, "cam", bound).unwrap();
        feeder.join().unwrap();
        assert_eq!(description, "a camera");
        let names: Vec<&str> = took.iter().map(|(s, _)| *s).collect();
        assert_eq!(names[0], "starting its thread");
        assert_eq!(names[1..], steps);
        assert!(took.iter().map(|(_, d)| *d).sum::<Duration>() > bound, "{took:?}");
    }

    /// A step that takes over its own bound is said, by name and bound; a refusal is the thread's own words; a thread
    /// that ends without a word is said with the step it was in.
    #[test]
    fn a_stalled_step_a_refusal_and_a_lost_thread_are_each_said() {
        let bound = Duration::from_millis(100);
        let (tx, rx) = channel();
        tx.send(Start::Step("connecting its graph", bound)).unwrap();
        assert_eq!(
            wait_start(&rx, "cam", bound),
            Err(NotStarted::Stalled(
                "cam: the camera did not start: connecting its graph took over 100 ms".to_owned()
            ))
        );
        tx.send(Start::Failed("cam: busy".to_owned())).unwrap();
        assert_eq!(
            wait_start(&rx, "cam", bound),
            Err(NotStarted::Refused("cam: busy".to_owned()))
        );
        tx.send(Start::Step("opening the device", bound)).unwrap();
        drop(tx);
        assert_eq!(
            wait_start(&rx, "cam", bound),
            Err(NotStarted::Gone(
                "cam: the camera's thread ended while opening the device".to_owned()
            ))
        );
        assert_eq!(
            wait_start(&rx, "cam", Duration::from_secs(10)),
            Err(NotStarted::Gone(
                "cam: the camera's thread ended while starting its thread".to_owned()
            ))
        );
    }
}
