// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth module of the 6230's first boards (N130 below HWID 0720: CSR's BC213143A, a BlueCore2, in Nokia's
//! module 4370975): the chip of [`crate::bluecore2`] with this module's own numbers ([`config`]), reached over the
//! accessory interface's third port and five lines. The boards from HWID 0720 carry ST's TJA4 on the same lines;
//! nothing in the firmware tells the two apart at this interface, so their node fits this module too \[D\].
//!
//! The lines \[C: the schematics, `ngfxe-products-tiku`'s RH-12\]: GENIO15 the chip's reset (low holds it), GENIO13 the
//! host's wake-up line to it, GENIO22 the host's RTS, GENIO16 the chip's CTS and GENIO12 its host wake-up line. CTS and
//! RTS are low for "send".
//!
//! What the 6230's stack does \[C:fw: 05.50's Bluetooth task at `0x5333FC`, its link at `0x549CCE`, its start at
//! `0x54AF28`, its lines at `0x549EE0` and `0x549D96`\], and what the chip answers:
//!
//! - The link. The stack holds the reset low 6 ms, releases it and queues a 10-byte packet of type 6 (its link's
//!   configuration). It sends what it has queued when CTS falls. It checks byte 2 (`0x20`) and byte 7 (`0x44`) of the
//!   packet that comes back, moves its port to 1.3 Mbit/s and queues a 4-byte packet of type 7 (sleep), of whose answer
//!   it checks byte 2 (`0xCC`).
//! - Its packets one by one, as [`crate::bluecore2`] sends them. The stack raises its RTS at each packet's header
//!   (`0x549E66`) and lowers it once the next receive is set up (`0x5334EC`, `0x533536`), so the chip begins a packet
//!   only with RTS low, and sends one it has begun whole \[D: a chip that paused there would never finish one\]. A
//!   packet the stack has queued goes on a fall of CTS, or at once where one came with nothing queued, and each send
//!   uses that up (`0x54A13A`, `0x549FCC`): so a pulse of CTS follows every packet from it, data too. The pulse waits
//!   for the answer, for at the link's configuration its fall has the stack start its next receive, over the answer's
//!   last word if that is still in the port's ring \[D: the times\].
//! - The start. Once the link is up the chip says it is ready: an HCI Command Status for opcode 0. The stack asks its
//!   version with a vendor command (`0xFC00`, parameters `F3 21 01`), passes a Command Status over (`0x54AE3E`) and
//!   takes a vendor event with four characters. Six codes choose two tables of the chip's persistent keys, any other
//!   the stack's default table, the Bluetooth address alone. Nothing in the firmware or the board ties a code to a
//!   chip, so the module answers a code outside the six ([`VERSION`], \[D\]). Then a warm reset, which the chip does
//!   not answer: it restarts and says it is ready again. The stack's start is then done. It counts two falls of CTS
//!   behind that reset (`0x549EFE` to `0x549F9E`): at the first it raises its RTS, at the second it sets its receive up
//!   and lowers RTS. So the restart shows on the lines after the packet's own pulse \[D: its time\]; with that pulse alone
//!   RTS stays high, so the ready event never goes, and the module never sleeps \[C:run\].
//! - The search. The end of a search carries the count of its answers behind its status, as Bluetooth 1.1 has it
//!   \[C:run: with the status alone 05.50's stack overruns a heap block, finds it freeing the block (`0x2A8AE8`, error
//!   -110) and resets the phone\].
//! - Sleep and wake. The stack lowers its wake-up line once the start is done. While it uses the chip it checks it with
//!   a type 7 after 4.9 s without a packet (`0x549C7C`): it reads CTS; high, it raises its line and waits for CTS's
//!   fall to send the packet; then it lowers its line again. With Bluetooth off it stops that timer once the
//!   transport's first commands are done. The chip's host wake-up line has the stack set up a receive at its rise
//!   (`0x549D96`), and its fall lets the stack release its hold on the phone's deep sleep. That fall ends the receive
//!   too, and a packet of two or three half-words is taken only by the receive's timeout, 9 to 14 ms after its last
//!   word: a module asleep before that has the stack misread the packet and the phone reset \[C:run\]. So the module
//!   stays awake [`STAYS_US`] after a packet.
//!
//! Bytes: the port moves half-words, so every packet is padded to an even length both ways, with a 0 (`0x54A122`; the
//! stack's receive rounds a packet's length up, `0x549EB0`).
//!
//! # The 9500's module
//!
//! The Nokia 9500 fits the same chip as BC213143A-17 (N6030) on a UART with RTS and CTS, and drives it as the 7610 does
//! its own ([`crate::bluecore2`]) \[C: RA-2's schematics; C:fw: 05.22's `Bc02_uart1.pdd` and `H4PlusHci.dll`\]. What
//! it answers ([`uart_config`]):
//!
//! - A real one's radio gives revision `0x0380` for its controller and its link manager, and its features \[C:hw\].
//! - The version code is that revision in hexadecimal, `0380` \[D: the driver knows it, and the table of keys
//!   the driver writes for it sets the features, key `0x00EF`, to those the real one gives\].
//! - For this code the driver reads the chip's memory after the warm reset: the word at [`COUNT_AT`], again and again
//!   until it is 8 or more (`0x50242F2C`), then the eight words at [`CELLS_AT`], which it writes to `0xD0EB` \[C:fw\].
//!   What the chip counts there is in no document. The module has counted to 8 from the start, and its eight words are
//!   0 \[S\].
//! - The driver switches its port off as the module's wake-up line falls (`0x5014D7C4`), what the port still holds gone
//!   \[C:fw\]. So the module stays awake behind a packet as the 6230's does ([`STAYS_US`]) \[D\]: asleep with the
//!   packet's last byte, it had both this phone's and the 7710's (`0x501623AC`) lose a short one whole \[C:run\].
//!
//! # The 7710's module
//!
//! The Nokia 7710 has the next chip of the family, a BC313143A11 (BlueCore3, N6030), on the same pins, with an older
//! driver of the same kind \[C: RM-12's schematics; C:fw: 4.10.0's `bc02_uart1.pdd` and `btchipman.dll`\]. That one
//! knows the older chip by the first three characters of its version code, `038` with 0, 1 or 2 behind them, and only
//! then reads that chip's memory. With any other code it goes on at once (`0x50412F10`). Which one the newer chip gives
//! is not read: it answers the 6230's here ([`VERSION`]) \[S\]. Its features are those the driver writes to it, key
//! `0x00EF` of its table (`0x504148F8`) \[C:fw\]; two of them came with Bluetooth 1.2, which it says it is, its
//! revisions 0 \[S\].

use crate::bluecore2::Config;

/// The model's key, which the parts' descriptions name.
pub const MODEL_KEY: &str = "bc213143a";

/// The version code the module answers: four characters outside the six the firmware knows, which take its default
/// table of keys \[D: the 6230's own chip's code is unknown; the six cannot be tied to a board\].
pub const VERSION: [u8; 4] = *b"0000";

/// The buffers Read Buffer Size answers: ACL data length, SCO data length, ACL packets, SCO packets \[D: CSR's
/// BlueCore chips' usual sizes; not read from this module\].
pub const BUFFERS: (u16, u8, u16, u16) = (310, 64, 10, 8);

/// How long the module stays awake after a packet, in microseconds: longer than the 14.5 ms in which the stack takes a
/// packet's last words \[D\].
pub const STAYS_US: u64 = 30_000;

/// The 7710's module's key, which the parts' descriptions name.
pub const BC3_MODEL_KEY: &str = "bc313143a11";

/// The 9500's module's key, which the parts' descriptions name.
pub const UART_MODEL_KEY: &str = "bc213143a-17";

/// The 9500's module's version code \[D: its revision in hexadecimal\].
pub const UART_VERSION: [u8; 4] = *b"0380";
/// Its answer to Read Local Version Information: Bluetooth 1.1, revision `0x0380`, the link manager's too, CSR as its
/// maker \[C:hw: a real 9500's radio\].
pub const UART_LOCAL_VERSION: [u8; 8] = [0x01, 0x80, 0x03, 0x01, 0x0A, 0x00, 0x80, 0x03];
/// Its answer to Read Local Supported Features \[C:hw: a real 9500's radio, its first four bytes; the others 0\].
pub const UART_FEATURES: [u8; 8] = [0xBF, 0xEE, 0x0F, 0x00, 0x00, 0x00, 0x00, 0x00];
/// The 7710's module's answer to Read Local Version Information: Bluetooth 1.2, the link manager's too, CSR as its
/// maker, both revisions 0 \[S\].
pub const BC3_LOCAL_VERSION: [u8; 8] = [0x02, 0x00, 0x00, 0x02, 0x0A, 0x00, 0x00, 0x00];
/// Its answer to Read Local Supported Features \[C:fw: what its driver has it answer\].
pub const BC3_FEATURES: [u8; 8] = [0xBF, 0xFE, 0x0F, 0x00, 0x18, 0x18, 0x00, 0x00];
/// The word the 9500's driver waits for, 8 or more \[C:fw\].
pub const COUNT_AT: u16 = 0xD864;
/// The first of the eight words it then reads \[C:fw\].
pub const CELLS_AT: u16 = 0xD858;

/// The 6230's module's chip, at `step_hz` steps a second.
#[must_use]
pub const fn config(step_hz: u64) -> Config {
    Config {
        step_hz,
        version: VERSION,
        local_version: crate::bluecore2::LOCAL_VERSION,
        features: crate::bluecore2::FEATURES,
        memory: &[],
        buffers: BUFFERS,
        counts_answers: true,
        restart_shows: true,
        stays_us: STAYS_US,
        wakes_us: 0,
    }
}

/// The chip of key `model` on a UART with RTS and CTS, at `step_hz` steps a second: the 6230's sizes and its stay awake
/// behind a packet, and the other times of the 7610's, whose kind of driver both phones have \[D\]. `None`: no such chip
/// here.
#[must_use]
pub fn uart_config(model: &str, step_hz: u64) -> Option<Config> {
    let any = Config {
        buffers: BUFFERS,
        stays_us: STAYS_US,
        ..Config::tja4(step_hz, VERSION)
    };
    match model {
        UART_MODEL_KEY => Some(Config {
            version: UART_VERSION,
            local_version: UART_LOCAL_VERSION,
            features: UART_FEATURES,
            memory: &[(COUNT_AT, 8)],
            ..any
        }),
        BC3_MODEL_KEY => Some(Config {
            local_version: BC3_LOCAL_VERSION,
            features: BC3_FEATURES,
            ..any
        }),
        _ => None,
    }
}
