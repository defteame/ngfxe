// SPDX-License-Identifier: MPL-2.0

//! A port in place of a socket and a clock: the time, the bytes in and out, and when something is due. Every engine
//! here uses it.
//!
//! The caller (`ngfxe-pc-tcp` on the wall clock, the virtual PC on guest time) owns the wire and the clock: it feeds
//! input, moves the time, reports a close, drains output, and polls again at [`Io::deadline`]. The engine waits on
//! [`Io::readable`] (bytes, a close, or a deadline) or [`Io::until`] (a deadline alone); a pending wait leaves its
//! deadline in the port.
//!
//! Polls ([`poll_once`], [`Task`]) use a no-op waker: the caller polls after each input and at each deadline. Time
//! never moves inside a poll, so a sequence's timings come from the caller's clock alone. An [`Io`] is a counted
//! handle shared by the caller and the running operation on one thread; no borrow is held across a wait.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
use core::time::Duration;

use crate::error::Error;

/// The port both sides share.
#[derive(Debug, Default)]
struct Port {
    now: Duration,
    rx: Vec<u8>,
    tx: Vec<u8>,
    closed: bool,
    wake: Option<Duration>,
    /// The engine's notes, kept only after [`Io::keep_notes`].
    notes: Option<Vec<String>>,
    /// Content bytes the far end has taken, and the total.
    progress: Option<(u64, u64)>,
    /// Entries done, and how many there are.
    counted: Option<(u64, u64)>,
    /// What the phone wants of its person now; `Some(None)`: nothing any more.
    asked: Option<Option<Ask>>,
}

/// What a job waits for that only the person can do, on the phone. The PC does not see the phone's screen: it says so
/// when the phone takes its time at a place where it asks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    /// Let the PC connect.
    Accept,
    /// Let it connect, and enter this code.
    Code(String),
}

/// A handle to the port the caller and the engine share.
#[derive(Clone, Default)]
pub struct Io(Rc<RefCell<Port>>);

impl fmt::Debug for Io {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = self.0.borrow();
        f.debug_struct("Io")
            .field("now", &p.now)
            .field("rx", &p.rx.len())
            .field("tx", &p.tx.len())
            .field("closed", &p.closed)
            .field("wake", &p.wake)
            .finish_non_exhaustive()
    }
}

/// What ended a [`Io::readable`] wait.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Wake {
    /// Bytes are waiting.
    Bytes,
    /// The far end closed, and every byte it sent has been taken.
    Closed,
    /// The deadline came.
    Time,
}

impl Io {
    /// An empty port at `now`.
    #[must_use]
    pub fn new(now: Duration) -> Io {
        Io(Rc::new(RefCell::new(Port { now, ..Port::default() })))
    }

    // --- the caller's side ------------------------------------------------------------------------------------------

    /// Bytes from the far end that arrived at `now`.
    pub fn input(&self, now: Duration, bytes: &[u8]) {
        let mut p = self.0.borrow_mut();
        p.now = now;
        p.rx.extend_from_slice(bytes);
    }

    /// Sets the clock to `now`.
    pub fn tick(&self, now: Duration) {
        self.0.borrow_mut().now = now;
    }

    /// The far end closed at `now`; once its bytes are taken, [`Io::readable`] ends with [`Wake::Closed`].
    pub fn close(&self, now: Duration) {
        let mut p = self.0.borrow_mut();
        p.now = now;
        p.closed = true;
    }

    /// Everything written since the last call, to put on the wire.
    #[must_use]
    pub fn output(&self) -> Vec<u8> {
        core::mem::take(&mut self.0.borrow_mut().tx)
    }

    /// Whether anything waits to go out.
    #[must_use]
    pub fn has_output(&self) -> bool {
        !self.0.borrow().tx.is_empty()
    }

    /// When to poll again if nothing arrives: the earliest deadline the last poll left pending (`None`: it waits for
    /// bytes alone, or it is done).
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        self.0.borrow().wake
    }

    /// Drops untaken input and forgets a close, for a new operation on a clean line.
    pub fn clear_input(&self) {
        let mut p = self.0.borrow_mut();
        p.rx.clear();
        p.closed = false;
    }

    /// Keeps the engine's notes ([`Io::note`]) for [`Io::take_notes`]; when off, they are dropped.
    pub fn keep_notes(&self, on: bool) {
        let mut p = self.0.borrow_mut();
        p.notes = on.then(Vec::new);
    }

    /// The lines kept since the last call.
    #[must_use]
    pub fn take_notes(&self) -> Vec<String> {
        self.0
            .borrow_mut()
            .notes
            .as_mut()
            .map(core::mem::take)
            .unwrap_or_default()
    }

    /// The latest progress since the last call: bytes taken, and the total.
    #[must_use]
    pub fn take_progress(&self) -> Option<(u64, u64)> {
        self.0.borrow_mut().progress.take()
    }

    /// The latest count since the last call: entries done, and how many there are.
    #[must_use]
    pub fn take_counted(&self) -> Option<(u64, u64)> {
        self.0.borrow_mut().counted.take()
    }

    /// What the person is asked for, when that changed since the last call; `Some(None)`: nothing any more.
    #[must_use]
    pub fn take_asked(&self) -> Option<Option<Ask>> {
        self.0.borrow_mut().asked.take()
    }

    // --- the engine's side ------------------------------------------------------------------------------------------

    /// The clock.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.0.borrow().now
    }

    /// Queues bytes for [`Io::output`].
    pub fn send(&self, bytes: &[u8]) {
        self.0.borrow_mut().tx.extend_from_slice(bytes);
    }

    /// Takes all untaken input.
    #[must_use]
    pub fn take(&self) -> Vec<u8> {
        core::mem::take(&mut self.0.borrow_mut().rx)
    }

    /// Whether the far end closed.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.0.borrow().closed
    }

    /// Adds a note (a job's step).
    pub fn note(&self, line: &str) {
        if let Some(n) = self.0.borrow_mut().notes.as_mut() {
            n.push(String::from(line));
        }
    }

    /// The far end has taken `done` of the content's `total` bytes.
    pub fn progress(&self, done: u64, total: u64) {
        self.0.borrow_mut().progress = Some((done, total));
    }

    /// `done` of `total` entries are read, or files dealt with.
    pub fn counted(&self, done: u64, total: u64) {
        self.0.borrow_mut().counted = Some((done, total));
    }

    /// The phone waits for its person; `None`: it goes on.
    pub fn ask(&self, what: Option<Ask>) {
        self.0.borrow_mut().asked = Some(what);
    }

    /// Waits for bytes, the far end's close, or `deadline`.
    pub fn readable(&self, deadline: Duration) -> Readable {
        Readable {
            io: self.clone(),
            deadline,
        }
    }

    /// Waits for the clock to reach `t`.
    pub fn until(&self, t: Duration) -> Until {
        Until { io: self.clone(), t }
    }

    /// Waits until `ready` gives something, for at most until `deadline`: `None` then. It is asked at every poll, for a
    /// state the caller moves beside the port.
    pub fn when<T, F: FnMut() -> Option<T> + Unpin>(&self, deadline: Duration, ready: F) -> When<F> {
        When {
            io: self.clone(),
            deadline,
            ready,
        }
    }

    /// Records a pending wait's deadline; the earliest wins.
    fn wake_at(&self, t: Duration) {
        let mut p = self.0.borrow_mut();
        p.wake = Some(p.wake.map_or(t, |w| w.min(t)));
    }
}

/// The wait of [`Io::readable`].
#[derive(Debug)]
#[must_use = "a wait does nothing until it is awaited"]
pub struct Readable {
    io: Io,
    deadline: Duration,
}

impl Future for Readable {
    type Output = Wake;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Wake> {
        let (bytes, closed, now) = {
            let p = self.io.0.borrow();
            (!p.rx.is_empty(), p.closed, p.now)
        };
        if bytes {
            Poll::Ready(Wake::Bytes)
        } else if closed {
            Poll::Ready(Wake::Closed)
        } else if now >= self.deadline {
            Poll::Ready(Wake::Time)
        } else {
            self.io.wake_at(self.deadline);
            Poll::Pending
        }
    }
}

/// The wait of [`Io::until`].
#[derive(Debug)]
#[must_use = "a wait does nothing until it is awaited"]
pub struct Until {
    io: Io,
    t: Duration,
}

impl Future for Until {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.io.now() >= self.t {
            Poll::Ready(())
        } else {
            self.io.wake_at(self.t);
            Poll::Pending
        }
    }
}

/// The wait of [`Io::when`].
#[must_use = "a wait does nothing until it is awaited"]
pub struct When<F> {
    io: Io,
    deadline: Duration,
    ready: F,
}

impl<F> fmt::Debug for When<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("When")
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}

impl<T, F: FnMut() -> Option<T> + Unpin> Future for When<F> {
    type Output = Option<T>;

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<T>> {
        if let Some(v) = (self.ready)() {
            Poll::Ready(Some(v))
        } else if self.io.now() >= self.deadline {
            Poll::Ready(None)
        } else {
            self.io.wake_at(self.deadline);
            Poll::Pending
        }
    }
}

/// A plain way to the phone and back: bytes in order, none lost, no messages. What runs over one (OBEX, a modem's
/// protocol) does not know the link beneath: an RFCOMM channel, a USB pipe, a serial cable.
#[allow(
    async_fn_in_trait,
    reason = "polled on the caller's thread, as everything here is: no future crosses one"
)]
pub trait Line {
    /// The port, for the clock and the job's notes.
    fn io(&self) -> &Io;

    /// Sends `bytes`.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`] when the line is over.
    fn send(&mut self, bytes: &[u8]) -> Result<(), Error>;

    /// The next bytes from the phone, waited for until the time `until`; empty when it came first.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`] when the line is over and all it brought is taken.
    async fn receive(&mut self, until: Duration) -> Result<Vec<u8>, Error>;

    /// The bytes sent that wait for their turn on this side still, where the line knows.
    fn waiting(&self) -> usize {
        0
    }
}

/// The bytes of the port itself are a line: a cable, or a USB pipe.
impl Line for Io {
    fn io(&self) -> &Io {
        self
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.closed() {
            return Err(Error::Closed);
        }
        Io::send(self, bytes);
        Ok(())
    }

    async fn receive(&mut self, until: Duration) -> Result<Vec<u8>, Error> {
        match self.readable(until).await {
            Wake::Bytes => Ok(self.take()),
            Wake::Closed => Err(Error::Closed),
            Wake::Time => Ok(Vec::new()),
        }
    }
}

/// A boxed future, so a long request sequence keeps a small stack frame (`large_stack_frames` counts every awaited
/// future).
pub type Waiting<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Polls `fut` once, clearing the port's deadline first so it holds only the waits this poll leaves pending.
pub fn poll_once<F: Future + ?Sized>(io: &Io, fut: Pin<&mut F>) -> Poll<F::Output> {
    io.0.borrow_mut().wake = None;
    let mut cx = Context::from_waker(Waker::noop());
    fut.poll(&mut cx)
}

/// A future kept between [`poll_once`] calls until it ends.
pub struct Task<T> {
    fut: Option<Pin<Box<dyn Future<Output = T>>>>,
}

impl<T> fmt::Debug for Task<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Task").field("running", &self.fut.is_some()).finish()
    }
}

impl<T> Task<T> {
    /// A task of `fut`, not polled yet.
    pub fn new(fut: impl Future<Output = T> + 'static) -> Task<T> {
        Task {
            fut: Some(Box::pin(fut)),
        }
    }

    /// A task of a future already on the heap.
    #[must_use]
    pub fn boxed(fut: Waiting<'static, T>) -> Task<T> {
        Task { fut: Some(fut) }
    }

    /// Polls it once on `io`: its output when it is done (once; later polls give `None`).
    pub fn poll(&mut self, io: &Io) -> Option<T> {
        let fut = self.fut.as_mut()?;
        match poll_once(io, fut.as_mut()) {
            Poll::Ready(v) => {
                self.fut = None;
                Some(v)
            }
            Poll::Pending => None,
        }
    }

    /// Whether it is still running.
    #[must_use]
    pub fn running(&self) -> bool {
        self.fut.is_some()
    }
}

/// `s` seconds as a [`Duration`]; a negative value is zero.
#[must_use]
pub fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(if s > 0.0 { s } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn echo(io: Io) -> (usize, Wake) {
        let mut got = 0;
        loop {
            let w = io.readable(io.now() + Duration::from_millis(10)).await;
            let b = io.take();
            got += b.len();
            io.send(&b);
            if w != Wake::Bytes {
                return (got, w);
            }
        }
    }

    #[test]
    fn a_task_waits_for_bytes_or_its_deadline() {
        let io = Io::new(Duration::ZERO);
        let mut t = Task::new(echo(io.clone()));
        assert_eq!(t.poll(&io), None);
        assert_eq!(io.deadline(), Some(Duration::from_millis(10)));
        io.input(Duration::from_millis(3), b"abc");
        assert_eq!(t.poll(&io), None);
        assert_eq!(io.output(), b"abc");
        assert_eq!(
            io.deadline(),
            Some(Duration::from_millis(13)),
            "a new wait from the new time"
        );
        io.tick(Duration::from_millis(12));
        assert_eq!(t.poll(&io), None, "not due yet");
        io.tick(Duration::from_millis(13));
        assert_eq!(t.poll(&io), Some((3, Wake::Time)));
        assert!(!t.running());
        assert_eq!(t.poll(&io), None, "done once");
    }

    #[test]
    fn a_close_comes_after_the_bytes_before_it() {
        let io = Io::new(Duration::ZERO);
        let mut t = Task::new(echo(io.clone()));
        io.input(Duration::from_millis(1), b"xy");
        io.close(Duration::from_millis(1));
        assert_eq!(t.poll(&io), Some((2, Wake::Closed)));
        assert_eq!(io.output(), b"xy");
    }

    #[test]
    fn until_waits_and_notes_are_kept_only_when_asked() {
        let io = Io::new(Duration::from_secs(1));
        let mut t = Task::new({
            let io = io.clone();
            async move {
                io.note("before");
                io.until(Duration::from_secs(2)).await;
                io.progress(5, 10);
                io.note("after");
            }
        });
        io.keep_notes(true);
        assert_eq!(t.poll(&io), None);
        assert_eq!(io.deadline(), Some(Duration::from_secs(2)));
        io.tick(Duration::from_secs(2));
        assert_eq!(t.poll(&io), Some(()));
        assert_eq!(io.take_notes(), ["before", "after"]);
        assert_eq!(io.take_progress(), Some((5, 10)));
        io.keep_notes(false);
        io.note("gone");
        assert!(io.take_notes().is_empty());
        assert_eq!(secs(-1.0), Duration::ZERO);
    }
}
