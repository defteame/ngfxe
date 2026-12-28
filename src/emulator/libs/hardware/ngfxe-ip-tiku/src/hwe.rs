// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's hardware extensions for image and video on TIKU's die: TI's coprocessor beside the C55x core that its
//! `copr()` instructions drive (SPRU098; the core's side is `ngfxe_cpu_c55x::copr`). The OMAP1510's DSP has the same
//! three \[C: SPRS197D §3.13\] and takes this model. Three extensions, chosen by the code's bits 7-5 (SPRU098 Figures
//! 2-2, 3-4, 4-8) \[C\]:
//!
//! | Bits 7-5 | Extension | Module |
//! |---|---|---|
//! | `000` | the pixel interpolation | [`pi`] |
//! | `001` | the DCT/IDCT | [`dct`] |
//! | `010` | the motion estimation | [`me`] |
//!
//! A code no extension takes, and any code of the others, executes as a no-operation: no accumulator written \[R:
//! EP 0 992 895 A1\]. Which codes each extension takes is what the A-DSP's code uses, each module says.
//!
//! TI never published the extensions' arithmetic past their formulas: the per-pixel sums of the motion estimation and
//! the pixel interpolation are US 6,930,689's \[R\], the transforms' arithmetic is chosen to meet H.263's accuracy
//! requirement (IEEE 1180) \[S\], and the registers and their timing are inferred from how the A-DSP's code uses them
//! \[S\]. So a recording's pixel values may differ slightly from a real phone's (the known-limitations row
//! `ngfxe-ip-tiku::hwe`).

pub mod dct;
pub mod me;
pub mod pi;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// The extensions' known-limitations row: their arithmetic and timing are this model's, not TI's.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[Fidelity {
    device: "hwe",
    rung: Rung::L1,
    target: Rung::L2,
}];

/// What an operation reads: SPRU098's data flows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flow {
    /// `ACy = copr(k8, ACx, Xmem, Ymem)`.
    Xy,
    /// `ACx, ACy = copr(k8, ACx, ACy, Xmem, Ymem, Cmem)`.
    Dual,
    /// `ACy = copr(k8, ACx, ACy)`: no memory read.
    Acc,
    /// `ACy = copr(k8, ACx, dbl(Lmem))`.
    Long,
}

/// One operation as the core hands it over: the code, its data flow, ACx and ACy as the instruction began (40 bits),
/// and the words read (`Xmem`, `Ymem`, `Cmem`, or a long word's most and least significant halves).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Op {
    /// The 8-bit code.
    pub code: u8,
    /// Its data flow.
    pub flow: Flow,
    /// ACx.
    pub acx: u64,
    /// ACy.
    pub acy: u64,
    /// The words read.
    pub mem: [u16; 3],
}

/// What an operation writes: ACx (the motion estimation's only) and ACy, 40 bits each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Out {
    /// ACx's new value.
    pub acx: Option<u64>,
    /// ACy's new value.
    pub acy: Option<u64>,
}

/// An accumulator's 40-bit pattern holding two 16-bit words, `hi` in bits 31-16 and `lo` in bits 15-0, bit 31
/// extended into the guard bits as a load of a long word extends it \[S: the long stores take bits 31-0, so the guard
/// bits are never seen\].
#[must_use]
pub const fn pair(hi: u16, lo: u16) -> u64 {
    let v = (hi as u32) << 16 | lo as u32;
    (v as i32 as i64 as u64) & 0xFF_FFFF_FFFF
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.adsp.hwe` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("hwe", STATE_VERSION);

/// The three extensions, and what they did. Its fields are its section's, in order.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Hwe {
    /// The DCT/IDCT.
    #[state]
    pub dct: dct::Dct,
    /// The motion estimation.
    #[state]
    pub me: me::Me,
    /// The pixel interpolation.
    #[state]
    pub pi: pi::Pi,
    /// The operations run.
    #[state]
    pub n_ops: u64,
    /// The no-operations: codes no extension takes, and arrangements outside the data flows.
    #[state]
    pub n_nops: u64,
}

impl Hwe {
    /// The extensions at their reset.
    #[must_use]
    pub fn new() -> Hwe {
        Hwe::default()
    }

    /// Runs `op`. A code no extension takes writes nothing.
    pub fn run(&mut self, op: &Op) -> Out {
        self.n_ops = self.n_ops.wrapping_add(1);
        let out = match op.code >> 5 {
            0b000 => self.pi.run(op),
            0b001 => self.dct.run(op),
            0b010 => self.me.run(op),
            _ => None,
        };
        out.unwrap_or_else(|| {
            self.n_nops = self.n_nops.wrapping_add(1);
            Out::default()
        })
    }

    /// An arrangement outside the data flows: a no-operation, counted.
    pub fn nop(&mut self) {
        self.n_ops = self.n_ops.wrapping_add(1);
        self.n_nops = self.n_nops.wrapping_add(1);
    }

    /// The reset: every register cleared, the counts kept \[S\].
    pub fn reset_state(&mut self) {
        self.dct = dct::Dct::default();
        self.me = me::Me::default();
        self.pi = pi::Pi::default();
    }
}
