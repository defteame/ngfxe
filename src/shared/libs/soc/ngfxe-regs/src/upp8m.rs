// SPDX-License-Identifier: MPL-2.0

//! The UPP8M: its MMIO blocks as the MCU addresses them.

/// The UPP8M's MMIO blocks (base, size, name) from the firmware's own access-control table (flash `0x016CC318`, 22
/// blocks, identical in every DCT-4 image) \[C\], sorted by base. `SCU`/`RxM` at `0x06010600`/`0x06010700` and `CDMA`
/// at `0x06011000` are named by size and elimination \[D\].
pub const BLOCKS: [(u32, u32, &str); 22] = [
    (0x0600_0000, 0x00E, "RHEA"),
    (0x0600_2000, 0x00E, "LEAD3MMI"),
    (0x0600_8000, 0x028, "DSPPLL"),
    (0x0600_9000, 0x028, "MCUPLL"),
    (0x0600_A000, 0x028, "ACCPLL"),
    (0x0600_B000, 0x008, "DSPMIF"),
    (0x0600_C000, 0x01A, "EBUSC"),
    (0x0600_D000, 0x016, "STI"),
    (0x0600_F000, 0x014, "TESTIF"),
    (0x0601_0000, 0x12E, "CTSI"),
    (0x0601_0200, 0x050, "PUP"),
    (0x0601_0300, 0x00C, "CODER"),
    (0x0601_0400, 0x042, "UIF"),
    (0x0601_0500, 0x08E, "ACCIF"),
    (0x0601_0600, 0x016, "SCU"),
    (0x0601_0700, 0x016, "RxM"),
    (0x0601_0800, 0x016, "SIMIF"),
    (0x0601_0900, 0x05C, "MFI"),
    (0x0601_0A00, 0x002, "BIF"),
    (0x0601_0B00, 0x012, "GPRSCIP"),
    (0x0601_1000, 0xC20, "CDMA"),
    (0x0610_0000, 0x20C, "BRAIN"),
];

#[cfg(test)]
mod tests {
    use super::BLOCKS;

    #[test]
    fn the_blocks_are_sorted_apart_and_named_once() {
        for w in BLOCKS.windows(2) {
            let ((a, size, name), (b, _, next)) = (w[0], w[1]);
            assert!(a + size <= b, "{name} at {a:#010X} reaches {next} at {b:#010X}");
        }
        for (k, (_, size, name)) in BLOCKS.iter().enumerate() {
            assert!(*size > 0, "{name} is empty");
            assert!(
                BLOCKS[k + 1..].iter().all(|(_, _, n)| n != name),
                "{name} is named twice"
            );
        }
    }
}
