// SPDX-License-Identifier: MPL-2.0

//! A scripted phone's infrared: `ngfxe-pc`'s own IrDA station as its transceiver, and an OBEX server behind it that
//! answers each packet as the test says.

use std::time::Duration;

use ngfxe_pc::io::{Io, Task};
use ngfxe_pc::irda::lmp::{IAS_LSAP, LM_CONNECT, LM_DISC, OBEX_LSAP};
use ngfxe_pc::irda::{Error, Event, Options, Peer};
use ngfxe_pc::obex::ObexStream;
use ngfxe_pc::{Pc, Update};

/// Where a phone that looks at the PC's services asks from: the 6600's own port for it.
const LOOKS_AT: u8 = 0x54;

/// The phone's side: its station answers the discovery, takes the connection and hands each OBEX packet to `answer`,
/// sending back what it gives, until the PC closes the link. One that `looks` connects to the PC's own list of services
/// at the first request and lets go of it at once.
async fn phone(mut p: Peer, looks: bool, mut answer: impl FnMut(&[u8]) -> Vec<u8>) -> Result<(), Error> {
    let deadline = p.now() + Duration::from_secs(120);
    while !p.answer_discovery(deadline.saturating_sub(p.now())).await? {
        assert!(p.now() < deadline, "the PC never looked for the phone");
    }
    assert!(p.accept_connection(Duration::from_secs(60)).await?, "no SNRM");
    let mut stream = ObexStream::new();
    let mut looked = !looks;
    p.pump(
        &mut |p: &mut Peer| {
            p.lmp_take()?;
            while !p.events.is_empty() {
                let d = match p.events.remove(0) {
                    Event::Data(OBEX_LSAP, d) => d,
                    Event::Connected(LOOKS_AT) => {
                        p.send_ctrl(IAS_LSAP, LOOKS_AT, LM_DISC, 0x01, &[]);
                        continue;
                    }
                    _ => continue,
                };
                if !core::mem::replace(&mut looked, true) {
                    p.new_conn(LOOKS_AT, IAS_LSAP, false);
                    p.send_ctrl(IAS_LSAP, LOOKS_AT, LM_CONNECT, 0, &[]);
                }
                for pkt in stream.feed(&d) {
                    let a = answer(&pkt);
                    p.ttp_send(OBEX_LSAP, &a)?;
                }
            }
            Ok(!p.connected)
        },
        Duration::from_secs(120),
    )
    .await
}

/// One simulated air between the PC's engine and the phone: bytes cross at once, and the clock steps to the earlier
/// deadline. The phone `looks` at the PC's services meanwhile, or not. Returns the PC's updates.
pub(crate) fn run(pc: &mut Pc, looks: bool, answer: impl FnMut(&[u8]) -> Vec<u8> + 'static) -> Vec<Update> {
    let io = Io::new(Duration::ZERO);
    let station = Peer::new(
        io.clone(),
        Options {
            seed: 99,
            log: None,
            raw: false,
        },
    );
    let mut task = Task::new(phone(station, looks, answer));
    let mut ended = None;
    let mut now = Duration::ZERO;
    let mut ups = Vec::new();
    let limit = Duration::from_secs(600);
    loop {
        io.tick(now);
        if ended.is_none() {
            ended = task.poll(&io);
        }
        let to_phone = pc.output(now);
        let to_pc = io.output();
        if !to_phone.is_empty() {
            io.input(now, &to_phone);
            if ended.is_none() {
                ended = task.poll(&io);
            }
        }
        if !to_pc.is_empty() {
            pc.input(now, &to_pc);
        }
        pc.drain(&mut ups);
        if (!pc.busy() && !io.has_output()) || now > limit {
            return ups;
        }
        if io.has_output() || pc.has_output() {
            continue; // the same instant: more bytes to cross
        }
        let next = [pc.deadline(), if ended.is_none() { io.deadline() } else { None }]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(now + Duration::from_millis(50));
        now = next.max(now);
        pc.tick(now);
    }
}
