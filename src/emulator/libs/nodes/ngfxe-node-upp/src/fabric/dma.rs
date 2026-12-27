// SPDX-License-Identifier: MPL-2.0

//! BRAIN's DMA port: the camera and the request lines as BRAIN's due asks them, the bus as its port.

use super::*;

impl ngfxe_ip_upp::uif::CameraPort for CamDue<'_> {
    fn command(&mut self, _: u64, _: u8) {}
    fn xfer_start(&mut self, _: u64) {}
    fn xfer_abort(&mut self, _: u64) {}
    fn tx(&mut self, _: u64) -> Option<(u8, bool)> {
        None
    }
    fn attention(&mut self, _: u64) -> bool {
        false
    }
    fn attention_due(&self) -> u64 {
        self.0.attention_due()
    }
    fn tx_due(&self) -> u64 {
        self.0.tx_due()
    }
}

impl DreqDue for Lines<'_> {
    fn dreq_due(&self, io: u32, to_io: bool, since: u64) -> u64 {
        let d = self.d;
        if to_io && io == LCDTDR {
            return d.uif.lcd_dreq_due(since);
        }
        if !to_io && io == CAMRDR {
            let cam = d.cam.as_ref().map(CamDue);
            return d.uif.cam_dreq_due(cam.as_ref());
        }
        if to_io && io == RBTXR {
            return if d.accif.ir_tx_dreq() { 0 } else { u64::MAX };
        }
        if !to_io && io == RBRXR {
            return if d.accif.ir_rx_dreq() { 0 } else { u64::MAX };
        }
        if to_io && io == LRBTXR {
            return d.accif.l_tx_dreq_due(since);
        }
        if !to_io && io == LRBRXR {
            return if d.accif.l_rx_dreq() { 0 } else { u64::MAX };
        }
        if to_io && io == CRDB {
            return d.wave.as_deref().map_or(u64::MAX, UifWave::dreq_due);
        }
        u64::MAX
    }
}

impl DmaPort<'_, '_> {
    /// A write of `n` bytes at `addr`, gathered for the MCU's code pages.
    #[inline(always)]
    fn wrote(&mut self, addr: u32, n: u32) {
        let (lo, hi) = self.wrote;
        let (a, b) = (u64::from(addr), u64::from(addr) + u64::from(n));
        self.wrote = if lo >= hi { (a, b) } else { (lo.min(a), hi.max(b)) };
    }

    fn after(&mut self) {
        let bus = &mut *self.port.bus;
        let lines = &mut bus.devs.d.lines;
        if !lines.is_empty() {
            for l in lines.drain(..) {
                bus.ctx.fx.diag(l);
            }
        }
    }
}

impl BrainPort for DmaPort<'_, '_> {
    fn now(&self) -> u64 {
        self.now
    }
    fn read8(&mut self, addr: u32) -> u8 {
        let v = self.port.read8(addr);
        self.after();
        v
    }
    fn read16(&mut self, addr: u32) -> u16 {
        let v = self.port.read16(addr);
        self.after();
        v
    }
    fn write8(&mut self, addr: u32, v: u8) {
        self.wrote(addr, 1);
        self.port.write8(addr, v);
        self.after();
    }
    fn write16(&mut self, addr: u32, v: u16) {
        self.wrote(addr, 2);
        self.port.write16(addr, v);
        self.after();
    }
    fn dreq(&mut self, io: u32, to_io: bool, since: u64, now: u64) -> bool {
        let d = &mut *self.port.bus.devs.d;
        if to_io && io == LCDTDR {
            return d.uif.lcd_dreq_take(since, now);
        }
        if !to_io && io == CAMRDR {
            let mut cam = d.cam.as_mut().map(Camera);
            return d.uif.cam_dreq_take(now, cam.as_mut());
        }
        if to_io && io == RBTXR {
            return d.accif.ir_tx_dreq();
        }
        if !to_io && io == RBRXR {
            return d.accif.ir_rx_dreq();
        }
        if to_io && io == LRBTXR {
            return d.accif.l_tx_dreq_take(since, now);
        }
        if !to_io && io == LRBRXR {
            return d.accif.l_rx_dreq();
        }
        if to_io && io == CRDB {
            return d.wave.as_deref_mut().is_some_and(UifWave::dreq_take);
        }
        false
    }
    fn raise(&mut self, net: ngfxe_emu_core::NetId) {
        // tick context: applied at once, before the next unit's deferred effects (the bus's next drain applies the
        // direct queue first)
        self.port.fx().raise(net);
    }
}
