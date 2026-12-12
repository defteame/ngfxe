// SPDX-License-Identifier: MPL-2.0

//! Display modules (L6), named for the controller behaviour that answers for them; their ids are the names `--lcd`
//! takes. Which vendor's module a given phone carries is not known, so a board lists the ones that may be fitted as
//! alternatives.

use ngfxe_desc::{CellSize, Fact, ModelKey, PanelPart};

/// The serial panels' controller RAM: 132 × 132 cells.
const RAM_132: Fact<CellSize> = Fact::c(
    CellSize { w: 132, h: 132 },
    "prior:work; survey:boards (the power-on clear, the LDS172 script's scroll lines)",
);

/// The Amazon controller's RAM: 132 × 132 cells, as the serial panels' \[D\]; the glass is 130 × 130 and the
/// controller's own size is not read \[U\].
const RAM_AMAZON: Fact<CellSize> = Fact::d(
    CellSize { w: 132, h: 132 },
    "survey:dossiers: build 06.22 on this controller paints its rows and columns 2..129 [C:run], centred as on the \
     132-cell controllers (survey:boards); survey:dossiers (a 130 x 130 glass)",
);

/// The DCT4 page-addressed monochrome module's six 84-byte pages (84 × 48
/// visible bits). The controller keeps packed bytes rather than colour cells.
const RAM_MONO_84X48: Fact<CellSize> = Fact::c(
    CellSize { w: 84, h: 48 },
    "prior:work; dct4 display capture: 84 x 48 active raster, six page-major 84-byte banks",
);

/// An LDS172-class controller (LCD-TYPE `0x16`, driver `hw_lcd_color_lds172.c`).
pub static LDS172: PanelPart = PanelPart {
    id: "lds172",
    title: "LDS172-class controller panel, LCD-TYPE 0x16",
    model: Fact::c(ModelKey("lds172"), "survey:boards"),
    ram: RAM_132,
};

/// A Samsung X4 controller (LCD-TYPE `0x1A`, driver `hw_lcd_color_x4.c`).
pub static X4: PanelPart = PanelPart {
    id: "x4",
    title: "Samsung X4 controller panel, LCD-TYPE 0x1A",
    model: Fact::c(ModelKey("x4"), "survey:boards"),
    ram: RAM_132,
};

/// An Epson SED15G10 (S1D15G-class) controller: LCD-TYPE `0x14`, the id the detection falls back to when a panel
/// answers nothing.
pub static SED15G10ITO: PanelPart = PanelPart {
    id: "sed15g10ito",
    title: "Epson SED15G10 ITO (S1D15G-class) controller panel, LCD-TYPE 0x14",
    model: Fact::c(ModelKey("sed15g10ito"), "survey:boards"),
    ram: RAM_132,
};

/// The "Amazon" active-matrix module (I008, LCD-TYPE `0x1B`): 64K colours at 16 bits a pixel on the 9-bit serial
/// link, a 130 × 130 glass with 128 × 128 shown.
pub static AMAZON_4850833: PanelPart = PanelPart {
    id: "amazon",
    title: "Amazon active-matrix module 4850833, LCD-TYPE 0x1B",
    model: Fact::c(
        ModelKey("amazon"),
        "survey:dossiers (the builds' driver lcd_color_amazon; the run's 16-bit pixels, the view painted); \
         survey:boards",
    ),
    ram: RAM_AMAZON,
};

/// Nokia's 84 × 48 page-addressed monochrome controller used by the DCT4
/// NHM-7 family. The model key names the controller behaviour, not a
/// particular glass vendor.
pub static DISPLAY_MONO_84X48: PanelPart = PanelPart {
    id: "display-mono-84x48",
    title: "84 x 48 page-addressed monochrome display controller",
    model: Fact::c(
        ModelKey("display-mono-84x48"),
        "prior:work; dct4 display capture: 0xB0..0xB7 page, 0x10..0x1F/0x00..0x0F column and 504-byte refresh",
    ),
    ram: RAM_MONO_84X48,
};

/// The TIKU EDGE boards' display module 4850339 with its Sharp panel: a 130 × 130 glass, 128 × 128 shown, 65K colours,
/// on the die's 8-bit display port. No document names a command; the display model answers what the drivers send.
pub static LR38860: PanelPart = PanelPart {
    id: "lr38860",
    title: "Sharp LR38860 on the display module 4850339 (130 x 130, 65K colours)",
    model: Fact::c(
        ModelKey("lr38860"),
        "survey:firmware: the TIKU EDGE builds' display drivers (05.50 0x095804.., 04.44 hw_lcd_color_lr38860.c): \
         the probe names SHARP on ID1 0x83; one command stream for both makers",
    ),
    ram: RAM_4850339,
};

/// The same module by its Seiko panel, whose controller no document or driver names (the firmware's generic display
/// port driver serves it \[D\]).
pub static SEIKO_4850339: PanelPart = PanelPart {
    id: "seiko-4850339",
    title: "the Seiko panel of the display module 4850339 (130 x 130, 65K colours)",
    model: Fact::c(
        ModelKey("seiko-4850339"),
        "survey:firmware: the TIKU EDGE builds' display driver (05.50 0x095804..): the probe names SEIKO on ID1 \
         0x29; the Sharp panel's command stream",
    ),
    ram: RAM_4850339,
};

/// Module 4850339's controller RAM: 132 × 132 cells, as the serial panels' \[S\]; the controller's own size is not
/// read.
const RAM_4850339: Fact<CellSize> = Fact::s(
    CellSize { w: 132, h: 132 },
    "survey:firmware: the TIKU EDGE builds' display drivers (05.50, 04.44): windows to cell 130 (0x82) on both axes, \
     the frame on cells 2..129, as on the 132-cell controllers; survey:tiku-wd2 (the module 4850339, a 130 x 130 \
     glass, 128 x 128 shown)",
);
