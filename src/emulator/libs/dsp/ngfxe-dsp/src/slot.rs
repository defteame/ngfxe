// SPDX-License-Identifier: MPL-2.0

//! **A DSP slot**: what sits behind one DSP's interface, chosen per session and dispatched with one `match` per call;
//! generic over what each implementation is on the node that holds the slot.
//!
//! | Variant | What | The DSP's agent |
//! |---|---|---|
//! | [`DspSlot::Null`] | nothing: the interface is never serviced; the MCU's own reaction is the measurement | gated for good |
//! | [`DspSlot::Hle`] | a model of the DSP's program at its interface (`H`), a timed model of the node's device phase | gated for good (or not registered) |
//! | [`DspSlot::Replay`] | a recorded transcript driven into the interface (`R`): a regression instrument | gated for good |
//! | [`DspSlot::Lle`] | the DSP's own code on its core, the node's agent (the slot holds nothing of it: the core runs on the node's bus, which holds the slot) | runs |
//! | [`DspSlot::Shadow`] | the LLE driving, a model predicting beside it (`S`, its half: [`ShadowHalf`]) | runs |
//!
//! **The variants' order is fixed**: a node's matches on the slot compile to its discriminants, so the order above, the
//! UPP node's, stays. Nothing here knows a mailbox: [`DspSlot::kind`] and the accessors hold for any implementations.
//! The slot answers the timed model's hooks ([`MailboxModel`]) where its implementations do: the HLE and the replay
//! through the box a node holds them in, the shadow through [`ShadowHalf`]. The `Lle` arm answers none (its hold,
//! events and work arrive as nets and bus accesses).

use core::fmt;
use core::ops::{Deref, DerefMut};

use ngfxe_emu_core::{DspImpl, Leaf};
use ngfxe_emu_state::Visitor;

use crate::mdi::MdiPort;
use crate::model::MailboxModel;
use crate::null::NullDsp;
use crate::ports::{DspPorts, Wiring};

/// What sits behind a DSP's interface: `H` the model, `R` the replay, `S` the shadow's half, each as a node holds it
/// (in a box, an LLE-mode part).
pub enum DspSlot<H, R, S> {
    /// Nothing behind the interface.
    Null(NullDsp),
    /// A model of the DSP's program at its interface.
    Hle(H),
    /// A recorded transcript, replayed into the interface.
    Replay(R),
    /// The DSP's own code on its core, the node's agent.
    Lle,
    /// The DSP's own code with a model predicting beside it.
    Shadow(S),
}

impl<H, R, S> DspSlot<H, R, S> {
    /// Which implementation it is.
    #[must_use]
    pub const fn kind(&self) -> DspImpl {
        match self {
            DspSlot::Null(_) => DspImpl::Null,
            DspSlot::Hle(_) => DspImpl::Hle,
            DspSlot::Replay(_) => DspImpl::Replay,
            DspSlot::Lle => DspImpl::Lle,
            DspSlot::Shadow(_) => DspImpl::Shadow,
        }
    }

    /// The model, when the slot holds it.
    #[must_use]
    pub fn hle(&self) -> Option<&H::Target>
    where
        H: Deref,
    {
        match self {
            DspSlot::Hle(h) => Some(h),
            _ => None,
        }
    }

    /// The model, mutably, when the slot holds it.
    pub fn hle_mut(&mut self) -> Option<&mut H::Target>
    where
        H: DerefMut,
    {
        match self {
            DspSlot::Hle(h) => Some(h),
            _ => None,
        }
    }

    /// The replay, when the slot holds one.
    #[must_use]
    pub fn replay(&self) -> Option<&R::Target>
    where
        R: Deref,
    {
        match self {
            DspSlot::Replay(r) => Some(r),
            _ => None,
        }
    }

    /// The shadow's half, when the slot holds it.
    #[must_use]
    pub fn shadow(&self) -> Option<&S::Target>
    where
        S: Deref,
    {
        match self {
            DspSlot::Shadow(s) => Some(s),
            _ => None,
        }
    }

    /// The shadow's half, mutably.
    pub fn shadow_mut(&mut self) -> Option<&mut S::Target>
    where
        S: DerefMut,
    {
        match self {
            DspSlot::Shadow(s) => Some(s),
            _ => None,
        }
    }
}

impl<H, R, S> fmt::Debug for DspSlot<H, R, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DspSlot::{:?}", self.kind())
    }
}

/// **The shadow's half of a slot** (the `Shadow` arm): a model predicting beside the DSP's own code from what the
/// interface carries, its ports private. It answers the timed model's hooks for itself only: to the machine it takes
/// no write, saves no section and has no due time (neither the quiet window nor the sleep bound waits on it). It reads
/// what it predicts from through the ports a node lends the hooks.
pub trait ShadowHalf {
    /// A write of the DSP interface's register at byte offset `off`, at `now`: the predictor hears it.
    fn dspmif_write<W: Wiring + ?Sized>(&mut self, off: u32, value: u32, now: u64, p: &mut DspPorts<'_, W>);

    /// The DSP stops at `now`, the power going.
    fn silence<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>);

    /// The node's reset reaches the DSP at `now`.
    fn reset<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>);

    /// The device phase: the predictor brought to `now`.
    fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>);
}

/// The timed model's hooks, answered by the implementation the slot holds.
impl<H, R, S> MailboxModel for DspSlot<H, R, S>
where
    H: DerefMut,
    H::Target: MailboxModel,
    R: DerefMut,
    R::Target: MailboxModel,
    S: DerefMut,
    S::Target: ShadowHalf,
{
    fn kind(&self) -> DspImpl {
        DspSlot::kind(self)
    }

    fn dspmif_write<W: Wiring + ?Sized>(&mut self, off: u32, value: u32, now: u64, p: &mut DspPorts<'_, W>) -> bool {
        match self {
            DspSlot::Null(n) => n.dspmif_write(off, value, now, p),
            DspSlot::Hle(h) => h.dspmif_write(off, value, now, p),
            DspSlot::Replay(r) => r.dspmif_write(off, value, now, p),
            // the start drives the DSP's nets in LLE mode
            DspSlot::Lle => false,
            // nothing for the machine; the predictor hears it
            DspSlot::Shadow(s) => {
                ShadowHalf::dspmif_write(&mut **s, off, value, now, p);
                false
            }
        }
    }

    fn regevent(&mut self, ret: u32) {
        match self {
            DspSlot::Null(n) => n.regevent(ret),
            DspSlot::Hle(h) => h.regevent(ret),
            DspSlot::Replay(r) => r.regevent(ret),
            // the machine's sleep controller carries the DSP's RET; the predictor's own events are its own
            DspSlot::Lle | DspSlot::Shadow(_) => {}
        }
    }

    fn silence<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        match self {
            DspSlot::Null(n) => MailboxModel::silence(n, now, p),
            DspSlot::Hle(h) => MailboxModel::silence(&mut **h, now, p),
            DspSlot::Replay(r) => MailboxModel::silence(&mut **r, now, p),
            DspSlot::Lle => {}
            DspSlot::Shadow(s) => ShadowHalf::silence(&mut **s, now, p),
        }
    }

    fn reset<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        match self {
            DspSlot::Null(n) => MailboxModel::reset(n, now, p),
            DspSlot::Hle(h) => MailboxModel::reset(&mut **h, now, p),
            DspSlot::Replay(r) => MailboxModel::reset(&mut **r, now, p),
            // the node's reset reaches the core as its interface's reset pulse and hold (the agent samples them)
            DspSlot::Lle => {}
            DspSlot::Shadow(s) => ShadowHalf::reset(&mut **s, now, p),
        }
    }

    fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        match self {
            DspSlot::Null(n) => MailboxModel::tick(n, now, p),
            DspSlot::Hle(h) => MailboxModel::tick(&mut **h, now, p),
            DspSlot::Replay(r) => MailboxModel::tick(&mut **r, now, p),
            DspSlot::Lle => {}
            DspSlot::Shadow(s) => ShadowHalf::tick(&mut **s, now, p),
        }
    }

    fn tick_due<M: MdiPort + ?Sized>(&self, mdi: &M, sys_select: Option<u16>) -> u64 {
        match self {
            DspSlot::Null(n) => n.tick_due(mdi, sys_select),
            DspSlot::Hle(h) => h.tick_due(mdi, sys_select),
            DspSlot::Replay(r) => r.tick_due(mdi, sys_select),
            // the predictor's due enters neither the quiet window nor the sleep bound
            DspSlot::Lle | DspSlot::Shadow(_) => u64::MAX,
        }
    }

    fn section(&self) -> Option<Leaf> {
        match self {
            DspSlot::Null(n) => n.section(),
            DspSlot::Hle(h) => MailboxModel::section(&**h),
            DspSlot::Replay(r) => MailboxModel::section(&**r),
            // a shadow's comparisons are never state
            DspSlot::Lle | DspSlot::Shadow(_) => None,
        }
    }

    fn visit(&mut self, v: &mut dyn Visitor) {
        match self {
            DspSlot::Null(n) => MailboxModel::visit(n, v),
            DspSlot::Hle(h) => MailboxModel::visit(&mut **h, v),
            DspSlot::Replay(r) => MailboxModel::visit(&mut **r, v),
            DspSlot::Lle | DspSlot::Shadow(_) => {}
        }
    }
}
