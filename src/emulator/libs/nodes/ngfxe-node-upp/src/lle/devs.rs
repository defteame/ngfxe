// SPDX-License-Identifier: MPL-2.0

//! LLE mode's own blocks ([`LleDevs`]).

use super::*;

/// The megacell's latch pages ([`LATCH_PAGES`]) at their reset. A separate function, so [`LleDevs::new`]'s frame holds
/// the three ~560-byte pages once (`clippy::large_stack_frames`).
fn latch_pages(dsp: MasterId) -> [Page; 3] {
    let [p0, _, p2, p3] = Page::all(dsp);
    [p0, p2, p3]
}

impl LleDevs {
    /// The blocks at their reset for DSP master `dsp`: the state machines over the API RAM `ram` in the program's
    /// `layout`; TESTIF when `testif`; the interrupt logic raising when `raise`; the MFI on the CTSI's clocks
    /// `(machine_hz, sys_hz)` with transmit lead `tx_lead`; the receive delay line when the RF die names a delay
    /// (`rx_delay`, machine ticks); the cell's air `cell` when the network is on; and the
    /// megacell DMA's local port as the die's DSP maps it (`dma_map`: RH-20's UPP8M v3 around the API RAM, RM-37's v2.2
    /// from `0x8000`).
    #[must_use]
    #[allow(
        clippy::too_many_arguments,
        reason = "the blocks' wiring from the node's build, each a fact of its own"
    )]
    pub fn new(
        dsp: MasterId,
        ram: &[u8],
        layout: ngfxe_mdi::Layout,
        testif: bool,
        raise: bool,
        clocks: (u64, u64),
        tx_lead: u64,
        rx_delay: Option<u64>,
        rf: LleRf,
        cell: Option<Box<CellAir>>,
        dma_map: ngfxe_desc::DmaLocalMap,
    ) -> LleDevs {
        let dma_map = match dma_map {
            ngfxe_desc::DmaLocalMap::AroundApi => LocalMap::AroundApi,
            ngfxe_desc::DmaLocalMap::High => LocalMap::High,
        };
        LleDevs {
            rhea: Rhea::new(dsp),
            pages: latch_pages(dsp),
            voice: None,
            dma: Dma::with_map(dsp, TPS, dma_map),
            coder: Coder::new(dsp),
            rxm: Rxm::new(dsp),
            scu: Scu::new(dsp),
            mfi: Mfi::with_clocks(dsp, clocks.0, clocks.1, tx_lead),
            cdma: Cdma::new(dsp),
            testif: testif.then(|| TestIf::with_lle(dsp)),
            sm: MdiSm::new(crate::wiring::mdi_sm().with_layout(layout), ram),
            irq: MdiIrq::new(MdiIrqConfig {
                layout,
                ..crate::wiring::mdi_irq(raise)
            }),
            air: RxAir::default(),
            cell,
            rx_delay: rx_delay.map(|t| Box::new(air::RxDelay::new(t))),
            rf,
            codec: UifCodec::new(clocks.0),
            codec_unfitted: false,
            dma_unfitted: false,
        }
    }

    /// Whether the access at `off` of block `d` is the serial port's where the board has one ([`LleDevs::voice`]): the
    /// first words of its page.
    pub(crate) const fn at_voice(d: DevId, off: u32) -> bool {
        d.0 == id::LLE_PAGE0 + 2 && off < megacell::dspsio::SIZE
    }

    /// A read of block `d`.
    pub(crate) fn read(&mut self, d: DevId, a: &Access, fx: &mut Effects) -> u32 {
        match d {
            id::LLE_RHEA => Device::read(&mut self.rhea, a, fx),
            id::LLE_CODER => Device::read(&mut self.coder, a, fx),
            id::LLE_RXM => Device::read(&mut self.rxm, a, fx),
            id::LLE_SCU => Device::read(&mut self.scu, a, fx),
            id::LLE_MFI => Device::read(&mut self.mfi, a, fx),
            id::LLE_CDMA => Device::read(&mut self.cdma, a, fx),
            id::LLE_TESTIF => self.testif.as_mut().map_or(0, |t| Device::read(t, a, fx)),
            id::LLE_DMA => Device::read(&mut self.dma, a, fx),
            DevId(k) => match self.voice.as_deref_mut() {
                Some(p) if Self::at_voice(d, a.off) => Device::read(p, a, fx),
                _ => self
                    .pages
                    .get_mut(usize::from(k.wrapping_sub(id::LLE_PAGE0)))
                    .map_or(0, |p| Device::read(p, a, fx)),
            },
        }
    }

    /// The CTSI's compare clocks the SCU's scheduled frame onto the HAGAR bus \[C:run\].
    pub(crate) fn scheduled_rf_write(&mut self, now: u64, fx: &mut Effects) {
        if self.rf.die.as_deref().is_some_and(|d| d.hagar().is_some()) {
            self.before_rf_write(now, fx);
            self.scu.scheduled_write(&mut self.rf.rf_port());
        }
    }

    /// A write to block `d`.
    pub(crate) fn write(&mut self, d: DevId, a: &Access, value: u32, fx: &mut Effects) {
        match d {
            id::LLE_RHEA => Device::write(&mut self.rhea, a, value, fx),
            id::LLE_CODER => Device::write(&mut self.coder, a, value, fx),
            id::LLE_RXM => Device::write(&mut self.rxm, a, value, fx),
            // the SCU reaches the RF die, the MFI the DBUS target and its FSMs: hear up to the write first
            id::LLE_SCU => {
                self.before_rf_write(ngfxe_ip_upp::clock::ticks(a.time), fx);
                self.scu.write_bus(a, value, fx, &mut self.rf.rf_port());
            }
            id::LLE_MFI => {
                let now = ngfxe_ip_upp::clock::ticks(a.time);
                self.before_rf_write(now, fx);
                // take the transmit window's samples before the write
                self.tx_take(now.saturating_sub(1));
                self.mfi.write_bus(a, value, fx, &mut self.rf.dbus_port());
            }
            id::LLE_CDMA => Device::write(&mut self.cdma, a, value, fx),
            id::LLE_TESTIF => {
                if let Some(t) = self.testif.as_mut() {
                    Device::write(t, a, value, fx);
                }
            }
            id::LLE_DMA => Device::write(&mut self.dma, a, value, fx),
            DevId(k) => match self.voice.as_deref_mut() {
                Some(p) if Self::at_voice(d, a.off) => Device::write(p, a, value, fx),
                _ => {
                    if let Some(p) = self.pages.get_mut(usize::from(k.wrapping_sub(id::LLE_PAGE0))) {
                        Device::write(p, a, value, fx);
                    }
                }
            },
        }
    }

    /// A debugger's read of block `d`.
    pub(crate) fn peek(&self, d: DevId, off: u32, width: Width) -> Option<u32> {
        match d {
            id::LLE_RHEA => Device::peek(&self.rhea, off, width),
            id::LLE_CODER => Device::peek(&self.coder, off, width),
            id::LLE_RXM => Device::peek(&self.rxm, off, width),
            id::LLE_SCU => Device::peek(&self.scu, off, width),
            id::LLE_MFI => Device::peek(&self.mfi, off, width),
            id::LLE_CDMA => Device::peek(&self.cdma, off, width),
            id::LLE_TESTIF => self.testif.as_ref().and_then(|t| Device::peek(t, off, width)),
            id::LLE_DMA => Device::peek(&self.dma, off, width),
            DevId(k) => match self.voice.as_deref() {
                Some(p) if Self::at_voice(d, off) => Device::peek(p, off, width),
                _ => self
                    .pages
                    .get(usize::from(k.wrapping_sub(id::LLE_PAGE0)))
                    .and_then(|p| Device::peek(p, off, width)),
            },
        }
    }

    /// The UPP's reset: every block to its reset \[S: each block's own rule\]; the state machines resync to the API
    /// RAM's cursors.
    pub(crate) fn upp_reset(&mut self, cx: &mut Ctx, ram: &[u8]) {
        let k = ResetKind::PowerOn;
        Device::reset(&mut self.rhea, k, cx);
        for p in &mut self.pages {
            Device::reset(p, k, cx);
        }
        if let Some(p) = self.voice.as_deref_mut() {
            Device::reset(p, k, cx);
        }
        Device::reset(&mut self.dma, k, cx);
        Device::reset(&mut self.coder, k, cx);
        Device::reset(&mut self.rxm, k, cx);
        Device::reset(&mut self.scu, k, cx);
        Device::reset(&mut self.mfi, k, cx);
        Device::reset(&mut self.cdma, k, cx);
        if let Some(t) = self.testif.as_mut() {
            Device::reset(t, k, cx);
        }
        self.codec.reset();
        self.sm.resync(ram);
        // the staged receive block goes with the MFI's window; the network does not reset with the phone
        if let Some(c) = self.cell.as_deref_mut() {
            c.rx.n_staged = 0;
        }
    }

    /// The device phase's look (item 18, in the HLE's slot after the SoC's models): the m2d state machine over the API
    /// RAM.
    pub(crate) fn look(&mut self, ram: &[u8], fx: &mut Effects) {
        self.sm.look(ram, fx);
    }

    /// The blocks' report lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, mut f: &mut dyn Write) -> fmt::Result {
        self.rhea.report(f)?;
        for p in &self.pages {
            p.report(f)?;
        }
        if let Some(p) = self.voice.as_deref() {
            writeln!(
                f,
                "voice bus: {} start(s), {} frame(s) since the last",
                p.n_starts, p.frames
            )?;
        }
        self.dma.report(f)?;
        self.coder.latches.report(f)?;
        self.coder.unit.report(f)?;
        self.rxm.latches.report(f)?;
        self.scu.latches.report(f)?;
        self.mfi.latches.report(f)?;
        self.mfi.rx.report(f)?;
        self.mfi.fsm.report(f)?;
        self.mfi.tx.report(f)?;
        // these take a generic writer
        match self.cell.as_deref() {
            Some(c) => c.report(&mut f)?,
            None => self.air.report(&mut f)?,
        }
        if let Some(d) = self.rx_delay.as_deref() {
            d.report(&mut f)?;
        }
        self.rf.report(&mut f)?;
        self.codec.report(f)?;
        self.cdma.latches.report(f)?;
        self.sm.report(f)?;
        self.irq.report(f)
    }
}
