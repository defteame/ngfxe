// SPDX-License-Identifier: MPL-2.0

//! The translators' block maker on a second browser worker (`xlat-wasm`; `docs/architecture/apps.md`): the module, instantiated
//! again in a worker beside the core's, makes the blocks the core's executors hand it as jobs. Its unit tests build it natively
//! too.

use alloc::vec::Vec;

use ngfxe_xlat_c55x::C55x;

use crate::fabric::Fab;

/// The DSPs' internal RAM as the translator has it (`crate::dsp_xlat`).
type DspRam = ngfxe_xlat_c55x::frame::Ram80K;

/// The maker: the blocks the core's executors hand it, the DSPs' and, with `mcu-xlat-wasm`, the MCU's, each job to its guest's maker
/// by its tag (`ngfxe_xlat_wasm::maker::guest_of`). It touches no machine. Its unit tests build it natively too.
#[derive(Default)]
pub struct XlatMaker {
    dsp: ngfxe_xlat_wasm::maker::Maker<C55x<DspRam>, ngfxe_xlat_c55x::wire::Maker<Fab>>,
    #[cfg(feature = "mcu-xlat-wasm")]
    mcu: ngfxe_xlat_wasm::maker::Maker<ngfxe_xlat_arm::ti925t::guest::Ti925t, ngfxe_xlat_arm::wire::Maker>,
}

impl XlatMaker {
    /// Whether `job` is one of this node's guests' (the DSPs' geometry, or the TI925T's), by its tag.
    #[must_use]
    pub fn takes(job: &[u8]) -> bool {
        use ngfxe_xlat::guest::Guest;
        let tag = ngfxe_xlat_wasm::maker::guest_of(job);
        tag == Some(C55x::<DspRam>::TAG.id) || tag == Some(ngfxe_xlat_arm::ti925t::guest::Ti925t::TAG.id)
    }

    /// The answer to `job`, made by its guest's maker (`ngfxe_xlat_wasm::maker::Maker::make`).
    pub fn make(&mut self, job: &[u8]) -> Vec<u8> {
        #[cfg(feature = "mcu-xlat-wasm")]
        if ngfxe_xlat_wasm::maker::guest_of(job)
            == Some(<ngfxe_xlat_arm::ti925t::guest::Ti925t as ngfxe_xlat::guest::Guest>::TAG.id)
        {
            return self.mcu.make(job);
        }
        self.dsp.make(job)
    }
}

/// The maker's routing: a DSP's job gets the DSP maker's answer byte for byte; a TI925T's job goes to the ARM guests' maker
/// with `mcu-xlat-wasm`; the UPP's guests' jobs are not this node's.
#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_cpu_c55x::PageModel;
    use ngfxe_cpu_c55x::regs::Regs;
    use ngfxe_xlat::exec::Made;
    use ngfxe_xlat::wire::Reasons;
    use ngfxe_xlat_c55x::C55x;
    use ngfxe_xlat_c55x::wire::{BundleCopy, Copied};
    use ngfxe_xlat_wasm::lower::Lowering;
    use ngfxe_xlat_wasm::maker::{Maker, answer, job};

    use super::{DspRam, Fab, XlatMaker};

    /// A DSP's job at 0x2000: four `NOP`s as the machine's decode copies them.
    fn dsp_job<R: ngfxe_xlat_c55x::frame::Geometry>() -> Vec<u8> {
        let mut snap = Regs::zero();
        snap.pc = 0x2000;
        let c = Copied {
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

    #[test]
    fn a_dsp_job_is_answered_as_the_dsp_s_maker_answers_it() {
        let mut both = XlatMaker::default();
        let mut dsp = Maker::<C55x<DspRam>, ngfxe_xlat_c55x::wire::Maker<Fab>>::new();
        let j = dsp_job::<DspRam>();
        assert!(XlatMaker::takes(&j));
        let a = both.make(&j);
        assert_eq!(a, dsp.make(&j), "the DSP's maker's answer, byte for byte");
        assert!(matches!(
            answer::<C55x<DspRam>>(&a, &mut Reasons::default()),
            Ok((Made::Block(..), _))
        ));
        // the UPP's DSP (64 K words) is another geometry, and not this node's
        assert!(!XlatMaker::takes(&dsp_job::<ngfxe_xlat_c55x::frame::Ram64K>()));
        assert!(!XlatMaker::takes(&[]));
    }
}
