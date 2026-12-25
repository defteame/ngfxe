// SPDX-License-Identifier: MPL-2.0

//! What a program draws in 4,096 colours is on a WD2 phone's screen as it draws it. Needs `--features wd2` and the dies in
//! the die cache (`NGFXE_CACHE`; `ngfxe factory build` with `rh51-v4.0421.4` and `nhl10-v5.53.0` makes them): a loud skip
//! without them.
//!
//! On each phone, a program made in code ([`program`]), started from the memory card by the menu's last place: it draws
//! sixteen levels of red, of green, of blue and of grey, in 4,096 and in 65,536 colours by turns. Held of two pictures of
//! each kind: the display driver has the panel in 12 or 16 bits a pixel, and every cell of the glass is the level drawn
//! there, in its own colour, widened from four bits by the panel's table: on the 6600 the one its driver sends, on the
//! 7610, whose driver sends none, the one the model starts with \[D: `ngfxe_part_display::dcs16`\]. The two pictures are so
//! the same on the 7610, and the same but for a level's low bits on the 6600.
//!
//! On the 6600, the one game in either ROM that asks for 4,096 colours, Mix Pix \[C:fw: the calls of `ws32.dll`'s
//! `SetRequiredDisplayMode` in both ROMs\]. From the idle screen of a first start: Menu, Games, Mix Pix, Options, New game.
//! Held:
//!
//! - while the game is on the screen, the display driver has the panel in 12 bits a pixel;
//! - the glass is S60's frame buffer, pixel for pixel, each of the three colours in its place, widened by the table of
//!   sixteen even levels that the driver has for the panel;
//! - the game's own clock moves on the screen, a new picture in every second;
//! - a snapshot taken there goes on to the same screens as the phone it was taken from;
//! - back at the idle screen the panel is in 16 bits again and the glass is the frame buffer as it is;
//!
//! At the end of each session the panel took all it was sent ([`panel_took_all`]).
//!
//! It prints counts, never a picture. No firmware byte is kept.

use ngfxe_card::Image;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::phone::{HOLD, Phone, Start, panel, panel_took_all, s60_frame_buffer};
use ngfxe_tests::wd2::{PHONES, SCREEN, program};
use ngfxe_tests::{fail, read_image};

/// The keys from the idle screen to the game's first puzzle, each with the time given to what it brings, in tenths of a
/// second: Menu, Games in its sixth row's third place, Mix Pix beside the other game, its list past its title picture,
/// Options, New game.
const TO_THE_GAME: [(&str, u64); 13] = [
    ("menu", 20),
    ("down", 5),
    ("down", 5),
    ("down", 5),
    ("down", 5),
    ("down", 5),
    ("right", 5),
    ("right", 5),
    ("select", 25),
    ("right", 10),
    ("select", 60),
    ("lsk", 15),
    ("select", 40),
];
/// The rows down to the card's program in each phone's menu, the last of its places and the second of its row.
const TO_THE_PROGRAM: [usize; 2] = [7, 6];
/// The pixel formats, `COLMOD`'s operands: 12 bits and 16.
const BITS_12: u8 = 3;
/// See [`BITS_12`].
const BITS_16: u8 = 5;

/// The glass against S60's frame buffer: the cells that differ, a cell of the buffer taken as `as_cell` gives it.
fn differ(p: &Phone, build: &str, as_cell: impl Fn(u16) -> u16) -> Result<usize, Failed> {
    let drawn = s60_frame_buffer(&p.f.s, build)?;
    let shown = panel(&p.f.s)?.lcd.ram();
    Ok(shown.iter().zip(&drawn).filter(|&(&s, &d)| s != as_cell(d)).count())
}

/// A 12-bit pixel of the frame buffer, red highest, as the panel's cell by the driver's table: each colour's level twice,
/// or four times for green's six bits.
fn even(v: u16) -> u16 {
    ((v >> 8) & 0xF) << 12 | ((v >> 4) & 0xF) << 7 | (v & 0xF) << 1
}

/// The game (the module's text).
fn game(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_panel {build}");
    let mut p = Phone::first_start(&what, build, read_image(build)?)?;
    c.ok("the idle screen is in 16 bits", panel(&p.f.s)?.lcd.colmod == BITS_16)?;
    for (key, tenths) in TO_THE_GAME {
        p.press(key, HOLD)?;
        p.on(tenths * SECOND / 10)?;
    }
    c.ok("the game is in 12 bits", panel(&p.f.s)?.lcd.colmod == BITS_12)?;
    let off = differ(&p, build, even)?;
    c.ok(
        &format!("the glass is S60's frame buffer but for {off} pixels"),
        off == 0,
    )?;

    let mut seen = vec![p.rows(0..208)];
    for _ in 0..5 {
        p.on(SECOND)?;
        seen.push(p.rows(0..208));
    }
    let moved = seen.windows(2).filter(|w| w[0] != w[1]).count();
    c.ok(&format!("the game's clock moved in {moved} of 5 seconds"), moved == 5)?;

    let start = Start {
        snapshot: Some(p.save()?),
        ..Start::default()
    };
    let mut twin = Phone::open(&format!("{what}: from the snapshot"), read_image(build)?, start)?;
    c.ok("the snapshot starts at its step", twin.at() == p.at())?;
    for _ in 0..3 {
        p.on(SECOND)?;
        twin.on(SECOND)?;
        let same = p.rows(0..208) == twin.rows(0..208) && !p.rows(0..208).is_empty();
        c.ok("the snapshot's screen is the phone's", same)?;
    }
    panel_took_all(c, &twin.f.s)?;
    drop(twin);

    p.press("end", HOLD)?;
    p.on(3 * SECOND)?;
    c.ok(
        "the idle screen is in 16 bits again",
        panel(&p.f.s)?.lcd.colmod == BITS_16,
    )?;
    let off = differ(&p, build, |v| v)?;
    c.ok(&format!("the glass is the frame buffer but for {off} pixels"), off == 0)?;
    panel_took_all(c, &p.f.s)
}

/// The panel's cell at (`x`, `y`) of the program's picture, on the phone at `place` in [`PHONES`]. In 16 bits a level is
/// its four bits twice, cut to five or six \[C:run: S60's frame buffer\]. In 12 bits the 7610's panel widens it to the same
/// \[D\], and the 6600's by empty low bits \[C:fw: the operands of `RGBSET` in its display driver\].
fn drawn(place: usize, colmod: u8, x: usize, y: usize) -> u16 {
    let level = (x / usize::from(program::LEVEL.0)) as u16;
    let (five, six) = if colmod == BITS_12 && place == 1 {
        (level << 1, level << 2)
    } else {
        ((level * 0x11) >> 3, (level * 0x11) >> 2)
    };
    let (red, green, blue) = (five << 11, six << 5, five);
    match y / usize::from(program::LEVEL.1) {
        0 => red,
        1 => green,
        2 => blue,
        _ => red | green | blue,
    }
}

/// The program made in code, on `build`, the phone at `place` (the module's text).
fn ramps(c: &mut Checks, place: usize, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_panel {build}: ramps");
    let card = Image::from_raw(&program::card()).map_err(|e| fail(format!("the program's card: {e}")))?;
    let start = Start {
        card: Some(card.to_file()),
        ..Start::default()
    };
    let mut p = Phone::open(&what, read_image(build)?, start)?;
    p.answers(build)?;
    p.press("menu", HOLD)?;
    p.on(2 * SECOND)?;
    for key in std::iter::repeat_n("down", TO_THE_PROGRAM[place]).chain(["right", "select"]) {
        p.press(key, HOLD)?;
        p.on(SECOND / 2)?;
    }
    for (k, colmod) in [BITS_12, BITS_16, BITS_12, BITS_16].into_iter().enumerate() {
        let by = p.at() + 10 * SECOND;
        while panel(&p.f.s)?.lcd.colmod != colmod {
            if p.at() > by {
                return Err(fail(format!(
                    "{what}: picture {k}: the panel never came to COLMOD {colmod}"
                )));
            }
            p.on(SECOND / 10)?;
        }
        p.on(2 * SECOND)?;
        let l = &panel(&p.f.s)?.lcd;
        c.ok(&format!("picture {k} stands in COLMOD {colmod}"), l.colmod == colmod)?;
        let cols = usize::from(SCREEN.0);
        let off = (l.ram().iter().enumerate())
            .filter(|&(i, &cell)| cell != drawn(place, colmod, i % cols, i / cols))
            .count();
        c.ok(&format!("picture {k} is the program's but for {off} pixels"), off == 0)?;
    }
    p.press("end", HOLD)?;
    p.on(3 * SECOND)?;
    c.ok("the idle screen is in 16 bits", panel(&p.f.s)?.lcd.colmod == BITS_16)?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    let mut trials: Vec<_> = (PHONES.into_iter().enumerate())
        .map(|(place, (build, phone))| {
            trial::on_die(
                &format!("wd2: the {phone} shows a program's colours in 12 bits a pixel as in 16"),
                build,
                false,
                move |c| ramps(c, place, build),
            )
        })
        .collect();
    let (build, phone) = PHONES[1];
    trials.push(trial::on_die(
        &format!("wd2: a game in 4,096 colours is on the {phone}'s screen as it draws it"),
        build,
        false,
        move |c| game(c, build),
    ));
    trial::run(trials);
}
