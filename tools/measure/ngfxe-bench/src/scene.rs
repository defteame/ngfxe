// SPDX-License-Identifier: MPL-2.0

//! The camera class's still 352 × 288 scene: part-camera's `PATTERN_BARS` (studio range) over a grey ramp. It is
//! written once as a binary PPM that the held states' maker reads (`ngfxe run --camera FILE`) and read back for the
//! bench's machine (`crate::machine::scene`); the same path gives both machines the same options identity.

use std::path::Path;

use ngfxe_part_camera::PATTERN_BARS;

/// The sensor's size: CIF, 352 × 288 (the VV6450 module behind the board's camera accelerator).
pub(crate) const W: u32 = 352;
/// ...
pub(crate) const H: u32 = 288;

/// The scene's pixels, RGB888 row-major: the eight bars over the top two thirds, a grey ramp left to right below.
#[must_use]
pub(crate) fn pixels() -> Vec<u8> {
    let (w, h) = (W as usize, H as usize);
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let px = if y < h * 2 / 3 {
                PATTERN_BARS[x * PATTERN_BARS.len() / w]
            } else {
                let g = (x * 255 / (w - 1)) as u8;
                [g, g, g]
            };
            rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&px);
        }
    }
    rgb
}

/// Writes the scene to `path` as a binary PPM (P6, maxval 255), unless it is there already with these bytes.
///
/// # Errors
///
/// The file cannot be written.
pub(crate) fn write(path: &Path) -> Result<(), String> {
    let mut bytes = format!("P6\n{W} {H}\n255\n").into_bytes();
    bytes.extend_from_slice(&pixels());
    if std::fs::read(path).is_ok_and(|b| b == bytes) {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scene_round_trips_through_its_ppm() {
        let dir = std::env::temp_dir().join(format!("ngfxe-bench-scene-{}", std::process::id()));
        let p = dir.join("scene.ppm");
        write(&p).unwrap();
        let s = crate::machine::scene(&std::fs::read(&p).unwrap(), "scene.ppm").unwrap();
        assert_eq!(s.size(), (W, H));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
