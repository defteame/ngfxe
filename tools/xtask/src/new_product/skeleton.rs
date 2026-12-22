// SPDX-License-Identifier: MPL-2.0

//! The skeleton's two files (`Skeleton::mod_rs`, `Skeleton::content_rs`): what the folder states,
//! and nothing it does not, with the radio systems as the descriptors spell them.

use super::*;

/// A radio system as the summary names it, as the descriptors spell it.
fn radio_system(s: &str) -> Option<&'static str> {
    Some(match s {
        "gsm" => "RadioSystem::Gsm",
        "wcdma" => "RadioSystem::Wcdma",
        "cdma" => "RadioSystem::CdmaIs95",
        "tdma" => "RadioSystem::TdmaIs136",
        "amps" => "RadioSystem::Amps",
        _ => return None,
    })
}

impl Skeleton<'_> {
    /// The citation of the folder.
    fn cite(&self) -> String {
        format!("the product catalog, its folder {}", self.folder.path)
    }

    /// The marketing names, as a product spells them.
    fn names(&self) -> Vec<String> {
        self.folder.names.iter().map(|n| format!("Nokia {n}")).collect()
    }

    /// The product's `mod.rs`, in rustfmt's form (the tool runs rustfmt over it too).
    pub(crate) fn mod_rs(&self) -> String {
        let f = self.folder;
        let d = &f.designator;
        let names = self.names();
        let who = if names.is_empty() {
            d.clone()
        } else {
            format!("{d} ({})", names.join(", "))
        };
        let mut s = String::from("// SPDX-License-Identifier: MPL-2.0\n\n");
        let from = if self.synthetic {
            "for no folder of the product catalog (`--synthetic`): a product for a scratch tree, the scale probe or a \
             test, never registered on `main`"
                .to_owned()
        } else {
            format!("from the product catalog's folder `{}`", f.path)
        };
        s.push_str(&doc(
            "//!",
            &format!(
                "{who}: the skeleton `cargo xtask new-product` wrote {from} \
                 (`docs/guide/adding-a-phone.md#ask-the-tool-then-write-the-skeleton`). What it states is the \
                 folder's; every other fact is to be read."
            ),
        ));
        let boards = board_ids(d, &f.hwids)
            .iter()
            .map(|b| format!("`{b}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let connectors = connector_ids(&f.connector)
            .iter()
            .map(|c| format!("`{c}`"))
            .collect::<Vec<_>>()
            .join(", ");
        s.push_str("//!\n");
        s.push_str(&doc(
            "//!",
            &format!(
                "**To write**: the boards, one per HWID range, each a revision key ({boards}), each with its node (the \
                 die, the companion and its setup, the parts at their roles), its bands, keys, battery and legality, \
                 its connectors ({connectors}: the ids its folder's `parts.connector` cell names, final once given; \
                 their lines and accessories the family's), and the pairing's package rule; then `cargo xtask new-product {d} --pin` records the boards' machine \
                 digests in `machine-digests.tsv`, and `cargo xtask new-product {d} --build <version>` adds a build \
                 this project verifies (its identity and DSP program the catalog's; its pins, content caps, row and \
                 status `Verified` with its verification)."
            ),
        ));
        if let Some(p) = self.parent {
            s.push_str("//!\n");
            s.push_str(&doc(
                "//!",
                &format!(
                    "**A twin of {p}** (`--parent`): it shares its parent's builds and inherits \
                     nothing else; its pairing accepts the images {p} spells."
                ),
            ));
        }
        s.push('\n');
        let mut uses = vec![
            "Abilities",
            "DspDefaults",
            "DspImpl",
            "Ev",
            "Fact",
            "FirmwarePairing",
            "ImageIdentity",
            "ImageRole",
            "Product",
        ];
        let radio: Vec<&str> = f.radio.iter().filter_map(|r| radio_system(r)).collect();
        if !radio.is_empty() {
            uses.push("RadioSystem");
        }
        let landmarks = (f.generation == "dct4" || self.synthetic) && f.family == "upp";
        if landmarks {
            uses.push("SetKey");
        }
        uses.sort_unstable();
        let _ = writeln!(s, "use ngfxe_desc::{{{}}};", uses.join(", "));
        s.push_str("\npub mod content;\n");
        let parent = self.parent.map_or("None".to_owned(), |p| {
            format!("Some(&super::{}::PRODUCT)", ngfxe_catalogue::ids::slug(p))
        });
        let image = self.parent.unwrap_or(d);
        let pairing_ev = if self.synthetic {
            "the skeleton's (`--synthetic`): a build nobody verified runs the DSP's own code".to_owned()
        } else if let Some(p) = self.parent {
            format!(
                "{}: a twin of {p}, whose builds it shares: its images spell {p}; a build nobody verified runs the \
                 DSP's own code",
                self.cite()
            )
        } else {
            format!(
                "{}, builds.yaml: its builds' images spell {d}; a build nobody verified runs the DSP's own code{}",
                self.cite(),
                if landmarks {
                    "; the image platform's landmark set by its key, to be measured on its builds"
                } else {
                    ""
                }
            )
        };
        s.push('\n');
        s.push_str(&doc("///", &format!("{who}.")));
        s.push_str("pub static PRODUCT: Product = Product {\n");
        let _ = writeln!(s, "    designator: {},", lit(d));
        let _ = writeln!(s, "    names: {},", str_list(&names));
        match f.labels.first() {
            Some(t) if !self.synthetic => s.push_str(&call_field_2(
                4,
                "label",
                "Fact::c",
                &lit(t),
                &format!("{}, identity.label (its statements' label token)", self.cite()),
            )),
            _ => s.push_str("    label: Fact::Unknown(\"no label read\"),\n"),
        }
        let _ = writeln!(s, "    parent: {parent},");
        s.push_str("    aliases: &[],\n    boards: &[],\n    pairings: &[FirmwarePairing {\n");
        let _ = writeln!(
            s,
            "        images: &[ImageIdentity {{\n            role: ImageRole::Mcu,\n            designator: {},\n        \
             }}],",
            lit(image)
        );
        s.push_str("        boards: &[],\n        package: None,\n");
        let _ = writeln!(
            s,
            "        landmarks: {},",
            if landmarks { "Some(SetKey(\"dct4\"))" } else { "None" }
        );
        s.push_str(
            "        landmarks_path: None,\n        absent: &[],\n        dsp: DspDefaults::All(DspImpl::Lle),\n",
        );
        s.push_str(&call_field(8, "ev", "Ev::d", &pairing_ev));
        s.push_str("    }],\n");
        s.push_str("    builds: &[],\n");
        s.push_str("    variants: &[],\n    reference_variant: None,\n    default_skin: None,\n");
        if radio.is_empty() {
            s.push_str("    radio: Fact::Unknown(\"not read yet\"),\n");
        } else {
            s.push_str(&call_field_2(
                4,
                "radio",
                "Fact::d",
                &format!("&[{}]", radio.join(", ")),
                &format!(
                    "{}, summary.radio ({}): GPRS and EGPRS not read yet",
                    self.cite(),
                    f.radio.join(", ")
                ),
            ));
        }
        s.push_str("    abilities: Abilities::unread(\"not read yet\"),\n");
        s.push_str("    legality: &[],\n};\n");
        s
    }

    /// The product's `content.rs`: none of its builds is verified yet, so no caps.
    pub(crate) fn content_rs(&self) -> String {
        format!(
            "// SPDX-License-Identifier: MPL-2.0\n\n//! What {}'s verified builds take as content, and how \
             (`ngfxe_desc::content`): one `ContentCaps` per\n//! verified build, measured on its die, each \
             reached from its build. None is verified yet.\n",
            self.folder.designator
        )
    }
}
