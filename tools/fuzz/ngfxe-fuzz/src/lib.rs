// SPDX-License-Identifier: MPL-2.0

//! The fuzz harnesses: one per parser family, their synthetic seeds, and the stable fuzz smoke that runs them. The
//! families: the snapshot loader, the traces, the scenario and key-map readers, the session's protocol and option
//! grammars, the DSP translator's profile, every firmware format and decompressor, the network codecs, and what reads
//! bytes the emulator does not control (the gateway's content rules, the operator's IP network, the PC's readers, a
//! person's skin packages, pictures and sounds, a phone's files and its personal data, the pre-built images' and the registries' files) — each harness a thin
//! function over the parsers' public entry points taking the fuzzer's bytes, the first of them a selector ([`pick`])
//! where one input drives several entry points.
//!
//! Two drivers run them, so neither can drift from the other: `tools/fuzz/ngfxe-fuzz-targets/` (cargo-fuzz: one
//! `fuzz_target!` per entry of [`TARGETS`], libFuzzer's coverage feedback, a nightly, `cargo xtask fuzz` in the `long`
//! tier) and this crate's
//! `tests/smoke.rs` (stable: each harness fed its [`seeds`] mutated and random inputs, thousands per harness, in every
//! `fast` tier). A harness passes when nothing panics and every property it states holds: a DR4T that reads writes back
//! byte for byte, opaque snapshot sections re-save byte for byte, a decoded options set re-encodes to itself, a
//! formatted key map parses back to itself, rendered command-line options parse back to themselves. Errors are fine; a
//! panic, an abort, a hang or an unbounded allocation is a finding.
//!
//! The inputs are synthetic only: seeds come from the crates' own encoders and `ngfxe-testkit`'s builders, never from a
//! firmware image, and the corpora libFuzzer grows live outside the tree.
//!
//! The feature `lzx-unwinds` (on by default) runs the LZX decoder, whose `lzxd` asserts on malformed input and which
//! the tools catch by unwinding; cargo-fuzz's build turns it off, because libFuzzer's panic hook aborts before any
//! unwinding and would report the caught assert as a crash.

pub mod content;
pub mod emu;
pub mod formats;
pub mod fw;
pub mod host;
pub mod media;
pub mod net;
pub mod personal;
pub mod seeds;
pub mod skin;

/// One harness: its name (the cargo-fuzz target's), the function, and its seeds.
#[derive(Clone, Copy)]
pub struct Target {
    /// The name, also `tools/fuzz/ngfxe-fuzz-targets/fuzz_targets/<name>.rs`.
    pub name: &'static str,
    /// The harness.
    pub run: fn(&[u8]),
    /// Valid synthetic inputs to start from (mutated by the smoke, written to libFuzzer's corpus).
    pub seeds: fn() -> Vec<Vec<u8>>,
}

/// Every harness.
pub const TARGETS: &[Target] = &[
    Target {
        name: "d4sn",
        run: emu::d4sn,
        seeds: seeds::d4sn,
    },
    Target {
        name: "snap_schema",
        run: emu::snap_schema,
        seeds: seeds::snap_schema,
    },
    Target {
        name: "dr4t",
        run: emu::dr4t,
        seeds: seeds::dr4t,
    },
    Target {
        name: "lst1",
        run: emu::lst1,
        seeds: seeds::lst1,
    },
    Target {
        name: "scenario",
        run: emu::scenario,
        seeds: seeds::scenario,
    },
    Target {
        name: "proto",
        run: emu::proto,
        seeds: seeds::proto,
    },
    Target {
        name: "replay_log",
        run: emu::replay_log,
        seeds: seeds::replay_log,
    },
    Target {
        name: "keys",
        run: emu::keys,
        seeds: seeds::keys,
    },
    Target {
        name: "session_spec",
        run: emu::session_spec,
        seeds: seeds::session_spec,
    },
    Target {
        name: "xlat_profile",
        run: emu::xlat_profile,
        seeds: seeds::xlat_profile,
    },
    Target {
        name: "args_native",
        run: host::args_native,
        seeds: seeds::args,
    },
    Target {
        name: "args_values",
        run: host::args_values,
        seeds: seeds::args_values,
    },
    Target {
        name: "keymap",
        run: host::keymap,
        seeds: seeds::keymap,
    },
    Target {
        name: "phone_files",
        run: host::phone_files,
        seeds: seeds::phone_files,
    },
    Target {
        name: "mcu",
        run: fw::mcu,
        seeds: seeds::mcu,
    },
    Target {
        name: "signatures",
        run: fw::signatures,
        seeds: seeds::signatures,
    },
    Target {
        name: "codec",
        run: fw::codec,
        seeds: seeds::codec,
    },
    Target {
        name: "crypt",
        run: fw::crypt,
        seeds: seeds::crypt,
    },
    Target {
        name: "kb",
        run: fw::kb,
        seeds: seeds::kb,
    },
    Target {
        name: "vfs_path",
        run: fw::vfs_path,
        seeds: seeds::vfs_path,
    },
    Target {
        name: "installer",
        run: formats::installer,
        seeds: seeds::installer,
    },
    Target {
        name: "archive",
        run: formats::archive,
        seeds: seeds::archive,
    },
    Target {
        name: "dp",
        run: formats::dp,
        seeds: seeds::dp,
    },
    Target {
        name: "phoenix",
        run: formats::phoenix,
        seeds: seeds::phoenix,
    },
    Target {
        name: "ppm",
        run: formats::ppm,
        seeds: seeds::ppm,
    },
    Target {
        name: "pm",
        run: formats::pm,
        seeds: seeds::pm,
    },
    Target {
        name: "symbian",
        run: formats::symbian,
        seeds: seeds::symbian,
    },
    Target {
        name: "fbus",
        run: net::fbus,
        seeds: seeds::fbus,
    },
    Target {
        name: "gsm",
        run: net::gsm,
        seeds: seeds::gsm,
    },
    Target {
        name: "gateway",
        run: net::gateway,
        seeds: seeds::gateway,
    },
    Target {
        name: "ipnet",
        run: net::ipnet,
        seeds: seeds::ipnet,
    },
    Target {
        name: "syncml",
        run: net::syncml,
        seeds: seeds::syncml,
    },
    Target {
        name: "pc_link",
        run: net::pc_link,
        seeds: seeds::pc_link,
    },
    Target {
        name: "link_guard",
        run: net::link_guard,
        seeds: seeds::link_guard,
    },
    Target {
        name: "ws",
        run: net::ws,
        seeds: seeds::ws,
    },
    Target {
        name: "content",
        run: content::content,
        seeds: seeds::content,
    },
    Target {
        name: "media",
        run: media::media,
        seeds: seeds::media,
    },
    Target {
        name: "mms",
        run: media::mms,
        seeds: seeds::mms,
    },
    Target {
        name: "mail",
        run: media::mail,
        seeds: seeds::mail,
    },
    Target {
        name: "cnt",
        run: media::cnt,
        seeds: seeds::cnt,
    },
    Target {
        name: "fat",
        run: media::fat,
        seeds: seeds::fat,
    },
    Target {
        name: "lffs",
        run: media::lffs,
        seeds: seeds::lffs,
    },
    Target {
        name: "volumes",
        run: media::volumes,
        seeds: seeds::volumes,
    },
    Target {
        name: "frames",
        run: media::frames,
        seeds: seeds::frames,
    },
    Target {
        name: "personal",
        run: personal::personal,
        seeds: seeds::personal,
    },
    Target {
        name: "phone_media",
        run: media::phone_media,
        seeds: seeds::phone_media,
    },
    Target {
        name: "files_followed",
        run: media::files_followed,
        seeds: seeds::files_followed,
    },
    Target {
        name: "skin",
        run: skin::skin,
        seeds: seeds::skin,
    },
    Target {
        name: "picture",
        run: host::picture,
        seeds: seeds::picture,
    },
    Target {
        name: "images",
        run: host::images,
        seeds: seeds::images,
    },
    Target {
        name: "registry",
        run: host::registry,
        seeds: seeds::registry_index,
    },
];

/// The harness named `name`.
#[must_use]
pub fn target(name: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.name == name)
}

/// The fuzzer's first byte as a selector (0 when there is none) and the rest: `[selector] ++ payload` is how the
/// seeds of a multi-entry harness are written.
#[must_use]
pub fn pick(data: &[u8]) -> (u8, &[u8]) {
    data.split_first().map_or((0, data), |(sel, rest)| (*sel, rest))
}

/// A little-endian number of up to 8 bytes taken from the front of `data`, and the rest.
#[must_use]
pub fn take_u64(data: &[u8], n: usize) -> (u64, &[u8]) {
    let n = n.min(8).min(data.len());
    let (head, rest) = data.split_at(n);
    let mut b = [0u8; 8];
    b[..n].copy_from_slice(head);
    (u64::from_le_bytes(b), rest)
}

/// The bytes as text, as a tool reads a file it is handed (invalid UTF-8 replaced).
#[must_use]
pub fn text(data: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(data)
}

/// The bytes before and after the first NUL (all of them and nothing when there is none).
#[must_use]
pub fn split_nul(data: &[u8]) -> (&[u8], &[u8]) {
    match data.iter().position(|b| *b == 0) {
        Some(i) => (&data[..i], &data[i + 1..]),
        None => (data, &[]),
    }
}

/// NUL-separated arguments, as a command line arrives.
#[must_use]
pub fn argv(data: &[u8]) -> Vec<String> {
    if data.is_empty() {
        return Vec::new();
    }
    data.split(|b| *b == 0)
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::pick;

    /// The selector and the payload each harness and seed was written for: the first byte and the rest, 0 and nothing
    /// for no input.
    #[test]
    fn a_selector_is_the_first_byte() {
        assert_eq!(pick(&[]), (0, &[][..]));
        assert_eq!(pick(&[7]), (7, &[][..]));
        assert_eq!(pick(&[0xFF, 1, 2]), (0xFF, &[1u8, 2][..]));
    }
}
