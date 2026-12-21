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

/// The 96 x 65 monochrome module's nine pages of 96 bytes, the ninth's lowest bit the last row.
const RAM_MONO_96X65: Fact<CellSize> = Fact::c(
    CellSize { w: 96, h: 65 },
    "census:dct4 (the display drivers of the builds that fit it send 9 pages of 96 bytes, 864 bytes a frame); \
     doc:L3 L4 Issue 1 2004-02, engine chapter p.29 (96 x 65, full dot matrix)",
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

/// The RM-4's glass: a monochrome one with two white LEDs at its side. Its cells are a little taller than wide, and the
/// field of cells sits towards the right of the window. Dark grey on a grey-green by the room's light, and maroon on a
/// warm white with the light on.
const GLASS_MONO_96X65: GlassLook = GlassLook {
    pitch_um: Fact::s(
        [274, 316],
        "web: Nokia's drawn front of the phone in its user guide, the window 30.6 x 24.4 mm against the body's 46 mm \
         (doc: the service manual's size, 107 x 46 x 21 mm), and a close photo of a real phone's lit display (Legacy \
         Portable Computing Wiki, GtrxAC, CC BY-SA 4.0), its idle screen fitted cell by cell: the window 111.6 cells \
         across and 77.1 down, a cell 1.16 times as tall as wide; estimated",
    ),
    round_um: Fact::s(
        [2480, 1600, 1800, 2210],
        "web: the same close photo, the window's edges against the fitted cells: 9.1, 5.1, 6.6 and 7.0 cells (left, top, \
         right, bottom) at the pitch above; estimated",
    ),
    unlit: Fact::s(
        GlassColours {
            ground: [157, 170, 148],
            ink: [41, 47, 47],
        },
        "web: the median of three real phones with the light off, each screen measured against its phone's light-grey \
         face: a video indoors (YouTube heIsWpqBgkc: 158 171 141), a short video in daylight (157 169 162), and a close \
         photo (137 175 148) and the worn front (Legacy Portable Computing Wiki, Realtimeless: 146 173 149), which show \
         one phone and count once; all for measuring only. The lightness that of the 84 x 48 glass, so that the light \
         coming on shows; the ink that glass's too, which the daylight video's dark grey text bears out",
    ),
    lit: Fact::s(
        GlassColours {
            ground: [229, 224, 224],
            ink: [60, 46, 47],
        },
        "web: the median of four real phones lit, each brought to the 84 x 48 glass's lightness: two videos indoors \
         (YouTube heIsWpqBgkc, 39 frames: 240 221 218; Mzj5h2w9Plw, 69 frames: 233 223 225), a photo in daylight against \
         the phone's light-grey face (226 224 228) and 21 close photos (Legacy Portable Computing Wiki, GtrxAC: 226 225 \
         222); a fifth photo, an article's, much bluer (164 225 255), left out as an outlier; all for measuring only. The \
         ink: the median of each source's ink against its own ground, which takes the light's colour out (red 1.40, \
         green 0.88 and blue 0.94 of its lightness), made as dark as the photos' lost contrast calls for",
    ),
    detail: DETAIL_ORDINARY,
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

/// The NAXOS module's controller RAM: 98 × 70 cells, its glass's size. Read in the Nokia 1600's 7.02 and in its
/// service bulletin SB-002, version 9 (`doc:rh64/Service Bulletins/SB-002 version 9`).
const RAM_NAXOS: Fact<CellSize> = Fact::c(
    CellSize { w: 98, h: 70 },
    "survey:firmware (7.02: the display driver's size is 98 x 70, 0x01103686, and its start-up clears columns 0 to \
     97 of rows 0 to 69); survey:boards (the board's service bulletin SB-002 version 9: the spare part \"LCD PM \
     98x70 RGB CSTN COG Naxos VE\")",
);

/// The NAXOS module of the 96 × 68 colour phones (spare part 4850859, from September 2007 4851068): a 98 × 70 glass,
/// 65K colours at 16 bits a pixel on the 9-bit serial link. The firmware (the Nokia 1600's 7.02) has drivers for three
/// makers' panels and tells them by the id bytes \[C:fw\]; TPO's with the ST7628 is modelled \[S: which a given phone
/// has is not known\].
pub static NAXOS_ST7628: PanelPart = PanelPart {
    id: "st7628",
    title: "NAXOS module, its TPO panel with the ST7628 controller (98 x 70, 65K colours)",
    model: Fact::c(
        ModelKey("st7628"),
        "survey:firmware (7.02: the probe, 0x0110347A, names TPO on ID1 0x45 with ID3 0x0E, and ST7628 on an ID2 of \
         0xD6 or more)",
    ),
    ram: RAM_NAXOS,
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

/// The 96 x 65 monochrome module by its Samsung controller. The software that fits it knows three controllers, from
/// Philips, Samsung and ST, tells them apart by two of the four identity lines, and takes this one where none answers.
/// Which one a given phone carries is not known.
pub static S6B0727: PanelPart = PanelPart {
    id: "s6b0727",
    title: "Samsung S6B0727 on the 96 x 65 monochrome display module",
    model: Fact::c(
        ModelKey("s6b0727"),
        "ngfxe:docs/architecture/families/upp.md#the-96-x-65-monochrome-display (the identity its driver asks for, \
         and the commands it sends)",
    ),
    ram: RAM_MONO_96X65,
    glass: Some(GLASS_MONO_96X65),
};

/// The RH-18's glass: the 2300's in shape and by the room's light, lit by two yellow-green LEDs at its side. A real
/// 1100's idle screen fills its window as the 2300's glass does, so the 2300's cells, window and unlit colours stand;
/// only its lit colours are its own. Its two LEDs: the engine chapter
/// (`doc:rh18/L3 L4 Issue 2 2004-07 RH-18 RH-36 RH-38/07-rh18-engine` p.24).
const GLASS_MONO_96X65_YELLOW_GREEN: GlassLook = GlassLook {
    pitch_um: Fact::s(
        [274, 316],
        "web: a real phone's idle screen photographed square on (Wikimedia Commons, Mux8cont, CC0, for measuring \
         only), its signal and battery bars and its top and bottom lines 26.7 x 20.8 mm against the body's 106 mm: \
         the 96 x 65 glass's 26.3 x 20.5 mm within the photo's reading, so that glass's pitch is taken; estimated",
    ),
    lit: Fact::s(
        GlassColours {
            ground: [197, 236, 175],
            ink: [42, 53, 36],
        },
        "web: Nokia's picture of the phone lit in its user guide for Taiwan, p.2 (141 169 125), its hue brought to the \
         96 x 65 glass's lit lightness, and the ink as much darker as that glass's; Nokia's press photos 04 and 05 show \
         it a little bluer (148 173 143; 131 148 130, its keys lit too). doc: L3 L4 Issue 2 2004-07, engine chapter p.24 (two side-firing \
         super yellow-green LEDs). No real phone's lit screen measured; estimated",
    ),
    ..GLASS_MONO_96X65
};

/// The RH-18's display module 4850341 on the S6B0727: the 2300's controller and glass, lit yellow-green.
pub static S6B0727_YELLOW_GREEN: PanelPart = PanelPart {
    id: "s6b0727",
    title: "Samsung S6B0727 on the 96 x 65 monochrome display module 4850341, lit yellow-green",
    model: Fact::c(
        ModelKey("s6b0727"),
        "ngfxe:docs/architecture/families/upp.md#the-96-x-65-monochrome-display (the identity its driver asks for, \
         and the commands it sends)",
    ),
    ram: RAM_MONO_96X65,
    glass: Some(GLASS_MONO_96X65_YELLOW_GREEN),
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

/// The 6600's module I005. The driver distinguishes two classes by an id read and neither controller is named
/// \[C:fw: 5.53.0's lcd.ldd, id test against 0x83\].
pub static TFT_4850343: PanelPart = PanelPart {
    id: "4850343",
    title: "Display module 4850343 (176 x 208, 65K colours)",
    model: Fact::s(
        ModelKey("4850343"),
        "survey:wd2-6600: 5.53.0's lcd.ldd [C:fw], the panel class on the eight-bit display port is unconfirmed", // not-a-model-name: the survey's id
    ),
    ram: Fact::d(
        CellSize { w: 176, h: 208 },
        "doc:nhl10/Iss4/02-nhl10-partslist p. 6 (I005, the glass size taken for the RAM)", // not-a-model-name: the document set's id
    ),
    glass: None,
};

/// The 7610's display module 4850831: a 176 × 208 active-matrix TFT, 65K colours, on the die's 8-bit display port. No
/// document names its controller; the display model answers what the drivers send.
pub static TFT_4850831: PanelPart = PanelPart {
    id: "4850831",
    title: "Display module 4850831 (176 x 208, 65K colours)",
    model: Fact::c(
        ModelKey("4850831"),
        wd2_builds!(
            "(the boot's and lcd.ldd's drivers: a DCS command set with 16-bit addresses, an id read and a panel class \
             made of it; no text names the controller) [C:fw]"
        ),
    ),
    ram: Fact::d(
        CellSize { w: 176, h: 208 },
        concat!(
            wd2_manual!("02", "partslist p. 6: 'LCD_MODULE_176X208'"),
            "; ",
            wd2_builds!(
                "(the boot fills columns 0 to 175 of rows 0 to 207, and no driver opens a window past them) [C:fw]; \
                 the controller's RAM is taken as the glass [D]"
            )
        ),
    ),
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
