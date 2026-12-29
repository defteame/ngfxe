// SPDX-License-Identifier: MPL-2.0

//! The chip's own wiring: which net each block drives, and where a net goes: a source of an interrupt handler, a
//! request line of the system DMA, the chip's reset \[C:doc: SPRS197 tables 3-73 to 3-76; SPRU674 table 9\].

use ngfxe_emu_core::NetId;

/// Level 1's sources.
pub mod l1 {
    /// Level 2's outputs.
    pub const LEVEL2: u8 = 0;
    /// The camera interface.
    pub const CAMERA: u8 = 1;
    /// McBSP2's transmitter and receiver.
    pub const MCBSP2: [u8; 2] = [4, 5];
    /// The DSP's memory management unit.
    pub const DSP_MMU: u8 = 7;
    /// The DSP's two mailboxes to the MPU.
    pub const MAILBOX: [u8; 2] = [10, 11];
    /// The GPIO.
    pub const GPIO: u8 = 14;
    /// UART3.
    pub const UART3: u8 = 15;
    /// The three timers.
    pub const TIMER: [u8; 3] = [26, 30, 16];
    /// The system DMA's lines: channels 0 and 6, 1 and 7, 2 and 8, 3, 4, 5, the LCD's.
    pub const DMA: [u8; 7] = [19, 20, 21, 22, 23, 24, 25];
    /// The watchdog as a timer.
    pub const WATCHDOG: u8 = 27;
    /// The LCD controller.
    pub const LCD: u8 = 31;
}

/// Level 2's sources.
pub mod l2 {
    /// The keyboard.
    pub const KEYBOARD: u8 = 1;
    /// The MicroWire's sender and receiver.
    pub const UWIRE: [u8; 2] = [2, 3];
    /// I²C.
    pub const I2C: u8 = 4;
    /// MPUIO.
    pub const MPUIO: u8 = 5;
    /// McBSP3's transmitter and receiver.
    pub const MCBSP3: [u8; 2] = [10, 11];
    /// McBSP1's.
    pub const MCBSP1: [u8; 2] = [12, 13];
    /// UART1 and UART2.
    pub const UART: [u8; 2] = [14, 15];
    /// MCSI1 and MCSI2, each for its three.
    pub const MCSI: [u8; 2] = [16, 17];
    /// The USB function controller's general interrupt.
    pub const USB_GENERAL: u8 = 20;
    /// The 32 kHz timer.
    pub const TIMER_32K: u8 = 22;
    /// The memory card controller.
    pub const MMC: u8 = 23;
    /// ULPD.
    pub const ULPD: u8 = 24;
    /// The real-time clock's period.
    pub const RTC_TIMER: u8 = 25;
    /// Its alarm.
    pub const RTC_ALARM: u8 = 26;
    /// The USB function controller's of its endpoints other than the control one \[C:doc: SPRU677 §11.2\].
    pub const USB_PACKETS: u8 = 30;
}

/// The DSP's interrupts, by their vectors.
pub mod dsp {
    /// Its second-level handler's FIQ.
    pub const LEVEL2: u8 = 3;
    /// The MPU's two mailboxes to it.
    pub const MAILBOX: [u8; 2] = [5, 19];
    /// Its three timers.
    pub const TIMER: [u8; 3] = [23, 22, 8];
    /// Its watchdog as a timer.
    pub const WATCHDOG: u8 = 13;
    /// Its DMA's six channels.
    pub const DMA: [u8; 6] = [18, 9, 20, 21, 14, 15];
    /// A time-out on its bus.
    pub const BUS_ERROR: u8 = 24;

    /// MCSI1's sources of the second-level handler and MCSI2's: the transmitter's, the receiver's, the frame error's
    /// \[C:doc: SPRS197 table 3-75\].
    pub const MCSI: [[u8; 3]; 2] = [[6, 7, 10], [8, 9, 11]];
    /// The DMA's events of MCSI2's transmitter and receiver. The receiver's is 3 \[C:fw: `_EnableXdnDMA` and
    /// `_openMCSI2forDMA` of the 9500's DSP program, 05.22, and of the 7710's: the receiver's request alone is let
    /// through, and event 3 paces both directions\]. TI's tables for the OMAP5910 have the two the other way round
    /// \[C:doc: SPRS197 table 3-77, SPRU685A table 15\]; the transmitter's is taken to be the other one \[S\]. The
    /// system DMA has others on these lines.
    pub const MCSI2_EVENTS: [u8; 2] = [4, 3];

    /// Whether request line `n` of the system DMA is the same event of the DSP's DMA \[C:doc: SPRS197 table 3-77\]:
    /// those of the blocks both processors reach.
    #[must_use]
    pub const fn event(n: u16) -> bool {
        matches!(n, 1 | 2 | 5 | 6 | 8..=15 | 18 | 19)
    }

    /// The source of its second-level handler that level 2's source `n` of the MPU's is too: McBSP3's two, McBSP1's,
    /// UART1 and UART2.
    #[must_use]
    pub const fn second(n: u32) -> Option<u32> {
        match n {
            10 => Some(0),
            11 => Some(1),
            12 => Some(2),
            13 => Some(3),
            14 => Some(5),
            15 => Some(4),
            _ => None,
        }
    }
}

/// The system DMA's request lines, by a channel's `SYNC` field.
pub mod dma {
    /// MCSI1's transmitter and receiver.
    pub const MCSI1: [u8; 2] = [1, 2];
    /// I²C's receiver.
    pub const I2C_RX: u8 = 3;
    /// Its transmitter.
    pub const I2C_TX: u8 = 4;
    /// The MicroWire's sender.
    pub const UWIRE_TX: u8 = 7;
    /// McBSP1's transmitter and receiver.
    pub const MCBSP1: [u8; 2] = [8, 9];
    /// McBSP3's.
    pub const MCBSP3: [u8; 2] = [10, 11];
    /// UART1's transmitter and receiver, UART2's, UART3's.
    pub const UART: [[u8; 2]; 3] = [[12, 13], [14, 15], [18, 19]];
    /// McBSP2's transmitter and receiver.
    pub const MCBSP2: [u8; 2] = [16, 17];
    /// The camera interface.
    pub const CAMERA: u8 = 20;
    /// The memory card controller's sender and receiver.
    pub const MMC: [u8; 2] = [21, 22];
}

/// Where a net goes.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Net {
    /// Source of level 1.
    Level1(u32),
    /// Source of level 2.
    Level2(u32),
    /// Request line of the system DMA.
    Dma(u16),
    /// The watchdog's reset of the chip.
    Bite,
    /// The DSP's watchdog's.
    DspBite,
    /// An interrupt of the DSP, pulsed.
    Vector(u8),
    /// Source of the DSP's second-level handler alone.
    Second(u32),
    /// Event of the DSP's DMA alone.
    Event(u16),
    /// Nowhere.
    Open,
}

const L2: u16 = 32;
const DMA: u16 = 64;

/// The watchdog's reset.
pub const BITE: NetId = NetId(96);
/// The DSP's watchdog's.
pub const DSP_BITE: NetId = NetId(97);
const VECTOR: u16 = 128;
const SECOND: u16 = 160;
const EVENT: u16 = 176;

/// The net into source `n` of level 1.
#[must_use]
pub const fn level1(n: u8) -> NetId {
    NetId(n as u16)
}

/// The net into source `n` of level 2.
#[must_use]
pub const fn level2(n: u8) -> NetId {
    NetId(L2 + n as u16)
}

/// The net on request line `n` of the system DMA.
#[must_use]
pub const fn request(n: u8) -> NetId {
    NetId(DMA + n as u16)
}

/// The net into interrupt `n` of the DSP.
#[must_use]
pub const fn vector(n: u8) -> NetId {
    NetId(VECTOR + n as u16)
}

/// The net into source `n` of the DSP's second-level handler alone.
#[must_use]
pub const fn second(n: u8) -> NetId {
    NetId(SECOND + n as u16)
}

/// The net on event `n` of the DSP's DMA alone.
#[must_use]
pub const fn event(n: u8) -> NetId {
    NetId(EVENT + n as u16)
}

/// Where net `n` goes.
#[must_use]
pub const fn net(n: NetId) -> Net {
    match n.0 {
        n @ 0..32 => Net::Level1(n as u32),
        n @ 32..=63 => Net::Level2((n - L2) as u32),
        n @ 65..96 => Net::Dma(n - DMA),
        96 => Net::Bite,
        97 => Net::DspBite,
        n @ 128..153 => Net::Vector((n - VECTOR) as u8),
        n @ 160..176 => Net::Second((n - SECOND) as u32),
        n @ 176..196 => Net::Event(n - EVENT),
        _ => Net::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_net_goes_where_it_was_made_for() {
        assert_eq!(net(level1(l1::LCD)), Net::Level1(31));
        assert_eq!(net(level2(l2::ULPD)), Net::Level2(24));
        assert_eq!(net(request(dma::UART[1][1])), Net::Dma(15));
        assert_eq!(net(request(0)), Net::Open, "line 0 is no synchronization");
        assert_eq!(net(BITE), Net::Bite);
        assert_eq!(net(DSP_BITE), Net::DspBite);
        assert_eq!(net(vector(dsp::TIMER[0])), Net::Vector(23));
        assert_eq!(net(vector(dsp::BUS_ERROR)), Net::Vector(24));
        assert_eq!(net(second(dsp::MCSI[1][1])), Net::Second(9));
        assert_eq!(net(event(dsp::MCSI2_EVENTS[1])), Net::Event(3));
        assert_eq!(net(NetId(98)), Net::Open);
    }
}
