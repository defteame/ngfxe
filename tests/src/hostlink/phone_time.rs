// SPDX-License-Identifier: MPL-2.0

//! A PC's clock that keeps the phone's time, for the trials that play the PC on the cable.
//!
//! A PC tool gives a phone seconds to answer: 10 s for a request, 1.5 s for "it stays silent". A real phone lives in the
//! same seconds. An emulated one falls behind the PC's clock on a busy PC, and a wait by that clock is then a wait for
//! less of the phone's time: at a fiftieth of real time, 10 s of the PC are 0.2 s of the phone, about what the 6020
//! takes for its list of message folders, and 1.5 s of silence say nothing. So these trials wait by the phone's own
//! time: [`PhoneTime`] reads it from the `speed` lines the run prints ([`PhoneTime::ARGS`]), and a [`PhoneWire`] is the
//! socket with that clock. While a client is connected the phone's time is never ahead of the PC's by more than a few
//! milliseconds, so on a PC with room the waits are as long as they were.
//!
//! One limit is the PC's: a phone that hangs, or a run that ended, moves no clock of its own. Once the phone's time has
//! stood still for [`PhoneTime`]'s limit, a wait ends the trial with an error that says where it stood.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ngfxe_pc_tcp::wire::{Recv, TcpWire, Wire};

/// The shortest read of the socket, so that the end of a wait (the phone's time comes in steps of 50 ms) is not a busy
/// loop.
const LOOK: Duration = Duration::from_millis(5);

/// The phone's time, as its run's log tells it.
#[derive(Debug)]
pub struct PhoneTime {
    log: PathBuf,
    /// The machine's steps in a second of the phone's time.
    hz: u64,
    /// The longest the phone's time may stand still, by the PC's clock.
    limit: Duration,
    read: RefCell<Tail>,
}

/// The log as far as it was read.
#[derive(Debug)]
struct Tail {
    file: Option<File>,
    /// The last line's bytes, until its end is written.
    line: Vec<u8>,
    steps: u64,
    /// When `steps` last grew.
    moved: Instant,
}

impl PhoneTime {
    /// The run's options that make it print its time: a `speed` line every 1.3 M steps, 50 ms at 26 MHz.
    pub const ARGS: [&'static str; 2] = ["--speed-every", "1300000"];

    /// The time of the phone whose output goes to `log`, at `hz` steps a second; its waits end with an error once it
    /// has stood still for `limit` of the PC's clock.
    #[must_use]
    pub fn new(log: &Path, hz: u64, limit: Duration) -> PhoneTime {
        PhoneTime {
            log: log.to_path_buf(),
            hz,
            limit,
            read: RefCell::new(Tail {
                file: None,
                line: Vec::new(),
                steps: 0,
                moved: Instant::now(),
            }),
        }
    }

    /// The phone's time at its last `speed` line; zero before the first.
    pub fn now(&self) -> Duration {
        let mut t = self.read.borrow_mut();
        t.advance(&self.log);
        Duration::from_nanos(
            u64::try_from(u128::from(t.steps) * 1_000_000_000 / u128::from(self.hz)).unwrap_or(u64::MAX),
        )
    }

    /// An error once the phone's time has stood still for the limit.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::TimedOut`], with the phone's time.
    pub fn in_time(&self) -> io::Result<()> {
        let now = self.now();
        let still = self.read.borrow().moved.elapsed();
        if still < self.limit {
            return Ok(());
        }
        Err(io::Error::new(
            ErrorKind::TimedOut,
            format!(
                "the phone's time has stood at {:.3} s for {:.0} s of the PC's clock",
                now.as_secs_f64(),
                still.as_secs_f64()
            ),
        ))
    }

    /// Lets `d` of the phone's time pass.
    ///
    /// # Errors
    ///
    /// As [`PhoneTime::in_time`].
    pub fn pass(&self, d: Duration) -> io::Result<()> {
        let to = self.now() + d;
        while self.now() < to {
            self.in_time()?;
            std::thread::sleep(LOOK);
        }
        Ok(())
    }
}

impl Tail {
    /// Reads what was written since the last look, line by line.
    fn advance(&mut self, log: &Path) {
        if self.file.is_none() {
            self.file = File::open(log).ok();
        }
        let Some(f) = self.file.as_mut() else { return };
        let mut new = Vec::new();
        let _ = f.read_to_end(&mut new); // what it read before an error is in `new`, and the file's position past it
        for b in new {
            if b != b'\n' {
                self.line.push(b);
                continue;
            }
            if let Some(at) = steps_of(&self.line)
                && at > self.steps
            {
                (self.steps, self.moved) = (at, Instant::now());
            }
            self.line.clear();
        }
    }
}

/// The step of a `speed     step N steps: …` line.
fn steps_of(line: &[u8]) -> Option<u64> {
    let rest = std::str::from_utf8(line).ok()?.strip_prefix("speed ")?.trim_start();
    rest.strip_prefix("step ")?.split_once(' ')?.0.parse().ok()
}

/// The cable's socket on the phone's time.
#[derive(Debug)]
pub struct PhoneWire<'a> {
    wire: TcpWire,
    time: &'a PhoneTime,
}

impl<'a> PhoneWire<'a> {
    /// `wire`, its clock `time`.
    #[must_use]
    pub fn new(wire: TcpWire, time: &'a PhoneTime) -> PhoneWire<'a> {
        PhoneWire { wire, time }
    }
}

impl Wire for PhoneWire<'_> {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.wire.send(bytes)
    }

    /// The socket's read for `timeout` of the PC's time: the phone's is at most as fast, so a wait reads again until its
    /// deadline has come on [`PhoneWire::now`]'s clock.
    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Recv> {
        self.time.in_time()?;
        self.wire.recv(buf, timeout.max(LOOK))
    }

    fn now(&self) -> Duration {
        self.time.now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{Scope, ScopedJoinHandle};

    use ngfxe_pc_tcp::fbus::{Dialect, Error, Link, frame};
    use ngfxe_testkit::scratch::TempDir;

    const HZ: u64 = 26_000_000;
    /// The request the phone here is asked: gnokii's version.
    const ASKED: (u8, &[u8]) = (0x1B, &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00]);

    /// A phone at `share` of real time, its log in `log`: it answers the request `answers_after` of its own time later,
    /// or never.
    fn phone<'s>(
        s: &'s Scope<'s, '_>,
        log: &Path,
        share: f64,
        answers_after: Option<Duration>,
        over: &'s AtomicBool,
    ) -> (String, ScopedJoinHandle<'s, ()>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let mut f = File::create(log).unwrap();
        let run = s.spawn(move || {
            l.set_nonblocking(true).unwrap();
            let (t0, mut client, mut asked) = (Instant::now(), None, None);
            while !over.load(Ordering::Relaxed) {
                let own = t0.elapsed().mul_f64(share);
                writeln!(
                    f,
                    "speed     step {} steps: 1.00 M/s",
                    own.as_nanos() * u128::from(HZ) / 1_000_000_000
                )
                .unwrap();
                if client.is_none() {
                    client = l.accept().ok().map(|(c, _)| c);
                    if let Some(c) = &client {
                        c.set_nonblocking(true).unwrap();
                    }
                }
                if let Some(c) = client.as_mut() {
                    let mut b = [0; 256];
                    if asked.is_none() && c.read(&mut b).is_ok_and(|n| n > 0) {
                        asked = Some(own);
                    }
                    if let (Some(at), Some(after)) = (asked, answers_after)
                        && own >= at + after
                    {
                        let _ = c.write_all(&frame::build_frame_to(
                            ASKED.0,
                            &[0x01, 0x39, 0x00, 0x08, 0x01, 0x40],
                            0x0C,
                            0x00,
                        ));
                        client = None;
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        (addr, run)
    }

    /// Asks that phone, giving it `patience`, the PC's own limit `limit`.
    fn ask(
        share: f64,
        answers_after: Option<Duration>,
        patience: Duration,
        limit: Duration,
    ) -> (Result<(), Error>, Duration) {
        let dir = TempDir::new("phone-time").unwrap();
        let log = dir.path().join("ngfxe.txt");
        let over = AtomicBool::new(false);
        std::thread::scope(|s| {
            let (addr, run) = phone(s, &log, share, answers_after, &over);
            let time = PhoneTime::new(&log, HZ, limit);
            let t0 = Instant::now();
            let wire = PhoneWire::new(TcpWire::connect(&addr, Duration::from_secs(5)).unwrap(), &time);
            let r = Link::new(wire, Dialect::Gammu).request_within(ASKED.0, ASKED.1, None, None, patience);
            let took = t0.elapsed();
            over.store(true, Ordering::Relaxed);
            run.join().unwrap();
            (r.map(|_| ()), took)
        })
    }

    const LONG: Duration = Duration::from_secs(60);

    /// A phone at a twentieth of real time that needs 50 ms of its time has 100 ms of it: a second of the PC's passes
    /// first, ten times those 100 ms.
    #[test]
    fn a_slow_phone_has_its_own_time_to_answer() {
        let (r, took) = ask(0.05, Some(Duration::from_millis(50)), Duration::from_millis(100), LONG);
        assert!(r.is_ok(), "{r:?}");
        assert!(took > Duration::from_millis(500), "{took:?}");
    }

    /// The same phone left without an answer is given up on, once 100 ms of its time are over.
    #[test]
    fn a_silent_phone_is_still_silent() {
        let (r, took) = ask(0.05, None, Duration::from_millis(100), LONG);
        assert!(matches!(r, Err(Error::NoAnswer(_))), "{r:?}");
        assert!(took > Duration::from_millis(1_500), "{took:?}");
    }

    /// An answer later than the wait, by the phone's time, is no answer: the clock is not merely generous.
    #[test]
    fn an_answer_after_the_wait_does_not_count() {
        let (r, _) = ask(0.2, Some(Duration::from_millis(200)), Duration::from_millis(100), LONG);
        assert!(matches!(r, Err(Error::NoAnswer(_))), "{r:?}");
    }

    /// A phone whose time stands still ends the wait at the PC's limit, and the error says so.
    #[test]
    fn a_phone_that_hangs_ends_at_the_pcs_limit() {
        let (r, took) = ask(0.0, None, Duration::from_millis(100), Duration::from_millis(700));
        let Err(Error::Io(e)) = r else { panic!("{r:?}") };
        assert_eq!(e.kind(), ErrorKind::TimedOut);
        assert!(e.to_string().contains("has stood at 0.000 s"), "{e}");
        assert!(took >= Duration::from_millis(600), "{took:?}");
    }

    #[test]
    fn a_speed_line_gives_its_step() {
        assert_eq!(
            steps_of(b"speed     step 25001984 steps: 50.00 M/s of wall time"),
            Some(25_001_984)
        );
        assert_eq!(steps_of(b"speed     the run, 400000000 steps: 100.00 M/s"), None);
        assert_eq!(steps_of(b"FBUS >> @383474000 14.749000s D1"), None);
    }
}
