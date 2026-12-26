// SPDX-License-Identifier: MPL-2.0

//! `ngfxe irda gateway`: the phone's infrared for PC tools that have none. No current system has an infrared stack, but
//! Gammu (`proxyphonet`) and obexftp (`-n`) can talk to a service through a plain connection, and so can a terminal or a
//! dialler to the phone's modem. The gateway is the PC with infrared in front of the phone: it finds the phone, holds the
//! link, and gives each tool that connects to its port the service behind it.
//!
//! The link is held for as long as the gateway runs, found again when the phone lets go of it. Each command of such a
//! tool is a connection of its own, and finding the phone takes longer than the tool waits. One tool at a time; the next
//! waits in the listen queue. The ports are on 127.0.0.1 alone, and a browser's connection to one is closed before the
//! phone hears it, as on the phone's own ports.

use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use ngfxe_host::console::{Console, To};
use ngfxe_hostlink::bind;
use ngfxe_hostlink::guard::{Guard, Taken};
use ngfxe_pc_tcp::drive::drive;
use ngfxe_pc_tcp::engine::{Error, Framing, Io, OUR_CLIENT_LSAP, Options, Peer, Stream, session};
use ngfxe_pc_tcp::wire::Wire as _;

use crate::exit;

/// The port Phonet is served at when no service is named.
const PHONET_PORT: u16 = 6101;
/// How long one look for the phone lasts before the person is told again.
const LOOK: Duration = Duration::from_secs(150);
/// How long the link runs before the sockets are looked at again.
const TURN: Duration = Duration::from_millis(30);
/// How long a tool may take to take the phone's bytes.
const WRITE: Duration = Duration::from_secs(5);

/// `ngfxe irda gateway`'s arguments.
#[derive(clap::Args, Debug)]
pub(crate) struct GatewayArgs {
    /// The phone's air: `--ir-tcp`'s address, [HOST:]PORT (host 127.0.0.1)
    #[arg(long, value_name = "[HOST:]PORT")]
    tcp: String,
    /// The port for tools that speak Phonet, as Gammu's `proxyphonet` does [default: 6101 when no other service is given]
    #[arg(long, value_name = "PORT")]
    phonet: Option<u16>,
    /// The port for tools that speak OBEX, as obexftp's `-n` does (it looks for port 650)
    #[arg(long, value_name = "PORT")]
    obex: Option<u16>,
    /// The port for tools that speak to a modem (AT commands), on a phone that offers one over infrared
    #[arg(long, value_name = "PORT")]
    modem: Option<u16>,
}

/// A port, and the service behind it.
struct Port {
    framing: Framing,
    listener: TcpListener,
}

/// Listens at each port asked for.
fn listen(a: &GatewayArgs) -> Result<Vec<Port>, String> {
    let phonet = a
        .phonet
        .or((a.obex.is_none() && a.modem.is_none()).then_some(PHONET_PORT));
    let mut ports = Vec::new();
    for (framing, port) in [
        (Framing::Phonet, phonet),
        (Framing::Obex, a.obex),
        (Framing::Serial, a.modem),
    ] {
        let Some(port) = port else { continue };
        let listener = bind::listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).map_err(|e| {
            if bind::taken(&e) {
                format!("port {port} is in use by another program: give another one")
            } else {
                format!("cannot listen on 127.0.0.1:{port}: {e}")
            }
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("cannot listen on 127.0.0.1:{port}: {e}"))?;
        ports.push(Port { framing, listener });
    }
    Ok(ports)
}

/// What the gateway does, a line each as it happens.
fn say(text: &str) {
    let _ = writeln!(std::io::stderr().lock(), "ngfxe irda gateway: {text}");
}

/// The name of a service, for people.
const fn name(f: Framing) -> &'static str {
    match f {
        Framing::Phonet => "Phonet",
        Framing::Obex => "OBEX",
        Framing::Serial => "modem",
    }
}

/// One tool's connection, its bytes and the phone's crossing until either closes.
async fn relay(p: &mut Peer, tool: &mut TcpStream, framing: Framing, lsap: u8) -> Result<(), Error> {
    let mut guard = Guard::default();
    let mut service: Option<Stream> = None;
    let (mut up, mut down) = (0usize, 0usize);
    let mut buf = vec![0u8; 4096];
    let _ = tool.set_nonblocking(true);
    let why = loop {
        match tool.read(&mut buf) {
            Ok(0) => break "the tool left",
            Ok(n) => match guard.take(&buf[..n]) {
                Taken::Held => {}
                Taken::Refused => {
                    say("closed a connection: not a PC tool (a browser's connection)");
                    return Ok(());
                }
                Taken::Pass(b) => {
                    // the phone is asked for the service once a tool has spoken
                    if service.is_none() {
                        service = Some(Stream::open(p, lsap, framing).await?);
                    }
                    if let Some(s) = service.as_mut() {
                        up += b.len();
                        s.send(p, &b)?;
                    }
                }
            },
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => break "the tool left",
        }
        if !p.connected {
            return Ok(());
        }
        let Some(s) = service.as_mut() else {
            idle(p).await?;
            continue;
        };
        let (got, gone) = s.pump(p, TURN).await?;
        if !got.is_empty() {
            down += got.len();
            let _ = tool.set_nonblocking(false);
            let _ = tool.set_write_timeout(Some(WRITE));
            let sent = tool.write_all(&got);
            let _ = tool.set_nonblocking(true);
            if sent.is_err() {
                break "the tool left";
            }
        }
        if gone {
            break "the phone closed the service";
        }
    };
    if let Some(s) = service {
        s.close(p).await?;
        say(&format!("{why}: {up} bytes to the phone, {down} from it"));
    }
    Ok(())
}

/// Keeps the link alive for a moment.
async fn idle(p: &mut Peer) -> Result<(), Error> {
    let r = p
        .pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                p.events.clear(); // nobody's
                Ok(false)
            },
            TURN,
        )
        .await;
    match r {
        Ok(()) | Err(Error::Timeout(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Finds the phone and serves the ports over its link until the link is lost.
async fn hold(p: &mut Peer, ports: &[Port]) -> Result<(), Error> {
    let phone = loop {
        match Box::pin(session::discover(p, LOOK)).await {
            Ok(d) => break d.phone_nickname,
            Err(Error::NotFound(_)) => say(super::LOOKING),
            Err(e) => return Err(e),
        }
    };
    if !p.connect(Duration::from_secs(20)).await? {
        say("the phone was found and did not connect; looking again");
        return Ok(());
    }
    say(&format!("connected to {phone}. A tool can connect now"));
    // each tool's end of the link is its own, so nothing of the last one's is taken for it
    let mut lsap = OUR_CLIENT_LSAP + 1;
    while p.connected {
        let came = ports
            .iter()
            .find_map(|o| o.listener.accept().ok().map(|(s, from)| (o.framing, s, from)));
        let Some((framing, mut tool, from)) = came else {
            idle(p).await?;
            continue;
        };
        say(&format!("a tool connected from {from} for {}", name(framing)));
        let _ = tool.set_nodelay(true);
        match Box::pin(relay(p, &mut tool, framing, lsap)).await {
            // the tool's own fault, or a service the phone has not: the link is good
            Err(Error::Protocol(why) | Error::Timeout(why)) if p.connected => say(&why),
            r => r?,
        }
        lsap = if lsap >= 0x6E { OUR_CLIENT_LSAP + 1 } else { lsap + 1 };
    }
    say("the phone let go of the link; looking for it again");
    Ok(())
}

/// `ngfxe irda gateway`: until the process is stopped or the phone's port closes.
pub(super) fn main(a: &GatewayArgs, con: &mut Console) -> u8 {
    if ngfxe_pc_tcp::wire::split_addr(&a.tcp).is_none() {
        con.line(To::Err, &format!("ngfxe irda gateway: {}: want [HOST:]PORT", a.tcp));
        return exit::USAGE;
    }
    let ports = match listen(a) {
        Ok(p) => p,
        Err(why) => {
            con.line(To::Err, &format!("ngfxe irda gateway: {why}"));
            return exit::REJECTED;
        }
    };
    for p in &ports {
        let addr = p
            .listener
            .local_addr()
            .map_or_else(|_| String::new(), |a| a.to_string());
        con.line(To::Out, &format!("{:<7} {addr}", name(p.framing)));
    }
    con.flush();
    say(super::LOOKING);
    loop {
        let mut wire = match ngfxe_pc_tcp::irda::connect(&a.tcp) {
            Ok(w) => w,
            Err(e) => {
                say(&format!("{}: {e}", a.tcp));
                return exit::FAILURE;
            }
        };
        let t0 = Instant::now();
        let io = Io::new(wire.now());
        let mut p = Peer::new(
            io.clone(),
            Options {
                seed: super::seed(None),
                log: None,
                raw: false,
            },
        );
        let mut rx = vec![0u8; 4096];
        match drive(&mut wire, &io, &mut rx, hold(&mut p, &ports)) {
            Ok(Ok(())) => {}
            Ok(Err(Error::Closed)) | Err(_) => {
                say("the phone's infrared port closed");
                return exit::FAILURE;
            }
            Ok(Err(e)) => say(&format!("{e}; looking for the phone again")),
        }
        // a phone that refuses at once is not asked in a tight loop
        std::thread::sleep(Duration::from_secs(1).saturating_sub(t0.elapsed()));
    }
}
