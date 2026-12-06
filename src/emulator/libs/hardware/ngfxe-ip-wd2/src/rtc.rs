// SPDX-License-Identifier: MPL-2.0

//! RTC0 and RTC1, the PDA generation's counters on the 32.768 kHz clock, at `0x0C3C5000` and `0x0C3C5020` (`0x1C`
//! bytes each) on TIKU's die \[C:fw\]. Each is the timers' [`crate::timer::Counter`] in its RTC configuration: the
//! same seven registers \[C:fw: Nokia's register database\] and the same driver through the image's timer table
//! \[C:fw: the 6230's 05.50\], with a 32-bit count and a 10-bit prescaler \[C:fw: the table's mask `0xFFFFFFFF` and
//! largest prescaler `0x3FF`\], counting the sleep clock \[C:fw: the table's clock, 32.768\].

use ngfxe_emu_core::{ClockDomain, NetId};

use crate::timer::{CounterConfig, domain};

/// RTC0's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_5000;
/// The RTCs' spacing: RTC `n` at `BASE + n × STRIDE` \[C:fw\].
pub const STRIDE: u32 = 0x20;
/// The RTCs \[C:fw\].
pub const RTCS: usize = 2;

/// The RTCs' count width in bits \[C:fw\].
pub const WIDTH: u8 = 32;
/// The RTCs' prescaler width in bits \[C:fw\].
pub const PRESCALER_BITS: u8 = 10;
/// The RTCs' clock, Hz: the sleep clock \[C:fw\].
pub const CLOCK_HZ: u64 = 32_768;

/// The RTCs' section leaf, the counter's section named per instance (`tiku.rtc0` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rtc", crate::timer::STATE_VERSION);

/// RTC `n`'s base.
#[must_use]
pub const fn base(n: usize) -> u32 {
    BASE + (n as u32) * STRIDE
}

/// The RTCs' clock on a master base of `master_hz`.
#[must_use]
pub const fn clock_on(master_hz: u64) -> Option<ClockDomain> {
    domain(master_hz, CLOCK_HZ, 1)
}

/// An RTC's configuration on a master base of `master_hz`, raising `irq` (none: the zeros are counted, not raised).
#[must_use]
pub const fn config(master_hz: u64, irq: Option<NetId>) -> Option<CounterConfig> {
    match clock_on(master_hz) {
        Some(clock) => Some(CounterConfig {
            clock,
            width: WIDTH,
            prescaler_bits: PRESCALER_BITS,
            irq,
        }),
        None => None,
    }
}
