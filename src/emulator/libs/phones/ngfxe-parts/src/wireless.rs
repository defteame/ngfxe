// SPDX-License-Identifier: MPL-2.0

//! The radios beside the cellular one (L6): Bluetooth chips and a wireless network's controller. A chip's host
//! interface (a UART, a PCM link, a memory bus) and its wake and reset lines are the board's.

use ngfxe_desc::{BluetoothPart, Fact, ModelKey, WlanPart};

/// CSR's BC213143A (BlueCore2), on the TIKU EDGE boards up to HWID 0700: a UART and a PCM link.
pub static BC213143A_4370975: BluetoothPart = BluetoothPart {
    name: "CSR BC213143A (BlueCore2)",
    nokia_code: Fact::c(
        4_370_975,
        "survey:tiku-wd2: CSR BC213143A (BlueCore2) 4370975 up to HWID 0700", // not-a-model-name: the part's own range
    ),
    model: Fact::c(
        ModelKey("bc213143a"),
        "the TIKU firmware the survey read, at the module's UART and lines: its link, its start and its sleep \
         (survey:tiku-wd2, ngfxe-part-wireless's bc213143a)",
    ),
};

/// CSR's BC213143A-17 (BlueCore2 with its program in a ROM), on the 9500's application engine: a UART and a PCM link.
pub static BC213143A_17_4370975: BluetoothPart = BluetoothPart {
    name: "CSR BC213143A-17 (BlueCore2)",
    nokia_code: Fact::c(
        4_370_975,
        "doc:ra2 (the parts list and the baseband chapter: BC213143A-17-RK-E4, Nokia 4370975)", // not-a-model-name: the part's own range
    ),
    model: Fact::c(
        ModelKey("bc213143a-17"),
        ape_cmt_builds!(
            "(the software, 05.22: its Bc02_uart1.pdd and H4PlusHci.dll, at the chip's UART and lines: its link, its \
             start and its sleep) [C:fw]; ngfxe-part-wireless's bc213143a"
        ),
    ),
};

/// CSR's BC313143A11 (BlueCore3 with its program in a ROM), on the 7710's application engine: a UART and a PCM link.
pub static BC313143A11: BluetoothPart = BluetoothPart {
    name: "CSR BC313143A11 (BlueCore3)",
    nokia_code: Fact::Unknown("the parts list's code isn't in the product catalog"),
    model: Fact::c(
        ModelKey("bc313143a11"),
        ape_touch_builds!(
            "(the software, 4.10.0: its bc02_uart1.pdd and btchipman.dll, at the chip's UART and lines: its link, its \
             start and its sleep) [C:fw]; ngfxe-part-wireless's bc213143a"
        ),
    ),
};

/// ST's TJA4, on the TIKU EDGE boards from HWID 0720 with its peripheral parts: a UART and a PCM link.
pub static TJA4_4376355: BluetoothPart = BluetoothPart {
    name: "ST TJA4",
    nokia_code: Fact::c(4_376_355, "survey:tiku-wd2: ST TJA4 4376355 from HWID 0720"), // not-a-model-name: its own range
    model: Fact::d(
        ModelKey("bc213143a"),
        "the same firmware drives it on the same lines with the same link, start and sleep: nothing in 05.50 tells the \
         two modules apart at this interface (survey:tiku-wd2, ngfxe-part-wireless's bc213143a)",
    ),
};

/// The LRB-5 module as fitted. The host port and pins are recorded on the board.
pub static LRB5_0700101: BluetoothPart = BluetoothPart {
    name: "LRB-5 BT202E",
    nokia_code: Fact::c(700_101, wd2_rohs!("N430")),
    model: Fact::d(
        ModelKey("lrb5"),
        "survey:wd2-6600: the registers 5.53.0's btldd.ldd uses, and hci.dll above it (ngfxe-part-wireless's lrb5)", // not-a-model-name: the survey's id
    ),
};

/// TI's TNETW1100B, an IEEE 802.11b controller: an ARM7 with 64 KiB of RAM, started by its host.
pub static TNETW_4377023: WlanPart = WlanPart {
    name: "TI TNETW1100B", // not-a-model-name: the chip's own name
    nokia_code: Fact::c(
        4_377_023,
        "the product catalog, the parts.unusual cell of the first two-node Communicator's folder: 'WLAN on the APE: ... \
         MAC/baseband (an ARM7 with 64 kB SRAM inside; ...; Nokia 4377023)'",
    ),
    model: Fact::c(
        ModelKey("tnetw1100b"), // not-a-model-name: the chip's own name
        ape_cmt_builds!(
            "(the software, 05.22: its WlanPdd.pdd and the program it lays into the chip; ngfxe-part-wireless's tnetw)"
        ),
    ),
};
