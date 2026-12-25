// SPDX-License-Identifier: MPL-2.0

//! A byte stream to one of the phone's services over infrared, for a PC tool that speaks Phonet, OBEX or a modem's
//! commands and has no infrared of its own (`ngfxe irda gateway`).
//!
//! The phone takes one message in a Tiny TP packet: of two Phonet messages in one, it answers the first alone \[C:run\]
//! (RM-37 04.40). So the stream's bytes are cut at the messages' own lengths ([`Framing`]), whatever pieces the tool
//! writes. A serial line has no messages: its bytes go as they come, in packets of [`serial`].

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use super::lmp::{LM_CONNECT, LM_DISC, TTP_CONNECT};
use super::{Error, Event, Peer, serial, timed_out};
use crate::io::secs;

/// The longest message a tool may announce: past a Phonet message's and OBEX's own limit is no message.
const MESSAGE_MAX: usize = 65_535;

/// How a service's messages say their length.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Framing {
    /// Phonet: the media, the two devices, the resource, then the length of the rest, two octets.
    Phonet,
    /// OBEX: the operation, then the whole packet's length, two octets.
    Obex,
    /// A serial line, the phone's modem behind it: no messages, any bytes.
    Serial,
}

impl Framing {
    /// The classes the phone's IAS may name the service by, in the order they are asked for.
    #[must_use]
    pub const fn classes(self) -> &'static [&'static str] {
        match self {
            Framing::Phonet => &["Nokia:PhoNet"],
            Framing::Obex => &["OBEX", "OBEX:IrXfer"],
            Framing::Serial => &[serial::CLASS],
        }
    }

    /// The length of the message `b` starts with; `None` while its length is not there yet. A serial line's is all of
    /// `b`.
    ///
    /// # Errors
    /// The stream is not this service's: a message shorter than its own head.
    pub fn message(self, b: &[u8]) -> Result<Option<usize>, Error> {
        let two = |at: usize| b.get(at..at + 2).map(|l| usize::from(l[0]) << 8 | usize::from(l[1]));
        let n = match self {
            Framing::Phonet => two(4).map(|n| n + 6),
            Framing::Obex => two(1),
            Framing::Serial => return Ok((!b.is_empty()).then_some(b.len())),
        };
        match n {
            Some(n) if !(3..=MESSAGE_MAX + 6).contains(&n) => Err(Error::Protocol(String::from(
                "the tool sent what is no message of the service",
            ))),
            n => Ok(n),
        }
    }
}

/// An open stream.
#[derive(Debug)]
pub struct Stream {
    lsap: u8,
    peer: u8,
    framing: Framing,
    /// The start of a message whose rest the tool has not sent yet.
    held: Vec<u8>,
}

impl Stream {
    /// Opens the service of `framing` on the connected link `p`, the PC's end at `lsap`.
    ///
    /// # Errors
    /// [`Error::Timeout`] when the phone names no such service, or does not connect it; the air's.
    pub async fn open(p: &mut Peer, lsap: u8, framing: Framing) -> Result<Stream, Error> {
        let Some(peer) = super::session::service(p, framing.classes()).await? else {
            return Err(timed_out("the phone offers no such service over infrared"));
        };
        p.new_conn(lsap, peer, true).recv_credit = 14;
        p.send_ctrl(peer, lsap, LM_CONNECT, 0, &TTP_CONNECT);
        p.pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                Ok(p.conn(lsap).is_some_and(|c| c.up))
            },
            secs(30.0),
        )
        .await?;
        if framing == Framing::Serial {
            p.ttp_send(lsap, &serial::opening())?;
        }
        Ok(Stream {
            lsap,
            peer,
            framing,
            held: Vec::new(),
        })
    }

    /// Sends the tool's bytes: each whole message in a packet of its own, the rest held.
    ///
    /// # Errors
    /// The bytes are no messages of the service; the air's.
    pub fn send(&mut self, p: &mut Peer, bytes: &[u8]) -> Result<(), Error> {
        self.held.extend_from_slice(bytes);
        while let Some(n) = self.framing.message(&self.held)?
            && self.held.len() >= n
        {
            let m: Vec<u8> = self.held.drain(..n).collect();
            if self.framing == Framing::Serial {
                // every packet on the air has its own parameters' length: IrLMP's two octets, Tiny TP's, then it
                for part in m.chunks(p.max_i.saturating_sub(4).max(1)) {
                    p.ttp_send(self.lsap, &serial::packet(part))?;
                }
            } else {
                p.ttp_send(self.lsap, &m)?;
            }
        }
        Ok(())
    }

    /// Runs the link for up to `time`, or until the phone has said something: its bytes, and whether it closed the
    /// service.
    ///
    /// # Errors
    /// The air's.
    pub async fn pump(&mut self, p: &mut Peer, time: Duration) -> Result<(Vec<u8>, bool), Error> {
        let (mut got, mut gone) = (Vec::new(), false);
        let (lsap, framing) = (self.lsap, self.framing);
        let r = p
            .pump(
                &mut |p: &mut Peer| {
                    p.lmp_take()?;
                    p.events.retain(|e| match e {
                        Event::Data(l, d) if *l == lsap => {
                            got.extend_from_slice(if framing == Framing::Serial { serial::data(d) } else { d });
                            false
                        }
                        Event::Disconnected(l) if *l == lsap => {
                            gone = true;
                            false
                        }
                        _ => true,
                    });
                    p.flush(lsap);
                    Ok(!got.is_empty() || gone)
                },
                time,
            )
            .await;
        match r {
            Ok(()) | Err(Error::Timeout(_)) => Ok((got, gone)),
            Err(e) => Err(e),
        }
    }

    /// Closes the service; the link stays up for the next one.
    ///
    /// # Errors
    /// The air's.
    pub async fn close(self, p: &mut Peer) -> Result<(), Error> {
        p.send_ctrl(self.peer, self.lsap, LM_DISC, 0x01, &[]);
        match p
            .pump(
                &mut |p: &mut Peer| {
                    p.lmp_take()?;
                    Ok(p.tx_idle())
                },
                secs(5.0),
            )
            .await
        {
            Ok(()) | Err(Error::Timeout(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::rc::Rc;
    use alloc::vec;
    use core::cell::RefCell;

    use super::super::Options;
    use super::super::lap::Slots;
    use super::super::lmp::{IAS_GETVALUEBYCLASS, IAS_LSAP, LM_CONNECT_CNF, OUR_CLIENT_LSAP, ias_int, pdu};
    use super::*;
    use crate::io::{Io, Task};

    /// Where the test's phone keeps its serial line.
    const LINE: u8 = 0x07;

    /// The phone's end: a station whose IAS names a serial line. It keeps each packet that comes on the line and
    /// answers the ones with bytes, its own wires' state before the answer.
    async fn phone(mut p: Peer, heard: Rc<RefCell<Vec<Vec<u8>>>>) -> Result<(), Error> {
        assert!(p.answer_discovery(secs(60.0)).await?, "nobody looked for the phone");
        assert!(p.accept_connection(secs(60.0)).await?, "nobody connected");
        p.pump(
            &mut |p: &mut Peer| {
                for d in core::mem::take(&mut p.rxq) {
                    if d[0] == 0x80 | LINE && d[2] == LM_CONNECT {
                        let c = p.new_conn(LINE, d[1], true);
                        (c.up, c.send_credit, c.recv_credit) = (true, i64::from(d[4] & 0x7F), 14);
                        p.send_ctrl(d[1], LINE, LM_CONNECT_CNF, 0, &TTP_CONNECT);
                    } else if d[0] == IAS_LSAP && d[2] == 0x80 | IAS_GETVALUEBYCLASS {
                        assert_eq!(&d[4..4 + usize::from(d[3])], serial::CLASS.as_bytes());
                        let mut a = vec![d[2], 0, 0, 1, 0, 0];
                        a.extend(ias_int(u32::from(LINE)));
                        p.queue(pdu(d[1], IAS_LSAP, &a, false));
                    } else {
                        p.rxq.push_back(d);
                        p.lmp_take()?;
                    }
                }
                for e in core::mem::take(&mut p.events) {
                    if let Event::Data(LINE, d) = e {
                        if !serial::data(&d).is_empty() {
                            p.ttp_send(LINE, b"\x03\x21\x01\xB0OK\r\n")?;
                        }
                        heard.borrow_mut().push(d);
                    }
                }
                Ok(!p.connected)
            },
            secs(60.0),
        )
        .await
    }

    /// The computer's end: finds the phone, opens its line, sends `bytes` and waits for as many answers.
    async fn computer(mut p: Peer, bytes: Vec<u8>, answers: usize) -> Result<Vec<u8>, Error> {
        assert!(p.discover(secs(10.0), Slots::One).await?, "no phone");
        assert!(p.connect(secs(10.0)).await?, "no connection");
        let mut s = Stream::open(&mut p, OUR_CLIENT_LSAP + 1, Framing::Serial).await?;
        s.send(&mut p, &bytes)?;
        let mut got = Vec::new();
        while got.len() < 4 * answers {
            let (b, gone) = s.pump(&mut p, secs(5.0)).await?;
            assert!(!gone && !b.is_empty(), "the phone went quiet after {got:02X?}");
            got.extend(b);
        }
        s.close(&mut p).await?;
        p.disconnect().await?;
        Ok(got)
    }

    #[test]
    fn a_serial_line_carries_bytes_behind_their_parameters() {
        let station = |seed| {
            let io = Io::new(Duration::ZERO);
            let opts = Options {
                seed,
                log: None,
                raw: false,
            };
            (io.clone(), Peer::new(io, opts))
        };
        let ((a, pc), (b, ph)) = (station(1), station(2));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let bytes: Vec<u8> = (0..3000u32).map(|i| (i * 7 + i / 256) as u8).collect();
        let mut pc = Task::new(computer(pc, bytes.clone(), 2));
        let mut ph = Task::new(phone(ph, Rc::clone(&heard)));
        let (mut now, mut got, mut over) = (Duration::ZERO, None, None);
        while got.is_none() {
            assert!(now < secs(120.0), "it never ends");
            a.tick(now);
            b.tick(now);
            got = pc.poll(&a);
            if over.is_none() {
                over = ph.poll(&b);
            }
            let (to_phone, to_pc) = (a.output(), b.output());
            if !to_phone.is_empty() {
                b.input(now, &to_phone);
            }
            if !to_pc.is_empty() {
                a.input(now, &to_pc);
            }
            if to_phone.is_empty() && to_pc.is_empty() {
                let next = [a.deadline(), b.deadline()].into_iter().flatten().min();
                now = next.unwrap_or(now).max(now + Duration::from_millis(1));
            }
        }
        assert_eq!(
            got,
            Some(Ok(b"OK\r\nOK\r\n".to_vec())),
            "without the phone's parameters"
        );
        let heard = heard.borrow();
        assert_eq!(heard[0], serial::opening(), "what line it is comes first");
        // a frame's 2,048 bytes less IrLMP's two, Tiny TP's one and the length of the parameters
        assert_eq!(heard[1..].iter().map(Vec::len).collect::<Vec<_>>(), [2045, 957]);
        assert!(
            heard[1..].iter().all(|p| p[0] == 0),
            "each packet says it has no parameters"
        );
        let line: Vec<u8> = heard[1..].iter().flat_map(|p| serial::data(p)).copied().collect();
        assert_eq!(line, bytes);
    }

    #[test]
    fn a_stream_is_cut_at_its_messages() {
        let phonet = [0x14, 0x00, 0x0C, 0x1B, 0x00, 0x03, 1, 2, 3];
        for n in 0..6 {
            assert_eq!(Framing::Phonet.message(&phonet[..n]), Ok(None), "{n}");
        }
        assert_eq!(Framing::Phonet.message(&phonet), Ok(Some(9)));
        let obex = [0x80, 0x00, 0x07, 0x10, 0x00, 0x04, 0x00];
        assert_eq!(Framing::Obex.message(&obex[..2]), Ok(None));
        assert_eq!(Framing::Obex.message(&obex), Ok(Some(7)));
        assert!(
            Framing::Obex.message(&[0x80, 0x00, 0x02]).is_err(),
            "shorter than its head"
        );
        assert_eq!(Framing::Serial.message(b""), Ok(None));
        assert_eq!(Framing::Serial.message(b"AT"), Ok(Some(2)), "no messages to wait for");
    }
}
