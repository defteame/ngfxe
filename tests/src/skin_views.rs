// SPDX-License-Identifier: MPL-2.0

//! The apps' test skin `e2e-skin`: an `ngfxe.skin/5` package fitting the RH-20, one picture look `main` with four views
//! painted in code, all at one scale.
//!
//! The back shows the main display again (its second placement). Each picture is CC0-1.0 with a source, so the
//! package exports as well as imports.

use std::path::{Path, PathBuf};

/// One view's picture: `w × h` grey, with each of `boxes` (`x0, y0, x1, y1`, its colour) painted over it.
fn picture(w: u32, h: u32, boxes: &[([u32; 4], [u8; 3])]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = boxes
                .iter()
                .rev()
                .find(|([x0, y0, x1, y1], _)| (*x0..*x1).contains(&x) && (*y0..*y1).contains(&y))
                .map_or([90, 90, 100], |(_, c)| *c);
            rgb.extend_from_slice(&c);
        }
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .expect("a PNG header")
            .write_image_data(&rgb)
            .expect("a PNG");
    }
    out
}

const BLACK: [u8; 3] = [0, 0, 0];
const KEY: [u8; 3] = [220, 220, 220];

/// The package's manifest; `author` names the tier that wrote it.
fn manifest(author: &str) -> String {
    let rights = r#""credit": "a test's own pictures, 2026", "licence": "CC0-1.0", "sources": [{ "url": "https://example.org/ngfxe/e2e-skin" }]"#;
    format!(
        r#"{{
  "schema": "ngfxe.skin/5",
  "id": "e2e-skin",
  "title": "a test's own phone, four views",
  "version": 1,
  "author": "{author}",
  "fits": ["RH-20"],
  "looks": [
    {{
      "kind": "picture",
      "id": "main",
      "title": "Main",
      "views": [
        {{
          "side": "front",
          "picture": {{ "file": "front.png", {rights} }},
          "frame": [0, 0, 256, 512],
          "scale": 5.57,
          "screens": [{{ "display": "main", "rect": [64, 64, 128, 128] }}],
          "keys": [
            {{ "key": "lsk", "outline": [[100, 300], [156, 300], [156, 330], [100, 330]] }},
            {{ "key": "5", "outline": [[100, 350, 6], [156, 350, 6], [156, 380, 6], [100, 380, 6]] }}
          ]
        }},
        {{
          "side": "back",
          "picture": {{ "file": "back.png", {rights} }},
          "frame": [0, 0, 256, 512],
          "scale": 5.57,
          "screens": [{{ "display": "main", "rect": [64, 96, 128, 128] }}]
        }},
        {{
          "side": "left",
          "picture": {{ "file": "left.png", {rights} }},
          "frame": [0, 0, 64, 512],
          "scale": 5.57,
          "keys": [
            {{ "key": "volup", "outline": [[20, 140], [44, 140], [44, 200], [20, 200]] }},
            {{ "key": "voldown", "outline": [[20, 210], [44, 210], [44, 270], [20, 270]] }}
          ]
        }},
        {{
          "side": "right",
          "picture": {{ "file": "right.png", {rights} }},
          "frame": [0, 0, 64, 512],
          "scale": 5.57,
          "keys": [
            {{ "key": "power", "outline": [[20, 90], [44, 90], [44, 140], [20, 140]] }}
          ]
        }}
      ]
    }}
  ]
}}
"#
    )
}

/// Checks the package and packs it into `dir/e2e-skin.ngfxe-skin`: its path.
pub fn four_views(dir: &Path, author: &str) -> PathBuf {
    let files = vec![
        ("skin.json".to_owned(), manifest(author).into_bytes()),
        (
            "front.png".to_owned(),
            picture(
                256,
                512,
                &[
                    ([64, 64, 192, 192], BLACK),
                    ([100, 300, 156, 330], KEY),
                    ([100, 350, 156, 380], KEY),
                ],
            ),
        ),
        (
            "back.png".to_owned(),
            picture(
                256,
                512,
                &[([56, 88, 200, 232], [60, 60, 70]), ([64, 96, 192, 224], BLACK)],
            ),
        ),
        (
            "left.png".to_owned(),
            picture(64, 512, &[([20, 140, 44, 200], KEY), ([20, 210, 44, 270], KEY)]),
        ),
        ("right.png".to_owned(), picture(64, 512, &[([20, 90, 44, 140], KEY)])),
    ];
    let (f, _) = ngfxe_skin::v5::Folder::from_files(files).expect("the package reads");
    assert!(f.check().is_ok(), "{:?}", f.check());
    // the apps' tests export it
    assert!(f.check_to_export(&[]).is_ok(), "{:?}", f.check_to_export(&[]));
    let path = dir.join("e2e-skin.ngfxe-skin");
    std::fs::write(&path, f.to_zip().expect("the zip")).expect("the package written");
    path
}

/// The package passes its checks. It runs in the fast tier, since the apps' tests are ignored without their inputs.
#[test]
fn the_four_views_package_is_right() {
    let dir = ngfxe_testkit::scratch::TempDir::new("skin-views").expect("a scratch folder");
    let path = four_views(dir.path(), "skin_views");
    assert!(path.is_file());
}
