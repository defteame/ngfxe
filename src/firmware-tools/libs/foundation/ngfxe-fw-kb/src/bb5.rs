// SPDX-License-Identifier: MPL-2.0

//! BB5 `B2` flash files: the device and ASIC types of their block headers. `[C]` is measured on the BB5 corpus by
//! ngfxe's readers (`survey:bb5-packages`), `[D]` stated by a cited prior source. The corpus's token measurements are
//! in [`crate::tokens`].

/// A code of a BB5 block or certificate header: a device type or an ASIC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    /// The byte.
    pub code: u8,
    /// Its name.
    pub name: &'static str,
    /// Where it was measured or read.
    pub src: &'static str,
}

/// The device byte of a BB5 header (NokiaCooker's `TDeviceType`), sorted by code.
#[rustfmt::skip]
pub const DEVICE_TYPES: &[Code] = &[
    Code { code: 0, name: "NOR", src: "[C] survey:bb5-packages: the S40 NOR product and the S60 2nd-edition cellular engine; [D] prior:work" },
    Code { code: 1, name: "NAND", src: "[C] survey:bb5-packages: the S60 2nd-edition application engine; [D] prior:work" },
    Code { code: 3, name: "MuxOneNAND", src: "[C] survey:bb5-packages: the S60 5th-edition product and the S40 NAND product; [D] prior:work" },
    Code { code: 4, name: "MMC", src: "[C] census:bb5: 914 files of the BB5 library address it (the product catalog); [D] prior:work" },
];

/// The ASIC byte of a BB5 header (NokiaCooker's `TASICType`), sorted by code.
#[rustfmt::skip]
pub const ASICS: &[Code] = &[
    Code { code: 0, name: "CMT", src: "[C] survey:bb5-packages: the cellular engine, every product; [D] prior:work" },
    Code { code: 1, name: "APE", src: "[C] survey:bb5-packages: the S60 2nd-edition application engine; [D] prior:work" },
];

/// The name of device type `code`.
#[must_use]
pub fn device_type(code: u8) -> Option<&'static str> {
    DEVICE_TYPES.iter().find(|d| d.code == code).map(|d| d.name)
}

/// The name of ASIC `code`.
#[must_use]
pub fn asic(code: u8) -> Option<&'static str> {
    ASICS.iter().find(|d| d.code == code).map(|d| d.name)
}
