// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds' tool: each stored file remade from its source by the manifest's recipe, with decodings and
//! frames.
//!
//! It covers every stored file of `modules/ngfxe-assets/sounds/` and its record's results (the file's bytes and
//! SHA-256, the decodings the machine takes, its far end's frames). `cargo xtask sounds build` runs it.
//!
//! ```text
//! ngfxe-sounds-tool build --sources DIR [--only ID,...] [--check] [--extends EARLIER]
//! ngfxe-sounds-tool codecs --fr DIR --amr DIR --amr-decoder EXE
//! ngfxe-sounds-tool digests [--sounds DIR]
//! ngfxe-sounds-tool decode FILE --rate R --channels C --out RAW
//! ```
//!
//! **build** finds each source in DIR by its SHA-256 (the sources stay outside the repository: the manifest names each
//! by its address, its day, its bytes and digest), decodes it with ffmpeg and holds the samples to the digest the
//! manifest records, then: ffmpeg's resampler to the recipe's rate and channels; the cut, the level (the whole's RMS
//! brought to its target, its peaks held under their limit by a look-ahead limiter) and the fades, in integers
//! ([`level`]); the Opus file, by ropus's encoder ([`write`](mod@write)); its decodings, by the decoder every host
//! uses (`ngfxe_sounds::opus`); and for a call's item its frames ([`frames`]: ffmpeg's libgsm and OpenCORE AMR-NB
//! over the decoded samples, their bits put in the far end's orders). The sounds the project makes (the echo test's
//! cue, the stations' test tones and sweep, the contacts' tunes, the microphone's phrase) are made here, from their
//! recipes ([`made`]). `--check` makes everything again in memory and says what differs from
//! the manifest, writing nothing; without it the files and the manifest's results are written, nothing else: what is
//! made of the manifest (CREDITS.md and the set's Rust) is xtask's, which `sounds build` makes after it. ffmpeg is
//! NGFXE_FFMPEG, else the one on PATH: a re-making with another version of it may differ (the sources' MP3 decoding and
//! the resampling are its), and says so.
//!
//! **`--extends EARLIER`** makes a set that only adds to the earlier one, whose manifest EARLIER is (its `sounds.yaml`,
//! or the `sounds.json` it was before, as the assets' history holds it): the new manifest names it in `extends` and its
//! identity's JSON (`Manifest::identity`, the old JSON's bytes as they were) is kept in the folder's `history/`, by its
//! SHA-256, so a replay log that names the earlier set still replays. Every write checks each set
//! the manifest extends against its kept bytes, and refuses to write when one of its files changed or went
//! (`ngfxe_sounds::manifest::additions_only`).
//!
//! **codecs** holds the two encoders' frames to the 3GPP material (outside the repository: `NGFXE_ORACLE_FR`,
//! `NGFXE_ORACLE_AMR`, and 26.073's reference decoder built out of tree): libgsm's parameters for 46.010's
//! `Seq01.inp` against `Seq01.cod`; OpenCORE's 12.2 kbit/s frames of 26.074's `T00.INP`, read back through 45.003's
//! sorting into 26.090's order and decoded by the reference decoder, against OpenCORE's own decoding — the evidence
//! that the frames' bit orders are right (the storage format's order is 45.003's sorting: 26.073's `sort_122`).
//!
//! **digests** decodes every decoding the set names (`ngfxe_sounds::ITEMS`, from `modules/ngfxe-assets/sounds/` or DIR)
//! with this build's decoder and prints each one's SHA-256, its samples and its file, rate and channels, failing on one
//! that is not the set's: the trial `sounds_decoders` runs it built for the CPU's AVX2 (the samples are the same on
//! every host). **decode** writes one file's decoding, raw, for a person's ear.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a program: it prints its reports and its usage"
)]

mod ffmpeg;
mod frames;
mod level;
mod made;
mod write;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use ngfxe_sounds::manifest::{self, Decoded, Form, Frames, Item, Manifest};
use ngfxe_sounds::{Codec, DIR, MANIFEST};
use ngfxe_testkit::corpus::repo_root;

/// The vendor string every file's comment header carries.
const VENDOR: &str = "ngfxe sounds (ropus 0.12.18)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ngfxe-sounds-tool: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// Each command's options.
const OPTIONS: [(&str, &[&str]); 4] = [
    ("build", &["--sources", "--only", "--check", "--extends"]),
    ("codecs", &["--fr", "--amr", "--amr-decoder"]),
    ("digests", &["--sounds"]),
    ("decode", &["--rate", "--channels", "--out"]),
];

const USAGE: &str = "usage: ngfxe-sounds-tool build --sources DIR [--only ID,...] [--check] [--extends EARLIER]
       ngfxe-sounds-tool codecs --fr DIR --amr DIR --amr-decoder EXE
       ngfxe-sounds-tool digests [--sounds DIR]
       ngfxe-sounds-tool decode FILE --rate R --channels C --out RAW";

/// The word after the option `name`; none where the next word is another option.
fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
        .filter(|v| !v.starts_with("--"))
}

fn run(args: &[String]) -> Result<bool> {
    let command = args.first().map(String::as_str);
    if let Some((_, known)) = OPTIONS.iter().find(|(c, _)| Some(*c) == command)
        && let Some(bad) = args
            .iter()
            .find(|a| a.starts_with("--") && !known.contains(&a.as_str()))
    {
        bail!("unknown option {bad}\n{USAGE}");
    }
    match command {
        Some("build") => {
            let sources = value(args, "--sources").ok_or_else(|| anyhow!("build needs --sources DIR"))?;
            let only: Vec<String> = value(args, "--only")
                .map(|o| o.split(',').map(str::to_owned).collect())
                .unwrap_or_default();
            build(
                &repo_root(),
                Path::new(sources),
                &only,
                args.iter().any(|a| a == "--check"),
                value(args, "--extends").map(Path::new),
            )
        }
        Some("decode") => {
            // a stored file's decoding as the hosts make it, raw (16-bit little-endian, interleaved): for a person's ear
            // and a trial's comparison
            let (Some(file), Some(out)) = (args.get(1), value(args, "--out")) else {
                anyhow::bail!("decode FILE --rate R --channels C --out RAW");
            };
            let rate: u32 = value(args, "--rate").unwrap_or("16000").parse()?;
            let ch: u8 = value(args, "--channels").unwrap_or("1").parse()?;
            let b = std::fs::read(file).with_context(|| format!("cannot read {file}"))?;
            let pcm = ngfxe_sounds::opus::decode(&b, rate, ch).map_err(|e| anyhow!("{file}: {e}"))?;
            std::fs::write(out, ngfxe_sounds::pcm_bytes(&pcm))?;
            println!(
                "decode: {file} at {rate} Hz, {ch} channel(s): {} samples, SHA-256 {}",
                pcm.len(),
                pcm_sha(&pcm)
            );
            Ok(true)
        }
        Some("digests") => {
            let dir = value(args, "--sounds").map_or_else(|| repo_root().join(DIR), PathBuf::from);
            digests(&dir)
        }
        Some("codecs") => {
            let fr = value(args, "--fr").ok_or_else(|| anyhow!("codecs needs --fr DIR"))?;
            let amr = value(args, "--amr").ok_or_else(|| anyhow!("codecs needs --amr DIR"))?;
            let dec = value(args, "--amr-decoder").ok_or_else(|| anyhow!("codecs needs --amr-decoder EXE"))?;
            frames::oracle(Path::new(fr), Path::new(amr), Path::new(dec))
        }
        _ => {
            eprintln!("{USAGE}");
            Ok(false)
        }
    }
}

/// Every decoding the set names, made by this build's decoder from the files in `dir`: a line each,
/// `SHA-256 samples file rate channels`; false when one is not the set's.
fn digests(dir: &Path) -> Result<bool> {
    let mut ok = true;
    for item in ngfxe_sounds::ITEMS {
        let path = dir.join(item.file);
        let b = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        for f in item.forms {
            let pcm = ngfxe_sounds::opus::decode(&b, f.rate, f.channels).map_err(|e| anyhow!("{}: {e}", item.file))?;
            let sha = ngfxe_digest::sha256(&ngfxe_sounds::pcm_bytes(&pcm));
            let same =
                sha == f.sha256 && pcm.len() == usize::try_from(f.samples).unwrap_or(0) * usize::from(f.channels);
            ok &= same;
            println!(
                "{} {} {} {} {}{}",
                ngfxe_digest::Hex(&sha),
                pcm.len(),
                item.file,
                f.rate,
                f.channels,
                if same { "" } else { "  NOT the set's" }
            );
        }
    }
    Ok(ok)
}

/// A file in `dir` (searched through) whose length is `bytes` and whose SHA-256 is `sha256`.
fn find_source(dir: &Path, bytes: u64, sha256: &str) -> Result<Option<PathBuf>> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).with_context(|| format!("cannot read {}", d.display()))? {
            let p = e?.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::metadata(&p).is_ok_and(|m| m.len() == bytes)
                && ngfxe_digest::sha256_hex(&std::fs::read(&p)?) == sha256
            {
                return Ok(Some(p));
            }
        }
    }
    Ok(None)
}

/// The samples' SHA-256 as the manifest writes it.
fn pcm_sha(pcm: &[i16]) -> String {
    ngfxe_digest::sha256_hex(&ngfxe_sounds::pcm_bytes(pcm)).to_string()
}

/// What one item became.
struct Made {
    opus: Vec<u8>,
    forms: Vec<Form>,
    frames: Vec<(Frames, Vec<u8>)>,
    decoded: Option<Decoded>,
}

/// Makes `item` (its piece's source found in `sources`).
fn make(m: &Manifest, item: &Item, sources: &Path, ff: &ffmpeg::Ffmpeg) -> Result<Made> {
    let piece = m
        .piece(&item.piece)
        .ok_or_else(|| anyhow!("{}: no piece {}", item.id, item.piece))?;
    let r = &item.recipe;
    let ch = usize::from(r.channels);
    let (mut pcm, decoded) = match &piece.source {
        None => (made::make(&piece.id, r)?, None),
        Some(src) => {
            let file = find_source(sources, src.bytes, &src.sha256)?.ok_or_else(|| {
                anyhow!(
                    "{}: its source ({} bytes, SHA-256 {}, {}) is not in {}",
                    item.id,
                    src.bytes,
                    src.sha256,
                    src.url,
                    sources.display()
                )
            })?;
            let (native, rate, channels) = ff.decode_native(&file)?;
            let samples = native.len() as u64 / u64::from(channels);
            let d = Decoded {
                by: ff.version.clone(),
                rate,
                channels,
                samples,
                sha256: pcm_sha(&native),
            };
            if d.sha256 != src.decoded.sha256 && !src.decoded.sha256.is_empty() {
                eprintln!(
                    "{}: the source decodes to other samples than the manifest's ({} by {}, {} here by {}): the files \
                     made from it may differ",
                    item.id, src.decoded.sha256, src.decoded.by, d.sha256, d.by
                );
            }
            (ff.resample(&file, r.rate, r.channels)?, Some(d))
        }
    };
    let rate = u64::from(r.rate);
    let from = usize::try_from(u64::from(r.from_ms) * rate / 1000)? * ch;
    let len = if r.length_ms == 0 {
        pcm.len().saturating_sub(from)
    } else {
        usize::try_from(u64::from(r.length_ms) * rate / 1000)? * ch
    };
    if from + len > pcm.len() {
        bail!(
            "{}: the cut ({} ms from {} ms) runs past the source's end",
            item.id,
            r.length_ms,
            r.from_ms
        );
    }
    pcm = pcm[from..from + len].to_vec();
    level::set(&mut pcm, ch, r.rate, r.rms_dbfs, r.peak_dbfs);
    level::fade(&mut pcm, ch, r.rate, r.fade_in_ms, r.fade_out_ms);
    let settings = write::Settings {
        rate: r.rate,
        channels: r.channels,
        bitrate: r.bitrate,
        music: r.music,
    };
    let mut tags = vec![format!("TITLE={}", piece.title), format!("ARTIST={}", piece.author)];
    tags.push(format!("LICENSE={} {}", piece.licence.spdx, piece.licence.url));
    for l in &piece.credit {
        tags.push(format!("CREDIT={l}"));
    }
    let opus = write::encode(&pcm, &settings, VENDOR, &tags).map_err(|e| anyhow!("{}: {}", item.id, e.0))?;
    let mut forms = Vec::new();
    for f in &item.forms {
        let d = ngfxe_sounds::opus::decode(&opus, f.rate, f.channels).map_err(|e| anyhow!("{}: {e}", item.id))?;
        forms.push(Form {
            rate: f.rate,
            channels: f.channels,
            samples: d.len() as u64 / u64::from(f.channels),
            sha256: pcm_sha(&d),
        });
    }
    let mut frames = Vec::new();
    if !r.frames.is_empty() {
        let pcm8 = ngfxe_sounds::opus::decode(&opus, 8_000, 1).map_err(|e| anyhow!("{}: {e}", item.id))?;
        for &codec in &r.frames {
            let (bytes, count) = match codec {
                Codec::Fr => frames::fr(ff, &pcm8)?,
                Codec::Amr12_2 | Codec::Amr10_2 | Codec::Amr7_95 | Codec::Amr4_75 => frames::amr(ff, &pcm8, codec)?,
            };
            frames.push((
                Frames {
                    codec,
                    file: format!("{}.{}.frames", item.id, codec.name()),
                    bytes: bytes.len() as u64,
                    sha256: ngfxe_digest::sha256_hex(&bytes).to_string(),
                    count,
                    by: ff.codec_version(codec),
                },
                bytes,
            ));
        }
    }
    Ok(Made {
        opus,
        forms,
        frames,
        decoded,
    })
}

/// `build`: every item (or `only`'s) made again; with `check` compared, else written — the files and the manifest,
/// which also extends the set whose manifest `extends` is, when given.
fn build(root: &Path, sources: &Path, only: &[String], check: bool, extends: Option<&Path>) -> Result<bool> {
    let dir = root.join(DIR);
    let mpath = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&mpath).with_context(|| format!("cannot read {}", mpath.display()))?;
    let mut m = Manifest::parse(&text).map_err(|e| anyhow!("{}: {e}", mpath.display()))?;
    let ff = ffmpeg::Ffmpeg::find()?;
    println!(
        "sounds: {} (libgsm {}, OpenCORE AMR-NB {})",
        ff.version,
        ff.codec_version(Codec::Fr),
        ff.codec_version(Codec::Amr12_2)
    );
    let mut differ = 0usize;
    for k in 0..m.items.len() {
        let item = m.items[k].clone();
        if !only.is_empty() && !only.contains(&item.id) {
            continue;
        }
        let made = make(&m, &item, sources, &ff)?;
        let sha = ngfxe_digest::sha256_hex(&made.opus).to_string();
        let mut new = item.clone();
        new.file = format!("{}.opus", item.id);
        new.bytes = made.opus.len() as u64;
        new.sha256 = sha;
        new.forms = made.forms.clone();
        new.frames = made.frames.iter().map(|(f, _)| f.clone()).collect();
        let piece_made = m.piece(&item.piece).is_some_and(|p| p.source.is_none());
        new.changes = manifest::changes(&new, piece_made);
        let same = new == item;
        let secs = made.forms.first().map_or(0, |f| f.samples / u64::from(f.rate.max(1)));
        println!(
            "sounds: {} {} B ({} s){}",
            new.id,
            new.bytes,
            secs,
            if same {
                ""
            } else if check {
                "  DIFFERS from the manifest"
            } else {
                "  (new)"
            }
        );
        if !same {
            differ += 1;
        }
        if !check {
            let path = dir.join(&new.file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, &made.opus)?;
            for (f, bytes) in &made.frames {
                std::fs::write(dir.join(&f.file), bytes)?;
            }
            if let (Some(d), Some(p)) = (made.decoded, m.pieces.iter_mut().find(|p| p.id == item.piece))
                && let Some(src) = p.source.as_mut()
            {
                src.decoded = d;
            }
            m.items[k] = new;
        }
    }
    if check {
        println!(
            "sounds build --check: {}",
            if differ == 0 {
                String::from("every file the manifest's")
            } else {
                format!("{differ} differ")
            }
        );
        return Ok(differ == 0);
    }
    if let Some(earlier) = extends {
        let text = std::fs::read_to_string(earlier).with_context(|| format!("cannot read {}", earlier.display()))?;
        // the earlier set's identity: the JSON it was written as, kept as it is, or the YAML's records as JSON
        let (before, identity) = if text.trim_start().starts_with('{') {
            let m = Manifest::from_identity(&text).map_err(|e| anyhow!("{}: {e}", earlier.display()))?;
            (m, text)
        } else {
            let m = Manifest::parse(&text).map_err(|e| anyhow!("{}: {e}", earlier.display()))?;
            let identity = m.identity();
            (m, identity)
        };
        let sha = ngfxe_digest::sha256_hex(identity.as_bytes()).to_string();
        let history = dir.join(manifest::HISTORY);
        std::fs::create_dir_all(&history)?;
        std::fs::write(history.join(format!("{sha}.json")), identity.as_bytes())?;
        for e in before.extends.iter().chain([&sha]) {
            if !m.extends.contains(e) {
                m.extends.push(e.clone());
            }
        }
    }
    extended(&dir, &m)?;
    std::fs::write(&mpath, m.text())?;
    let total: u64 = m
        .items
        .iter()
        .map(|i| i.bytes + i.frames.iter().map(|f| f.bytes).sum::<u64>())
        .sum();
    println!(
        "sounds build: {} items, {total} B and the manifest written",
        m.items.len()
    );
    Ok(true)
}

/// Holds the manifest `m` to every set it extends: each earlier manifest kept in `dir`'s history by its SHA-256, and
/// each of its files still in `m` unchanged. Refuses (before anything is written) a set that changed or dropped one.
fn extended(dir: &Path, m: &Manifest) -> Result<()> {
    for sha in &m.extends {
        let path = dir.join(manifest::HISTORY).join(format!("{sha}.json"));
        let bytes =
            std::fs::read(&path).with_context(|| format!("the set extends {sha}: cannot read {}", path.display()))?;
        if ngfxe_digest::sha256_hex(&bytes).to_string() != *sha {
            bail!("{}: its SHA-256 is not its name", path.display());
        }
        let earlier =
            Manifest::from_identity(std::str::from_utf8(&bytes)?).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        manifest::additions_only(&earlier, m)
            .map_err(|why| anyhow!("the set extends {sha} and only adds to it, so it cannot be written: {why}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{extended, run};
    use ngfxe_sounds::manifest::{HISTORY, Manifest};

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn a_misspelt_or_missing_option_is_refused_before_anything_is_read() {
        let e = run(&args(&["build", "--sources", "Z:/none", "--checks"]))
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("unknown option --checks"), "{e}");
        assert!(e.contains("usage: ngfxe-sounds-tool build"), "{e}");
        let e = run(&args(&["build", "--sources", "--check"])).unwrap_err().to_string();
        assert_eq!(e, "build needs --sources DIR");
        assert!(run(&args(&["digests", "--sound", "Z:/none"])).is_err());
    }

    /// A manifest that extends an earlier set is written only when it holds every file of it unchanged: a file added
    /// passes; a file changed, or the earlier manifest missing or not its name's, is refused.
    #[test]
    fn a_set_that_extends_an_earlier_one_must_only_add_to_it() {
        let root = ngfxe_testkit::corpus::repo_root();
        let text = std::fs::read_to_string(root.join(ngfxe_sounds::DIR).join(ngfxe_sounds::MANIFEST)).unwrap();
        let mut earlier = Manifest::parse(&text).unwrap();
        earlier.extends.clear();
        let bytes = earlier.identity().into_bytes();
        let sha = ngfxe_digest::sha256_hex(&bytes).to_string();
        let tmp = ngfxe_testkit::scratch::TempDir::new("sounds-extends").unwrap();
        let dir = tmp.path();
        let now = |f: fn(&mut Manifest)| {
            let mut m = earlier.clone();
            m.extends = vec![sha.clone()];
            f(&mut m);
            m
        };
        // the earlier manifest not kept: refused
        assert!(extended(dir, &now(|_| {})).is_err());
        std::fs::create_dir_all(dir.join(HISTORY)).unwrap();
        std::fs::write(dir.join(HISTORY).join(format!("{sha}.json")), &bytes).unwrap();
        // only additions: written
        extended(dir, &now(|_| {})).unwrap();
        extended(
            dir,
            &now(|m| {
                let mut more = m.items[0].clone();
                more.id = String::from("calls/more");
                more.file = String::from("calls/more.opus");
                m.items.push(more);
            }),
        )
        .unwrap();
        // a file changed, or gone: refused, by its file
        let e = extended(dir, &now(|m| m.items[0].sha256 = "11".repeat(32)))
            .unwrap_err()
            .to_string();
        assert!(e.contains("only adds to it, so it cannot be written"), "{e}");
        assert!(e.contains(&earlier.items[0].file), "{e}");
        assert!(
            extended(
                dir,
                &now(|m| {
                    m.items.remove(0);
                })
            )
            .is_err()
        );
        // the kept manifest not its name's: refused
        std::fs::write(dir.join(HISTORY).join(format!("{sha}.json")), b"{}").unwrap();
        let e = extended(dir, &now(|_| {})).unwrap_err().to_string();
        assert!(e.contains("its SHA-256 is not its name"), "{e}");
    }
}
