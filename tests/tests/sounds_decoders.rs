// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds decode the same on every host, AVX2 and wasm `simd128` included. The machine names each sound
//! by the SHA-256 of its samples (`ngfxe_sounds::Form`); every host decodes the stored Ogg Opus with the same
//! fixed-point decoder (`ngfxe_sounds::opus`, ropus: integers on every path a complete file takes), natively or in the
//! browser's sounds module (`src/emulator/apps/ngfxe-web-sounds`). Each test checks every decoding the set names
//! against its digest and length.
//!
//! `NGFXE_WEB_DIST` names the web build (default `target/web`). A test skips without the web build, Node,
//! wasm-bindgen or AVX2 CPU it needs.

use std::path::{Path, PathBuf};
use std::process::Command;

use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::trial::say;
use ngfxe_tests::skip::skip;
use ngfxe_tests::web::{dist_or_skip, node_or_skip};

/// The sounds' folder.
fn sounds() -> PathBuf {
    repo_root().join("modules/ngfxe-assets/sounds")
}

/// Every decoding the set names: the file's path, the rate, the channels, the digest (hex) and the samples (all
/// channels').
fn decodings() -> Vec<(PathBuf, u32, u8, String, usize)> {
    let dir = sounds();
    let mut out = Vec::new();
    for item in ngfxe_sounds::ITEMS {
        for f in item.forms {
            out.push((
                dir.join(item.file),
                f.rate,
                f.channels,
                ngfxe_digest::Hex(&f.sha256).to_string(),
                usize::try_from(f.samples).unwrap_or(0) * usize::from(f.channels),
            ));
        }
    }
    out
}

/// Every decoding, natively in this binary (the hosts' build).
#[test]
fn every_decoding_is_the_set_s_natively() {
    let all = decodings();
    assert!(!all.is_empty(), "the set names no decoding");
    for (file, rate, ch, sha, n) in &all {
        let b = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let pcm = ngfxe_sounds::opus::decode(&b, *rate, *ch).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert_eq!(
            pcm.len(),
            *n,
            "{} at {rate} Hz, {ch} channel(s): its length",
            file.display()
        );
        assert_eq!(
            ngfxe_digest::sha256_hex(&ngfxe_sounds::pcm_bytes(&pcm)).to_string(),
            *sha,
            "{} at {rate} Hz, {ch} channel(s): its digest",
            file.display()
        );
    }
    say(&format!(
        "sounds_decoders: {} decodings natively, each the set's",
        all.len()
    ));
}

/// The script Node runs over a sounds module's glue (`--target web`): each listed decoding's digest and length. Node
/// takes the SHA-256 of the samples as the set does (little-endian, interleaved: `ngfxe_sounds::pcm_bytes`), so the
/// module exports only its decoder.
const NODE_SCRIPT: &str = r#"import { createHash } from "node:crypto";
import fs from "node:fs";
import { pathToFileURL } from "node:url";
const [glue, wasm, list] = process.argv.slice(2);
const m = await import(pathToFileURL(glue).href);
m.initSync({ module: fs.readFileSync(wasm) });
for (const line of fs.readFileSync(list, "utf8").split("\n").filter(Boolean)) {
  const [file, rate, ch] = line.split("\t");
  const pcm = m.decode(fs.readFileSync(file), Number(rate), Number(ch));
  const bytes = new DataView(new ArrayBuffer(pcm.length * 2));
  pcm.forEach((s, i) => bytes.setInt16(i * 2, s, true));
  const digest = createHash("sha256").update(new Uint8Array(bytes.buffer)).digest("hex");
  console.log(`${digest}\t${pcm.length}\t${file}\t${rate}\t${ch}`);
}
"#;

/// Where the variants are built and the scripts written: `sounds-variants/` in the tests' target folder.
fn work() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || {
            std::env::current_exe()
                .ok()
                .and_then(|e| e.ancestors().nth(3).map(Path::to_path_buf))
                .unwrap_or_else(|| repo_root().join("target"))
        },
        PathBuf::from,
    );
    let w = target.join("sounds-variants");
    std::fs::create_dir_all(&w).unwrap_or_else(|e| panic!("cannot create {}: {e}", w.display()));
    w
}

/// Checks every decoding a module makes under Node against the set's; returns the count.
fn under_node(node: &str, glue: &Path, wasm: &Path, what: &str) -> usize {
    let w = work();
    let script = w.join("decode.mjs");
    std::fs::write(&script, NODE_SCRIPT).expect("the script");
    let all = decodings();
    let list = w.join("decodings.tsv");
    let text: String = all
        .iter()
        .map(|(f, r, c, _, _)| format!("{}\t{r}\t{c}\n", f.display()))
        .collect();
    std::fs::write(&list, text).expect("the list");
    let out = Command::new(node)
        .arg(&script)
        .arg(glue)
        .arg(wasm)
        .arg(&list)
        .output()
        .unwrap_or_else(|e| panic!("cannot run {node}: {e}"));
    assert!(
        out.status.success(),
        "{what} under Node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), all.len(), "{what}: a line a decoding");
    for (line, (file, rate, ch, sha, n)) in lines.iter().zip(&all) {
        let mut f = line.split('\t');
        let (got, len) = (f.next().unwrap_or(""), f.next().unwrap_or(""));
        assert_eq!(
            (got, len),
            (sha.as_str(), n.to_string().as_str()),
            "{what}: {} at {rate} Hz, {ch} channel(s)",
            file.display()
        );
    }
    all.len()
}

/// The web build's sounds module (`ngfxe_web_sounds.js` and its `_bg.wasm`, built by `cargo xtask web` and
/// `wasm-opt -O3`'d) under Node.
#[test]
#[ignore = "the web build's sounds module under Node (the default tier, after the web build)"]
fn the_web_build_s_sounds_module_decodes_as_natively() {
    let t = "the_web_build_s_sounds_module_decodes_as_natively";
    let Some(dist) = dist_or_skip(t, &["ngfxe_web_sounds.js", "ngfxe_web_sounds_bg.wasm"], "sounds module") else {
        return;
    };
    let Some(node) = node_or_skip(t) else { return };
    let n = under_node(
        &node,
        &dist.join("ngfxe_web_sounds.js"),
        &dist.join("ngfxe_web_sounds_bg.wasm"),
        "the web build's sounds module",
    );
    say(&format!(
        "sounds_decoders: {n} decodings in the web build's sounds module, each the native one"
    ));
}

/// The cargo that built this test.
fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

/// `cargo build` of `args` into `target`, with `rustflags`: whether it built.
fn build(target: &Path, rustflags: &str, args: &[&str]) -> bool {
    let st = Command::new(cargo())
        .current_dir(repo_root())
        .args(["build", "--locked"])
        .args(args)
        .env("CARGO_TARGET_DIR", target)
        .env("RUSTFLAGS", rustflags)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()
        .unwrap_or_else(|e| panic!("cannot run cargo: {e}"));
    st.success()
}

/// The pinned wasm-bindgen the web build installed (`<target>/xtask-tools/wasm-bindgen-cli-<version>/bin/`), if any.
fn wasm_bindgen() -> Option<PathBuf> {
    let tools = work().parent()?.join("xtask-tools");
    let exe = format!("wasm-bindgen{}", std::env::consts::EXE_SUFFIX);
    std::fs::read_dir(tools)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("wasm-bindgen-cli-"))
        })
        .map(|p| p.join("bin").join(&exe))
        .find(|p| p.is_file())
}

/// The sounds tool built for AVX2 (`-C target-feature=+avx2,+fma,+bmi2`, where the CPU has it), and the sounds module
/// built with `simd128` and bound by the web build's pinned wasm-bindgen, under Node; each in its own folder under
/// `sounds-variants/`.
#[test]
#[ignore = "builds the AVX2 and simd128 variants and decodes every sound with each (the long tier)"]
fn variants_avx2_and_simd128_decode_as_natively() {
    let t = "variants_avx2_and_simd128_decode_as_natively";
    let w = work();
    // the native build for the CPU's AVX2
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
            && std::arch::is_x86_feature_detected!("bmi2")
        {
            let target = w.join("avx2");
            assert!(
                build(
                    &target,
                    "-C target-feature=+avx2,+fma,+bmi2",
                    &["-p", "ngfxe-sounds-tool", "--release"]
                ),
                "the AVX2 build of ngfxe-sounds-tool failed"
            );
            let exe = target
                .join("release")
                .join(format!("ngfxe-sounds-tool{}", std::env::consts::EXE_SUFFIX));
            let out = Command::new(&exe)
                .args(["digests", "--sounds"])
                .arg(sounds())
                .output()
                .unwrap_or_else(|e| panic!("cannot run {}: {e}", exe.display()));
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success(),
                "the AVX2 build's decodings are not the set's:\n{text}"
            );
            say(&format!(
                "sounds_decoders: {} decodings by the AVX2 build, each the set's",
                text.lines().count()
            ));
        } else {
            skip(t, "the AVX2 leg: this CPU has no AVX2, FMA or BMI2");
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    skip(t, "the AVX2 leg: not an x86-64 host");
    // the sounds module with simd128
    let Some(node) = node_or_skip(t) else { return };
    let Some(bindgen) = wasm_bindgen() else {
        skip(
            t,
            "the simd128 leg: no wasm-bindgen in the target's xtask-tools (`cargo xtask web` installs the pinned one)",
        );
        return;
    };
    let target = w.join("simd128");
    assert!(
        build(
            &target,
            "-C target-feature=+simd128",
            &[
                "-p",
                "ngfxe-web-sounds",
                "--bin",
                "ngfxe-web-sounds",
                "--target",
                "wasm32-unknown-unknown",
                "--profile",
                "wasm-machine"
            ]
        ),
        "the simd128 build of ngfxe-web-sounds failed"
    );
    let raw = target
        .join("wasm32-unknown-unknown")
        .join("wasm-machine")
        .join("ngfxe-web-sounds.wasm");
    let bound = w.join("simd128-bound");
    let st = Command::new(&bindgen)
        .arg(&raw)
        .args(["--target", "web", "--out-name", "ngfxe_web_sounds", "--out-dir"])
        .arg(&bound)
        .status()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", bindgen.display()));
    assert!(st.success(), "wasm-bindgen over the simd128 build failed");
    let n = under_node(
        &node,
        &bound.join("ngfxe_web_sounds.js"),
        &bound.join("ngfxe_web_sounds_bg.wasm"),
        "the simd128 sounds module",
    );
    say(&format!(
        "sounds_decoders: {n} decodings by the simd128 sounds module, each the native one"
    ));
}
