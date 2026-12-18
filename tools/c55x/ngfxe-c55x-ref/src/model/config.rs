// SPDX-License-Identifier: MPL-2.0

//! The reference's configuration: the page model, the decoder's knobs, and a knob wherever the sources leave a
//! choice the reference must make (each default tagged, each alternative a documented behaviour).

use crate::decode::DecodeKnobs;
use crate::shared::PageModel;

/// The execution knobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Knobs {
    /// The pre-2.2 INTM window: nonzero (default 5 \[S\]) before revision 2.2, 0 for revision 2.2 and later. SPRU371F
    /// §2.10.2.8: "the INTM bit is updated in the execute phase of the pipeline", so before revision 2.2 "an interrupt
    /// can be taken in between any of the 5 instructions following the INTM set instruction"; "in CPU cores with
    /// revisions 2.2 or newer, no interrupt is taken after the INTM set instruction" \[C\]. The five are the packets
    /// between the decode, where an interrupt is taken, and the execute phase (Figure 1-7) \[D\], so acceptance reads
    /// the INTM the packet five back found ([`crate::shared::MachineState::intm_lag`]): a set leaves five boundaries
    /// open, and **a clear none before the sixth, under both readings** \[D: the cause stands in both; revision 2.2's
    /// protection names the set\] — the firmware's pad of six NOPs between a clear and a set after the light idle's
    /// `idle` (A 06.34 `0x01F5A4`-`0x01F5B4`) and its `BCLR INTM; IDLE` with nothing between, race-free only so
    /// \[C:fw\]. The Lead3 firmware pads its critical sections for the set \[D\]. The interrupt-wait loops (A 04.08
    /// `0x01F585`: `BCLR INTM; ADD #1, *(#79A2h); BSET INTM; RPT #8; NOP`, until a flag an interrupt handler sets) open
    /// two boundaries, the clear's and the add's values reaching acceptance before the set's. The lag keeps every value
    /// in flight: one that restarted at the set would shut those loops (the trace replay).
    pub intm_window: u8,
    /// The MMRs appear at word offsets 0x00-0x5F of every main data page (US 6,658,578 §1.5.12: "mapped in each of
    /// the 128 Main Data Pages" \[R\]) rather than in page 0 only (SPRU371F §3.1 \[C\]). Default: on under `Lead3Mdp`,
    /// off under `Rev2`.
    pub mmr_every_page: bool,
    /// A reserved condition code (Table 6-2 p. 6-17..6-18: `110 0111`, `110 11xx`, `111 0111`) evaluates true (US
    /// 6,658,578 Table 61 note: "if the condition code is undefined, the conditional instruction assumes the
    /// condition is true" \[R\]) instead of stopping. Default: on under `Lead3Mdp`, off (stop) under `Rev2`.
    pub reserved_cond_true: bool,
    /// After a hardware reset every interrupt stays disabled until software has written both SP and SSP (SPRU371F
    /// §5.1 note 2, §5.5.1 note 2 \[C\]). Default on.
    pub stack_init_gate: bool,
    /// When a `while (cond && (RPTC < k8)) repeat` ends on a false condition, the iteration that tested false still
    /// performs its stores to memory ("the store-to-memory instruction is only disabled one cycle after the
    /// condition is evaluated to be false", SPRU375G p. 5-358 \[C\]). Default on.
    pub rptcc_exit_store: bool,
    /// When that happens, the iterations already past the address phase behind the failing one (CSR of them, at most
    /// 4) keep their address-phase work — the pointer modifications CSR lets software rewind with `repeat(CSR)`
    /// ("they may have modified the pointer registers", SPRU375G p. 5-357 \[C\]; that CSR counts exactly those is
    /// read from p. 5-358's table \[S\]). Off: only the failing iteration's. Default on.
    pub rptcc_lookahead: bool,
    /// `idle` idles the CPU only when the idle configuration register (ICR, I/O port 0001h) selects its domain, bit 0,
    /// and the core goes on otherwise: `L3-IDLE-ICR0` (the firmware executes IDLE with ICR = 0 and no interrupt
    /// enabled, and the code after it runs \[D\]; the register's default `IdleIcrZero::Continue`) and the firmware's
    /// other IDLEs -- after clearing ICR's bits 0 and 4 it goes on at once to code that restores ICR, and it sets bits
    /// 0-4 before the IDLE that waits on the idle handshake \[D, found by the core's P unit\] -- with bit 0 as TI's CPU
    /// domain \[S\] (not "ICR = 0" alone: ICR 0020h does not idle either). Off: `idle` always waits (the manuals: it
    /// "forces the program being executed to wait until an interrupt or a reset occurs", SPRU375G p. 5-171). Default:
    /// on under `Lead3Mdp`, off under `Rev2`.
    pub idle_icr_cpu_bit: bool,
    /// MPNMC after a hardware reset ("may be dependent on the state of predefined pins", SPRU371F §2.10.4.7).
    /// Default 0 \[S\].
    pub mpnmc_reset: bool,
    /// Under `Lead3Mdp`, the reset vector's bits 29-28 `10` select the dual 16-bit stack with **fast** return (the
    /// return address in RETA and CFCT) rather than the slow one: the die's own reading, as the core reads it on a die
    /// whose bus answers `VectorReturn::Fast` (the UPP2M's: its reset handler copies 16 K words over both stacks
    /// inside a call and returns \[C:fw\]). Default off, the UPP8M's reading \[S\]; a replay sets it from the die it
    /// replays.
    pub lead3_fast_return: bool,
}

/// A reference's configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The page model.
    pub model: PageModel,
    /// What decodes.
    pub decode: DecodeKnobs,
    /// How it executes where the sources leave a choice.
    pub knobs: Knobs,
    /// The mutation tests' planted defects ([`crate::fault`]; the `faults` feature only).
    #[cfg(feature = "faults")]
    pub faults: crate::fault::Faults,
}

impl Config {
    /// `model` with every default.
    #[must_use]
    pub fn new(model: PageModel) -> Self {
        let lead3 = model == PageModel::Lead3Mdp;
        Config {
            model,
            decode: DecodeKnobs::default(),
            knobs: Knobs {
                intm_window: 5,
                mmr_every_page: lead3,
                reserved_cond_true: lead3,
                stack_init_gate: true,
                rptcc_exit_store: true,
                rptcc_lookahead: true,
                idle_icr_cpu_bit: lead3,
                mpnmc_reset: false,
                lead3_fast_return: false,
            },
            #[cfg(feature = "faults")]
            faults: crate::fault::Faults::NONE,
        }
    }

    /// Whether planted defect `f` is on: always `false` without the `faults` feature, where every site compiles to its
    /// correct arm ([`crate::fault`], the mutation tests).
    #[must_use]
    #[inline(always)]
    pub fn fault(&self, f: crate::fault::Fault) -> bool {
        #[cfg(feature = "faults")]
        {
            self.faults.has(f)
        }
        #[cfg(not(feature = "faults"))]
        {
            let _ = f;
            false
        }
    }
}
