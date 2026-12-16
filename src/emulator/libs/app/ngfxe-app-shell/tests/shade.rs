// SPDX-License-Identifier: MPL-2.0

//! Where a view's picture lays the frame's shade on the glass goes with the view to the page (`SkinView::shade`), so a
//! page that draws a monochrome display flat can leave the picture out there: the built-in packages' looks as the
//! registered boards are offered them.

use ngfxe_app_proto::face::SkinView;
use ngfxe_app_shell::face::catalogue_face;
use ngfxe_app_shell::skin::{builtin, device_of, fitting};

/// The views of `package`'s looks on the board that shows them first.
fn views(package: &str) -> Vec<SkinView> {
    let b = ngfxe_catalogue::CATALOGUE
        .boards()
        .find(|b| {
            ngfxe_catalogue::CATALOGUE
                .default_skin(b.id)
                .is_some_and(|s| s.starts_with(&format!("{package}/")))
        })
        .expect("a board with the package's look first");
    let device = device_of(&catalogue_face(b.id).expect("the board's face"));
    let skins = fitting(&device, &builtin(), &[]);
    skins
        .into_iter()
        .filter(|s| s.package == package)
        .flat_map(|s| s.views)
        .collect()
}

/// The 8310's looks lay the frame's shade over the screen's box and the hole round it; the 6220's lay none.
#[test]
fn a_views_shaded_windows_go_to_the_page() {
    let mono = views("nhm-7");
    assert!(!mono.is_empty());
    for v in &mono {
        let [screen] = v.screens.as_slice() else {
            panic!("{}: one screen", v.id)
        };
        let [x, y, w, h] = screen.rect.map(f64::from);
        assert_eq!(v.shade.len(), 2, "{}: the screen's box and the hole round it", v.id);
        assert_eq!(
            v.shade[0].chords,
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            "{}: the box first",
            v.id
        );
        let (mx, my) = (x + w / 2.0, y + h / 2.0);
        assert!(
            ngfxe_skin::ring::chords_contain(&v.shade[1].chords, mx, my),
            "{}: the hole round it",
            v.id
        );
    }
    let colour = views("rh-20");
    assert!(
        !colour.is_empty() && colour.iter().all(|v| v.shade.is_empty()),
        "a colour phone's look shades no glass"
    );
}
