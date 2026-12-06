// SPDX-License-Identifier: MPL-2.0

//! The CDMA NFP package's manifests (`dp.nfp-header`, `dp.nfp-index`), readable once the package's ZipCrypto layer is
//! removed with the user's key.
//!
//! ```text
//! Header.txt  [Information]    Version, McuVersion (the .nep), Expiration, UseCount, Password (secret)
//!             [FlashDevice]    SoftwareVersion = NN.NN.NNN
//!             [Files]          FlashFile (.nep), PPMFile (.l??), EraseFile (_p_erase.*), ContentPackageFile (.ucp*)
//!             [TuningTemplate] <branch> = <branch>.tun, DEFAULT = default.tun
//!             [TransitionMap], [Description]
//! index.txt   MODEL <n> · TYPE <designator> · PP9 <n> · PP18 <n> · PRI <file> · PRL <file> · UCP <file> ·
//!             UTICERT <cer>,X509,2,0 · JAVACERT1 <cer>,X509,4,0   (one per line)
//! ```
//!
//! `Password=` is a credential (secret): the reader never keeps its value, only whether it is present, its length, and
//! the first eight bytes of its SHA-256, so a decrypted header can confirm the key without anything printable holding
//! it. Nothing here is measured: the corpus's 81 NFP packages are encrypted and no key is configured; the grammar is
//! the published one, tested on synthetic manifests.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_digest::sha256;
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read::bad;
use ngfxe_fw_core::{Error, FormatId, OpCtx, Source};

use crate::ini::{Ini, decode_text, looks_like_ini};
use crate::{Leaf, TEXT_MAX, read_text};

/// `dp.nfp-header`.
pub const NFP_HEADER: FormatId = FormatId::new("dp.nfp-header");
/// `dp.nfp-index`.
pub const NFP_INDEX: FormatId = FormatId::new("dp.nfp-index");

/// The password field's public traces: never its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordTrace {
    /// Its length in bytes.
    pub len: usize,
    /// The first eight bytes of its SHA-256.
    pub sha256_prefix: [u8; 8],
}

/// A `Header.txt`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NfpHeader {
    /// `[Information] Version`.
    pub version: Option<String>,
    /// `[Information] McuVersion` (the MCU member's name).
    pub mcu_version: Option<String>,
    /// `[Information] Expiration`.
    pub expiration: Option<String>,
    /// `[Information] UseCount`.
    pub use_count: Option<String>,
    /// `[Information] Password`, as traces only.
    pub password: Option<PasswordTrace>,
    /// `[FlashDevice] SoftwareVersion`.
    pub software_version: Option<String>,
    /// `[Files] FlashFile`.
    pub flash_file: Option<String>,
    /// `[Files] PPMFile`.
    pub ppm_file: Option<String>,
    /// `[Files] EraseFile`.
    pub erase_file: Option<String>,
    /// `[Files] ContentPackageFile`.
    pub content_file: Option<String>,
    /// `[TuningTemplate]`'s keys and values.
    pub tuning: Vec<(String, String)>,
}

impl NfpHeader {
    /// Reads the typed view, when `ini` has `[Information]` and `[Files]`.
    #[must_use]
    pub fn from_ini(ini: &Ini) -> Option<NfpHeader> {
        let info = ini.section("Information")?;
        let files = ini.section("Files")?;
        let password = info.get("Password").map(|p| {
            let digest = sha256(p.as_bytes());
            let mut prefix = [0u8; 8];
            prefix.copy_from_slice(digest.get(..8).unwrap_or(&[0; 8]));
            PasswordTrace {
                len: p.len(),
                sha256_prefix: prefix,
            }
        });
        Some(NfpHeader {
            version: info.text("Version"),
            mcu_version: info.text("McuVersion"),
            expiration: info.text("Expiration"),
            use_count: info.text("UseCount"),
            password,
            software_version: ini.text("FlashDevice", "SoftwareVersion"),
            flash_file: files.text("FlashFile"),
            ppm_file: files.text("PPMFile"),
            erase_file: files.text("EraseFile"),
            content_file: files.text("ContentPackageFile"),
            tuning: ini
                .section("TuningTemplate")
                .map(|s| s.keys.iter().map(|k| (k.name.clone(), k.value.clone())).collect())
                .unwrap_or_default(),
        })
    }
}

/// An `index.txt`: its `KEY value` lines in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NfpIndex {
    /// The lines.
    pub entries: Vec<(String, String)>,
}

impl NfpIndex {
    /// The first value of `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

/// The keys an `index.txt` line may start with.
const INDEX_KEYS: &[&str] = &[
    "MODEL",
    "TYPE",
    "PP9",
    "PP18",
    "PRI",
    "PRL",
    "UCP",
    "UTICERT",
    "JAVACERT1",
];

/// Parses an `index.txt`: every non-blank line a known key and a value; `MODEL` and `TYPE` present.
#[must_use]
pub fn index(b: &[u8]) -> Option<NfpIndex> {
    let (t, _) = decode_text(b);
    let mut out = NfpIndex::default();
    for raw in t.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let (k, v) = line.split_once(char::is_whitespace)?;
        if !INDEX_KEYS.iter().any(|x| x.eq_ignore_ascii_case(k)) {
            return None;
        }
        out.entries.push((String::from(k), String::from(v.trim())));
    }
    (out.get("MODEL").is_some() && out.get("TYPE").is_some()).then_some(out)
}

/// Where a header's credentials are, for a surface to redact them (secret: redacted field by field in text and hex
/// views): the byte range of every `Password` key's value, each line's key compared ASCII
/// case-insensitively. `None` when the text is not a single-byte text this rule can walk (a NUL in it: UTF-16), so
/// the caller redacts all of it.
#[must_use]
pub fn password_values(text: &[u8]) -> Option<Vec<core::ops::Range<usize>>> {
    if text.contains(&0) {
        return None;
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    for line in text.split(|b| *b == b'\n') {
        let end = at.saturating_add(line.len());
        if let Some(eq) = line.iter().position(|b| *b == b'=') {
            let key = line.get(..eq).unwrap_or_default();
            let key = key.trim_ascii();
            if key.eq_ignore_ascii_case(b"Password") {
                let value_end = if line.last() == Some(&b'\r') {
                    end.saturating_sub(1)
                } else {
                    end
                };
                let start = at.saturating_add(eq).saturating_add(1);
                if start < value_end {
                    out.push(start..value_end);
                }
            }
        }
        at = end.saturating_add(1);
    }
    Some(out)
}

/// The `dp.nfp-header` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct NfpHeaderFormat;

impl Format for NfpHeaderFormat {
    fn id(&self) -> FormatId {
        NFP_HEADER
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.len <= TEXT_MAX && looks_like_ini(p.head) {
            let ini = Ini::parse(p.head);
            if NfpHeader::from_ini(&ini).is_some_and(|h| h.flash_file.is_some()) {
                out.push(
                    Candidate::new(NFP_HEADER, 85, ProbeFit::Exact)
                        .because("[Information] and [Files] FlashFile", None),
                );
            }
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let ini = Ini::parse(&read_text(src, "NFP manifest size")?);
        NfpHeader::from_ini(&ini).ok_or_else(|| bad(NFP_HEADER, 0, "[Information] and [Files]"))?;
        Ok(Box::new(Leaf::with_diags(ini.diagnostics)))
    }
}

/// The `dp.nfp-index` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct NfpIndexFormat;

impl Format for NfpIndexFormat {
    fn id(&self) -> FormatId {
        NFP_INDEX
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.len <= TEXT_MAX && !p.head.contains(&0) && index(p.head).is_some() {
            out.push(Candidate::new(NFP_INDEX, 80, ProbeFit::Exact).because("MODEL and TYPE lines", None));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        index(&read_text(src, "NFP manifest size")?).ok_or_else(|| bad(NFP_INDEX, 0, "MODEL and TYPE"))?;
        Ok(Box::new(Leaf::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::{NfpHeader, index, password_values};
    use crate::ini::Ini;

    #[test]
    fn the_password_s_value_is_located_for_redaction() {
        let t =
            b"[Information]\r\nVersion=1.0\r\n password = synthetic-secret\r\nPASSWORD=x\n[Files]\r\nFlashFile=a\r\n";
        let r = password_values(t).unwrap();
        let values: alloc::vec::Vec<&[u8]> = r.iter().map(|x| &t[x.clone()]).collect();
        assert_eq!(values, [&b" synthetic-secret"[..], b"x"]);
        assert!(password_values(b"[Information]\r\nVersion=1\r\n").unwrap().is_empty());
        assert!(password_values(b"P\0a\0s\0s\0").is_none(), "UTF-16: redact it all");
    }

    #[test]
    fn headers_keep_no_password() {
        let t = b"[Information]\r\nVersion=1.0\r\nMcuVersion=S100V0100.nep\r\nPassword=synthetic-secret\r\n\
                  [FlashDevice]\r\nSoftwareVersion=01.00.001\r\n[Files]\r\nFlashFile=S100V0100.nep\r\n\
                  PPMFile=S100V0100.lsy\r\nEraseFile=S100V0100_p_erase.bb\r\nContentPackageFile=\r\n\
                  [TuningTemplate]\r\nS100=S100.tun\r\nDEFAULT=default.tun\r\n";
        let h = NfpHeader::from_ini(&Ini::parse(t)).unwrap();
        assert_eq!(h.flash_file.as_deref(), Some("S100V0100.nep"));
        assert_eq!(h.content_file, None);
        assert_eq!(h.software_version.as_deref(), Some("01.00.001"));
        assert_eq!(h.tuning.len(), 2);
        let p = h.password.unwrap();
        assert_eq!(p.len, 16);
        assert!(!alloc::format!("{h:?}").contains("synthetic-secret"));
    }

    #[test]
    fn index_lines() {
        let i = index(b"MODEL 9999\r\nTYPE XY-91\r\nPP9 1\r\nUTICERT r.cer,X509,2,0\r\n").unwrap();
        assert_eq!((i.get("MODEL"), i.get("TYPE")), (Some("9999"), Some("XY-91")));
        assert!(index(b"MODEL 1\r\nOTHER x\r\n").is_none());
        assert!(index(b"PP9 1\r\n").is_none());
    }
}
