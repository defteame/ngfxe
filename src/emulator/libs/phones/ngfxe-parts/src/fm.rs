// SPDX-License-Identifier: MPL-2.0

//! FM receivers (L6) on a three-wire bus the firmware bit-bangs over GenIO lines.

use ngfxe_desc::{Fact, FmPart};

/// W/R high selects write mode. Derived: the firmware raises W/R for the write frame and lowers it to read (04.08
/// `0x01385A48`/`0x01385AFE`, 06.34 `0x0110D4D8`/`0x0110D58A`); with the polarity inverted the RADIO test fails.
const WRITE_LEVEL_HIGH: Fact<u8> = Fact::d(1, "survey:boards");

/// The read frame's status bytes 3 and 4 (stereo/IF counter, level/chip id): zero for no station.
const STATUS_NO_STATION: Fact<[u8; 2]> = Fact::s([0x00, 0x00], "survey:boards");

/// Philips TEA5767HN, Nokia code 4341427 ("FM RECEIVER TEA5767HN LQFP40"), in 3-wire mode.
pub static TEA5767HN: FmPart = FmPart {
    name: "TEA5767HN",
    nokia_code: Fact::c(4_341_427, "survey:boards (N356)"),
    write_level: WRITE_LEVEL_HIGH,
    status: STATUS_NO_STATION,
};

/// Philips TEA5757, Nokia code 4341023, fitted at N356 on the LA5.
pub static TEA5757: FmPart = FmPart {
    name: "TEA5757",
    nokia_code: Fact::c(4_341_023, "doc:LA5 parts list issue 13.2 p.26"),
    write_level: Fact::c(1, "doc:Philips TEA5757, 1999-08-26, fig.4"),
    status: Fact::Unknown("the TEA5757 reports tuning and stereo on MO/ST"),
};
