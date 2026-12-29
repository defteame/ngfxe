// SPDX-License-Identifier: MPL-2.0

//! The guests' wire, the ARM7TDMI's and the TI925Ts': a making's copies and a block as bytes and back, with the guest's tag,
//! for the browser's second worker; and [`Maker`], the guests' maker there.
//!
//! **A making and a block cross whole**, so the block made there is the one the dispatcher's own job makes (literals
//! are read from the copied pages, [`Src::literal`]). The struct
//! literals in [`Wire::get_copied`] and [`Wire::get_block`] fail to compile until an added field crosses. The only
//! field left out is the exits' diagnostic source line (`ExitSite::why` comes back `None`). Resume points must cross:
//! without them the keys inside a block made away turn hot and are made again (5.5–9.8 times the code, measured).

use alloc::vec::Vec;

use ngfxe_xlat::exec::Made;
use ngfxe_xlat::wire::{
    BAD, Got, In, Make, Out, Reasons, Wire, check_header, get_code, get_counts, get_spans, header, put_code,
    put_counts, put_spans,
};

use crate::cached::Cached;
use crate::copies::{CODE_PAGE, CodePage, Copied, Copies, OK_WORDS};
use crate::front::{Block, FrontOptions, ResumeSite, Window};
use crate::guest::{Arm7, NF};
use crate::ti915t::Ti915t;
use crate::ti925t::guest::Ti925t;

#[cfg(doc)]
use crate::front::Src;

/// The guest's maker (`ngfxe_xlat::wire::Make`): [`Copied::make`] over the wire, keeping nothing between makings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Maker;

impl Make<Arm7> for Maker {
    fn make(&mut self, c: &Copied) -> Made<Block> {
        c.make()
    }
}

impl Make<Ti915t> for Maker {
    fn make(&mut self, c: &Copied<Ti915t>) -> Made<Block> {
        c.make()
    }
}

impl Make<Ti925t> for Maker {
    fn make(&mut self, c: &Copied<Ti925t>) -> Made<Block> {
        c.make()
    }
}

impl Make<Cached> for Maker {
    fn make(&mut self, c: &Copied<Cached>) -> Made<Block> {
        c.make()
    }
}

/// The wire of an ARM guest (`$g`, `$nf` its fields): both share the copies' and the block's shapes, and differ in their
/// tag, their fields and their code's byte order, which the copies keep as bytes.
macro_rules! arm_wire {
    ($g:ty, $nf:expr) => {
        impl Wire for $g {
            fn put_copied(c: &Copied<$g>, out: &mut Vec<u8>) {
                let o = &mut Out(out);
                header::<$g>(o);
                o.u32(c.pc);
                o.bool(c.thumb);
                let FrontOptions {
                    journal,
                    clean,
                    widths,
                    follow,
                    split,
                    resumes,
                } = c.opts;
                for f in [journal, clean, widths, split, resumes] {
                    o.bool(f);
                }
                o.u8(follow);
                o.bool(c.rounds);
                let (windows, pages, lists) = c.copies.parts();
                o.list(windows, |o, w| {
                    o.u32(w.base);
                    o.u32(w.end);
                    o.0.extend_from_slice(&w.ws);
                });
                o.list(pages, |o, p| {
                    o.u32(p.base);
                    o.bytes(&p.bytes);
                    for w in &p.ok {
                        o.0.extend_from_slice(&w.to_le_bytes());
                    }
                });
                for l in lists {
                    o.list(l, |o, k| o.u32(*k));
                }
            }

            fn get_copied(bytes: &[u8]) -> Got<(Copied<$g>, &[u8])> {
                let i = &mut In(bytes);
                check_header::<$g>(i)?;
                let pc = i.u32()?;
                let thumb = i.bool()?;
                let [journal, clean, widths, split, resumes] = [i.bool()?, i.bool()?, i.bool()?, i.bool()?, i.bool()?];
                let opts = FrontOptions {
                    journal,
                    clean,
                    widths,
                    follow: i.u8()?,
                    split,
                    resumes,
                };
                let rounds = i.bool()?;
                let windows = i.list(|i| {
                    Ok(Window {
                        base: i.u32()?,
                        end: i.u32()?,
                        ws: [i.u8()?, i.u8()?, i.u8()?, i.u8()?],
                    })
                })?;
                let pages = i.list(|i| {
                    let base = i.u32()?;
                    let b = i.bytes()?;
                    if base % CODE_PAGE != 0 || b.len() != CODE_PAGE as usize {
                        return Err(BAD);
                    }
                    let mut ok = [0u64; OK_WORDS];
                    for w in &mut ok {
                        let mut le = [0u8; 8];
                        for x in &mut le {
                            *x = i.u8()?;
                        }
                        *w = u64::from_le_bytes(le);
                    }
                    Ok(CodePage {
                        base,
                        bytes: b.into(),
                        ok,
                    })
                })?;
                let lists = [i.list(In::u32)?, i.list(In::u32)?, i.list(In::u32)?];
                let c = Copied {
                    pc,
                    thumb,
                    opts,
                    rounds,
                    copies: Copies::<$g>::of_parts(windows, pages, lists),
                };
                Ok((c, i.0))
            }

            fn put_block(o: &mut Out<'_>, b: &Block) {
                put_code(o, &b.func, &b.exits);
                o.u32(b.pc);
                o.u32(u32::from(b.thumb));
                o.u32(b.len);
                put_spans(o, &b.spans);
                o.list(&b.flips, |o, &f| o.u32(u32::from(f)));
                o.list(&b.dyns, |o, &d| o.u32(u32::from(d)));
                o.str(b.why);
                o.list(&b.resumes, |o, r| {
                    o.u32(r.pc);
                    o.u16(r.entry);
                    put_counts(o, &r.counts);
                });
            }

            fn get_block(i: &mut In<'_>, reasons: &mut Reasons) -> Got<Block> {
                let (func, exits) = get_code(i, $nf)?;
                let (pc, thumb, len) = (i.u32()?, i.u32()? != 0, i.u32()?);
                let spans = get_spans(i)?;
                let flips = i.list(|i| Ok(i.u32()? as u16))?;
                let dyns = i.list(|i| Ok(i.u32()? as u16))?;
                let why = reasons.get(core::str::from_utf8(i.bytes()?).map_err(|_| BAD)?);
                let resumes = i.list(|i| {
                    Ok(ResumeSite {
                        pc: i.u32()?,
                        entry: i.u16()?,
                        counts: get_counts(i)?,
                    })
                })?;
                Ok(Block {
                    func,
                    exits,
                    pc,
                    thumb,
                    len,
                    spans,
                    flips,
                    dyns,
                    why,
                    resumes,
                })
            }

            fn same_block(a: &Block, b: &Block) -> bool {
                a.func == b.func
                    && ngfxe_xlat::wire::same_exits(&a.exits, &b.exits)
                    && (a.pc, a.thumb, a.len) == (b.pc, b.thumb, b.len)
                    && a.spans == b.spans
                    && a.flips == b.flips
                    && a.dyns == b.dyns
                    && a.why == b.why
                    && a.resumes == b.resumes
            }
        }
    };
}

arm_wire!(Arm7, NF);
arm_wire!(Ti915t, crate::ti925t::guest::NF);
arm_wire!(Ti925t, crate::ti925t::guest::NF);
arm_wire!(Cached, crate::ti925t::guest::NF);

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_xlat::exec::Made;
    use ngfxe_xlat::wire::{self, In, Make, Out, Reasons, Wire};

    use super::Maker;
    use crate::cached::Cached;
    use crate::copies::{Copied, Copies};
    use crate::front::tests::{Code, thumb_code};
    use crate::front::{Block, FrontOptions, Window, make, make_with};
    use crate::guest::Arm7;
    use crate::guests::ArmGuest;
    use crate::ti915t::Ti915t;
    use crate::ti925t::guest::Ti925t;

    /// A block crosses the wire whole.
    #[test]
    fn a_block_crosses_the_wire_whole() {
        // MOVS r0, #1; ADDS r0, #2; BX r14
        let c: Code = thumb_code(0x1000, &[0x2001, 0x3002, 0x4770]);
        let b = make(&c, 0x1000, true, false).expect("a block");
        assert!(!b.dyns.is_empty(), "BX is a computed exit");
        let mut bytes = Vec::new();
        Arm7::put_block(&mut Out(&mut bytes), &b);
        let back: Block = Arm7::get_block(&mut In(&bytes), &mut Reasons::default()).expect("back");
        assert!(Arm7::same_block(&b, &back));
    }

    /// The tests' image: Thumb code at 0x1000 (a literal load, a branch over its literal, a loop, a call, two returns,
    /// an instruction not seen yet, a stop) and ARM code at 0x2_0000 in a window of its own, other wait states (a
    /// literal load, a return).
    fn image() -> Code {
        let mut c = thumb_code(
            0x1000,
            &[
                0x2001, 0x4901, 0x1840, 0xE001, 0x1234, 0x5678, 0x3801, 0xD1FD, 0xF000, 0xF802, 0x4770, 0x46C0, 0x3002,
                0x4770,
            ],
        );
        for (k, w) in [0xE3A0_0001u32, 0xE280_0002, 0xE59F_1000, 0xE12F_FF1E, 0xDEAD_BEEF]
            .iter()
            .enumerate()
        {
            c.lay(0x2_0000 + 4 * k as u32, &w.to_be_bytes());
        }
        c.windows.push(Window {
            base: 0x2_0000,
            end: 0x3_0000,
            ws: [2, 3, 4, 6],
        });
        c.not_ok.push(0x101A);
        c.stops.push((0x1018, true));
        c
    }

    /// `c` through the wire and back, the bytes left unchanged.
    fn crossed(c: &Copied) -> Copied {
        let mut bytes = Vec::new();
        Arm7::put_copied(c, &mut bytes);
        bytes.extend_from_slice(&[7, 7]);
        let (back, rest) = Arm7::get_copied(&bytes).expect("copies back");
        assert_eq!(rest, &[7, 7], "the bytes after the copies");
        back
    }

    /// A making's copies cross whole; every truncation and another guest's tag are refused.
    #[test]
    fn a_making_s_copies_cross_whole() {
        let c = image();
        let mut copies = Copies::take(&c, 0x1000);
        copies.add(&c, &[0x2_0000]);
        copies.set_entries(alloc::vec![0x100D, 0x2_0000]);
        copies.set_far(alloc::vec![0x2_0008, 0x1002]);
        let m = Copied {
            pc: 0x1004,
            thumb: true,
            opts: FrontOptions {
                journal: true,
                clean: false,
                widths: false,
                follow: 1,
                split: true,
                resumes: true,
            },
            rounds: true,
            copies,
        };
        let back = crossed(&m);
        assert_eq!(
            (back.pc, back.thumb, back.opts, back.rounds),
            (m.pc, m.thumb, m.opts, m.rounds)
        );
        let (w0, p0, l0) = m.copies.parts();
        let (w1, p1, l1) = back.copies.parts();
        assert_eq!((w0, l0), (w1, l1));
        assert!(w0.len() == 2 && !l0[0].is_empty() && l0[1].len() == 2 && l0[2] == [0x1002, 0x2_0008]);
        assert!(p0.len() == 2 && p0.len() == p1.len());
        for (a, b) in p0.iter().zip(p1) {
            assert_eq!((a.base, &a.bytes, a.ok), (b.base, &b.bytes, b.ok));
        }
        assert!(
            p0.iter().any(|p| p.ok.iter().any(|&w| w != u64::MAX)),
            "a halfword not seen crosses"
        );
        let mut bytes = Vec::new();
        Arm7::put_copied(&m, &mut bytes);
        for n in 0..bytes.len() {
            assert!(
                Arm7::get_copied(&bytes[..n]).is_err(),
                "{n} of {} bytes read as copies",
                bytes.len()
            );
        }
        bytes[1] = 1;
        assert!(Arm7::get_copied(&bytes).is_err(), "another guest's copies");
    }

    /// A block made on the second worker is the one the machine's thread makes: at every key of the image, in both
    /// states and under several options, the same block, hash or refusal comes back.
    #[test]
    fn a_block_made_from_crossed_copies_is_the_machine_s() {
        let c = image();
        let ways = [
            FrontOptions::default(),
            FrontOptions {
                resumes: true,
                widths: false,
                ..FrontOptions::default()
            },
            FrontOptions {
                journal: true,
                follow: 0,
                ..FrontOptions::default()
            },
            FrontOptions {
                clean: false,
                follow: 1,
                resumes: true,
                ..FrontOptions::default()
            },
        ];
        let keys = (0x1000..0x101C)
            .step_by(2)
            .map(|pc| (pc, true))
            .chain((0x1000..0x101C).step_by(4).map(|pc| (pc, false)))
            .chain((0x2_0000..0x2_0014).step_by(4).map(|pc| (pc, false)));
        let mut reasons = Reasons::default();
        let (mut blocks, mut resumed, mut refused) = (0, 0, 0);
        for (pc, thumb) in keys {
            for opts in ways {
                let direct: Made<Block> = match make_with(&c, pc, thumb, &opts) {
                    Ok(b) => {
                        let h = <Copies>::hash(&b.spans, &c);
                        Made::Block(alloc::boxed::Box::new(b), h)
                    }
                    Err(why) => Made::Failed(why),
                };
                let mut copies = Copies::take(&c, pc);
                let away = loop {
                    let m = Copied {
                        pc,
                        thumb,
                        opts,
                        rounds: true,
                        copies: copies.clone(),
                    };
                    let mut answer = Vec::new();
                    wire::put_made::<Arm7>(&Make::<Arm7>::make(&mut Maker, &crossed(&m)), &mut answer);
                    let (made, rest) = wire::get_made::<Arm7>(&answer, &mut reasons).expect("an answer");
                    assert!(rest.is_empty());
                    match made {
                        Made::More(a) => copies.add(&c, &a),
                        m => break m,
                    }
                };
                assert!(
                    wire::same::<Arm7>(&away, &direct),
                    "{pc:#x} {thumb} {opts:?}: {away:?} against {direct:?}"
                );
                match &away {
                    Made::Block(b, _) => {
                        blocks += 1;
                        resumed += usize::from(!b.resumes.is_empty());
                    }
                    _ => refused += 1,
                }
            }
        }
        assert!(
            blocks > 40 && resumed > 10 && refused > 0,
            "{blocks} blocks, {resumed} with resume points, {refused} refused"
        );
    }

    /// A block's resume points cross, and every truncation is refused.
    #[test]
    fn a_block_s_resume_points_cross() {
        // MOVS r0, #1; ADDS r0, #2; LDR r1, [r0]; ADDS r1, #3; BX r14
        let c: Code = thumb_code(0x1000, &[0x2001, 0x3002, 0x6801, 0x3103, 0x4770]);
        let opts = FrontOptions {
            resumes: true,
            ..FrontOptions::default()
        };
        let b = make_with(&c, 0x1000, true, &opts).expect("a block");
        assert!(b.resumes.len() >= 3, "{:?}", b.resumes);
        assert!(b.resumes.iter().any(|r| r.counts.iter().any(|&x| x != 0)));
        let mut bytes = Vec::new();
        Arm7::put_block(&mut Out(&mut bytes), &b);
        let back: Block = Arm7::get_block(&mut In(&bytes), &mut Reasons::default()).expect("back");
        assert_eq!(back.resumes, b.resumes);
        assert!(Arm7::same_block(&b, &back));
        // a block without them is another
        let mut bare = back.clone();
        bare.resumes.clear();
        assert!(!Arm7::same_block(&b, &bare));
        for n in 0..bytes.len() {
            assert!(
                Arm7::get_block(&mut In(&bytes[..n]), &mut Reasons::default()).is_err(),
                "{n} of {} bytes read as a block",
                bytes.len()
            );
        }
    }

    /// The makings of `G`, a little-endian guest, cross as the ARM7TDMI's, under their own tag: from the halfwords `ops`
    /// at 0x1000, the block made from crossed copies is the one the same copies make at home, and the ARM7TDMI's side
    /// refuses the guest's copies. The blocks made.
    fn crosses<G: ArmGuest + Wire>(ops: &[u16], thumb: bool) -> usize
    where
        Maker: Make<G>,
    {
        let mut c = thumb_code(0x1000, &[]);
        for (k, op) in ops.iter().enumerate() {
            c.lay(0x1000 + 2 * k as u32, &op.to_le_bytes());
        }
        let mut reasons = Reasons::default();
        let mut blocks = 0;
        let end = 0x1000 + 2 * ops.len() as u32;
        for pc in (0x1000..end).step_by(if thumb { 2 } else { 4 }) {
            let mut copies = Copies::<G>::take(&c, pc);
            let (home, away) = loop {
                let m = Copied::<G> {
                    pc,
                    thumb,
                    opts: FrontOptions::default(),
                    rounds: true,
                    copies: copies.clone(),
                };
                let mut bytes = Vec::new();
                G::put_copied(&m, &mut bytes);
                assert!(
                    Arm7::get_copied(&bytes).is_err(),
                    "the ARM7TDMI's side took the {}'s copies",
                    G::TAG.name
                );
                let (back, rest) = G::get_copied(&bytes).expect("copies back");
                assert!(rest.is_empty());
                let mut answer = Vec::new();
                wire::put_made::<G>(&Make::<G>::make(&mut Maker, &back), &mut answer);
                let (away, _) = wire::get_made::<G>(&answer, &mut reasons).expect("an answer");
                match away {
                    Made::More(a) => copies.add(&c, &a),
                    away => break (m.make(), away),
                }
            };
            assert!(wire::same::<G>(&home, &away), "{pc:#x}: {away:?} against {home:?}");
            blocks += usize::from(matches!(away, Made::Block(..)));
        }
        blocks
    }

    #[test]
    fn the_little_endian_guests_makings_cross_as_the_arm7tdmi_s() {
        let thumb = [
            0x2001u16, 0x4901, 0x1840, 0xE001, 0x1234, 0x5678, 0x3801, 0xD1FD, 0xF000, 0xF802, 0x4770, 0x46C0, 0x3002,
            0x4770,
        ];
        // MRS r0, CPSR; ORR r0, r0, #0xC0; MSR CPSR_c, r0; MCR p15, 0, r1, c7, c10, 4; BX r14
        let arm = [0xE10Fu16, 0xE380, 0xE121, 0xEE07, 0xE12F]
            .into_iter()
            .zip([0x0000u16, 0x00C0, 0xF000, 0x1F9A, 0xFF1E])
            .flat_map(|(hi, lo)| [lo, hi])
            .collect::<Vec<_>>();
        let blocks = [crosses::<Ti925t>(&thumb, true), crosses::<Ti915t>(&thumb, true)];
        assert!(blocks[0] > 5 && blocks[0] == blocks[1], "{blocks:?} blocks");
        // the status forms are the TI915T's alone
        let blocks = [crosses::<Ti925t>(&arm, false), crosses::<Ti915t>(&arm, false)];
        assert_eq!(blocks, [2, 5]);
        // with the caches' time, the status forms are translated and the cache operation is not
        assert!(crosses::<Cached>(&thumb, true) > 5);
        assert_eq!(crosses::<Cached>(&arm, false), 4);
    }
}
