// SPDX-License-Identifier: MPL-2.0

//! The processor's bus: `ngfxe-cpu-arm`'s `ArmBus` over the fabric.

use super::*;

impl ArmBus for Fab {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        let i = self.view.fetch_region(pa)?;
        let r = self.view.region(i)?;
        // the MCU lead: a fetch window a device answers or another master writes is not the lead's
        if self.lead.on && (r.kind == kind::MMIO || r.notify) {
            self.lead.foul = true;
        }
        if let Some(b) = r.backing
            && let Some((store, offset)) = self.boxed_backing(b)
        {
            self.fetch = FetchCache {
                id: u32::from(i),
                store,
                offset,
                reported: self.code.ok.get(usize::from(b.store.0)).copied().unwrap_or(false),
            };
        }
        Some(FetchRegion {
            base: r.base,
            mask: r.size.wrapping_sub(1),
            id: u32::from(i),
            // the region's wait states, cached with the window (mGBA's active*Cycles*)
            waits: WaitStates::from_ws(r.ws),
        })
    }

    // every instruction's fetch, in line in every build (LLVM kept it a call in the wasm build: 2.1-2.6 ns a step)
    #[inline(always)]
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        let Some((store, base)) = self.fetch_backing(id) else {
            return [0; 4];
        };
        let bytes = self.stores.boxed_bytes(store);
        let at = base.wrapping_add(off) as usize;
        // one bounds check for the word; past the store's end byte by byte, 0 beyond
        match bytes.get(at..at.wrapping_add(4)) {
            Some(&[a, b, c, d]) => [a, b, c, d],
            _ => core::array::from_fn(|k| bytes.get(at.wrapping_add(k)).copied().unwrap_or(0)),
        }
    }

    #[inline(always)]
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        let Some((store, base)) = self.fetch_backing(id) else {
            return [0; 2];
        };
        let bytes = self.stores.boxed_bytes(store);
        let at = base.wrapping_add(off) as usize;
        match bytes.get(at..at.wrapping_add(2)) {
            Some(&[a, b]) => [a, b],
            _ => core::array::from_fn(|k| bytes.get(at.wrapping_add(k)).copied().unwrap_or(0)),
        }
    }

    #[inline(always)]
    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        if !self.plain_access() {
            return None;
        }
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        // the MCU lead: a store another master shares is not read ahead of it
        if self.lead.on && !self.lead_read_ok(pa) {
            return Some(0);
        }
        let v = match self.view.read_plain(&self.stores, pa, w) {
            None => self.held_read(pa, w),
            v => v,
        };
        // a waiting loop's recording (`crate::mcu_wait`)
        if self.watch.on {
            self.watch_read(pa, w, v);
        }
        v
    }

    #[inline(always)]
    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        // the MCU lead: its own plain memory, the old bytes journaled; anything else to the full path, which refuses it
        if self.lead.on {
            return self.lead_write(pa, w, value);
        }
        // a waiting loop's recording
        if self.watch.on {
            self.watch_write(pa, w, value);
        }
        // the MCU translator's lockstep: the interpreter's writes while a check waits
        if self.xlat_ilog.is_some() {
            self.xlat_logged(pa, size);
        }
        self.plain_store() && (self.view.write_plain(&mut self.stores, pa, w, value) || self.held_write(pa, w, value))
    }

    fn read32(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.cpu_read(pa, Width::W32, ctx)
    }

    fn read16(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.cpu_read(pa, Width::W16, ctx)
    }

    fn read8(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.cpu_read(pa, Width::W8, ctx)
    }

    fn write32(&mut self, pa: u32, value: u32, ctx: &Origin) -> Ack {
        self.cpu_write(pa, Width::W32, value, ctx)
    }

    fn write16(&mut self, pa: u32, value: u16, ctx: &Origin) -> Ack {
        self.cpu_write(pa, Width::W16, u32::from(value), ctx)
    }

    fn write8(&mut self, pa: u32, value: u8, ctx: &Origin) -> Ack {
        self.cpu_write(pa, Width::W8, u32::from(value), ctx)
    }

    fn abort_source(&mut self, out: &mut SourceBuf) {
        out.set(self.abort_source);
    }

    fn fetch_fault_source(&mut self, pa: u32, size: u8, ctx: &Origin, out: &mut SourceBuf) {
        let ac = self.cpu_ac(ctx);
        let f = {
            cpu_bus!(self, devs, bus);
            bus.fetch_fault(&ac, pa, size)
        };
        out.set(f.source);
    }
}

impl MgbaBus for Fab {
    // the LST1 window's records (`--lstrace`): the core hands its `F`/`I` records and data accesses here
    const TAP: bool = true;
    const LST1: bool = true;

    fn irq_entry(&mut self, fiq: bool) {
        // the interrupt delivery before each entry (`docs/architecture/machine.md#the-step`)
        let busy = self.nor_busy();
        if fiq {
            if busy {
                self.run.n_fiq_nor_busy += 1;
            }
            return;
        }
        if busy {
            self.run.n_irq_nor_busy += 1;
        }
        if !self.run.irq_first_seen {
            // the IRQ vector's target at the first delivery: four counted byte reads through the space
            let mut v = 0u32;
            for a in 0x38..0x3C {
                v = (v << 8) | u32::from(self.harness_read8(a));
            }
            self.run.irq_first_vec = v;
            self.run.irq_first_step = self.cx.steps;
            self.run.irq_first_seen = true;
        }
        self.run.n_irq_delivered += 1;
    }

    /// The window the core was last given, when its store's every write reaches the core (`CodeReach::ok`).
    fn code_writes_reported(&self, id: u32) -> bool {
        id == self.fetch.id && self.fetch.reported
    }

    #[inline]
    fn tap(&mut self, kind: TapKind, size: u8, addr: u32, value: u32) {
        if let Some(w) = self.lst1_writer() {
            w.data(kind, size, addr, value);
        }
    }

    #[inline]
    fn lst1(&mut self, record: &[u8]) {
        if let Some(w) = self.lst1_writer() {
            w.record(record);
        }
    }

    /// Whether the LST1 window is open; the core builds no record while it is not.
    #[inline]
    fn lst1_open(&self) -> bool {
        self.lst1.as_ref().is_some_and(Lst1Window::flowing)
    }

    fn trip_first_hit(&mut self, hit: &TripHit) {
        // the MCU lead: no line is printed ahead
        if self.lead.on {
            self.lead.foul = true;
            return;
        }
        self.cx.fx.diag(Diag::Line {
            stream: Stream::Stderr,
            text: alloc::format!("{hit}"),
        });
    }
}
