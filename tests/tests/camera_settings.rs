// SPDX-License-Identifier: MPL-2.0

//! Every phone with a camera opens with whatever its configuration has in front of it: this device's camera asked for
//! on demand or always, the test card, a picture file, no camera at all. The settings are the ones the page has
//! ([`settings`]), and each start is planned as the apps plan it (`ngfxe_app_shell::launch::plan`), so a board that a
//! setting does not suit fails here, not as a phone that a person can't start.
//!
//! No firmware: a synthetic image of each family on each board of it, opened and not run. The workspace's run has the
//! families of the default build; the gate's `features-camera-settings` has them all.

use std::collections::BTreeSet;
use std::path::Path;

use ngfxe_app_model::options::{BoardTraits, CameraChoice, PhoneOptions};
use ngfxe_app_shell::image::{MachineInfo, PhoneImage};
use ngfxe_app_shell::launch::{self, Place};
use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::card::board_card;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_proto::payload::Scene;
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;
use ngfxe_testkit::synth;

/// The page's types, made from the protocol's: the camera's setting is one of them.
const PROTOCOL: &str = "../src/emulator/libs/app/ngfxe-core/src/generated/protocol.ts";

/// The picture file's name and its one colour.
const PICTURE: &str = "grey.png";
const GREY: [u8; 3] = [0x55, 0x55, 0x55];

/// The size of what is looked at of the camera's picture.
const LOOK: (u16, u16) = (8, 6);

/// Every setting a page can have for the camera, read from its own type, so one more is tried here by itself.
fn settings() -> Vec<CameraChoice> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(PROTOCOL);
    let types = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let line = types
        .lines()
        .find_map(|l| l.strip_prefix("export type CameraChoice = "))
        .expect("the page's type of the camera's setting");
    line.trim_end_matches(';')
        .split(" | ")
        .map(|v| serde_json::from_str(v).unwrap_or_else(|e| panic!("{v}: {e}")))
        .collect()
}

/// An image that opens on every board of `family`, made in code.
fn image(family: &str) -> Vec<u8> {
    match family {
        "upp" | "upp-omap1" => synthetic::synthetic_image(),
        "tiku" => synth::tiku::image(&synth::tiku::TikuSpec::typical(7)),
        "wd2" => synth::wd2::core(7).file,
        other => panic!("the family {other} has no image made in code here: add one"),
    }
}

/// `board` on `image` as the apps start it with `setting`, and what is in front of its camera then, `None` where the
/// phone has no camera.
fn seen(board: &str, image: Vec<u8>, setting: CameraChoice) -> Option<Vec<u8>> {
    let what = format!("{board} with the camera's setting {setting:?}");
    let card = board_card(board).unwrap_or_else(|e| panic!("{board}: {e}"));
    let phone = PhoneImage {
        ok: true,
        machine: Some(MachineInfo {
            traits: BoardTraits {
                camera: card.camera,
                ..BoardTraits::default()
            },
            ..MachineInfo::default()
        }),
        ..PhoneImage::default()
    };
    let options = PhoneOptions {
        board: board.to_owned(),
        camera: setting,
        camera_file: PICTURE.to_owned(),
        keep_state: false,
        ..PhoneOptions::default()
    };
    let place = Place {
        image: "synthetic.img",
        slug: "synthetic",
        die: "",
        rtc: "",
        has_die: false,
        empty_die: false,
        settings_due: false,
    };
    let mut plan = launch::plan(&phone, &options, &place, |_| true).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(plan.notes.is_empty(), "{what}: {:?}", plan.notes);
    // the phone's own DSP code, which every family runs
    plan.options.machine.dsp = DspChoice::Lle;
    let picture = Scene {
        name: PICTURE.to_owned(),
        width: 4,
        height: 3,
        rgb: GREY.repeat(4 * 3),
    };
    let inputs = SessionInputs {
        image: Some(Ok(image)),
        camera: (setting == CameraChoice::File).then_some(Ok(picture)),
        ..SessionInputs::default()
    };
    let s = Session::open_app(plan.options, inputs).unwrap_or_else(|e| panic!("{what} does not open: {:?}", e.lines));
    let seen = s.camera_preview(LOOK.0, LOOK.1);
    assert_eq!(s.cameras().len(), usize::from(seen.is_some()), "{what}");
    seen
}

#[test]
fn every_phone_with_a_camera_opens_with_every_setting_of_it() {
    let settings = settings();
    assert!(settings.len() >= 5, "{settings:?}");
    let pixels = usize::from(LOOK.0) * usize::from(LOOK.1);
    let mut families = BTreeSet::new();
    for f in CATALOGUE.families {
        for board in f.products.iter().flat_map(|p| p.boards) {
            if !board_card(board.id)
                .unwrap_or_else(|e| panic!("{}: {e}", board.id))
                .camera
            {
                continue;
            }
            families.insert(f.name);
            let image = image(f.name);
            let card = seen(board.id, image.clone(), CameraChoice::Pattern).expect("a camera");
            assert!(
                card.chunks_exact(3).any(|p| p != &card[..3]),
                "{}: the test card",
                board.id
            );
            for &setting in &settings {
                let want = match setting {
                    // asked for once the phone uses it: the test card until then
                    CameraChoice::Ask | CameraChoice::Pattern => Some(card.clone()),
                    CameraChoice::File => Some(GREY.repeat(pixels)),
                    // black until the first picture comes
                    CameraChoice::Live => Some(vec![0; pixels * 3]),
                    CameraChoice::None => None,
                };
                assert!(
                    seen(board.id, image.clone(), setting) == want,
                    "{}: another picture with {setting:?}",
                    board.id
                );
            }
        }
    }
    assert!(!families.is_empty(), "no phone has a camera");
    #[cfg(all(feature = "tiku", feature = "wd2", feature = "upp-omap1"))]
    assert_eq!(
        families.into_iter().collect::<Vec<_>>(),
        ["tiku", "upp", "upp-omap1", "wd2"]
    );
}
