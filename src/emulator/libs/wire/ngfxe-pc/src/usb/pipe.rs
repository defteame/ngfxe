// SPDX-License-Identifier: MPL-2.0

//! A function's two bulk endpoints as a plain way of bytes ([`Pair`]): what OBEX and the modem's commands run over.
//!
//! What is sent is a transfer, which ends with a packet that isn't full \[C:doc: USB 2.0, 5.8.3\]: one that fills its
//! last packet has an empty one behind it. Each message of OBEX or Phonet is a transfer of its own. The modem's bytes are
//! a stream: more of them that wait go on in the empty one's place.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_usb::cable::{DATA_MAX, Pipe, Request};

use super::descriptor::{Endpoint, Function};
use super::host::{ADDRESS, Host, Phone, done};
use crate::error::Error;
use crate::io::{Io, Line};

/// The pair, open.
#[derive(Debug)]
pub struct Pair {
    host: Host,
    to_phone: Pipe,
    from_phone: Pipe,
    /// The bytes that wait for their turn: the messages, or the stream in one piece. One with none left is its empty
    /// packet.
    queue: VecDeque<Vec<u8>>,
    /// Those of the request under way.
    under_way: Option<usize>,
    /// What is sent is a message each time.
    messages: bool,
    /// The phone has been asked for its next bytes.
    asked: bool,
}

const fn pipe(e: Endpoint) -> Pipe {
    Pipe {
        address: ADDRESS,
        endpoint: e.address,
        packet: if e.packet == 0 || e.packet > 64 {
            64
        } else {
            e.packet as u8
        },
        interval: 0,
    }
}

impl Pair {
    /// Opens `f`'s pair on the phone `p`, both ways at their start: a function with a setting at rest goes through it, so
    /// that the phone's program begins anew.
    ///
    /// # Errors
    ///
    /// The phone refused the setting, or went.
    pub async fn open(mut host: Host, p: &Phone, f: &Function) -> Result<Pair, Error> {
        let (to_phone, from_phone) = (pipe(f.to_phone), pipe(f.from_phone));
        if let Some(rest) = f.rest {
            host.set_interface(p, f.data, rest, &[]).await?;
            host.set_interface(p, f.data, f.setting, &[to_phone, from_phone])
                .await?;
        }
        Ok(Pair {
            host,
            to_phone,
            from_phone,
            queue: VecDeque::new(),
            under_way: None,
            messages: false,
            asked: false,
        })
    }

    /// The pair for a program that reads messages: each [`Line::send`] is one, a transfer of its own.
    #[must_use]
    pub const fn of_messages(mut self) -> Pair {
        self.messages = true;
        self
    }

    /// Closes it, `f` at rest again, and gives the port back.
    ///
    /// # Errors
    ///
    /// The phone refused the setting, or went.
    pub async fn close(mut self, p: &Phone, f: &Function) -> Result<Host, Error> {
        for p in [self.to_phone, self.from_phone] {
            self.host.ask(&Request::Cancel {
                address: p.address,
                endpoint: p.endpoint,
                afresh: false,
            });
        }
        if let Some(rest) = f.rest {
            self.host.set_interface(p, f.data, rest, &[]).await?;
        }
        Ok(self.host)
    }

    /// The next requests, where none is under way.
    fn next(&mut self) {
        if self.under_way.is_none()
            && let Some(first) = self.queue.front_mut()
        {
            let n = first.len().min(DATA_MAX);
            self.host.ask(&Request::Out {
                pipe: self.to_phone,
                data: &first[..n],
            });
            first.drain(..n);
            let full = n > 0 && n.is_multiple_of(self.to_phone.packet.into());
            if first.is_empty() && !full {
                self.queue.pop_front();
            }
            self.under_way = Some(n);
        }
        if !self.asked {
            self.asked = true;
            self.host.ask(&Request::In {
                pipe: self.from_phone,
                most: DATA_MAX as u16,
            });
        }
    }
}

impl Line for Pair {
    fn io(&self) -> &Io {
        self.host.io()
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        match self.queue.back_mut() {
            _ if bytes.is_empty() => {}
            Some(last) if !self.messages => last.extend_from_slice(bytes),
            _ => self.queue.push_back(bytes.to_vec()),
        }
        self.next();
        Ok(())
    }

    async fn receive(&mut self, until: Duration) -> Result<Vec<u8>, Error> {
        let (to, from) = (self.to_phone.endpoint, self.from_phone.endpoint);
        loop {
            self.next();
            let end = self
                .host
                .until(until, |h| h.end_of(from).or_else(|| h.end_of(to)))
                .await?;
            match end {
                None => return Ok(Vec::new()),
                Some(e) if e.endpoint == to => {
                    self.under_way = None;
                    done(&e, "take data")?;
                }
                Some(e) => {
                    self.asked = false;
                    done(&e, "give data")?;
                    if !e.data.is_empty() {
                        return Ok(e.data);
                    }
                }
            }
        }
    }

    fn waiting(&self) -> usize {
        self.queue.iter().map(Vec::len).sum::<usize>() + self.under_way.unwrap_or(0)
    }
}
