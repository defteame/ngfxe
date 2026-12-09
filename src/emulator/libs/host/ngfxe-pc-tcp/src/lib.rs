// SPDX-License-Identifier: MPL-2.0

//! A socket shell over `ngfxe-pc`'s engines: the PC on a TCP connection with the wall clock, for `--fbus-tcp` and
//! `--ir-tcp`. This PC sits at the far end of the phone's cable and air.
//!
//! The protocols live in `ngfxe-pc`, sans-IO: driven by bytes, a clock and deadlines, so the same engines also run in
//! process on the session's guest time (`ngfxe-hostlink`'s `virtual_pc`). Here [`drive`] gives them a socket and the
//! wall clock.
//!
//! The peers keep the real tools' protocols and sequences, byte for byte: every byte on the wire, every timeout and
//! retry, the pass/fail semantics. The results are `ngfxe-pc`'s data (`serde`), so `ngfxe fbus --json` and
//! `ngfxe irda --json` print them and the host-link trials (`tests/tests/hostlink_*.rs`) judge them. gnokii and Gammu
//! themselves run in their Docker kit (`tools/xtask/docker/phonetools/`, `cargo xtask phonetools`).

pub mod drive;
/// The infrared PC itself, for a program that holds the link and drives it in its own way (`ngfxe irda gateway`).
pub mod engine {
    pub use ngfxe_pc::io::Io;
    pub use ngfxe_pc::irda::lmp::OUR_CLIENT_LSAP;
    pub use ngfxe_pc::irda::stream::{Framing, Stream};
    pub use ngfxe_pc::irda::{Error, Options, Peer, session};
}
pub mod fbus;
pub mod irda;
pub mod wire;
