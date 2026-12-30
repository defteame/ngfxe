// SPDX-License-Identifier: MPL-2.0

//! The chip's clocks as the clock manager, DPLL1 and the configuration module give them ([`Tree::of`]) \[C:doc:
//! SPRU678A §2 and §4; SPRU671 table 102 for the UARTs' choice\].
//!
//! The MPU, the DSP, the traffic controller, the LCD controller and the peripherals run from DPLL1 over their dividers.
//! The UARTs, the MicroWire and I²C run from the 12 MHz reference, a UART from ULPD's 48 MHz where `MOD_CONF_CTRL_0`
//! says so, and the memory card controller from that alone: the 48 MHz are always there here (known limitations,
//! `ngfxe-ip-omap::omap1.ulpd`).

use ngfxe_emu_core::ClockDomain;
use ngfxe_ip_omap::omap1::clocks::{Clkm, Dpll, EN_DSPCK, enable};

use crate::sdram::{SDRAM, Sdram};

/// `MOD_CONF_CTRL_0`'s bits that give UART1, UART2 and UART3 the 48 MHz clock.
const UART_48M: [u32; 3] = [1 << 29, 1 << 30, 1 << 31];
/// Its bit that asks for the memory card controller's 48 MHz \[C:doc: SPRU680 §1.3\].
const MMC_48M: u32 = 1 << 23;

/// The clocks, `None` for one that stands.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Tree {
    /// The MPU's.
    pub mpu: ClockDomain,
    /// The traffic controller's, which the system DMA counts by.
    pub traffic: ClockDomain,
    /// The DSP's.
    pub dsp: Option<ClockDomain>,
    /// The peripheral clock.
    pub peripheral: Option<ClockDomain>,
    /// The LCD controller's.
    pub lcd: Option<ClockDomain>,
    /// The three MPU timers'.
    pub timers: Option<ClockDomain>,
    /// Whether the watchdog's runs as a timer's.
    pub watchdog: bool,
    /// The peripherals' 12 MHz.
    pub reference: Option<ClockDomain>,
    /// The UARTs'.
    pub uarts: [Option<ClockDomain>; 3],
    /// The memory card controller's.
    pub mmc: Option<ClockDomain>,
}

/// The 12 MHz reference times `mult` over `div`.
fn of_reference(mult: u32, div: u32) -> ClockDomain {
    ClockDomain::new(crate::REFERENCE_TICKS * u64::from(div), u64::from(mult)).unwrap_or(crate::REFERENCE)
}

impl Tree {
    /// The clocks the registers give, `mod_conf` in `MOD_CONF_CTRL_0`, `idles`: while the MPU idles.
    #[must_use]
    pub fn of(m: &Clkm, pll: &Dpll, mod_conf: u32, idles: bool) -> Tree {
        let (mult, div) = pll.ratio();
        let over = |d: u32| of_reference(mult, div * d);
        let reference = m.on(enable::XORPCK).then_some(crate::REFERENCE);
        let fast = of_reference(4, 1);
        Tree {
            mpu: over(m.arm_div()),
            traffic: over(m.tc_div()),
            dsp: (m.ckctl & EN_DSPCK != 0).then(|| over(m.dsp_div())),
            peripheral: m.on(enable::PERCK).then(|| over(m.per_div())),
            lcd: m.on(enable::LCDCK).then(|| over(m.lcd_div())),
            timers: (m.on(enable::TIMCK) && !(idles && m.timers_idle()))
                .then(|| if m.timers_on_dpll() { over(1) } else { crate::REFERENCE }),
            watchdog: m.on(enable::WDTCK),
            reference,
            uarts: UART_48M.map(|bit| if mod_conf & bit != 0 { Some(fast) } else { reference }),
            mmc: (mod_conf & MMC_48M != 0).then_some(fast),
        }
    }

    /// `n` eighths of the traffic controller's cycle in eighths of the MPU's, to the nearest.
    #[must_use]
    pub fn traffic_eighths(&self, n: u32) -> u32 {
        let ((mpu, per_mpu), (traffic, per_traffic)) = (self.mpu.ratio(), self.traffic.ratio());
        let over = u128::from(per_traffic) * u128::from(mpu);
        let eighths = u128::from(n) * u128::from(traffic) * u128::from(per_mpu);
        ((eighths + over / 2) / over.max(1)) as u32
    }

    /// What the SDRAM takes in eighths of the MPU's cycle.
    #[must_use]
    pub fn sdram(&self) -> Sdram {
        let of = |n: u32| self.traffic_eighths(n);
        Sdram {
            line: of(SDRAM.line),
            read: of(SDRAM.read),
            write: of(SDRAM.write),
            table: of(SDRAM.table),
            row: of(SDRAM.row),
        }
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_ip_omap::omap1::clocks::IDLTIM_ARM;

    use super::*;

    /// A clock's frequency.
    fn hz(d: ClockDomain) -> u64 {
        let (num, den) = d.ratio();
        crate::TIME_BASE.master_hz() * den / num
    }

    #[test]
    fn at_power_on_the_chip_runs_from_its_crystal() {
        let t = Tree::of(&Clkm::new(), &Dpll::new(), 0, false);
        assert_eq!((hz(t.mpu), hz(t.traffic)), (12_000_000, 12_000_000));
        assert_eq!(t.dsp.map(hz), Some(12_000_000));
        assert_eq!((t.timers, t.lcd, t.reference, t.uarts), (None, None, None, [None; 3]));
        assert_eq!(t.mmc, None);
        assert_eq!(t.sdram(), SDRAM, "one clock for both");
    }

    #[test]
    fn the_dpll_and_the_dividers_give_the_working_clocks() {
        // 12 MHz x 25 / 2; the traffic controller and the LCD controller over 2, the peripherals over 4
        let mut m = Clkm::new();
        m.ckctl = 1 << 8 | 1 << 2 | 2;
        m.idlect2 = enable::XORPCK | enable::PERCK | enable::LCDCK | enable::TIMCK;
        let mut pll = Dpll::new();
        pll.ctl = 25 << 7 | 1 << 5 | 1 << 4;
        let t = Tree::of(&m, &pll, 1 << 30 | 1 << 23, false);
        assert_eq!(hz(t.mpu), 150_000_000);
        assert_eq!(hz(t.traffic), 75_000_000);
        assert_eq!(t.dsp, None, "EN_DSPCK 0 stops it");
        assert_eq!(t.lcd.map(hz), Some(75_000_000));
        assert_eq!(t.peripheral.map(hz), Some(37_500_000));
        assert_eq!(t.timers, Some(crate::REFERENCE), "ARM_TIMXO 0 is the reference");
        assert_eq!(
            Tree::of(&m, &pll, 1 << 30 | 1 << 23, true),
            t,
            "IDLTIM_ARM 0: they go on"
        );
        m.idlect1 |= IDLTIM_ARM;
        assert_eq!(Tree::of(&m, &pll, 1 << 30 | 1 << 23, false), t, "the MPU runs");
        let idle = Tree::of(&m, &pll, 1 << 30 | 1 << 23, true);
        assert_eq!(idle, Tree { timers: None, ..t }, "theirs alone stands with the MPU's");
        assert_eq!(
            t.uarts.map(|u| u.map(hz)),
            [Some(12_000_000), Some(48_000_000), Some(12_000_000)]
        );
        assert_eq!(t.mmc.map(hz), Some(48_000_000));
        // the memory at half the MPU's clock
        assert_eq!(
            t.sdram(),
            Sdram {
                line: 356,
                read: 260,
                write: 74,
                table: 384,
                row: 64
            }
        );
    }
}
