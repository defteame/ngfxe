// SPDX-License-Identifier: MPL-2.0

//! One node of the walk: its format chosen, a transport container descended, a locked member counted;
//! and the walk finished into the package's census, with its outcome.

use ngfxe_fmt_archive::ids::ZIP_NFP;
use ngfxe_fmt_dp::ids::{DCP_CONFIG, DCT3_MARKET_INI, PRODUCT_CODE_INI, PRODUCT_TYPE_INI, VPL};
use ngfxe_fmt_installer::ids::PE;
use ngfxe_fmt_phoenix::ids::CRYPTED;

use super::*;

impl Walk<'_> {
    /// One node of the walk; the children to visit next, when it is a container that opened.
    /// Counts a member that needs a key the run was not given, with what the archive's directory says of it.
    fn locked_member(&mut self, name: String, size: u64) {
        self.record.locked = self.record.locked.saturating_add(1);
        if self.record.locked_members.len() < MAX_LOCKED_MEMBERS {
            self.record.locked_members.push(LockedMember { name, size });
        }
    }

    pub(super) fn visit(
        &mut self,
        n: NodeId,
        depth: usize,
        known: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Vec<NodeId>, Error> {
        let Ok(path) = self.s.path_of(n) else {
            return Ok(Vec::new());
        };
        // a root node's path is the host file's: its name is that path's last segment
        let name = last_segment(path.as_str());
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned();
        let Ok(node) = self.s.node(n) else {
            return Ok(Vec::new());
        };
        if depth > 0 && node.source.is_some() {
            self.record.files = self.record.files.saturating_add(1);
        }
        let locked = |e: &Error| matches!(e.status(), StatusCode::KeyRequired | StatusCode::Encrypted);
        let format = match self.s.interpretation(n, self.ctx) {
            Ok(c) => c.map(|c| c.format),
            // a member whose bytes need a key the run was not given: its name and size are the directory's
            Err(e) if locked(&e) => {
                self.locked_member(name, node.source.as_ref().map_or(0, |x| x.len()));
                return Ok(Vec::new());
            }
            Err(_) => None,
        };
        match format {
            Some(f) if f.family() == ngfxe_fmt_phoenix::ids::FAMILY => {
                self.flash_file(n, name, f, known);
                return Ok(Vec::new());
            }
            Some(CRYPTED) => {
                self.crypted_file(n, name, known);
                return Ok(Vec::new());
            }
            Some(VPL) => {
                self.packing_list(n);
                return Ok(Vec::new());
            }
            Some(DCP_CONFIG) => {
                self.product_config(n);
                return Ok(Vec::new());
            }
            Some(DCT3_MARKET_INI) => {
                self.market_file(n);
                return Ok(Vec::new());
            }
            // a CDMA NFP archive: its members are enciphered, and its own name is what names the package
            Some(ZIP_NFP) => {
                self.record.form = Some("diego-nfp".to_owned());
                if self.record.named.is_none() {
                    self.record.named = Some(named::of_name(&name));
                }
            }
            Some(PRODUCT_TYPE_INI) => {
                self.product_type_file(n, &name);
                return Ok(Vec::new());
            }
            Some(PRODUCT_CODE_INI) => {
                self.manifest.product_codes = self.manifest.product_codes.saturating_add(1);
                return Ok(Vec::new());
            }
            _ => {}
        }
        // a transport container, as its format declares; of no plain format, the root, a view, a directory
        let transport = match format.and_then(|f| crate::package::transport(self.s, f)) {
            Some(t) => t,
            None => depth == 0 || name.starts_with('@') || node.source.is_none(),
        };
        if !transport {
            // an archive of a kind no reader opens is a member the census could not see into
            let lower = name.to_ascii_lowercase();
            let archive = [".rar", ".7z", ".cab", ".tar", ".gz", ".ace"]
                .iter()
                .any(|x| lower.ends_with(x));
            if format.is_none() && archive {
                self.unopened(name, "an archive no reader opens".to_owned(), true);
            } else if format.is_none() && node.source.is_some() {
                self.leaves.push((name, n));
            }
            return Ok(Vec::new());
        }
        if depth > MAX_DEPTH {
            return Ok(Vec::new());
        }
        match self.s.children(n, self.ctx) {
            Ok(kids) => {
                self.opened_any |= !kids.is_empty();
                Ok(kids.to_vec())
            }
            Err(e) if locked(&e) => {
                self.locked_member(name, node.source.as_ref().map_or(0, |x| x.len()));
                Ok(Vec::new())
            }
            // the package itself does not open: its failure
            Err(e) if depth == 0 => Err(e),
            Err(e) => {
                // a container this build has no decoder for (an installer's LZX engine cabinet) is listed, but it is
                // not where a payload is (as `package::find` passes it over): it does not make the package partial
                if format.is_some_and(|f| f != PE) {
                    self.unopened(name, e.to_string(), e.status() != StatusCode::FeatureDisabled);
                }
                Ok(Vec::new())
            }
        }
    }

    pub(super) fn finish(mut self) -> PackageCensus {
        self.manifest.product_types.sort();
        self.manifest.versions.sort();
        if self.manifest != PackageManifest::default() {
            self.record.manifest = Some(self.manifest);
        }
        if self.care.lists > 0 || !self.care.platforms.is_empty() {
            self.care.product_types.sort();
            self.care.sw_versions.sort();
            self.care.groups.sort();
            self.care.platforms.sort();
            self.care.product_codes = u32::try_from(self.care_codes.len()).unwrap_or(u32::MAX);
            for sub in self.care_files.values() {
                let n = self.care.files.entry(sub.clone()).or_insert(0);
                *n = n.saturating_add(1);
            }
            self.record.care = Some(std::mem::take(&mut self.care));
        }
        // the role a packing list gives a BB5 file, on the records this package adds
        for r in &mut self.images {
            if let Some(b) = &mut r.bb5
                && let Some(sub) = self.care_files.get(&r.name.to_ascii_lowercase())
            {
                b.listed_as.clone_from(sub);
            }
        }
        let none = self.record.images.is_empty();
        self.record.outcome = if none && self.record.locked > 0 {
            PackageOutcome::Locked
        } else if none && !self.opened_any {
            self.record.error = Some(match &self.record.format {
                Some(f) => format!("`{f}` opened to nothing"),
                None => "no reader recognises it".to_owned(),
            });
            PackageOutcome::Failed
        } else if none {
            PackageOutcome::Empty
        } else if self.blocked == 0 {
            PackageOutcome::Ok
        } else {
            PackageOutcome::Partial
        };
        PackageCensus {
            record: self.record,
            images: self.images,
        }
    }
}
