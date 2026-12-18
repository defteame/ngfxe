// SPDX-License-Identifier: MPL-2.0

//! A monochrome display's glass on one sheet, to set a part's values by (`GlassLook` in `ngfxe-parts`): a phone's
//! picture at two to eight canvas pixels a cell, unlit, half lit and lit, each flat and beside it as it is drawn, with
//! a corner of it enlarged at the row's end. Look at it at 100 %. It also says what a frame costs to paint.
//!
//! ```text
//! cargo run --release -p ngfxe-app-driver --example glass_sheet -- FRAME.png BOARD SHEET.png [NAME=VALUE ...]
//! ```
//!
//! `FRAME.png` is the phone's own picture, a pixel a cell (`ngfxe run IMAGE --screenshot FRAME.png --shot-scale 1`). The
//! board's values come from its display part; `NAME=VALUE` tries others, by the names of `FaceGlass` and `GlassDetail`:
//! `blur=80`, `shadow=60,120`, `ground=150,160,150`. `strength=150` draws what shows from near as strongly as the
//! *Strength* of *Realistic LCD* does at 150 %. The sheet shows the firmware's screen: it is not written into a git work
//! tree.

#![allow(
    clippy::print_stdout,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a tool at the command line: its arguments, two files and the host's clock"
)]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match sheet::main() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(why) => {
            println!("glass_sheet: {why}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod sheet {
    use std::time::Instant;

    use ngfxe_app_driver::display::Picture;
    use ngfxe_app_driver::display::glass::Painter;
    use ngfxe_app_proto::glass::FaceGlass;
    use ngfxe_app_shell::face::{catalogue_face, glass_of};

    /// The scales shown, canvas pixels a cell.
    const SCALES: [u32; 5] = [2, 3, 4, 6, 8];
    /// The lights shown, percent.
    const LIGHTS: [u8; 3] = [0, 50, 100];
    /// The strength's name among the values.
    const STRENGTH: &str = "strength=";
    /// The sheet round the pictures, and how far they stand apart.
    const GREY: [u8; 3] = [48, 48, 48];
    const GAP: usize = 16;
    /// The cells of the enlarged corner, and how wide it is about, sheet pixels.
    const CORNER: [usize; 2] = [20, 14];
    const CORNER_WIDE: usize = 320;

    /// Paints a picture, its count told it.
    type Paint<'a> = Box<dyn FnMut(u32, &mut Picture) -> bool + 'a>;

    pub(super) fn main() -> Result<(), String> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [frame, board, sheet, values @ ..] = &args[..] else {
            return Err("FRAME.png BOARD SHEET.png [NAME=VALUE ...]".to_owned());
        };
        let to = std::path::absolute(sheet).map_err(|e| format!("{sheet}: {e}"))?;
        if ngfxe_host::files::inside_git_tree(&to) {
            return Err(format!("refusing to write {sheet}: it is inside a git work tree"));
        }
        let data = std::fs::read(frame).map_err(|e| format!("{frame}: {e}"))?;
        let picture = ngfxe_host::image::decode(&data).map_err(|e| format!("{frame}: {e}"))?;
        let face = catalogue_face(board)?;
        let size = face.lcd;
        if [picture.w, picture.h].map(u64::from) != size.map(u64::from) {
            let ([w, h], [cols, rows]) = ([picture.w, picture.h], size);
            return Err(format!(
                "{frame}: {w} x {h} pixels, and the display has {cols} x {rows} cells: a pixel a cell (--shot-scale 1)"
            ));
        }
        let glass = face.glass.ok_or_else(|| format!("{board} has no monochrome display"))?;
        let (strength, values): (Vec<&String>, Vec<&String>) = values.iter().partition(|v| v.starts_with(STRENGTH));
        let glass = values.iter().try_fold(glass_of(&glass), |g, v| with(g, v))?;
        println!("{glass:?}");

        let mut painter = Painter::new(glass);
        for v in strength {
            painter.strength(v[STRENGTH.len()..].parse().map_err(|e| format!("{v}: {e}"))?);
        }
        let mut rows = Vec::new();
        for scale in SCALES {
            let margin = u32::from(size[0]) * scale / 10;
            let mut row = Vec::new();
            for light in LIGHTS {
                for paint in [Painter::paint, Painter::paint_detailed] {
                    let mut p = Picture::default();
                    if !paint(&mut painter, Some(&picture.rgb), size, scale, margin, light, &mut p) {
                        return Err("the frame is not the phone's own picture".to_owned());
                    }
                    row.push(p);
                }
            }
            for at in [1, LIGHTS.len() * 2 - 1] {
                row.push(enlarged(&row[at], scale, margin));
            }
            rows.push(row);
            println!(
                "{scale} px a cell: {}",
                cost(&mut painter, &picture.rgb, size, scale, margin)
            );
        }
        let (rgb, w, h) = together(&rows);
        let png = ngfxe_host::png::encode_rgb(&rgb, w as u32, h as u32, 1).ok_or("the sheet is too large")?;
        std::fs::write(sheet, png).map_err(|e| format!("{sheet}: {e}"))
    }

    /// `glass` with one value of its own or of its detail's changed, `name=1` or `name=1,2,3`.
    fn with(glass: FaceGlass, change: &str) -> Result<FaceGlass, String> {
        let (name, value) = change.split_once('=').ok_or_else(|| format!("{change}: NAME=VALUE"))?;
        let mut all = serde_json::to_value(glass).map_err(|e| e.to_string())?;
        let own = if all.get(name).is_some() {
            Some(&mut all)
        } else {
            all.get_mut("detail")
        };
        let slot = own
            .and_then(|o| o.get_mut(name))
            .ok_or_else(|| format!("{name}: no such value"))?;
        let text = if slot.is_array() {
            format!("[{value}]")
        } else {
            value.to_owned()
        };
        *slot = serde_json::from_str(&text).map_err(|e| format!("{change}: {e}"))?;
        serde_json::from_value(all).map_err(|e| format!("{change}: {e}"))
    }

    /// The first cells of `p`, its glass beside them, each canvas pixel a block.
    fn enlarged(p: &Picture, scale: u32, margin: u32) -> Picture {
        let scale = scale as usize;
        let from = (margin as usize).saturating_sub(2 * scale);
        let whole = [p.width, p.height].map(|s| s as usize - from);
        let [w, h]: [usize; 2] = core::array::from_fn(|i| (CORNER[i] * scale).min(whole[i]));
        let k = (CORNER_WIDE / w.max(1)).max(1);
        let mut rgba = Vec::with_capacity(w * h * k * k * 4);
        for y in 0..h * k {
            for x in 0..w * k {
                let at = ((from + y / k) * p.width as usize + from + x / k) * 4;
                rgba.extend_from_slice(&p.rgba[at..at + 4]);
            }
        }
        Picture {
            width: (w * k) as u32,
            height: (h * k) as u32,
            rgba,
        }
    }

    /// Every row of pictures, one under another.
    fn together(rows: &[Vec<Picture>]) -> (Vec<u8>, usize, usize) {
        let wide = |row: &[Picture]| row.iter().map(|p| p.width as usize + GAP).sum::<usize>() + GAP;
        let high = |row: &[Picture]| row.iter().map(|p| p.height as usize).max().unwrap_or(0) + GAP;
        let w = rows.iter().map(|r| wide(r)).max().unwrap_or(0);
        let h = rows.iter().map(|r| high(r)).sum::<usize>() + GAP;
        let mut rgb: Vec<u8> = GREY.iter().copied().cycle().take(w * h * 3).collect();
        let mut top = GAP;
        for row in rows {
            let mut left = GAP;
            for p in row {
                for (y, line) in p.rgba.chunks_exact(p.width as usize * 4).enumerate() {
                    let at = ((top + y) * w + left) * 3;
                    for (to, px) in rgb[at..].chunks_exact_mut(3).zip(line.chunks_exact(4)) {
                        to.copy_from_slice(&px[..3]);
                    }
                }
                left += p.width as usize + GAP;
            }
            top += high(row);
        }
        (rgb, w, h)
    }

    /// What painting costs, milliseconds: the size made ready, then a frame flat, with its detail, and with the light
    /// changed too.
    fn cost(painter: &mut Painter, rgb: &[u8], size: [u16; 2], scale: u32, margin: u32) -> String {
        const TIMES: u32 = 100;
        let mut p = Picture::default();
        let mut timed = |times: u32, mut paint: Paint<'_>| {
            let from = Instant::now();
            for i in 0..times {
                let _ = paint(i, &mut p);
            }
            from.elapsed().as_secs_f64() * 1000.0 / f64::from(times)
        };
        let ready = {
            let mut fresh = Painter::new(*painter.glass());
            timed(
                1,
                Box::new(move |_, p| fresh.paint_detailed(None, size, scale, margin, 0, p)),
            )
        };
        let flat = timed(
            TIMES,
            Box::new(|_, p| painter.paint(Some(rgb), size, scale, margin, 100, p)),
        );
        let same = timed(
            TIMES,
            Box::new(|_, p| painter.paint_detailed(Some(rgb), size, scale, margin, 100, p)),
        );
        let other = timed(
            TIMES,
            Box::new(|i, p| painter.paint_detailed(Some(rgb), size, scale, margin, (i % 100) as u8, p)),
        );
        format!(
            "{ready:.2} ms to make ready; a frame flat {flat:.2}, detailed {same:.2}, its light changing {other:.2}"
        )
    }
}
