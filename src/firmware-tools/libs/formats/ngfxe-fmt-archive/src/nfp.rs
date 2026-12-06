// SPDX-License-Identifier: MPL-2.0

//! CDMA NFP packages (`archive.zip.nfp`): a plain zip whose members carry ZipCrypto (general-purpose bit 0) and the NFP
//! member set.
//!
//! Listing needs no key: the central directory is plaintext, so the names, sizes, CRC-32s and flags list, and
//! the member kinds identify the package (the MCU `.nep`, the language pack `.l??`, the content `.ucp_*`, the erase
//! file `_p_erase.*`, the `Header.txt` manifest, the tuning `.tun`, …, [`MemberKind`]).
//!
//! Reading needs the user's key (secret; `NGFXE_NFP_KEY_FILE` at the surface), which arrives through the
//! operation's key provider and is accepted only on its fingerprint (its SHA-256 equals the digest the kb records,
//! never the key) and the check-byte self-test (`ZipCryptoCheckByte`: the twelfth plaintext byte of every member's
//! encryption header equals its CRC-32's high byte, general-purpose bit 3 being clear). A member that fails the test
//! while its siblings pass needs another key (one `.dcp` of one package does): it stays listed and unreadable, and the
//! package is never aborted; if every member fails, the key is an unknown NFP key variant and nothing is decrypted.
//! Members stored without encryption (bit 0 clear: the certificates of one package) read as ordinary zip members.
//!
//! Without an accepted key an encrypted member is listed with bytes that refuse to materialise
//! (`IoError::KeyRequired`), so a listing never fails and reading one reports `KeyRequired`. The reader does not check
//! the central directory's CRC-32s (`ZipCrc`). The key's derived registers live only in memory and are zeroed on drop;
//! nothing here prints, logs or stores them.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_bytes::{DriveCtx, IoError};
use ngfxe_digest::sha256;
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::deflate::{self, INPUT_CHUNK, InflateFactory, Inflater, RING};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{
    Entry, EntryOrigin, EntrySource, PRODUCE_MAX, Produced, Producer, ProducerFactory, StreamSpec,
};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto};
use ngfxe_fw_core::{
    Check, CheckKind, CipherId, CodecId, Diagnostic, Error, FormatId, KeySubject, OpCtx, Source, Verdict, XformId,
};

use crate::zip::{self, Directory, METHOD_DEFLATE, METHOD_STORED, Member};
use crate::zipcrypto::{self, Keys};

/// `archive.zip.nfp`.
pub const ZIP_NFP: FormatId = FormatId::new("archive.zip.nfp");

/// What an NFP member is, by its name (989 members of the 219 archive packages).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemberKind {
    /// `Header.txt`: the manifest INI (`dp.nfp-header`).
    Header,
    /// `index.txt`: the signed-package index (`dp.nfp-index`).
    Index,
    /// `*.nep`: the MCU flash file (an `A2` Phoenix container once decrypted).
    Mcu,
    /// `*.l??`: the language pack.
    Language,
    /// `*.ucp*`: the content package.
    Content,
    /// `*_p_erase.*`, `*.nbp`: the erase-only file.
    Erase,
    /// `*.tun`: the RF tuning template.
    Tuning,
    /// `*.pri`: provisioning (unit data).
    Provisioning,
    /// `*.cer`, `*.509`: an X.509 certificate.
    Certificate,
    /// `*.bss`, `*.spt`: settings or SIM-lock stores (unit data).
    Settings,
    /// `*.pvf`, `*.mib`, `*.fer`: text manifests and dictionaries.
    Manifest,
    /// `*.dcp`: a nested zip of content.
    Nested,
    /// `*.image_ba`: a content image.
    Image,
    /// Anything else.
    Other,
}

impl MemberKind {
    /// The kind of a member named `name` (case-insensitive; the extension decides, `Header.txt`/`index.txt` by name).
    #[must_use]
    pub fn of(name: &str) -> MemberKind {
        let lower: String = name.rsplit(['/', '\\']).next().unwrap_or(name).to_ascii_lowercase();
        if lower == "header.txt" {
            return MemberKind::Header;
        }
        if lower == "index.txt" {
            return MemberKind::Index;
        }
        if lower.contains("_p_erase.") || lower.ends_with(".nbp") {
            return MemberKind::Erase;
        }
        let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
        match ext {
            "nep" => MemberKind::Mcu,
            "tun" => MemberKind::Tuning,
            "pri" => MemberKind::Provisioning,
            "cer" | "509" => MemberKind::Certificate,
            "bss" | "spt" => MemberKind::Settings,
            "pvf" | "mib" | "fer" => MemberKind::Manifest,
            "dcp" => MemberKind::Nested,
            "image_ba" => MemberKind::Image,
            e if e.starts_with("ucp") => MemberKind::Content,
            e if e.len() == 3 && e.starts_with('l') => MemberKind::Language,
            _ => MemberKind::Other,
        }
    }

    /// Whether the kind belongs to the NFP member set.
    #[must_use]
    pub const fn is_nfp(self) -> bool {
        matches!(
            self,
            MemberKind::Header
                | MemberKind::Mcu
                | MemberKind::Language
                | MemberKind::Content
                | MemberKind::Erase
                | MemberKind::Tuning
                | MemberKind::Provisioning
        )
    }
}

/// The key's verdict for the whole package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyVerdict {
    /// No key was supplied.
    Absent,
    /// The key's fingerprint matched and at least one member passed its check byte.
    Accepted,
    /// The key's SHA-256 is not the recorded fingerprint: refused before any decryption.
    WrongFingerprint,
    /// The fingerprint matched but every member failed its check byte: an unknown NFP key variant.
    UnknownVariant,
}

/// How one member reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberState {
    /// Stored without encryption (general-purpose bit 0 clear).
    Plain,
    /// Encrypted, and the accepted key passes its check byte.
    Readable,
    /// Encrypted, and no accepted key.
    KeyRequired,
    /// Encrypted, and the accepted key fails its check byte: it needs another key.
    NeedsAlternateKey,
    /// A directory.
    Directory,
}

/// Whether the zip central directory in `tail` (the last bytes of a file of `len` bytes) lists an NFP: at least
/// one encrypted member and at least one member of the NFP set. `None` when the directory is not in the tail. The end
/// record is the zip reader's: the last one whose comment fits before the end.
#[must_use]
pub fn looks_like_nfp(tail: &[u8], len: u64) -> Option<bool> {
    let eocd = zip::end_record_in(tail)?;
    let entries = usize::from(le_u16(tail, eocd.saturating_add(10))?);
    let cd_size = u64::from(le_u32(tail, eocd.saturating_add(12))?);
    let tail_start = len.checked_sub(tail.len() as u64)?;
    let eocd_at = tail_start.saturating_add(eocd as u64);
    // the directory ends at the end record (no zip64 in any NFP measured)
    let cd_at = usize::try_from(eocd_at.checked_sub(cd_size)?.checked_sub(tail_start)?).ok()?;
    let (mut encrypted, mut nfp_member) = (false, false);
    let mut p = cd_at;
    for _ in 0..entries {
        if le_u32(tail, p)? != zip::CDH_SIG {
            return Some(false);
        }
        let flags = le_u16(tail, p.saturating_add(8))?;
        let n = usize::from(le_u16(tail, p.saturating_add(28))?);
        let x = usize::from(le_u16(tail, p.saturating_add(30))?);
        let k = usize::from(le_u16(tail, p.saturating_add(32))?);
        let name_at = p.saturating_add(zip::CDH_LEN);
        let name = tail.get(name_at..name_at.saturating_add(n))?;
        let name: String = name.iter().map(|&b| char::from(b)).collect();
        encrypted |= flags & 1 != 0;
        nfp_member |= MemberKind::of(&name).is_nfp();
        p = name_at.saturating_add(n).saturating_add(x).saturating_add(k);
    }
    Some(encrypted && nfp_member)
}

/// Whether the local headers at the start of `head` (a zip's first bytes) hold an encrypted member of the NFP set,
/// walking them back to back while their compressed sizes are in the header (a data descriptor ends the walk).
#[must_use]
pub fn nfp_in_head(head: &[u8]) -> bool {
    let mut p = 0usize;
    while le_u32(head, p) == Some(zip::LFH_SIG) {
        let (Some(flags), Some(csize), Some(n), Some(x)) = (
            le_u16(head, p.saturating_add(6)),
            le_u32(head, p.saturating_add(18)),
            le_u16(head, p.saturating_add(26)),
            le_u16(head, p.saturating_add(28)),
        ) else {
            return false;
        };
        let name_at = p.saturating_add(zip::LFH_LEN);
        let Some(name) = head.get(name_at..name_at.saturating_add(usize::from(n))) else {
            return false;
        };
        let name: String = name.iter().map(|&b| char::from(b)).collect();
        if flags & 1 != 0 && MemberKind::of(&name).is_nfp() {
            return true;
        }
        if flags & 8 != 0 {
            return false;
        }
        let Some(next) = usize::try_from(csize).ok().and_then(|c| {
            name_at
                .saturating_add(usize::from(n))
                .saturating_add(usize::from(x))
                .checked_add(c)
        }) else {
            return false;
        };
        p = next;
    }
    false
}

/// The opened package. Its outcome is `Supported` with or without a key: the listing is complete without one, and
/// each member answers for itself.
pub struct NfpContainer {
    src: Source,
    dir: Directory,
    entries: Vec<Entry>,
    kinds: Vec<MemberKind>,
    states: Vec<MemberState>,
    key: Option<Keys>,
    verdict: KeyVerdict,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for NfpContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NfpContainer")
            .field("members", &self.dir.members.len())
            .field("key", &self.verdict)
            .finish_non_exhaustive()
    }
}

/// A member's encryption header (the 12 bytes before its data).
fn encryption_header(src: &Source, m: &Member) -> Result<[u8; zipcrypto::HEADER_LEN], Error> {
    let start = zip::data_start(src, m)?;
    let h = read_upto(src, start, zipcrypto::HEADER_LEN as u64)?;
    h.as_slice()
        .try_into()
        .map_err(|_| bad(ZIP_NFP, start, "ZipCrypto encryption header"))
}

impl NfpContainer {
    /// Opens the package in `src`, asking `ctx`'s key provider for a ZipCrypto key and accepting it only when its
    /// SHA-256 is `fingerprint` and the check bytes pass.
    ///
    /// # Errors
    /// As [`zip::read_directory`].
    pub fn open(src: &Source, ctx: &OpCtx<'_>, fingerprint: &[u8; 32]) -> Result<NfpContainer, Error> {
        let dir = zip::read_directory(src, ctx.limits)?;
        let mut diags = Vec::new();
        let mut entries = Vec::with_capacity(dir.members.len());
        let mut kinds = Vec::with_capacity(dir.members.len());
        for m in &dir.members {
            kinds.push(MemberKind::of(m.name.display()));
            entries.push(if m.is_dir() {
                Entry::dir(m.name.clone())
            } else {
                Entry::file(m.name.clone(), m.size)
            });
        }
        let supplied = ctx.keys.key(
            CipherId::ZIPCRYPTO,
            &KeySubject {
                node: None,
                hint: Some(ZIP_NFP.as_str()),
            },
        );
        let (mut key, mut verdict) = match supplied {
            None => (None, KeyVerdict::Absent),
            Some(k) => {
                let digest = sha256(k.expose());
                if &digest == fingerprint {
                    (Some(Keys::new(k.expose())), KeyVerdict::Accepted)
                } else {
                    diags.push(codes::CRY0004.diag("the NFP key's fingerprint is not the recorded one: refused"));
                    (None, KeyVerdict::WrongFingerprint)
                }
            }
        };
        // the check-byte self-test over every encrypted member, before any output
        let mut states = Vec::with_capacity(dir.members.len());
        let mut checks = Vec::new();
        let (mut passed, mut failed) = (0usize, 0usize);
        for (i, m) in dir.members.iter().enumerate() {
            let state = if m.is_dir() {
                MemberState::Directory
            } else if !m.encrypted() {
                MemberState::Plain
            } else if let Some(k) = &key {
                let header = encryption_header(src, m)?;
                let want = zipcrypto::expected_check(m.flags, m.crc32, m.dos_date_time.1);
                let ok = k.check_byte(&header) == want;
                let c = Check::new(
                    CheckKind::ZipCryptoCheckByte,
                    if ok { Verdict::Pass } else { Verdict::Fail },
                );
                if let Some(e) = entries.get_mut(i) {
                    e.checks.push(c.clone());
                }
                checks.push(c);
                if ok {
                    passed = passed.saturating_add(1);
                    MemberState::Readable
                } else {
                    failed = failed.saturating_add(1);
                    diags.push(codes::ZIP0002.diag(format!(
                        "{}: the key fails its check byte (needs an alternate key)",
                        m.name.display()
                    )));
                    MemberState::NeedsAlternateKey
                }
            } else {
                MemberState::KeyRequired
            };
            states.push(state);
        }
        if key.is_some() && passed == 0 && failed > 0 {
            diags.push(codes::CRY0004.diag("unknown NFP key variant: every member fails its check byte"));
            verdict = KeyVerdict::UnknownVariant;
            key = None;
            for s in &mut states {
                if *s == MemberState::NeedsAlternateKey {
                    *s = MemberState::KeyRequired;
                }
            }
        }
        if key.is_none() && states.contains(&MemberState::KeyRequired) {
            diags.push(codes::ZIP0002.diag(format!(
                "{} encrypted members listed; reading them needs the NFP key",
                states.iter().filter(|s| **s == MemberState::KeyRequired).count()
            )));
        }
        Ok(NfpContainer {
            src: src.clone(),
            dir,
            entries,
            kinds,
            states,
            key,
            verdict,
            checks,
            diags,
        })
    }

    /// The central directory.
    #[must_use]
    pub fn directory(&self) -> &Directory {
        &self.dir
    }

    /// Each member's kind, in directory order.
    #[must_use]
    pub fn kinds(&self) -> &[MemberKind] {
        &self.kinds
    }

    /// Each member's state, in directory order.
    #[must_use]
    pub fn states(&self) -> &[MemberState] {
        &self.states
    }

    /// The key's verdict.
    #[must_use]
    pub fn key_verdict(&self) -> KeyVerdict {
        self.verdict
    }
}

/// A member that needs a key the package does not hold: its factory refuses to build.
struct KeyGated;

impl ProducerFactory for KeyGated {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Err(IoError::KeyRequired { cipher: "zipcrypto" })
    }
}

/// Decrypts (and inflates) one member.
struct CryptFactory {
    data: Source,
    keys: Keys,
    method: u16,
    size: u64,
}

impl ProducerFactory for CryptFactory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(MemberProducer::new(
            self.data.clone(),
            self.keys.clone(),
            self.method,
            self.size,
        )?))
    }
}

/// A ZipCrypto member's bytes: decrypted (its 12-byte encryption header first), then inflated or passed through.
/// Decrypted input the inflater has not taken yet is kept as plaintext, so the key stream is never replayed.
struct MemberProducer {
    data: Source,
    initial: Keys,
    keys: Keys,
    method: u16,
    size: u64,
    read: u64,
    produced: u64,
    inflater: Inflater,
    pending: Vec<u8>,
    output: Vec<u8>,
    header_done: bool,
}

impl MemberProducer {
    fn new(data: Source, keys: Keys, method: u16, size: u64) -> Result<MemberProducer, IoError> {
        Ok(MemberProducer {
            data,
            initial: keys.clone(),
            header_done: false,
            keys,
            method,
            size,
            read: 0,
            produced: 0,
            inflater: Inflater::new(&CodecLimits::default())?,
            pending: Vec::new(),
            output: Vec::new(),
        })
    }

    fn decode_error(&self) -> IoError {
        IoError::Decode {
            codec: "zipcrypto",
            input_offset: self.read,
            produced: self.produced,
        }
    }

    /// Appends the next input chunk, decrypted, to `pending`; false at the end of the member.
    fn fill(&mut self) -> Result<bool, IoError> {
        let total = self.data.len();
        if self.read >= total {
            return Ok(false);
        }
        let n = usize::try_from(total.saturating_sub(self.read).min(INPUT_CHUNK as u64)).unwrap_or(INPUT_CHUNK);
        let from = self.pending.len();
        self.pending.resize(from.saturating_add(n), 0);
        let fresh = self.pending.get_mut(from..).unwrap_or_default();
        self.data.read_exact_at(self.read, fresh)?;
        self.keys.decrypt(fresh);
        self.read = self.read.saturating_add(n as u64);
        Ok(true)
    }
}

impl Producer for MemberProducer {
    fn stage(&self) -> &'static str {
        "nfp.decrypt"
    }

    fn final_len(&self) -> u64 {
        self.size
    }

    fn working_set(&self) -> u64 {
        (RING + 2 * INPUT_CHUNK + PRODUCE_MAX) as u64
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if cx.cancelled() {
            return Err(IoError::Cancelled);
        }
        if !self.header_done {
            let mut h = [0u8; zipcrypto::HEADER_LEN];
            if self.data.len() < h.len() as u64 {
                return Err(self.decode_error());
            }
            self.data.read_exact_at(0, &mut h)?;
            self.keys.decrypt(&mut h);
            self.read = h.len() as u64;
            self.header_done = true;
        }
        let stored = self.method == METHOD_STORED;
        self.output.clear();
        while self.output.len() < PRODUCE_MAX && (stored || !self.inflater.is_done()) {
            if self.pending.is_empty() && !self.fill()? {
                break;
            }
            if stored {
                self.output.append(&mut self.pending);
                continue;
            }
            let more = self.read < self.data.len();
            let sink = &mut self.output;
            let fed = self
                .inflater
                .feed(&self.pending, more, &mut |p| {
                    sink.extend_from_slice(p);
                    Ok(())
                })
                .map_err(IoError::from)?;
            self.pending.drain(..fed.consumed.min(self.pending.len()));
            if fed.done {
                break;
            }
            if fed.consumed == 0 && !self.fill()? {
                return Err(self.decode_error());
            }
        }
        let n = self.output.len() as u64;
        if self.produced.saturating_add(n) > self.size {
            return Err(self.decode_error());
        }
        if !self.output.is_empty() {
            out(&self.output)?;
        }
        self.produced = self.produced.saturating_add(n);
        cx.progress(self.stage(), self.produced, self.size);
        let finished = if stored {
            self.read >= self.data.len() && self.pending.is_empty()
        } else {
            self.inflater.is_done()
        };
        if finished {
            if self.produced != self.size {
                return Err(self.decode_error());
            }
            Ok(Produced::Done)
        } else if self.read >= self.data.len() && self.pending.is_empty() {
            Err(self.decode_error())
        } else {
            Ok(Produced::More)
        }
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.keys = self.initial.clone();
        self.header_done = false;
        self.read = 0;
        self.produced = 0;
        self.pending.clear();
        self.inflater = Inflater::new(&CodecLimits::default())?;
        Ok(())
    }
}

impl Container for NfpContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let m = self.dir.members.get(i).ok_or(Error::NotFound)?;
        let state = self.states.get(i).copied().ok_or(Error::NotFound)?;
        match state {
            MemberState::Directory => Err(Error::NotFound),
            MemberState::Plain => {
                let (start, data) = zip::member_data(&self.src, m)?;
                match m.method {
                    METHOD_STORED if m.compressed == m.size => {
                        Ok((EntrySource::Bytes(data), EntryOrigin::Window { offset: start }))
                    }
                    METHOD_DEFLATE => Ok((
                        EntrySource::Stream(StreamSpec {
                            len: m.size,
                            codec: CodecId::DEFLATE,
                            factory: Box::new(InflateFactory::new(data, m.size, deflate::End::Exact, "zip.inflate")),
                        }),
                        EntryOrigin::Decoded {
                            codec: CodecId::DEFLATE,
                            input: start..start.saturating_add(m.compressed),
                        },
                    )),
                    other => Err(Error::unsupported(
                        Some(ZIP_NFP),
                        &format!("zip compression method {other}"),
                    )),
                }
            }
            MemberState::KeyRequired | MemberState::NeedsAlternateKey => Ok((
                EntrySource::Stream(StreamSpec {
                    len: m.size,
                    codec: CodecId::DEFLATE,
                    factory: Box::new(KeyGated),
                }),
                EntryOrigin::Transformed {
                    xform: XformId::ZIPCRYPTO,
                },
            )),
            MemberState::Readable => {
                let keys = self.key.clone().ok_or(Error::Internal)?;
                if m.method != METHOD_STORED && m.method != METHOD_DEFLATE {
                    return Err(Error::unsupported(
                        Some(ZIP_NFP),
                        &format!("zip compression method {}", m.method),
                    ));
                }
                let (start, data) = zip::member_data(&self.src, m)?;
                Ok((
                    EntrySource::Stream(StreamSpec {
                        len: m.size,
                        codec: CodecId::DEFLATE,
                        factory: Box::new(CryptFactory {
                            data,
                            keys,
                            method: m.method,
                            size: m.size,
                        }),
                    }),
                    EntryOrigin::Decoded {
                        codec: CodecId::DEFLATE,
                        input: start..start.saturating_add(m.compressed),
                    },
                ))
            }
        }
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }
}

/// The `archive.zip.nfp` format, accepting keys whose SHA-256 is `fingerprint`.
#[derive(Clone, Copy, Debug)]
pub struct NfpFormat {
    fingerprint: [u8; 32],
}

impl NfpFormat {
    /// The format with the kb's recorded fingerprint of the NFP key.
    #[must_use]
    pub const fn new() -> NfpFormat {
        NfpFormat {
            fingerprint: ngfxe_fw_kb::nfp::KEY_SHA256,
        }
    }
}

impl Default for NfpFormat {
    fn default() -> Self {
        NfpFormat::new()
    }
}

impl Format for NfpFormat {
    fn id(&self) -> FormatId {
        ZIP_NFP
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(b"MZ") {
            return;
        }
        // the central directory from the tail, or from the head when the head is the whole file; a probe without
        // either (a member decoded from a stream, whose tail the VFS does not read ahead) looks at the local headers
        let directory = p.tail_or_whole().and_then(|t| looks_like_nfp(t, p.len));
        match directory {
            Some(true) => out.push(Candidate::new(ZIP_NFP, 85, ProbeFit::Exact).because(
                "a zip whose central directory lists ZipCrypto members of the NFP set",
                None,
            )),
            Some(false) => {}
            None if nfp_in_head(p.head) => out.push(Candidate::new(ZIP_NFP, 85, ProbeFit::Plausible).because(
                "a ZipCrypto member of the NFP set among the first local headers",
                Some(0..4),
            )),
            None => {}
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(NfpContainer::open(src, ctx, &self.fingerprint)?))
    }
}

#[cfg(test)]
mod tests {
    use super::MemberKind;

    #[test]
    fn member_kinds_by_name() {
        for (name, kind) in [
            ("Header.txt", MemberKind::Header),
            ("index.txt", MemberKind::Index),
            ("O100V0800.nep", MemberKind::Mcu),
            ("O100V0800.ljp", MemberKind::Language),
            ("M190V0200.ucp_f", MemberKind::Content),
            ("O100V0800_p_erase.bb", MemberKind::Erase),
            ("FL175V0400.nbp", MemberKind::Erase),
            ("default.tun", MemberKind::Tuning),
            ("123456a.pri", MemberKind::Provisioning),
            ("UTI_root.cer", MemberKind::Certificate),
            ("x.509", MemberKind::Certificate),
            ("x.bss", MemberKind::Settings),
            ("x.dcp", MemberKind::Nested),
            ("x.image_ba", MemberKind::Image),
            ("readme.doc", MemberKind::Other),
        ] {
            assert_eq!(MemberKind::of(name), kind, "{name}");
        }
        assert!(MemberKind::Mcu.is_nfp());
        assert!(!MemberKind::Other.is_nfp());
    }
}
