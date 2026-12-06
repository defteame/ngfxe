// SPDX-License-Identifier: MPL-2.0

//! The software images probed: an MCU image or a WD2 core decrypted in memory and handed to the probes; a variant's
//! extension ROM listed and the identity its `sw.txt` states; a Symbian image listed from its bytes ([`symbian`]: the
//! summary, the drivers, the platform stubs).
//!
//! A WD2 core's Symbian ROM is listed for its device drivers and telephony modules, not probed. The version the phone
//! shows is the variant's `sw.txt` (the core's version files are holes): read from the variant's extension ROM listing
//! (S60 2nd edition), else found in its data by its form (UTF-16 `V <version>`, the date and the designator, lines
//! ended by the characters `\n`; S60 1st edition, whose variants rewrite a section of the core's ROM with no directory
//! of their own). The roll-up gives a core its packages' variants' version.

use super::*;

/// A Symbian image listed from its bytes (a core's flat flash image, a ROM, a ROFS, a variant's extension): the
/// summary, the device drivers' names, and the platform versions its install stubs name. A version file that holds
/// no text (a core's are unwritten flash) is left out.
pub(super) fn symbian(flat: &[u8]) -> Option<(SymbianFacts, Vec<String>, Vec<String>)> {
    let sum = ngfxe_fmt_symbian::summarise(flat)?;
    let versions: BTreeMap<String, String> = sum
        .versions
        .iter()
        .map(|(name, body)| {
            // a file's last unit may be a NUL or a line end
            let body = body.trim_matches(|c: char| c.is_control() || c.is_whitespace());
            (name.clone(), body.replace("\r\n", "\n").replace(['\r', '\n'], " | "))
        })
        .filter(|(_, body)| {
            body.chars().filter(char::is_ascii_alphanumeric).count() >= 3
                && body.chars().all(|c| c == ' ' || c.is_ascii_graphic())
        })
        .collect();
    let mut drivers: Vec<String> = Vec::new();
    let mut stubs: Vec<String> = Vec::new();
    let mut file = |path: &str| {
        let name = last_segment(path).to_ascii_lowercase();
        let driver = [".pdd", ".ldd", ".tsy", ".csy", ".fsy"]
            .iter()
            .any(|x| name.ends_with(x));
        if driver && !drivers.contains(&name) {
            drivers.push(name);
        } else if let Some(stub) = platform_stub(&name)
            && !stubs.contains(&stub)
        {
            stubs.push(stub);
        }
    };
    if let Some(h) = RomHeader::parse(flat) {
        let listing = romdir::walk(&VMem::one(h.base, flat), h.root_list, MAX_ROM_ENTRIES);
        for e in listing.files() {
            file(&e.path);
        }
    } else if let Some(h) = RofsHeader::parse(flat) {
        let listing = rofs::listing(flat, &h, rofs::origin(&h), MAX_ROM_ENTRIES);
        for e in listing.files() {
            file(&e.path);
        }
    }
    drivers.sort();
    stubs.sort();
    Some((
        SymbianFacts {
            kind: sum.kind.format_id().as_str().into(),
            files: u32::try_from(sum.files).unwrap_or(u32::MAX),
            dirs: u32::try_from(sum.dirs).unwrap_or(u32::MAX),
            versions,
        },
        drivers,
        stubs,
    ))
}

/// The data of the WD2 variant `c` above the core's first block, as islands: runs that follow one another without a
/// megabyte's gap, each read whole (at most 64 MiB; a variant's are a few).
fn variant_islands(c: &FlashFile) -> Vec<Vec<u8>> {
    let Ok((base, src)) = c.flash_cpu() else {
        return Vec::new();
    };
    let mut spans: Vec<(u32, u32)> = Vec::new();
    for r in c
        .cpu_runs()
        .into_iter()
        .filter(|r| r.start >= base.saturating_add(0x1_0000))
    {
        match spans.last_mut() {
            Some((_, end)) if r.start <= end.saturating_add(1 << 20) => *end = (*end).max(r.end),
            _ => spans.push((r.start, r.end)),
        }
    }
    spans
        .into_iter()
        .filter_map(|(start, end)| {
            let len = usize::try_from(end.saturating_sub(start))
                .ok()
                .filter(|n| *n <= 64 << 20)?;
            let mut bytes = vec![0u8; len];
            src.read_exact_at(u64::from(start.saturating_sub(base)), &mut bytes)
                .ok()?;
            Some(bytes)
        })
        .collect()
}

/// Reads the variant `c` into `r`: its extension ROM's listing where it has one, and the identity its `sw.txt` states.
pub(super) fn probe_variant(c: &FlashFile, r: &mut ImageRecord) {
    let islands = variant_islands(c);
    if let Some((facts, _, _)) = islands.iter().find_map(|b| symbian(b)) {
        r.identity = facts.versions.get("sw.txt").and_then(|l| sw_txt_identity(l));
        r.software = Some(ngfxe_fw_census::record::Software {
            symbian: Some(facts),
            ..Default::default()
        });
    }
    if r.identity.is_none() {
        r.identity = islands.iter().find_map(|b| utf16_identity(b));
    }
}

/// Decrypts and probes the software image `c` into `r`.
pub(super) fn probe_software(c: &FlashFile, r: &mut ImageRecord) {
    let c2 = c.model.token_value(0xC2);
    let c3: Vec<&[u8]> = c.model.token_values(0xC3).collect();
    let profile = ngfxe_fw_crypt::dispatch(c2, &c3)
        .0
        .map_or_else(String::new, |d| d.profile().id.0.to_owned());
    let (plain, base, facts) = match decrypt::decrypt_file(c, &DecryptOpts::default()) {
        Ok(d) => {
            let outcome = if decrypt::checksum_closes(&d.report) {
                Plain::Supported
            } else {
                Plain::Partial
            };
            let ladder = d
                .report
                .steps
                .iter()
                .map(|s| LadderStep {
                    check: String::from(s.oracle.name()),
                    verdict: String::from(s.verdict.name()),
                })
                .collect();
            (
                d.plain,
                d.base,
                DecryptFacts {
                    profile,
                    outcome,
                    ladder,
                    error: None,
                },
            )
        }
        // the plaintext guard refuses to run a cipher over plaintext: the container's bytes are the image
        Err(e) if e.status() == StatusCode::Rejected => match c.flash_cpu_bytes() {
            Ok((base, flat)) => (
                flat,
                base,
                DecryptFacts {
                    profile,
                    outcome: Plain::Plaintext,
                    ladder: Vec::new(),
                    error: None,
                },
            ),
            Err(e2) => {
                r.decrypt = Some(DecryptFacts {
                    profile,
                    outcome: Plain::Failed,
                    ladder: Vec::new(),
                    error: Some(e2.to_string()),
                });
                return;
            }
        },
        Err(e) => {
            r.decrypt = Some(DecryptFacts {
                profile,
                outcome: Plain::Failed,
                ladder: Vec::new(),
                error: Some(e.to_string()),
            });
            return;
        }
    };
    r.decrypt = Some(facts);
    r.plain = Some(PlainFacts {
        base,
        len: plain.len() as u64,
        sha256: ngfxe_digest::sha256_hex(&plain).to_string(),
    });
    // a WD2 core is more than what the cipher covers: the boot code and the window are the decrypted bytes; the rest of
    // the cellular software (its task and self-test names are there) and the Symbian ROM above them are plaintext in
    // the container. The probes read the whole core.
    let deciphered = plain.len();
    let image = match c.flash_cpu_bytes() {
        Ok((_, mut flat)) if r.kind == ImageKind::Core => {
            let n = deciphered.min(flat.len());
            if let (Some(dst), Some(src)) = (flat.get_mut(..n), plain.get(..n)) {
                dst.copy_from_slice(src);
            }
            flat
        }
        _ => plain,
    };
    let p = probe_image(&Image::new(&image, r.platform));
    r.silicon = Some(p.silicon);
    r.dsp = Some(p.dsp);
    let mut names = p.names;
    let mut software = p.software;
    if r.kind == ImageKind::Core {
        // the block the probes found in a core lies in its boot code or its cellular software: the phone's version
        // is its version file's, read below
        software.core_block = p.identity;
    } else {
        r.identity = p.identity;
    }
    if r.kind == ImageKind::Core {
        let flat = &image;
        let n = deciphered.min(flat.len());
        if let Some((facts, drivers, _)) = symbian(flat) {
            // a core that does carry its sw.txt names its version there: the phone's own version file, before any
            // text of the same shape the probes found elsewhere in the ROM
            if let Some(id) = facts.versions.get("sw.txt").and_then(|l| sw_txt_identity(l)) {
                r.identity = Some(id);
            }
            names.rom_drivers = drivers;
            software.symbian = Some(facts);
        }
        // a core whose ROM holds the version file's text where its own listing does not reach it (the 3230's, the
        // 6600's): found by its form, above the window
        if r.identity.is_none() {
            r.identity = utf16_identity(flat.get(n..).unwrap_or_default());
        }
    }
    r.names = Some(names);
    r.software = Some(software);
}
