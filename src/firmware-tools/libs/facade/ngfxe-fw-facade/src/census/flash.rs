// SPDX-License-Identifier: MPL-2.0

//! The images a walk lists: a flash container hashed, identified and probed unless known; an
//! enciphered `crypted V` image; a BB5 file's plain parts read through its views; and the files no
//! reader recognises tried as raw DCT-3 images.

use ngfxe_bytes::endian::{Order, Words};
use ngfxe_fmt_phoenix::ids::FIASCO;
use ngfxe_fw_core::FormatId;

use super::*;

impl Walk<'_> {
    /// A flash container: hashed, identified, and probed unless `known` already.
    pub(super) fn flash_file(
        &mut self,
        n: NodeId,
        name: String,
        format: FormatId,
        known: &mut dyn FnMut(&str) -> bool,
    ) {
        let len = self.s.node(n).ok().and_then(|x| x.source.as_ref().map(|src| src.len()));
        let Some(len) = len else { return };
        if len > MAX_IMAGE {
            self.unopened(name, "a flash file over 1 GiB is not read".to_owned(), true);
            return;
        }
        let bytes = match crate::package::bytes(self.s, n) {
            Ok(b) => b,
            Err(e) => {
                self.unopened(name, e.to_string(), true);
                return;
            }
        };
        let key = ngfxe_digest::sha256_hex(&bytes).to_string();
        let seen = known(&key);
        if format == FIASCO {
            let r = dct3::fiasco_record(&name, &bytes, key, !seen);
            if dct3::listable(&r) {
                self.list(r, seen);
            }
            return;
        }
        self.modern = true;
        let mut r = image_record(&name, format.as_str(), bytes, key, !seen, self.ctx.limits);
        if !seen && r.bb5.is_some() {
            self.bb5_parts(n, &mut r);
        }
        self.list(r, seen);
    }

    /// An enciphered flash image of the `crypted V` form (`raw.tdma-crypted`, the DCT-3 years' TDMA and CDMA phones):
    /// recorded as what it is; no profile serves it, and its header does not say its radio system.
    pub(super) fn crypted_file(&mut self, n: NodeId, name: String, known: &mut dyn FnMut(&str) -> bool) {
        let Ok(bytes) = crate::package::bytes(self.s, n) else {
            self.unopened(name, "an enciphered image that could not be read".to_owned(), true);
            return;
        };
        let key = ngfxe_digest::sha256_hex(&bytes).to_string();
        let seen = known(&key);
        let mut r = ImageRecord::new(key, bytes.len() as u64, name, ImageKind::Other, Platform::Unknown);
        r.decrypt = Some(DecryptFacts {
            profile: String::new(),
            outcome: Plain::Failed,
            ladder: Vec::new(),
            error: Some("an enciphered image (`crypted V`): no profile serves its cipher".to_owned()),
        });
        self.record.form = Some("crypted".to_owned());
        self.list(r, seen);
    }

    /// Reads the plain parts of the BB5 file at `n` into `r`, through the container's own views: the cellular
    /// engine's software partition probed as an image, the DSP partition by its length and digest, the small code
    /// partitions as loaders, the Symbian images listed. A security partition's view is never opened.
    fn bb5_parts(&mut self, n: NodeId, r: &mut ImageRecord) {
        let Ok(kids) = self.s.children(n, self.ctx) else {
            return;
        };
        let kids = kids.to_vec();
        let Some(mut facts) = r.bb5.take() else { return };
        // where a file carries an ISA partition for Symbian (`SOS*ISASW`, `SOS+ISASW`), that is the cellular
        // engine's software, and `MCUSW` beside it is the OS's
        let isa = facts
            .partitions
            .iter()
            .any(|p| p.name.ends_with("ISASW") && !p.toc_only);
        let mut cellular: Option<Identity> = None;
        let mut os: Option<Identity> = None;
        let mut has_os = false;
        let mut programs: Vec<DspProgram> = Vec::new();
        let mut names = r.names.take().unwrap_or_default();
        let mut software = r.software.take().unwrap_or_default();
        let mut soc: Vec<String> = facts.soc_names.clone();
        let note = |soc: &mut Vec<String>, found: Vec<String>| {
            for x in found {
                if !soc.contains(&x) {
                    soc.push(x);
                }
            }
        };
        for k in kids {
            let Ok(path) = self.s.path_of(k) else { continue };
            let view = last_segment(path.as_str()).to_owned();
            let (part, loose) = match (view.strip_prefix("@part:"), view.strip_prefix("@image:")) {
                (Some(p), _) => (p, false),
                (_, Some(p)) => (p, true),
                _ => continue,
            };
            // a name two devices share is qualified with its space: `PRIMAPP.bb5-1`
            let (name, asic) = match part.rsplit_once(".bb5-") {
                Some((name, "0")) if !loose => (name, "CMT"),
                Some((name, "1")) if !loose => (name, "APE"),
                _ => (part, ""),
            };
            if !loose && bb5_security_partition(name) {
                continue;
            }
            let len = self
                .s
                .node(k)
                .ok()
                .and_then(|x| x.source.as_ref().map(|src| src.len()))
                .unwrap_or(0);
            if len == 0 || len > MAX_PART {
                continue;
            }
            let entry = facts
                .partitions
                .iter()
                .find(|p| p.name == name && (asic.is_empty() || p.asic == asic));
            let asic = entry.map_or(asic, |p| p.asic.as_str()).to_owned();
            let at = entry.and_then(|p| p.at).unwrap_or(0);
            let format = self.s.interpretation(k, self.ctx).ok().flatten().map(|c| c.format);
            // the cellular engine's software: `MCUSW` on the two-engine and the S40 products, `SOS*ISASW` (compressed
            // in place) on the single-chip Symbian ones
            let cellular_sw = !loose && (name.ends_with("ISASW") || (name.starts_with("MCUSW") && !isa));
            let dsp = !loose && name.ends_with("DSP0");
            let os_image = format.is_some_and(|f| f.family() == ngfxe_fmt_symbian::ids::FAMILY);
            if !(cellular_sw || dsp || os_image || (!loose && len <= MAX_LOADER)) {
                continue;
            }
            let Ok(bytes) = crate::package::bytes(self.s, k) else {
                continue;
            };
            if os_image {
                has_os = true;
                if let Some((sym, drivers, stubs)) = symbian(&bytes) {
                    if os.is_none() {
                        os = sym.versions.get("sw.txt").and_then(|l| sw_txt_identity(l));
                    }
                    // the model the image's own `model.txt` names, beside the designator of its version file
                    if let (Some(id), Some(model)) = (&mut os, sym.versions.get("model.txt"))
                        && let Some(d) = id.designators.first().cloned()
                        && let Some(model) = model_name(model)
                        && id.models.is_empty()
                    {
                        id.models.push([model, d]);
                    }
                    for d in drivers {
                        if !names.rom_drivers.contains(&d) {
                            names.rom_drivers.push(d);
                        }
                    }
                    for x in stubs {
                        if !software.ua.contains(&x) {
                            software.ua.push(x);
                        }
                    }
                    // the core ROM's listing is the record's; a file system's stands in where there is none
                    let rom = sym.kind.starts_with("rom.");
                    match &mut software.symbian {
                        Some(have) if rom && !have.kind.starts_with("rom.") => {
                            let mut versions = std::mem::take(&mut have.versions);
                            versions.extend(sym.versions.clone());
                            *have = SymbianFacts { versions, ..sym };
                        }
                        Some(have) => {
                            for (file, text) in sym.versions {
                                have.versions.entry(file).or_insert(text);
                            }
                        }
                        None => software.symbian = Some(sym),
                    }
                }
            } else if cellular_sw {
                let p = probe_image(&Image::new(&bytes, Platform::Bb5));
                note(&mut soc, socnames::scan(&bytes));
                if cellular.is_none() {
                    cellular = p.identity;
                }
                if r.silicon.is_none() {
                    r.silicon = Some(p.silicon);
                    r.dsp = Some(p.dsp);
                    names.hw = p.names.hw;
                    names.tasks = p.names.tasks;
                    names.selftests = p.names.selftests;
                    names.makers = p.names.makers;
                    names.parts = p.names.parts;
                    software.midp = p.software.midp;
                    software.cldc = p.software.cldc;
                    for x in p.software.ua {
                        if !software.ua.contains(&x) {
                            software.ua.push(x);
                        }
                    }
                }
            } else if dsp {
                programs.push(DspProgram {
                    slot: Slot::Dsp,
                    at: u32::try_from(at).unwrap_or(u32::MAX),
                    len: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
                    code_id: ngfxe_digest::sha256_hex(&bytes).to_string(),
                    rule: "partition".to_owned(),
                    vec: None,
                    walk: None,
                });
            } else {
                // a small plain code partition: a loader
                let w = Words::new(&bytes, Order::Little);
                let all = 0..bytes.len();
                let whole = core::slice::from_ref(&all);
                let found = socnames::scan(&bytes);
                note(&mut soc, found.clone());
                facts.code.push(Bb5Code {
                    name: name.to_owned(),
                    asic,
                    len: bytes.len() as u64,
                    sha256: ngfxe_digest::sha256_hex(&bytes).to_string(),
                    cp15: Some(cp15::count(&w, whole)),
                    arch: Some(arch::count(&w, whole)),
                    load_map: loadmap::find(&bytes),
                    soc_names: found,
                });
            }
        }
        names.rom_drivers.sort();
        software.ua.sort();
        soc.sort();
        facts.soc_names = soc;
        programs.sort_by_key(|p| p.at);
        if !programs.is_empty() {
            r.dsp.get_or_insert_with(Default::default).programs = programs;
        }
        // the phone's version is its OS's version file's where the file carries an OS; the cellular engine's own
        // block then states the engine's software
        if has_os {
            r.identity = os;
            software.core_block = cellular;
        } else {
            r.identity = cellular;
        }
        if r.kind == ImageKind::Core {
            r.decrypt = Some(DecryptFacts {
                profile: String::new(),
                outcome: Plain::Plaintext,
                ladder: Vec::new(),
                error: None,
            });
        }
        if names != ngfxe_fw_census::record::Names::default() {
            r.names = Some(names);
        }
        if software != ngfxe_fw_census::record::Software::default() {
            r.software = Some(software);
        }
        r.bb5 = Some(facts);
    }

    /// The files no reader recognises, tried as raw images: a flat image that carries a version block or a language
    /// pack's header is read as one ([`dct3::raw_record`]); a file named the way flash images are
    /// ([`dct3::image_like`]) and identified by nothing is listed as an image of no known kind, by its name, length
    /// and digest. Only in a package that holds no flash container of a later generation.
    pub(super) fn raw_images(&mut self, known: &mut dyn FnMut(&str) -> bool) {
        if self.modern {
            return;
        }
        let candidates: Vec<(String, NodeId)> = self
            .leaves
            .iter()
            .filter(|(_, n)| {
                self.s
                    .node(*n)
                    .ok()
                    .and_then(|x| x.source.as_ref().map(|src| src.len()))
                    .is_some_and(|len| (RAW_MIN..=RAW_MAX).contains(&len))
            })
            .take(MAX_RAW)
            .cloned()
            .collect();
        for (name, n) in candidates {
            let Ok(bytes) = crate::package::bytes(self.s, n) else {
                continue;
            };
            let key = ngfxe_digest::sha256_hex(&bytes).to_string();
            // a raw image is probed when it is one: whether it is known is asked only then
            let Some(probe) = dct3::raw_record(&name, &bytes, &key, false) else {
                if dct3::image_like(&name) {
                    let seen = known(&key);
                    let r = ImageRecord::new(key, bytes.len() as u64, name, ImageKind::Other, Platform::Unknown);
                    self.list(r, seen);
                }
                continue;
            };
            let seen = known(&key);
            let r = if seen {
                probe
            } else {
                dct3::raw_record(&name, &bytes, &key, true).unwrap_or(probe)
            };
            self.list(r, seen);
        }
    }
}
