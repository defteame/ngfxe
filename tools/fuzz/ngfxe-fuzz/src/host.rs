// SPDX-License-Identifier: MPL-2.0

//! The host's parsers: `ngfxe run`'s command line, every option-value grammar, the apps' key map and the phone
//! folder's files; a person's own picture and sound, the pre-built images' manifest and gzip members, a registry's
//! index and parts.

use ngfxe_app_model::folder::ImageStamp;
use ngfxe_app_model::ini::IniReader;
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_model::recent::Recent;
use ngfxe_app_model::{keycode, keymap};
use ngfxe_args::native;
use ngfxe_args::values::{self, HostKind};
use ngfxe_emu_proto::options::CellOptions;

use crate::{argv, pick, split_nul, text};

/// `ngfxe run`'s grammar (`ngfxe_args::native::parse_run`; the arguments NUL-separated after `ngfxe`).
pub fn args_native(data: &[u8]) {
    let mut args = vec!["ngfxe".to_owned()];
    args.extend(argv(data));
    let _ = native::parse_run(args);
}

/// Every option-value grammar of `ngfxe_args::values`, one per selector.
pub fn args_values(data: &[u8]) {
    let (sel, rest) = pick(data);
    let t = text(rest);
    match sel % 15 {
        0 => {
            let _ = values::count(&t);
        }
        1 => {
            let _ = values::step_count(&t);
        }
        2 => {
            let _ = values::address(&t);
        }
        3 => {
            let _ = values::flash_id(&t);
        }
        4 => {
            let mut points = Vec::new();
            for spec in t.split('\u{0}') {
                let _ = values::snapshot_at(&mut points, spec);
            }
        }
        5 => {
            let _ = values::rewind(&t, u32::from(sel >> 4) * 4);
        }
        6 => {
            let _ = values::abort_at(&t);
        }
        7 => {
            let mut cell = CellOptions::default();
            let _ = values::net_cell(&mut cell, &t);
        }
        8 => {
            let kind = match sel >> 4 & 3 {
                0 => HostKind::Sms,
                1 => HostKind::Call,
                _ => HostKind::Hangup,
            };
            let _ = values::net_host(kind, &t);
        }
        9 => {
            let _ = values::fbus_send(&t);
        }
        10 => {
            let _ = values::fbus_until(&t);
        }
        11 => {
            let _ = values::fbus_walk(&t);
        }
        12 => {
            let mut windows = Vec::new();
            let _ = values::mmio_windows(&mut windows, &t);
        }
        13 => {
            let mut mask = 0u32;
            let _ = values::uem_regs(&mut mask, &t);
        }
        _ => {
            let mut pcs = Vec::new();
            let _ = values::watches(&mut pcs, &t);
        }
    }
}

/// Phone-key names as a board spells them (the built-in map's targets).
const PHONE_KEYS: &[&str] = &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "#", "up", "down", "left", "right", "lsk", "rsk", "send",
    "end", "volup", "voldown", "power", "charger", "headset", "hook", "simout",
];

/// The apps' key map (`ngfxe_app_model::keymap`), read as the built-in map is (every phone-key name as written) and as
/// a phone's page reads it (against its key names). The lines of the map the page found, formatted back, must parse to
/// the same keys and targets (the format's contract; an entry's `line` is where it was read, which formatting changes;
/// a key that goes by its name has none, and one that the text took away does so again), with no error where the text
/// had none and no shortcut moved (the format writes `[keys]` alone: a map the page refuses for a
/// key the browser keeps is refused again, and a moved `[shortcuts.web]` shortcut is back on its built-in key). Without
/// a names list the contract has a known gap: a name ending in a CR before a `; comment` is taken as written (the
/// comment cut trims only spaces and tabs) and does not survive formatting. Read by a phone with fewer keys, a line for
/// a key it lacks and another phone has is a note, never an error the full phone would not also give. The key-spec and
/// INI readers under it.
pub fn keymap(data: &[u8]) {
    let t = text(data);
    let _ = keymap::parse(&t, None, false);
    let parsed = keymap::parse(&t, Some(keymap::PhoneKeys::of(PHONE_KEYS)), false);
    let formatted = parsed.map.format();
    let again = keymap::parse(&formatted, Some(keymap::PhoneKeys::of(PHONE_KEYS)), false);
    // a phone without the last five keys, the full set the vocabulary: no more errors than the full phone gives, and
    // its map binds none of the keys it lacks
    let few = PHONE_KEYS.get(..PHONE_KEYS.len() - 5).unwrap_or(PHONE_KEYS);
    let fewer = keymap::parse(&t, Some(keymap::PhoneKeys::among(few, PHONE_KEYS)), false);
    assert!(
        fewer.errors.len() <= parsed.errors.len() && fewer.map.entries.iter().all(|e| few.contains(&e.target.as_str())),
        "a phone with fewer keys: {:?} against {:?}",
        fewer.errors,
        parsed.errors
    );
    let pairs = |m: &keymap::KeyMap| {
        let lines = m.entries.iter().filter(|e| e.line > 0);
        lines.map(|e| (e.key, e.target.clone())).collect::<Vec<_>>()
    };
    let moved_none = parsed.shortcuts == keymap::parse("", None, false).shortcuts;
    assert!(
        pairs(&again.map) == pairs(&parsed.map) && (again.errors.is_empty() || !parsed.is_ok() || !moved_none),
        "a formatted key map did not parse back to its keys: {formatted:?} -> {:?}",
        again.errors
    );
    let _ = keycode::parse_spec(&t);
    for _ in IniReader::new(&t).take(100_000) {}
}

/// The phone folder's files: the backup domain's RTC file (`ngfxe_host::rtc`: a cell that reads must read back from
/// the text written for it), the folder's image stamp, the launcher's recent list, a phone's options as its
/// `options.toml` holds them, and the INI reader under an options text.
pub fn phone_files(data: &[u8]) {
    let (sel, rest) = pick(data);
    let t = text(rest);
    let base = PhoneOptions::default();
    match sel % 5 {
        0 => {
            if let Ok(saved) = ngfxe_host::rtc::parse(rest) {
                let text = ngfxe_host::rtc::to_native_text(&ngfxe_host::rtc::format(&saved.cell, saved.saved_unix));
                assert!(
                    ngfxe_host::rtc::parse(&text).is_ok_and(|again| again == saved),
                    "an RTC file written for a cell that read did not read back to it"
                );
                let _ = ngfxe_host::rtc::advanced(&saved, 1_790_000_000);
            }
        }
        1 => {
            let _ = ImageStamp::from_toml(&t);
        }
        2 => {
            let _ = Recent::from_toml(&t);
        }
        3 => {
            let _ = PhoneOptions::from_toml(&t, &base);
        }
        _ => for _ in IniReader::new(&t).take(100_000) {},
    }
}

/// A person's own picture and sound, as the host services read them: a camera's picture (`ngfxe_host::image::decode`:
/// `--camera FILE`, and a picture dropped for the camera on the web; PNG, BMP, binary PPM) and the microphone's WAV
/// (`ngfxe_host::wav::read`, `--mic`). A WAV that reads, its header written again for its rate and samples, reads back
/// to the same rate and samples.
pub fn picture(data: &[u8]) {
    let (sel, rest) = pick(data);
    if sel % 2 == 0 {
        let _ = ngfxe_host::image::decode(rest);
        return;
    }
    let Ok(w) = ngfxe_host::wav::read(rest) else { return };
    let mut again = ngfxe_host::wav::header(w.rate, w.samples.len() as u64).to_vec();
    again.extend(w.samples.iter().flat_map(|s| s.to_le_bytes()));
    assert!(
        ngfxe_host::wav::read(&again).is_ok_and(|back| back.rate == w.rate && back.samples == w.samples),
        "a WAV that read, written again, did not read back to its samples"
    );
}

/// The pre-built images' manifest (`ngfxe_images::Manifest::read`, from a registry a person may name) and the
/// gzip member a die is published in (`ngfxe_images::gzip::gunzip`). A manifest that reads writes its file, which reads
/// back to it; a member that unpacks, packed again, unpacks to the same bytes.
pub fn images(data: &[u8]) {
    let (sel, rest) = pick(data);
    if sel % 2 == 0 {
        let Ok(m) = ngfxe_images::Manifest::read(rest) else {
            return;
        };
        let text = m.to_json();
        let back = ngfxe_images::Manifest::read(text.as_bytes()).expect("a manifest's own file reads");
        assert_eq!(back.to_json(), text, "a manifest's file did not read back to itself");
        return;
    }
    let Ok(out) = ngfxe_images::gzip::gunzip(rest, 1 << 20) else {
        return;
    };
    let again = ngfxe_images::gzip::gzip(&out);
    assert!(
        ngfxe_images::gzip::gunzip(&again, 1 << 20).is_ok_and(|back| back == out),
        "a gzip member that unpacked, packed again, did not unpack to its bytes"
    );
}

/// How many flash images a registry's index and its part `named` list, read as a program that runs phones of more than
/// one medium, of the lay `test-lay`, reads them.
pub(crate) fn flash_images(index: &[u8], named: &ngfxe_registry::PartRef, part: &[u8]) -> Option<usize> {
    use ngfxe_images::listing::{Reads, add_part, read};
    let lays = [ngfxe_images::offer::Lay {
        procedure: "test-lay".to_owned(),
        by: ngfxe_images::offer::This {
            factory: 2,
            machine_behaviour: 9,
        },
    }];
    let reads = Reads {
        lays: &lays,
        ..Reads::ONE
    };
    let mut l = read(index, reads).ok()?;
    add_part(&mut l, named, part, reads).ok()?;
    Some(l.manifest.images.len())
}

/// A registry's index and a part it names (`ngfxe_registry::Index::read`, `ngfxe_registry::read::read_part`), as a
/// person adds a registry: the bytes up to a NUL the index, the rest a part it may name (its size and SHA-256 those of
/// the bytes). An index that reads writes its JSON, which reads back to the same index. Its flash images are read of both
/// (`ngfxe_images::listing`), as a program that runs the phones of a lay of its own reads them.
pub fn registry(data: &[u8]) {
    let (index, part) = split_nul(data);
    let named = ngfxe_registry::PartRef {
        url: "part.json".to_owned(),
        size: part.len() as u64,
        sha256: ngfxe_digest::sha256_hex(part).to_string(),
        title: String::new(),
        kinds: Vec::new(),
        products: Vec::new(),
        count: None,
    };
    let _ = flash_images(index, &named, part);
    let Ok(mut read) = ngfxe_registry::Index::read(index) else {
        return;
    };
    let text = read.index.to_json();
    let back = ngfxe_registry::Index::read(text.as_bytes()).expect("an index's own JSON reads");
    assert_eq!(
        back.index.to_json(),
        text,
        "an index's JSON did not read back to itself"
    );
    let _ = ngfxe_registry::read_part(part, &named, &mut read);
}
