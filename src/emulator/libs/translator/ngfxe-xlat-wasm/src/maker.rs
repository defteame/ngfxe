// SPDX-License-Identifier: MPL-2.0

//! Blocks made on a second worker (the same module instantiated again, with its own memory): the [`job`] the core's
//! worker sends, the [`Maker`] that runs the guest's front end over the copies ([`Make`]) and lowers the block once
//! ([`crate::lower::frag`]), and the [`answer`] it sends back ([`Wire::put_copied`], [`ngfxe_xlat::wire::put_made`]).
//! The core's worker then only puts lowered blocks into modules.
//!
//! Every input crosses in the job, and the maker keeps nothing between makings but a decode cache, so the second
//! worker decides only *when* an answer comes back; the machine's state does not depend on that.

use alloc::vec::Vec;
use core::marker::PhantomData;

use ngfxe_xlat::exec::Made;
use ngfxe_xlat::guest::Block as _;
use ngfxe_xlat::wire::{self, Got, In, Make, Out, Reasons, Wire};

use crate::lower::{Frag, Lowering, frag};

/// The job's version byte, raised whenever the job's bytes change.
const VERSION: u8 = 5;

/// The lowering's flags a job carries (bits 0–1).
const FLAGS: u32 = 2;

/// `l` as two bytes of flags (little-endian).
fn lowering_bits(l: Lowering) -> u16 {
    u16::from(l.log_writes) | u16::from(l.chain) << 1
}

/// The lowering two bytes of flags name.
fn lowering_of(b: u16) -> Got<Lowering> {
    if b >> FLAGS != 0 {
        return Err(wire::BAD);
    }
    Ok(Lowering {
        log_writes: b & 1 != 0,
        chain: b & 2 != 0,
    })
}

/// Appends a making's job to `out`: the executor's `lowering`, then the copies in guest `G`'s wire.
pub fn job<G: Wire>(lowering: Lowering, copied: &G::Copied, out: &mut Vec<u8>) {
    out.push(VERSION);
    out.extend_from_slice(&lowering_bits(lowering).to_le_bytes());
    G::put_copied(copied, out);
}

/// The guest tag a job's copies carry ([`ngfxe_xlat::guest::Guest::TAG`]), or `None` where the bytes are not a job of
/// this build's.
#[must_use]
pub fn guest_of(job: &[u8]) -> Option<u8> {
    match job {
        [VERSION, _, _, v, tag, ..] if *v == wire::VERSION => Some(*tag),
        _ => None,
    }
}

/// The maker's side for guest `G`, its blocks made by the guest's maker `M`.
pub struct Maker<G: Wire, M: Make<G>> {
    wire: M,
    guest: PhantomData<G>,
}

impl<G: Wire, M: Make<G> + Default> Default for Maker<G, M> {
    fn default() -> Maker<G, M> {
        Maker {
            wire: M::default(),
            guest: PhantomData,
        }
    }
}

impl<G: Wire, M: Make<G> + Default> Maker<G, M> {
    /// A maker.
    #[must_use]
    pub fn new() -> Maker<G, M> {
        Maker::default()
    }
}

impl<G: Wire, M: Make<G>> Maker<G, M> {
    /// The answer to the job `bytes` ([`job`]); an unreadable job is answered as a failure ([`wire::BAD`]).
    pub fn make(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let read = || -> Got<(Lowering, G::Copied)> {
            let (v, rest) = bytes.split_first().ok_or(wire::BAD)?;
            if *v != VERSION || rest.len() < 2 {
                return Err(wire::BAD);
            }
            let lowering = lowering_of(u16::from_le_bytes([rest[0], rest[1]]))?;
            let rest = &rest[2..];
            let (c, _) = G::get_copied(rest)?;
            Ok((lowering, c))
        };
        let (lowering, copied) = match read() {
            Ok(x) => x,
            Err(why) => {
                wire::put_made::<G>(&Made::Failed(why), &mut out);
                return out;
            }
        };
        let made = self.wire.make(&copied);
        wire::put_made::<G>(&made, &mut out);
        if let Made::Block(b, _) = &made {
            let f = frag::<G>(b.func(), lowering);
            let o = &mut Out(&mut out);
            o.bytes(&f.code);
            o.u32(f.nvars);
            o.u8(f.unit);
        }
        out
    }
}

/// Reads an answer ([`Maker::make`]): what the making came to (its reasons kept in `reasons`) and, for a block, its
/// lowered code.
///
/// # Errors
/// [`wire::BAD`] where the bytes are not an answer.
pub fn answer<G: Wire>(bytes: &[u8], reasons: &mut Reasons) -> Got<(Made<G::Block>, Option<Frag>)> {
    let (made, rest) = wire::get_made::<G>(bytes, reasons)?;
    if !matches!(made, Made::Block(..)) {
        return Ok((made, None));
    }
    let i = &mut In(rest);
    let code = i.bytes()?.to_vec();
    let nvars = i.u32()?;
    let unit = i.u8()?;
    // whether its code calls the coprocessor: its block's, which crossed whole
    #[cfg(feature = "copr")]
    let copr = match &made {
        Made::Block(b, _) => crate::lower::calls_copr::<G>(b.func()),
        _ => false,
    };
    // whether it calls the long far read, a bundle's waits and a far write: as its block's
    let (far2, waits, far_write) = match &made {
        Made::Block(b, _) => (
            crate::lower::calls_far2(b.func()),
            crate::lower::calls_waits(b.func()),
            crate::lower::calls_far_write(b.func()),
        ),
        _ => (false, false, false),
    };
    Ok((
        made,
        Some(Frag {
            code,
            nvars,
            unit,
            #[cfg(feature = "copr")]
            copr,
            far2,
            waits,
            far_write,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_xlat::guest::Guest as _;
    use ngfxe_xlat_testkit::toy::{self, Toy};

    #[test]
    fn every_lowering_crosses() {
        for b in 0u16..1 << FLAGS {
            assert_eq!(lowering_bits(lowering_of(b).expect("a lowering")), b);
        }
        assert!(lowering_of(1 << FLAGS).is_err());
    }

    /// The toy guest's makings, sent as jobs, come back the same as the direct making for every block of its scenario;
    /// a job with another guest's tag is refused.
    #[test]
    fn a_toy_making_crosses_the_maker() {
        use ngfxe_xlat_testkit::run::Identity;
        let (program, _, _) = toy::scenario();
        let m = toy::Machine::new(&program);
        let mut maker = Maker::<Toy, toy::Maker>::new();
        let mut reasons = Reasons::default();
        let mut blocks = 0;
        for k in 0..program.len() as u32 {
            let id = Identity { at: 4 * k, pc: 4 * k };
            let c = m.copies(id);
            let mut job_bytes = Vec::new();
            job::<Toy>(Lowering::default(), &c, &mut job_bytes);
            let (made, frag) = answer::<Toy>(&maker.make(&job_bytes), &mut reasons).expect("an answer");
            let direct = toy::Maker.make(&c);
            assert!(wire::same::<Toy>(&made, &direct), "{k}: {made:?} against {direct:?}");
            if let Made::Block(b, _) = &made {
                let f = frag.expect("a block's code lowered");
                assert_eq!(f, crate::lower::frag::<Toy>(&b.func, Lowering::default()));
                blocks += 1;
            }
        }
        assert!(blocks > 10, "{blocks} blocks");
        // another guest's job: refused (the job's version, its lowering's two bytes, the wire's version, the tag)
        let mut job_bytes = Vec::new();
        job::<Toy>(
            Lowering::default(),
            &m.copies(Identity { at: 0, pc: 0 }),
            &mut job_bytes,
        );
        assert_eq!(job_bytes[4], Toy::TAG.id);
        assert_eq!(guest_of(&job_bytes), Some(Toy::TAG.id));
        assert_eq!(guest_of(&job_bytes[..4]), None);
        job_bytes[4] = 1;
        assert_eq!(guest_of(&job_bytes), Some(1));
        let (made, _) = answer::<Toy>(&maker.make(&job_bytes), &mut reasons).expect("an answer");
        assert!(matches!(made, Made::Failed(wire::BAD)), "{made:?}");
    }

    #[test]
    fn a_job_the_codec_cannot_read_is_a_failure() {
        let mut m = Maker::<Toy, toy::Maker>::new();
        let mut reasons = Reasons::default();
        for bad in [
            &[][..],
            &[VERSION][..],
            &[VERSION, 0, 0, 9, 9][..],
            &[7, 0, 0][..],
            &[VERSION, 0, 9][..],
        ] {
            let (made, frag) = answer::<Toy>(&m.make(bad), &mut reasons).expect("an answer");
            assert!(matches!(made, Made::Failed(wire::BAD)), "{made:?}");
            assert!(frag.is_none());
        }
    }
}
