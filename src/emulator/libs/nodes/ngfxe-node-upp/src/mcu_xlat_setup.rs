// SPDX-License-Identifier: MPL-2.0

//! The MCU translator's switch and setup, defined in every build so that callers compile without the translator.

/// How the MCU's code runs; a run-time switch, never state. A build without the translator refuses all but
/// [`McuXlatMode::Off`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McuXlatMode {
    /// The interpreter alone.
    Off,
    /// Translated blocks wherever they may run.
    On,
    /// The lockstep: every run is checked against the interpreter at its end and at each hop.
    Check,
}

/// How the translator makes its blocks ([`UppNode::set_mcu_xlat_with`](crate::UppNode::set_mcu_xlat_with)). The
/// machine's state must not depend on when a block is ready.
///
/// The default is the translator's values (`crate::mcu_xlat`'s `Default`), or every lever zero in a build without it.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(mcu_xlat), derive(Default))]
pub struct McuXlatSetup {
    /// The meetings of a key before its block is made (1,024 as built).
    pub hot: u32,
    /// Natively, make and compile blocks on the machine's thread, each ready at once (the browser always does).
    pub here: bool,
    /// Natively, the clock the executor's compiles read at start and end; a test's clock may hold each compile there.
    pub clock: Option<fn() -> core::time::Duration>,
    /// The IR's clean-up on each block made.
    pub clean: bool,
    /// The clean-up's width rules; `None`: the executor's (`Caps::widths`: on in the browser only).
    pub widths: Option<bool>,
    /// Remake, with the missing page, a block made off-thread whose copies lack one
    /// (`ngfxe_xlat_arm::dispatch::DispatchOptions::rounds`; off as built).
    pub rounds: bool,
    /// Natively, Cranelift's `opt_level` and `regalloc` for the blocks (`ngfxe_xlat_native::NativeOptions`); `None` as
    /// built: no optimisation passes, the executor's allocator.
    pub cranelift: (Option<&'static str>, Option<&'static str>),
    /// Runs go past the quiet device phases `crate::phases` predicts (on as built; needs `UppNode::set_quiet_phases`
    /// on too).
    pub phases: bool,
    /// Natively, where the blocks' code lies (`ngfxe_xlat_native::CodeArena`: `"sealed"`, `"packed"`, `"off"`); `None`:
    /// the executor's.
    pub arena: Option<&'static str>,
    /// The static branches the blocks follow (`ngfxe_xlat_arm::front::FrontOptions::follow`; every one as built).
    pub follow: u8,
    /// A block made on the machine's thread ends at another block's entry
    /// (`ngfxe_xlat_arm::dispatch::DispatchOptions::split`).
    pub split: bool,
    /// Resume points: a key inside a live block's code enters it there
    /// (`ngfxe_xlat_arm::dispatch::DispatchOptions::resumes`; on as built, measured 5–15 % fewer process instructions).
    pub resumes: bool,
    /// A key whose runs average fewer steps than this is left to the interpreter for a while
    /// (`ngfxe_xlat_arm::dispatch::DispatchOptions::decline`; a run that leaves at its first instruction makes none).
    /// 0: never.
    pub decline: u16,
    /// In the browser (`ngfxe_xlat_wasm::exec::WasmOptions`), a block waiting for its module goes to the interpreter,
    /// not the safe executor (`Waiting::Interpret`).
    pub wasm_interpret_waiting: bool,
    /// In the browser, the blocks a module holds (`batch`; `None`: the executor's).
    pub wasm_batch: Option<u32>,
    /// In the browser, a waiting block's entries before its module compiles however small (`flush_after`; `None`: the
    /// executor's).
    pub wasm_flush_after: Option<u32>,
    /// In the browser, the entries before the hot blocks are regrouped (`regroup_after`, 0 never; `None`: the
    /// executor's).
    pub wasm_regroup_after: Option<u64>,
    /// The step the translator starts at; before it everything is interpreted, as a boot's first seconds run their
    /// code once. A machine restored past it starts at once. 0: the first step.
    pub start: u64,
    /// Offer a run only at a head (on as built): a jump's target, the plain batch's first step, a step after the
    /// virtual MCU or a lead, and the two after a translated run. Off: at every plain step's top
    /// ([`UppNode::set_mcu_xlat_heads`](crate::UppNode::set_mcu_xlat_heads)).
    pub heads: bool,
}
