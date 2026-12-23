// SPDX-License-Identifier: MPL-2.0

//! The translator's block maker on a second browser worker (`mcu-xlat-wasm`): the module, instantiated again in a worker
//! beside the core's, makes the blocks the core's executor hands it as jobs. Without the TI915T's here every making
//! would come back lost, and its code stay the interpreter's. Its unit tests build it natively too.

use alloc::vec::Vec;

use ngfxe_xlat::guest::Guest;
use ngfxe_xlat_arm::ti915t::Ti915t;

/// The maker: the MCU's blocks. It touches no machine.
#[derive(Default)]
pub struct XlatMaker {
    mcu: ngfxe_xlat_wasm::maker::Maker<Ti915t, ngfxe_xlat_arm::wire::Maker>,
}

impl XlatMaker {
    /// Whether `job` is the TI915T's, by its tag.
    #[must_use]
    pub fn takes(job: &[u8]) -> bool {
        ngfxe_xlat_wasm::maker::guest_of(job) == Some(Ti915t::TAG.id)
    }

    /// The answer to `job` (`ngfxe_xlat_wasm::maker::Maker::make`).
    pub fn make(&mut self, job: &[u8]) -> Vec<u8> {
        self.mcu.make(job)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use ngfxe_xlat::exec::Made;
    use ngfxe_xlat::wire::Reasons;
    use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copied, Copier, Copies, page_as};
    use ngfxe_xlat_arm::front::{FrontOptions, Src, Window};
    use ngfxe_xlat_arm::guests::ArmGuest;
    use ngfxe_xlat_arm::ti925t::guest::Ti925t;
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
}
