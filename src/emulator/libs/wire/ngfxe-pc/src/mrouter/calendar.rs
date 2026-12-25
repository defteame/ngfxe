// SPDX-License-Identifier: MPL-2.0

//! Changes to a phone's calendar and its to-do list with its agenda service, behind port 3000 (`Agndasvr.cs`, Series 60
//! 1.x) \[C:fw: the 6600's 5.53.0\].
//!
//! **The service.** A request is a command in one octet and what goes with it, an answer the phone's error number in
//! one (Symbian's, negative, 0 for none) and what was asked for. Neither is longer than 2,048 octets. The PC opens the
//! calendar's file, says between which days it wants to work, and then names each entry by its running number, which
//! the file has too ([`Event::location`]): what a phone holds can be read from there, so only changes are done here.
//!
//! An entry goes over the line in the file's own form (`entry`), in blocks that each end in an octet: 1 when more
//! follows, 0 for the last.

mod entry;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_bytes::endian::le_u32;
use ngfxe_media::personal::{Event, Todo};
use serde::Serialize;

use super::{Options, Session, Socket, visit};
use crate::error::Error;
use crate::io::Line;

/// The service's library.
const LIBRARY: &str = "AGNDASVR";
/// The phone's calendar.
const CALENDAR: &str = "C:\\System\\Data\\Calendar";
/// The octets of an entry in one block \[S\].
const BLOCK: usize = 0x700;
/// The most octets of an entry taken from the phone \[S\].
const ENTRY_MAX: usize = 1 << 20;
/// A day the calendar has, in microseconds since the year 0: 1 January 2000. The five days a PC works between only
/// matter to the lists of what was changed since, which are not read here.
const SOME_DAY: u64 = 730_485 * 86_400_000_000;

/// The service's commands used here.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Command {
    Open = 1,
    Get = 2,
    Add = 11,
    Delete = 12,
    Change = 13,
    /// Says between which days the PC works.
    Between = 25,
    TodoLists = 27,
    Close = 29,
}

/// A change to a phone's calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarStep {
    /// Adds an entry; its `location` does not matter.
    Add {
        /// The entry.
        event: Event,
    },
    /// Changes the entry at `event.location` to what `event` says.
    Change {
        /// The entry.
        event: Event,
    },
    /// Adds a to-do, to the phone's first list of them; its `location` does not matter.
    AddTodo {
        /// The to-do.
        todo: Todo,
    },
    /// Changes the to-do at `todo.location` to what `todo` says.
    ChangeTodo {
        /// The to-do.
        todo: Todo,
    },
    /// Deletes an entry or a to-do.
    Delete {
        /// Its [`Event::location`] or [`Todo::location`].
        location: u32,
    },
}

/// What came of a [`CalendarStep`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum CalendarAnswer {
    /// It is in the phone, at this place.
    At {
        /// The [`Event::location`] or [`Todo::location`].
        location: u32,
    },
    /// It is deleted.
    Done,
    /// There is nothing at that place.
    NotFound,
    /// The phone's memory is full.
    Full,
    /// The phone's calendar has no such entry: no day, or one that comes again in a way it does not know.
    NotOffered,
    /// The phone did not do it.
    Refused {
        /// Its error number, as [`FileAnswer::Refused`](crate::files::FileAnswer::Refused) has it.
        code: u32,
    },
}

/// Why a step did not come to its end.
enum Stop {
    Number(i32),
    NotOffered,
    Line(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Stop {
        Stop::Line(e)
    }
}

/// `steps` one after the other with the agenda service of the phone logged in at `s`. Returns an answer for each; a
/// refusal is one, and the steps behind it are still done.
///
/// # Errors
/// The line's, and a phone without the service: the steps behind are not done.
pub async fn run<L: Line>(s: &mut Session<L>, steps: &[CalendarStep]) -> Result<Vec<CalendarAnswer>, Error> {
    let mut c = Calendar::open(s).await?;
    let mut out = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        out.push(match c.step(step).await {
            Ok(a) => a,
            // Symbian's KErrNotFound and KErrDiskFull
            Err(Stop::Number(-1)) => CalendarAnswer::NotFound,
            Err(Stop::Number(-26)) => CalendarAnswer::Full,
            Err(Stop::Number(e)) => CalendarAnswer::Refused {
                code: e.cast_unsigned(),
            },
            Err(Stop::NotOffered) => CalendarAnswer::NotOffered,
            Err(Stop::Line(e)) => return Err(e),
        });
        c.s.io().counted(k as u64 + 1, steps.len() as u64);
    }
    c.close().await?;
    Ok(out)
}

/// `steps` in a session of their own with the phone that calls on `line`, as [`super::files::on`].
///
/// # Errors
/// As [`Session::login`]'s and [`run`]'s.
pub async fn on<L: Line>(
    line: L,
    seed: u32,
    steps: &[CalendarStep],
    timeout: Duration,
) -> Result<Vec<CalendarAnswer>, Error> {
    visit(line, Options { log: None, seed }, timeout, async |s| {
        run(s, steps).await
    })
    .await
}

fn odd() -> Error {
    Error::Protocol(String::from("the phone's calendar service answered something else"))
}

/// The agenda service with the calendar open.
struct Calendar<'a, L> {
    s: &'a mut Session<L>,
    socket: Socket,
}

impl<'a, L: Line> Calendar<'a, L> {
    async fn open(s: &'a mut Session<L>) -> Result<Calendar<'a, L>, Error> {
        let socket = s.library(LIBRARY, "calendar").await?;
        let mut c = Calendar { s, socket };
        match c.begin().await {
            Ok(()) => Ok(c),
            Err(Stop::Line(e)) => Err(e),
            Err(Stop::Number(e)) => Err(Error::Protocol(format!(
                "the phone did not open its calendar: its error number is {e}"
            ))),
            Err(Stop::NotOffered) => Err(odd()),
        }
    }

    async fn begin(&mut self) -> Result<(), Stop> {
        let mut name = Vec::new();
        entry::put_name(&mut name, CALENDAR);
        self.ask(Command::Open, &name).await?;
        self.ask(Command::Between, &[SOME_DAY.to_le_bytes(); 5].concat())
            .await?;
        Ok(())
    }

    /// One request, and what the phone answered behind its error number.
    async fn ask(&mut self, c: Command, with: &[u8]) -> Result<Vec<u8>, Stop> {
        let mut b = Vec::from((with.len() as u32 + 1).to_le_bytes());
        b.push(c as u8);
        b.extend_from_slice(with);
        self.s.write(self.socket, &b)?;
        let len = self.s.read(self.socket, 4).await?;
        let len = le_u32(&len, 0).ok_or_else(odd)? as usize;
        let mut answer = self.s.read(self.socket, len).await?;
        match answer.first().ok_or_else(odd)?.cast_signed() {
            0 => Ok(answer.split_off(1)),
            e => Err(Stop::Number(i32::from(e))),
        }
    }

    /// Gives the phone `entry` with `c`; what it answered to the last block.
    async fn put(&mut self, c: Command, entry: &[u8]) -> Result<Vec<u8>, Stop> {
        let mut blocks = entry.chunks(BLOCK).peekable();
        let mut answer = Vec::new();
        while let Some(block) = blocks.next() {
            let mut b = Vec::from(block);
            b.push(u8::from(blocks.peek().is_some()));
            answer = self.ask(c, &b).await?;
        }
        Ok(answer)
    }

    /// The entry at `location`, as the phone keeps it.
    async fn get(&mut self, location: u32) -> Result<Vec<u8>, Stop> {
        let mut out = Vec::new();
        loop {
            let mut block = self.ask(Command::Get, &location.to_le_bytes()).await?;
            let more = block.pop().ok_or_else(odd)?;
            out.append(&mut block);
            if more == 0 {
                return Ok(out);
            }
            if out.len() > ENTRY_MAX {
                return Err(Stop::Line(odd()));
            }
        }
    }

    /// The number of the phone's first to-do list.
    async fn todo_list(&mut self) -> Result<u32, Stop> {
        let lists = self.ask(Command::TodoLists, &[]).await?;
        // how many there are, in one octet for fewer than 128 of them
        match lists.first() {
            Some(n) if n & 1 == 0 && *n > 0 => Ok(le_u32(&lists, 1).ok_or_else(odd)?),
            _ => Err(Stop::NotOffered),
        }
    }

    async fn step(&mut self, step: &CalendarStep) -> Result<CalendarAnswer, Stop> {
        let (command, entry) = match step {
            CalendarStep::Add { event } => (Command::Add, entry::event(event, entry::Kept::default())),
            CalendarStep::AddTodo { todo } => {
                let list = self.todo_list().await?;
                (Command::Add, entry::todo(todo, entry::Kept::default(), list))
            }
            CalendarStep::Change { event } => {
                let old = self.get(event.location).await?;
                let kept = entry::Kept::of(&old).ok_or_else(odd)?;
                (Command::Change, entry::event(event, kept))
            }
            CalendarStep::ChangeTodo { todo } => {
                let old = self.get(todo.location).await?;
                let kept = entry::Kept::of(&old).ok_or_else(odd)?;
                let list = self.todo_list().await?;
                (Command::Change, entry::todo(todo, kept, list))
            }
            CalendarStep::Delete { location } => {
                self.get(*location).await?;
                self.ask(Command::Delete, &location.to_le_bytes()).await?;
                return Ok(CalendarAnswer::Done);
            }
        };
        let answer = self.put(command, &entry.ok_or(Stop::NotOffered)?).await?;
        let location = match step {
            CalendarStep::Change { event } => event.location,
            CalendarStep::ChangeTodo { todo } => todo.location,
            _ => le_u32(&answer, 0).ok_or_else(odd)?,
        };
        Ok(CalendarAnswer::At { location })
    }

    async fn close(mut self) -> Result<(), Error> {
        let closed = self.ask(Command::Close, &[]).await;
        self.s.end(self.socket);
        match closed {
            Err(Stop::Line(e)) => Err(e),
            _ => Ok(()),
        }
    }
}
