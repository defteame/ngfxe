// SPDX-License-Identifier: MPL-2.0

//! Synthetic pre-built images for the web and desktop trials: dies with no firmware, published into a folder as
//! `ngfxe factory publish` writes it (with a factory stamp), and served.
//!
//! A die is an identity block the machine resolves (an RH-20, `V t0.09`) and patterned or pseudo-random bytes.

use std::path::Path;

use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::{FACTORY_REV, MACHINE_BEHAVIOUR};
use ngfxe_images::manifest::{Producer, file_name};
use ngfxe_images::verify::STAMP_SCHEMA;
use ngfxe_images_publish::publish::{Facts, Others, Publisher};
use ngfxe_testkit::synth::mcu;

/// When the trials' images were made.
const MADE: &str = "2026-09-25T12:00:00Z";

/// A synthetic MCU image of `size` patterned bytes with the end pointer, the entry branch and each of `idents`
/// (`V <version>\n<date>\n<product>\n(test)`, an identity block the catalogue resolves) stamped by `synth::mcu::stamp`.
#[must_use]
pub fn mcu_image(size: u32, idents: &[&str]) -> Vec<u8> {
    let mut img = mcu::patterned(size as usize);
    mcu::stamp(&mut img, idents);
    img
}

/// A synthetic MCU image of `size` bytes with an identity block the library resolves (`synth::mcu::stamp`): patterned
/// when `seed` is 0 (it gzips to almost nothing), else pseudo-random (a member about as large as the die, for a slow
/// transfer).
#[must_use]
pub fn synthetic_die(size: u32, seed: u32) -> Vec<u8> {
    let mut x = seed;
    let mut img: Vec<u8> = (0..size)
        .map(|i| {
            if seed == 0 {
                if i >= 0x4000 {
                    0xFF
                } else {
                    ((i * 131 + 7) % 0xFF) as u8
                }
            } else {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (x >> 24) as u8
            }
        })
        .collect();
    mcu::stamp(&mut img, &["V t0.09\n25-09-26\nRH-20\n(test)"]);
    img
}

/// A whole die of a synthetic RH-20 a phone runs: its identity block over the spin image, the rest erased. The `n`th of
/// them, told from the others by one byte in the middle.
#[must_use]
pub fn running_die(n: u8) -> Vec<u8> {
    let mut die = mcu::spin(0x4000);
    mcu::stamp(&mut die, &["V 04.08\n23-09-26\nRH-20\n(test)"]);
    die.resize(16 << 20, 0xFF);
    let at = die.len() / 2;
    die[at] = 0xFF - n;
    die
}

/// A [`running_die`] whose phone fails again and again and runs on, as a real one does whose software goes on after a
/// data abort: it counts for some 109 million steps, past the first capture of the ring every window's phone has
/// (`--rewind 100M:4`), reads an address nothing answers at, and starts over when the abort returns.
#[must_use]
pub fn failing_die(n: u8) -> Vec<u8> {
    const PROGRAM: [u32; 10] = [
        0xE3A0_0030, //        mov  r0, #0x30        the data abort's handler, in the table the boot ROM's vectors read
        0xE28F_1018, //        add  r1, pc, #0x18    `handler`
        0xE580_1000, //        str  r1, [r0]
        0xE3A0_250D, // again: mov  r2, #0x03400000
        0xE252_2001, // count: subs r2, r2, #1
        0x1AFF_FFFD, //        bne  count
        0xE3A0_340F, //        mov  r3, #0x0F000000  no memory or chip select decodes it
        0xE593_4000, //        ldr  r4, [r3]
        0xEAFF_FFF9, //        b    again
        0xE25E_F004, // handler: subs pc, lr, #4
    ];
    let mut die = running_die(n);
    for (i, word) in PROGRAM.iter().enumerate() {
        die[0x1000 + 4 * i..][..4].copy_from_slice(&word.to_be_bytes());
    }
    die
}

/// What an image is published as. [`Default`]: an RH-20 on `rh20-0901`, `t0.09`, the trials' date.
#[derive(Clone, Copy, Debug)]
pub struct PublishedAs<'a> {
    /// The type designator.
    pub product: &'a str,
    /// The board's id.
    pub board: &'a str,
    /// The firmware's version.
    pub firmware: &'a str,
    /// When it was made (RFC 3339): the folder's and the image's date.
    pub made: &'a str,
}

impl Default for PublishedAs<'static> {
    fn default() -> Self {
        PublishedAs {
            product: "RH-20",
            board: "rh20-0901",
            firmware: "t0.09",
            made: MADE,
        }
    }
}

/// Publishes `die` into `dir` as `build`'s, with its factory stamp: its image id.
pub fn publish(dir: &Path, build: &str, die: &[u8]) -> String {
    publish_as(dir, build, &PublishedAs::default(), die)
}

/// Publishes a real die into `dir` as the registered `build`'s, with the catalogue's product and board: its image id.
///
/// # Panics
///
/// A build the catalogue does not have, or with no pins.
pub fn publish_build(dir: &Path, build: &str, die: &[u8]) -> String {
    let (product, b) = ngfxe_catalogue::CATALOGUE.build(build).expect("a registered build");
    let board = b.pins.expect("its pins").board.id;
    let release = PublishedAs {
        product: product.designator,
        board,
        ..PublishedAs::default()
    };
    publish_as(dir, build, &release, die)
}

/// Publishes `die` into `dir` as `build`'s, as `release` says, with its factory stamp: its image id.
///
/// # Panics
///
/// When the folder cannot be written.
pub fn publish_as(dir: &Path, build: &str, release: &PublishedAs<'_>, die: &[u8]) -> String {
    publish_of(dir, build, release, die, None, (FACTORY_REV, MACHINE_BEHAVIOUR))
}

/// A lay procedure and its pair (the factory's revision, the machine's behaviour).
pub type Laid<'a> = (&'a str, (u32, u32));

/// The lay procedure [`publish_two`]'s images are made by, and its pair: none of the factory's.
pub const TWO: Laid<'static> = ("test-lay", (71, 72));

/// The pair of the lay `procedure` as the apps have it (`lays.json`, made from the sources): an app built with the
/// lay's phones reads an image made by it.
///
/// # Panics
///
/// When no lay with a pair of its own has the name.
#[must_use]
pub fn pair_of_lay(procedure: &str) -> (u32, u32) {
    let at = "src/emulator/libs/app/ngfxe-core/src/generated/lays.json";
    let text = std::fs::read(ngfxe_testkit::corpus::repo_root().join(at)).expect("the lays");
    let lays: Vec<serde_json::Value> = serde_json::from_slice(&text).expect("json");
    let lay = lays
        .iter()
        .find(|l| l["procedure"] == procedure)
        .expect("a lay with a pair of its own");
    let number = |name: &str| u32::try_from(lay[name].as_u64().expect("a number")).expect("a small one");
    (number("factory"), number("machine_behaviour"))
}

/// Publishes `die` with `nand` beside it, a die of two media made by the lay [`TWO`]: its image id.
///
/// # Panics
///
/// When the folder cannot be written.
pub fn publish_two(dir: &Path, build: &str, release: &PublishedAs<'_>, die: &[u8], nand: &[u8]) -> String {
    publish_laid(dir, build, release, die, nand, TWO)
}

/// [`publish_two`] by the lay `lay`: an entry of the registry's part.
///
/// # Panics
///
/// When the folder cannot be written.
pub fn publish_laid(
    dir: &Path,
    build: &str,
    release: &PublishedAs<'_>,
    die: &[u8],
    nand: &[u8],
    lay: Laid<'_>,
) -> String {
    publish_of(dir, build, release, die, Some((nand, lay.0)), lay.1)
}

fn publish_of(
    dir: &Path,
    build: &str,
    release: &PublishedAs<'_>,
    die: &[u8],
    nand: Option<(&[u8], &str)>,
    (factory, machine): (u32, u32),
) -> String {
    let (mut p, _) = Publisher::open(
        dir,
        release.made,
        Producer {
            name: "ngfxe".into(),
            version: "0.1.0".into(),
        },
    )
    .expect("a folder");
    let facts = Facts {
        build: build.into(),
        product: release.product.into(),
        model: "a model".into(),
        firmware: release.firmware.into(),
        firmware_date: "25-09-26".into(),
        board: release.board.into(),
        board_title: String::new(),
        hwid: (release.board == "rh20-0901").then(|| "0901".into()),
        factory,
        machine_behaviour: machine,
        made: release.made.into(),
    };
    let blob = |b: &[u8]| serde_json::json!({"size": b.len(), "sha256": sha256_hex(b).to_string()});
    let mut stamp = serde_json::json!({
        "schema": STAMP_SCHEMA,
        "build": build,
        "key": {"factory": factory, "machine": machine},
        "die": {"image": blob(die)},
    });
    let img = match nand {
        None => p.add(&facts, die, Some(&serde_json::to_vec(&stamp).expect("json"))),
        Some((n, procedure)) => {
            stamp["die"]["media"] = serde_json::json!([{"slot": "soc.nand", "image": blob(n)}]);
            let others = Others {
                procedure,
                media: &[("final.nand".to_owned(), n.to_vec())],
                profile: None,
            };
            p.add_media(&facts, die, others, &serde_json::to_vec(&stamp).expect("json"))
        }
    }
    .expect("published");
    p.finish().expect("the manifest");
    img.id
}

/// Changes a byte in the middle of `id`'s member in `dir` after publishing: what a server must not hand over.
pub fn tamper(dir: &Path, id: &str) {
    let member = dir.join(file_name(id));
    let mut gz = std::fs::read(&member).expect("the member");
    let at = gz.len() / 2;
    gz[at] ^= 0x20;
    std::fs::write(&member, gz).expect("changed");
}

/// Serves the published `images` on a free loopback port at `/images/`, beside the web build `dist`
/// (`crate::web::preview`) or, with no `dist`, alone (`ngfxe_testkit::http`): its origin (`http://127.0.0.1:N`).
#[must_use]
pub fn serve(dist: Option<&Path>, images: &Path) -> String {
    match dist {
        Some(d) => crate::web::preview(d, None, Some(images)),
        None => format!("http://{}", ngfxe_testkit::http::serve_folder(images, "/images/")),
    }
}
