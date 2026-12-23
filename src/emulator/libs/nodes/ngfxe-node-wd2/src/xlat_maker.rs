// SPDX-License-Identifier: MPL-2.0

//! The translators' block maker on a second browser worker (`xlat-wasm`): the module, instantiated again in a worker
//! beside the core's, makes the blocks the core's executors hand it as jobs. Without a guest's maker here every making
//! of its blocks would come back lost, and its code stay the interpreter's. Its unit tests build it natively too.

use alloc::vec::Vec;

use ngfxe_xlat::guest::Guest;
#[cfg(feature = "mcu-xlat-wasm")]
use ngfxe_xlat_arm::ti915t::Ti915t;
use ngfxe_xlat_c55x::C55x;

use crate::fabric::Fab;

/// The DSP's internal RAM as the translator has it (`crate::dsp_xlat`).
type DspRam = ngfxe_xlat_c55x::frame::Ram64K;

/// The maker: the DSP's blocks and, with `mcu-xlat-wasm`, the MCU's, each job to its guest's maker by its tag
/// (`ngfxe_xlat_wasm::maker::guest_of`). It touches no machine.
#[derive(Default)]
pub struct XlatMaker {
    dsp: ngfxe_xlat_wasm::maker::Maker<C55x<DspRam>, ngfxe_xlat_c55x::wire::Maker<Fab>>,
    #[cfg(feature = "mcu-xlat-wasm")]
    mcu: ngfxe_xlat_wasm::maker::Maker<Ti915t, ngfxe_xlat_arm::wire::Maker>,
}

impl XlatMaker {
    /// Whether `job` is one of this node's guests' (the DSP's geometry, or the TI915T's), by its tag.
    #[must_use]
    pub fn takes(job: &[u8]) -> bool {
        let tag = ngfxe_xlat_wasm::maker::guest_of(job);
        #[cfg(feature = "mcu-xlat-wasm")]
        if tag == Some(Ti915t::TAG.id) {
            return true;
        }
        tag == Some(C55x::<DspRam>::TAG.id)
    }

    /// The answer to `job` (`ngfxe_xlat_wasm::maker::Maker::make`).
    pub fn make(&mut self, job: &[u8]) -> Vec<u8> {
        #[cfg(feature = "mcu-xlat-wasm")]
        if ngfxe_xlat_wasm::maker::guest_of(job) == Some(Ti915t::TAG.id) {
            return self.mcu.make(job);
        }
        self.dsp.make(job)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use ngfxe_cpu_c55x::PageModel;
    use ngfxe_cpu_c55x::regs::Regs;
    use ngfxe_xlat::exec::Made;
    use ngfxe_xlat::wire::Reasons;
    use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copied, Copier, Copies, page_as};
    use ngfxe_xlat_arm::front::{FrontOptions, Src, Window};
    use ngfxe_xlat_arm::guests::ArmGuest;
    use ngfxe_xlat_arm::ti925t::guest::Ti925t;
    use ngfxe_xlat_c55x::frame::Geometry;
    use ngfxe_xlat_c55x::wire::BundleCopy;
    use ngfxe_xlat_wasm::lower::Lowering;
    use ngfxe_xlat_wasm::maker::{answer, job};

    use super::*;

    /// Thumb code at 0x1000: MOVS r0, #1; ADDS r0, #2; BX lr.
    struct Code;

    impl Src for Code {
        fn code32(&self, pc: u32) -> u32 {
            u32::from(self.code16(pc)) | u32::from(self.code16(pc + 2)) << 16
        }

        fn code16(&self, pc: u32) -> u16 {
            match pc {
                0x1000 => 0x2001,
                0x1002 => 0x3002,
                0x1004 => 0x4770,
                _ => 0,
            }
        }

        fn window(&self, pc: u32) -> Option<Window> {
            self.windows().into_iter().find(|w| w.holds(pc, 1))
        }

        fn windows(&self) -> Vec<Window> {
            vec![Window {
                base: 0,
                end: 2 * CODE_PAGE,
                ws: [0; 4],
            }]
        }

        fn ok(&self, _pc: u32) -> bool {
            true
        }

        fn literal(&self, a: u32) -> Option<u32> {
            Some(self.code32(a))
        }
    }

    impl Copier for Code {
        fn page(&self, a: u32) -> Option<CodePage> {
            page_as::<Ti915t>(self, a)
        }

        fn stops(&self) -> Vec<u32> {
            Vec::new()
        }
    }

    /// The job of the code's block for guest `G`.
    fn job_of<G: ArmGuest + ngfxe_xlat::wire::Wire>() -> Vec<u8> {
        let c = Copied::<G> {
            pc: 0x1000,
            thumb: true,
            opts: FrontOptions::default(),
            rounds: false,
            copies: Copies::take(&Code, 0x1000),
        };
        let mut out = Vec::new();
        job::<G>(Lowering::default(), &c, &mut out);
        out
    }

    /// The core's worker asks for the TI915T's blocks, so the second worker answers with one; another guest's job is not
    /// this node's.
    #[test]
    fn a_job_of_the_mcu_s_is_answered_with_its_block() {
        let j = job_of::<Ti915t>();
        assert!(XlatMaker::takes(&j));
        let a = XlatMaker::default().make(&j);
        let (made, code) = answer::<Ti915t>(&a, &mut Reasons::default()).expect("an answer");
        match made {
            Made::Block(b, _) => assert!(b.len == 3 && code.is_some(), "{b:?}"),
            m => panic!("{m:?}"),
        }
        assert!(!XlatMaker::takes(&job_of::<Ti925t>()));
        assert!(!XlatMaker::takes(&[]));
    }

    /// A DSP's job at 0x2000: four `NOP`s as the machine's decode copies them.
    fn dsp_job<R: Geometry>() -> Vec<u8> {
        let mut snap = Regs::zero();
        snap.pc = 0x2000;
        let c = ngfxe_xlat_c55x::wire::Copied {
            page: PageModel::Lead3Mdp,
            opts: ngfxe_xlat_c55x::front::FrontOptions::default(),
            snap,
            bundles: (0..4)
                .map(|k| BundleCopy {
                    pc: 0x2000 + k,
                    bytes: vec![0x20; 8],
                    fetch_wait: 0,
                    cacheable: false,
                })
                .collect(),
            copies: vec![(0x2000, vec![0x20; 12])],
            last: true,
        };
        let mut out = Vec::new();
        job::<C55x<R>>(Lowering::default(), &c, &mut out);
        out
    }

    /// The same for the DSP's blocks: without its maker here every one would come back lost. TIKU's DSPs, with more
    /// internal RAM, are not this node's.
    #[test]
    fn a_job_of_the_dsp_s_is_answered_with_its_block() {
        let j = dsp_job::<DspRam>();
        assert!(XlatMaker::takes(&j));
        let a = XlatMaker::default().make(&j);
        assert!(matches!(
            answer::<C55x<DspRam>>(&a, &mut Reasons::default()),
            Ok((Made::Block(..), Some(_)))
        ));
        assert!(!XlatMaker::takes(&dsp_job::<ngfxe_xlat_c55x::frame::Ram80K>()));
    }
}
