// SPDX-License-Identifier: MPL-2.0

//! A view's outlines imported from an SVG drawing and exported to one, for the editor (`Command::SkinImportSvg`,
//! `Command::SkinExportSvg`, both hosts' rule; `docs/formats/skin.md#outlines-from-svg`): the manifest as an editor
//! keeps it, read by the format's reader; the import done by `ngfxe_skin::v5::svg::import` against the face of a board
//! the package names; and the manifest answered in canonical text with the import's report. Nothing is written or used:
//! the editor takes the answer as one step.

use ngfxe_app_proto::protocol::{SkinSvgExported, SkinSvgImported, SkinSvgOutcome, SkinSvgRow, SkinSvgUnknown};
use ngfxe_catalogue::CATALOGUE;
use ngfxe_skin::Device;
use ngfxe_skin::v5::Package;
use ngfxe_skin::v5::svg::{self, Outcome};

/// The face the names are of: `board`'s, else the running phone's board `running` where the package names it, else
/// the first registered board the package names.
fn face(p: &Package, board: Option<&str>, running: Option<&str>) -> Result<Device, String> {
    let faces: Vec<Device> = CATALOGUE
        .boards()
        .filter_map(|b| ngfxe_catalogue::face::board_face(&CATALOGUE, b).ok())
        .map(|f| crate::skin::device_of(&f))
        .collect();
    if let Some(b) = board {
        return faces
            .into_iter()
            .find(|d| d.id == b)
            .ok_or_else(|| format!("no board `{b}` is registered"));
    }
    let named: Vec<Device> = faces.into_iter().filter(|d| p.names(d)).collect();
    let pick = running.and_then(|r| named.iter().position(|d| d.id == r)).unwrap_or(0);
    named.into_iter().nth(pick).ok_or_else(|| {
        format!(
            "the package names no phone this ngfxe knows (`fits`: {}): the names of its drawing have no face to be \
             held to",
            p.fits.join(", ")
        )
    })
}

/// The drawing `svg` imported into the view `view` of the manifest `text`, whose picture is `size` pixels.
///
/// # Errors
/// A manifest that does not read, a view it lacks, a drawing that does not read or whose units are not the picture's
/// pixels, or no face to hold its names to.
pub fn imported(
    text: &str,
    view: &str,
    svg_text: &str,
    size: [u16; 2],
    board: Option<&str>,
    running: Option<&str>,
) -> Result<SkinSvgImported, String> {
    let p = Package::parse(text)?;
    let d = face(&p, board, running)?;
    let i = svg::import(&p, view, svg_text.as_bytes(), size, &d)?;
    let rows = i
        .rows
        .iter()
        .map(|r| SkinSvgRow {
            name: r.name.clone(),
            item: r.item.clone(),
            outcome: match r.outcome {
                Outcome::Replaced => SkinSvgOutcome::Replaced,
                Outcome::Added => SkinSvgOutcome::Added,
                Outcome::LeftAlone => SkinSvgOutcome::LeftAlone,
                Outcome::Refused => SkinSvgOutcome::Refused,
            },
            reason: r.reason.clone(),
            line: r.line,
            outline: r.outline.as_ref().map(ngfxe_skin::ring::Ring::text),
            rect: r.rect,
        })
        .collect();
    let unknown = i
        .unknown
        .iter()
        .map(|u| SkinSvgUnknown {
            name: u.name.clone(),
            element: u.element.clone(),
            line: u.line,
        })
        .collect();
    Ok(SkinSvgImported {
        manifest: i.package.to_json(),
        rows,
        unknown,
        lines: i.lines(),
    })
}

/// The view `view` of the manifest `text`, whose picture is `size` pixels, exported as an SVG drawing.
///
/// # Errors
/// A manifest that does not read, or a view it lacks.
pub fn exported(text: &str, view: &str, size: [u16; 2]) -> Result<SkinSvgExported, String> {
    let p = Package::parse(text)?;
    let e = svg::export(&p, view, size)?;
    Ok(SkinSvgExported {
        svg: e.svg,
        notes: e.notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A package of one view for a registered phone: its `fits` the first board's product.
    fn package() -> (String, String) {
        let b = CATALOGUE
            .boards()
            .filter_map(|b| ngfxe_catalogue::face::board_face(&CATALOGUE, b).ok())
            .map(|f| crate::skin::device_of(&f))
            .find(|d| d.keys.iter().any(|k| k.name == "5"))
            .expect("a registered board with a key 5");
        let text = format!(
            r#"{{
  "schema": "ngfxe.skin/5",
  "id": "mine",
  "title": "Mine",
  "version": 1,
  "author": "A. Person",
  "fits": ["{}"],
  "looks": [
    {{
      "kind": "picture",
      "id": "grey",
      "title": "Grey",
      "views": [
        {{
          "side": "front",
          "picture": {{ "file": "front.png", "credit": "A. Person, 2026", "licence": "CC0-1.0",
                        "sources": [{{ "url": "https://example.org/front.png" }}] }},
          "frame": [0, 0, 200, 400],
          "keys": [ {{ "key": "5", "outline": [[10, 10], [30, 10], [30, 30], [10, 30]] }} ]
        }}
      ]
    }}
  ]
}}
"#,
            b.product
        );
        (text, b.product)
    }

    #[test]
    fn a_drawing_is_imported_into_the_manifest_an_editor_keeps() {
        let (text, product) = package();
        let drawing = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 400\">\n\
                       <rect id=\"key-5\" x=\"12\" y=\"12\" width=\"20\" height=\"20\" rx=\"4\"/>\n\
                       <rect id=\"key-99\" x=\"50\" y=\"50\" width=\"20\" height=\"20\"/>\n\
                       <path id=\"path3\" d=\"M0 0h1v1z\"/></svg>";
        let i = imported(&text, "grey/front", drawing, [200, 400], None, None).unwrap();
        assert_eq!(
            i.rows.iter().map(|r| (r.name.as_str(), r.outcome)).collect::<Vec<_>>(),
            [("key-5", SkinSvgOutcome::Replaced), ("key-99", SkinSvgOutcome::Refused)]
        );
        assert_eq!(
            i.rows[0].outline.as_deref(),
            Some("[[12, 12, 4], [32, 12, 4], [32, 32, 4], [12, 32, 4]]")
        );
        assert_eq!(i.rows[1].reason, format!("the {product} has no key 99 (line 3)"));
        assert_eq!(i.unknown.len(), 1);
        let back = Package::parse(&i.manifest).unwrap();
        assert_eq!(
            back.looks[0].views()[0].keys[0].outline.text(),
            i.rows[0].outline.clone().unwrap()
        );
        let e = exported(&i.manifest, "grey/front", [200, 400]).unwrap();
        assert!(
            e.svg.contains("<path d=\"M 16 12 L 28 12 A 4 4 0 0 1 32 16 "),
            "{}",
            e.svg
        );
        assert!(e.svg.contains("id=\"key-5\""));
    }

    #[test]
    fn what_makes_it_impossible_is_said() {
        let (text, _) = package();
        let ok = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 400\"/>";
        assert!(imported("{", "grey/front", ok, [200, 400], None, None).is_err());
        assert_eq!(
            imported(&text, "grey/back", ok, [200, 400], None, None).unwrap_err(),
            "the look `grey` has no view back; its views are front"
        );
        assert_eq!(
            imported(&text, "grey/front", ok, [200, 400], Some("no-such-board"), None).unwrap_err(),
            "no board `no-such-board` is registered"
        );
        let other = text.replace("\"fits\": [\"", "\"fits\": [\"QQ-");
        assert!(
            imported(&other, "grey/front", ok, [200, 400], None, None)
                .unwrap_err()
                .starts_with("the package names no phone this ngfxe knows")
        );
        assert!(exported(&text, "grey/front@open", [200, 400]).is_err());
    }
}
