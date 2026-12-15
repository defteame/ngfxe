// SPDX-License-Identifier: MPL-2.0

//! Display modules (L6), named for the controller behaviour that answers for them; their ids are the names `--lcd`
//! takes. Which vendor's module a given phone carries is not known, so a board lists the ones that may be fitted as
//! alternatives.

use ngfxe_desc::{CellSize, Fact, GlassColours, GlassDetail, GlassGrain, GlassLook, GlassShadow, ModelKey, PanelPart};

/// The serial panels' controller RAM: 132 × 132 cells.
const RAM_132: Fact<CellSize> = Fact::c(
    CellSize { w: 132, h: 132 },
    "prior:work; survey:boards (the power-on clear, the LDS172 script's scroll lines)",
);

/// The Amazon controller's RAM: 132 × 132 cells, as the serial panels' \[D\]: 06.22 clears all 132 × 132 on each screen,
/// the glass is the 130 × 130 in their middle, and the controller's own size is not read \[U\].
const RAM_AMAZON: Fact<CellSize> = Fact::d(
    CellSize { w: 132, h: 132 },
    "survey:dossiers: build 06.22 on this controller clears all 132 x 132 cells in each screen's colour and paints its \
     frame on rows and columns 2..129 [C:run], centred as on the 132-cell controllers (survey:boards); \
     survey:dossiers (a 130 x 130 glass)",
);

/// The DCT4 page-addressed monochrome module's six 84-byte pages (84 × 48 visible bits). The controller keeps packed
/// bytes rather than colour cells.
const RAM_MONO_84X48: Fact<CellSize> = Fact::c(
    CellSize { w: 84, h: 48 },
    "prior:work; dct4 display capture: 84 x 48 active raster, six page-major 84-byte banks",
);

/// What shows from near in an ordinary reflective monochrome glass, for a module nobody has measured: a part's own
/// record names what is known of it and takes the rest from here. The values start from those fitted, cell by cell, to
/// the glass Nokia drew in its press picture of the 8390, where the three are plain: lines of 2 % of a cell across and
/// 5 to 6 % down, a shadow 78 um to the right and 79 to 102 um down, its blur 73 to 77 um, 59 to 66 % dark, a grain of
/// 8 %. Each record says where it leaves them; the photos are of 8310s.
const DETAIL_ORDINARY: GlassDetail = GlassDetail {
    line_um: Fact::s(
        [12, 12],
        "web: the glass drawn in Nokia's press picture (5 to 8 um across, 18 to 26 um down) and a close video frame of \
         a real one (8 to 11 um both ways); wider lines make small lit text pale",
    ),
    shadow: Fact::s(
        GlassShadow {
            offset_um: [75, 140],
            blur_um: 100,
            dark_pct: 75,
        },
        "web: the glass drawn in Nokia's press picture (78 um right, 79 to 102 um down, blur 73 to 77 um, 59 to 66 % \
         dark), taken a little towards a studio photo, perhaps of a dummy with a printed screen (National Museum of \
         Norway, NMK.2008.0028: 124 um right, 530 um down, blur 440 um, 52 % dark), whose wide shadow blurs small text",
    ),
    grain: Fact::s(
        GlassGrain {
            size_um: 30,
            permille: 53,
        },
        "web: the glass drawn in Nokia's press picture (7.7 % at 5.8 pixels a cell, finer) and two studio photos, \
         perhaps of dummies with a printed screen (National Museum of Norway: 4.8 to 5.3 % at 5.4 pixels a cell, \
         coarser)",
    ),
    own_light_pct: Fact::s(
        40,
        "design: between no shadow under the phone's own light and the whole one; with it a lit screen's shadow is two \
         thirds of an unlit one's, as plain as in the glass drawn in Nokia's press picture, and its text as crisp as \
         without",
    ),
    clear_permille: Fact::s(
        60,
        "web: photos of real glasses with the phone on: a lit phone's (about 70) and those of Nokia's car displays (16 \
         to 29 lit, 63 to 95 unlit); the one drawn in Nokia's press picture shows none",
    ),
};

/// The NHM-7's glass: a transflective monochrome one with white LEDs behind it. Its cells are taller than wide (the
/// 84 × 48 of them fill a 4:3 area), dark on a greenish grey by the room's light, and dark on a pale lilac-blue with
/// the light on.
const GLASS_MONO_84X48: GlassLook = GlassLook {
    pitch_um: Fact::d(
        [320, 420],
        "web: Nokia's front picture of the phone, 84 x 48 cells fitted to its display: 1.32 times as tall as wide \
         (five photos of real phones: 1.26 to 1.30); the size from the body's 97 x 43 mm",
    ),
    round_um: Fact::d(
        [1300, 1900, 800, 500],
        "web: a studio photo of a real phone brought square (National Museum of Norway, NMK.2008.0028), its window \
         against the 84 x 48 cells of its picture: 1.27, 1.92, 0.79 and 0.46 mm, the mean of each side",
    ),
    unlit: Fact::s(
        GlassColours {
            ground: [155, 167, 156],
            ink: [41, 47, 47],
        },
        "web: the hue from a studio photo of a real phone, its screen on and unlit (National Museum of Norway, \
         NMK.2008.0028: the ground 198 205 198 beside a white cover of 226); the lightness chosen between that and two \
         photos in daylight (83 118 96, 145 163 148), so that the light coming on shows; the ink at 5.4 to 1 to it",
    ),
    lit: Fact::s(
        GlassColours {
            ground: [217, 225, 244],
            ink: [42, 40, 74],
        },
        "web: Nokia's front picture, the light on (ground 219 224 234, ink 85 84 84), taken towards the bluer ground \
         and the violet ink of four videos of real phones",
    ),
    detail: GlassDetail {
        line_um: Fact::s(
            [12, 12],
            "web: a close video frame of a real phone, its cells laid over one another: the line 2.5 % of a cell across \
             and 2.7 % down, 8 to 11 um; chosen a little wider, so that it shows at six pixels a cell",
        ),
        clear_permille: Fact::s(
            60,
            "web: a photo of a real phone, its light on (Wikimedia Commons, by Cybula00): at 38 places along the \
             field's left and top edges the empty cells are 24 to 173 per mille darker than the glass, 74 in the middle; \
             chosen a little lower: the field can just be told from the glass, lit and unlit",
        ),
        ..DETAIL_ORDINARY
    },
};

/// An LDS172-class controller (LCD-TYPE `0x16`, driver `hw_lcd_color_lds172.c`).
pub static LDS172: PanelPart = PanelPart {
    id: "lds172",
    title: "LDS172-class controller panel, LCD-TYPE 0x16",
    model: Fact::c(ModelKey("lds172"), "survey:boards"),
    ram: RAM_132,
    glass: None,
};

/// A Samsung X4 controller (LCD-TYPE `0x1A`, driver `hw_lcd_color_x4.c`).
pub static X4: PanelPart = PanelPart {
    id: "x4",
    title: "Samsung X4 controller panel, LCD-TYPE 0x1A",
    model: Fact::c(ModelKey("x4"), "survey:boards"),
    ram: RAM_132,
    glass: None,
};

/// An Epson SED15G10 (S1D15G-class) controller: LCD-TYPE `0x14`, the id the detection falls back to when a panel
/// answers nothing.
pub static SED15G10ITO: PanelPart = PanelPart {
    id: "sed15g10ito",
    title: "Epson SED15G10 ITO (S1D15G-class) controller panel, LCD-TYPE 0x14",
    model: Fact::c(ModelKey("sed15g10ito"), "survey:boards"),
    ram: RAM_132,
    glass: None,
};

/// The "Amazon" active-matrix module (I008, LCD-TYPE `0x1B`): 64K colours at 16 bits a pixel on the 9-bit serial
/// link, a 130 × 130 glass shown whole.
pub static AMAZON_4850833: PanelPart = PanelPart {
    id: "amazon",
    title: "Amazon active-matrix module 4850833, LCD-TYPE 0x1B",
    model: Fact::c(
        ModelKey("amazon"),
        "survey:dossiers (the builds' driver lcd_color_amazon; the run's 16-bit pixels, the view painted); \
         survey:boards",
    ),
    ram: RAM_AMAZON,
    glass: None,
};

/// Nokia's 84 × 48 page-addressed monochrome controller used by the DCT4 NHM-7 family. The model key names the
/// controller behaviour, not a particular glass vendor.
pub static DISPLAY_MONO_84X48: PanelPart = PanelPart {
    id: "display-mono-84x48",
    title: "84 x 48 page-addressed monochrome display controller",
    model: Fact::c(
        ModelKey("display-mono-84x48"),
        "prior:work; dct4 display capture: 0xB0..0xB7 page, 0x10..0x1F/0x00..0x0F column and 504-byte refresh",
    ),
    ram: RAM_MONO_84X48,
    glass: Some(GLASS_MONO_84X48),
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
    glass: None,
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
    glass: None,
};

/// Module 4850339's controller RAM: 132 × 132 cells, as the serial panels' \[S\]; the controller's own size is not
/// read.
const RAM_4850339: Fact<CellSize> = Fact::s(
    CellSize { w: 132, h: 132 },
    "survey:firmware: the TIKU EDGE builds' display drivers (05.50, 04.44): windows to cell 130 (0x82) on both axes, \
     the frame on cells 2..129, as on the 132-cell controllers; survey:tiku-wd2 (the module 4850339, a 130 x 130 \
     glass, 128 x 128 shown)",
);
