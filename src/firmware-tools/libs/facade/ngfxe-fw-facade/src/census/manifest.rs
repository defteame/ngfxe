// SPDX-License-Identifier: MPL-2.0

//! The package's manifest: a Care packing list, a DCT-3 market file, a Care product configuration,
//! a product-type file; and the files the manifest names as a separate DSP's image.

use super::*;

impl Walk<'_> {
    /// A Care packing list: the identity it states and the role it gives each file.
    pub(super) fn packing_list(&mut self, n: NodeId) {
        let Ok(b) = crate::package::bytes(self.s, n) else {
            return;
        };
        let Ok(v) = Vpl::parse(&b) else { return };
        self.care.lists = self.care.lists.saturating_add(1);
        let push = |list: &mut Vec<String>, x: Option<&String>| {
            if let Some(x) = x.map(|x| x.trim().to_owned()).filter(|x| !x.is_empty())
                && !list.contains(&x)
            {
                list.push(x);
            }
        };
        let designator = v
            .identity
            .type_designator
            .as_deref()
            .and_then(ngfxe_fw_kb::normalise)
            .map(|d| d.as_str().to_owned());
        push(&mut self.care.product_types, designator.as_ref());
        push(&mut self.care.sw_versions, v.identity.sw_version.as_ref());
        push(&mut self.care.groups, v.identity.variant_group.as_ref());
        if let Some(code) = &v.identity.product_code {
            self.care_codes.insert(code.clone());
        }
        for f in &v.files {
            let sub = f.subtype.clone().or_else(|| f.file_type.clone()).unwrap_or_default();
            // the flash files and the content only: the lists also name the handset's security data, its
            // certificates' templates and its labels, which are not the census's to list
            if FLASH_SUBTYPES.iter().any(|k| sub.eq_ignore_ascii_case(k)) {
                self.care_files.entry(f.name.to_ascii_lowercase()).or_insert(sub);
            }
        }
    }

    /// A DCT-3 package's market file: the product it names, the erase limits it sets, its markets.
    pub(super) fn market_file(&mut self, n: NodeId) {
        let Ok(b) = crate::package::bytes(self.s, n) else {
            return;
        };
        let Some(m) = MarketIni::from_ini(&Ini::parse(&b)) else {
            return;
        };
        let named = ngfxe_fw_kb::normalise_any(&m.product).map(String::from);
        if let Some(d) = named
            && !self.manifest.product_types.contains(&d)
        {
            self.manifest.product_types.push(d);
        }
        if let Some((lo, hi)) = m.erase {
            self.manifest.erase_limits = Some([lo, hi]);
        }
        self.manifest.markets = self
            .manifest
            .markets
            .max(u32::try_from(m.markets.len()).unwrap_or(u32::MAX));
        self.manifest.market_packs = self
            .manifest
            .market_packs
            .max(u32::try_from(m.ppm_files().len()).unwrap_or(u32::MAX));
    }

    /// A Care product configuration: the platforms its use cases name.
    pub(super) fn product_config(&mut self, n: NodeId) {
        let Ok(b) = crate::package::bytes(self.s, n) else {
            return;
        };
        let Ok(c) = ProductConfig::parse(&b) else { return };
        for p in c.platforms() {
            if !self.care.platforms.contains(&p) {
                self.care.platforms.push(p);
            }
        }
    }

    /// A product-type file: the product type it names (or its own name does), the version it states, its separate
    /// DSP-file templates.
    pub(super) fn product_type_file(&mut self, n: NodeId, name: &str) {
        let Ok(b) = crate::package::bytes(self.s, n) else {
            return;
        };
        let Some(t) = ProductTypeIni::from_ini(&Ini::parse(&b)) else {
            return;
        };
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let named = t
            .product_type
            .as_deref()
            .and_then(ngfxe_fw_kb::normalise)
            .or_else(|| ngfxe_fw_kb::normalise(stem));
        if let Some(d) = named {
            let d = d.as_str().to_owned();
            if !self.manifest.product_types.contains(&d) {
                self.manifest.product_types.push(d);
            }
        }
        if let Some(v) = t.image_file_version
            && !self.manifest.versions.contains(&v)
        {
            self.manifest.versions.push(v);
        }
        for a in t.adsp_files.into_iter().flatten() {
            if !self.manifest.adsp_files.contains(&a) {
                self.manifest.adsp_files.push(a);
            }
        }
    }

    /// The files the manifest names as a separate DSP's image, among the files no reader recognises.
    pub(super) fn aux_dsp_files(&mut self, known: &mut dyn FnMut(&str) -> bool) {
        let templates: Vec<String> = self
            .manifest
            .adsp_files
            .iter()
            .map(|t| t.to_ascii_lowercase())
            .collect();
        let named: Vec<(String, NodeId)> = self
            .leaves
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                templates.iter().any(|t| template_matches(t, &lower))
            })
            .cloned()
            .collect();
        for (name, n) in named {
            let Ok(bytes) = crate::package::bytes(self.s, n) else {
                continue;
            };
            let key = ngfxe_digest::sha256_hex(&bytes).to_string();
            let seen = known(&key);
            let r = ImageRecord::new(key, bytes.len() as u64, name, ImageKind::AuxDsp, Platform::Unknown);
            self.list(r, seen);
        }
    }
}
