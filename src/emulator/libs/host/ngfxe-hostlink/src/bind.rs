// SPDX-License-Identifier: MPL-2.0

//! A listening port that is this program's alone.
//!
//! Some systems let two programs listen on one port: one on every address, the other on 127.0.0.1, which then takes the
//! first one's local clients. [`listen`] first makes sure that no program has the port on either, so a PC tool never
//! reaches another program and the phone never takes another program's clients.
//!
//! - Windows allows it, and lets a third program join later: the port is also asked for exclusively.
//! - macOS allows it by its rules for a socket that may use an address again, which every server's is. Not tried there:
//!   the test stands in for such a system.
//! - Linux refuses such a pair itself.

#![cfg_attr(windows, allow(unsafe_code))] // repo-policy.toml [unsafe]: SO_EXCLUSIVEADDRUSE

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};

/// Listens on `addr` (port 0: a free one).
///
/// # Errors
///
/// The host's refusal; [`taken`] tells a port another program has.
pub fn listen(addr: SocketAddrV4) -> io::Result<TcpListener> {
    let s = alone(addr, imp::bound)?;
    s.listen(128)?;
    Ok(s.into())
}

/// `addr` as `bind` gives it, where no program has its port, neither on every address nor on 127.0.0.1.
fn alone<T>(addr: SocketAddrV4, bind: impl Fn(SocketAddrV4) -> io::Result<T>) -> io::Result<T> {
    if addr.port() != 0 {
        let other = if addr.ip().is_unspecified() {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        // refused while another program has it there; let go at once
        drop(bind(SocketAddrV4::new(other, addr.port()))?);
    }
    bind(addr)
}

/// Whether [`listen`] failed because the port is not to be had: another program has it, or Windows keeps it for itself
/// (its reserved ranges are refused as "access denied").
#[must_use]
pub fn taken(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied | io::ErrorKind::AddrNotAvailable
    )
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::net::SocketAddrV4;
    use std::os::windows::io::AsRawSocket as _;

    use socket2::{Domain, Protocol, Socket, Type};
    use windows_sys::Win32::Networking::WinSock::{SO_EXCLUSIVEADDRUSE, SOCKET, SOL_SOCKET, setsockopt};

    /// A socket bound to `addr` that no other may share, not listening yet.
    pub(super) fn bound(addr: SocketAddrV4) -> io::Result<Socket> {
        let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        let on: i32 = 1;
        // SAFETY: the socket is open for as long as `s` lives, and the option is an `i32` the call only reads, its
        // length given.
        let r = unsafe {
            setsockopt(
                s.as_raw_socket() as SOCKET,
                SOL_SOCKET,
                SO_EXCLUSIVEADDRUSE,
                core::ptr::from_ref(&on).cast::<u8>(),
                size_of::<i32>() as i32,
            )
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        s.bind(&addr.into())?;
        Ok(s)
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::net::SocketAddrV4;

    use socket2::{Domain, Protocol, Socket, Type};

    /// A socket bound to `addr`, not listening yet: as std's listener is, at once after another that had clients.
    pub(super) fn bound(addr: SocketAddrV4) -> io::Result<Socket> {
        let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        s.set_reuse_address(true)?;
        s.bind(&addr.into())?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpStream;

    use super::*;

    #[test]
    fn a_port_another_socket_has_on_any_address_is_refused() {
        for ip in [Ipv4Addr::LOCALHOST, Ipv4Addr::UNSPECIFIED] {
            // as another program binds it: the system's own listener
            let other = TcpListener::bind((ip, 0)).expect("a port");
            let port = other.local_addr().expect("its address").port();
            for mine in [Ipv4Addr::LOCALHOST, Ipv4Addr::UNSPECIFIED] {
                let e = listen(SocketAddrV4::new(mine, port)).expect_err("taken");
                assert!(taken(&e), "{mine} beside {ip}: {e}");
            }
            drop(other);
            let mine = listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).expect("free again");
            assert!(
                listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).is_err(),
                "and ours is ours"
            );
            drop(mine);
        }
    }

    /// A system that lets every address and 127.0.0.1 be two programs' on one port, and refuses only the same address
    /// twice: a port is still had alone or not at all.
    #[test]
    fn a_port_is_not_shared_where_the_system_would_allow_it() {
        const EVERY: Ipv4Addr = Ipv4Addr::UNSPECIFIED;
        const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;
        for other in [EVERY, HERE] {
            let bind = |a: SocketAddrV4| {
                if (*a.ip(), a.port()) == (other, 6000) {
                    return Err(io::Error::from(io::ErrorKind::AddrInUse));
                }
                Ok(a)
            };
            for mine in [EVERY, HERE] {
                let e = alone(SocketAddrV4::new(mine, 6000), bind).expect_err("another program has it");
                assert!(taken(&e), "{mine} beside {other}");
                assert!(alone(SocketAddrV4::new(mine, 6001), bind).is_ok());
            }
        }
    }

    /// A phone's restart closes its port and listens there again at once, with a tool still connected.
    #[test]
    fn a_port_is_to_be_had_again_at_once() {
        let first = listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let addr = first.local_addr().expect("its address");
        let client = TcpStream::connect(addr).expect("a tool");
        let (served, _) = first.accept().expect("taken");
        drop((first, served));
        let port = addr.port();
        listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).expect("again at once");
        drop(client);
    }
}
