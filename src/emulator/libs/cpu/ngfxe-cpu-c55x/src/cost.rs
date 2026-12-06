// SPDX-License-Identifier: MPL-2.0

//! The cost model: cycles per instruction class, a named parameter table.
//!
//! An instruction that does not change the flow costs one cycle; a flow instruction costs what SPRU374G's cycle
//! column gives for revision 2 (the page each row cites) \[C:doc\]. The Lead3's own counts are \[U\], so the model is
//! \[S\] and every timing derived from it is \[D, cost-model-dependent\] until a real phone measures one. A parallel
//! pair costs its dearer half \[S\]; each repetition of a repeated instruction costs the instruction again \[S\].
//! Nothing inside the emulator can calibrate it: the DSP's own load report counts the cycles this table produces (FTD
//! 82.01, a consistency check).
//!
//! The memory's wait states come from the bus ([`crate::C55xBus::fetch_wait`] for program bytes,
//! [`crate::C55xBus::take_wait`] for data and port accesses) in master ticks, which the core rounds up to whole cycles
//! at its rate ([`crate::Clock::cycles_of`]).
//!
//! Not costed: conflicting memory accesses and the pipeline-protection stalls (SPRU371F §1.7), the instruction-buffer
//! refills, the 1-cycle condition latency, and the 3-cycle latency of a pointer register load before its use in the
//! address phase (SPRU374G p. 5-266). The pipeline-visible effects a sequential ISS does not reproduce are counted as
//! tripwires ([`crate::tripwire`]). Changing a row re-pins the LLE goldens.

/// An instruction's cost class, which its semantics report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum CostClass {
    /// Does not change the flow.
    Plain = 0,
    /// `B L7`, `B L16`.
    Branch = 1,
    /// `B P24`.
    BranchFar = 2,
    /// `B ACx`.
    BranchInd = 3,
    /// `BCC l4/L8/L16`, condition true.
    CondTaken = 4,
    /// `BCC P24`, condition true.
    CondTakenFar = 5,
    /// A conditional branch, call or return whose condition is false.
    CondNotTaken = 6,
    /// `CALL L16`, `CALLCC L16` true.
    Call = 7,
    /// `CALL P24`, `CALLCC P24` true.
    CallFar = 8,
    /// `CALL ACx`.
    CallInd = 9,
    /// `RET`, `RETCC` true.
    Return = 10,
    /// `RETI`.
    ReturnInt = 11,
    /// A status-bit write that flushes the pipeline (`BSET`/`BCLR` of CAFRZ, CAEN or CACLR, revision 2).
    Flush = 12,
    /// `BCC[U] L8, src RELOP K8`, the comparison true.
    CompareTaken = 13,
    /// `BCC[U] L8, src RELOP K8`, the comparison false.
    CompareNotTaken = 14,
    /// `INTR`, `TRAP`, `RESET`, and a hardware interrupt's entry.
    Interrupt = 15,
}

/// How many classes.
pub const N_CLASSES: usize = 16;

/// One row of the default table: the class, its cycles, where the number comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostRow {
    /// The class.
    pub class: CostClass,
    /// Cycles.
    pub cycles: u8,
    /// The source of the number.
    pub cite: &'static str,
}

/// The default table: SPRU374G's revision-2 cycle counts \[C:doc\], taken as the Lead3's \[S\].
pub const COST_ROWS: [CostRow; N_CLASSES] = [
    CostRow {
        class: CostClass::Plain,
        cycles: 1,
        cite: "SPRU374G: 1 cycle for every non-flow row the frame implements [S for the rest]",
    },
    CostRow {
        class: CostClass::Branch,
        cycles: 6,
        cite: "SPRU374G p. 5-85, B L7/L16",
    },
    CostRow {
        class: CostClass::BranchFar,
        cycles: 5,
        cite: "SPRU374G p. 5-85, B P24",
    },
    CostRow {
        class: CostClass::BranchInd,
        cycles: 10,
        cite: "SPRU374G p. 5-85, B ACx",
    },
    CostRow {
        class: CostClass::CondTaken,
        cycles: 6,
        cite: "SPRU374G p. 5-90, BCC true",
    },
    CostRow {
        class: CostClass::CondTakenFar,
        cycles: 5,
        cite: "SPRU374G p. 5-93, BCC P24 true",
    },
    CostRow {
        class: CostClass::CondNotTaken,
        cycles: 5,
        cite: "SPRU374G pp. 5-90, 5-129, 5-379: false",
    },
    CostRow {
        class: CostClass::Call,
        cycles: 6,
        cite: "SPRU374G p. 5-125, CALL L16; p. 5-129, CALLCC L16 true",
    },
    CostRow {
        class: CostClass::CallFar,
        cycles: 5,
        cite: "SPRU374G p. 5-125, CALL P24; p. 5-129, CALLCC P24 true",
    },
    CostRow {
        class: CostClass::CallInd,
        cycles: 10,
        cite: "SPRU374G p. 5-125, CALL ACx",
    },
    CostRow {
        class: CostClass::Return,
        cycles: 5,
        cite: "SPRU374G p. 5-377, RET; p. 5-379, RETCC true",
    },
    CostRow {
        class: CostClass::ReturnInt,
        cycles: 5,
        cite: "SPRU374G p. 5-381, RETI",
    },
    CostRow {
        class: CostClass::Flush,
        cycles: 5,
        cite: "SPRU374G p. 5-112, BSET/BCLR of CAFRZ, CAEN, CACLR",
    },
    CostRow {
        class: CostClass::CompareTaken,
        cycles: 7,
        cite: "SPRU374G p. 5-97, BCC[U] L8, src RELOP K8 true",
    },
    CostRow {
        class: CostClass::CompareNotTaken,
        cycles: 6,
        cite: "SPRU374G p. 5-97, BCC[U] L8, src RELOP K8 false",
    },
    CostRow {
        class: CostClass::Interrupt,
        cycles: 3,
        cite: "SPRU374G p. 5-157, INTR [S for TRAP, RESET and a hardware interrupt's entry, whose counts it leaves open]",
    },
];

/// Cycles per class, a parameter of the core ([`crate::Config::cost`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CostModel {
    /// Cycles, indexed by [`CostClass`].
    pub cycles: [u8; N_CLASSES],
}

impl CostModel {
    /// [`COST_ROWS`] as a model.
    pub const DEFAULT: CostModel = {
        let mut cycles = [0u8; N_CLASSES];
        let mut i = 0;
        while i < N_CLASSES {
            cycles[COST_ROWS[i].class as usize] = COST_ROWS[i].cycles;
            i += 1;
        }
        CostModel { cycles }
    };

    /// The cycles of `class`.
    #[must_use]
    pub const fn of(&self, class: CostClass) -> u32 {
        self.cycles[class as usize] as u32
    }
}

impl Default for CostModel {
    fn default() -> CostModel {
        CostModel::DEFAULT
    }
}
