// SPDX-License-Identifier: MPL-2.0

//! The catalog's folder of a product read (`Folder::read`, `find_folder`: by its designator or an alias), and what
//! this build models of it (`modelled_words`): its node lines, its main die and its power chip against the enabled
//! families' capabilities.

use super::*;

impl Folder {
    /// The folder's statements read from its two files.
    fn read(path: String, generation: String, facts: &Value, builds: &Value) -> Folder {
        let sum = facts.get("summary").unwrap_or(&Value::Null);
        let texts = |k: &str| sum.texts(k).into_iter().map(str::to_owned).collect::<Vec<_>>();
        let cell_values = |at: &[&str]| -> Vec<String> {
            facts
                .at(at)
                .map(statements)
                .unwrap_or_default()
                .iter()
                .filter_map(|st| st.get("value").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        };
        let mut labels: Vec<String> = Vec::new();
        for v in cell_values(&["identity", "label"]) {
            for t in lists::label_tokens(&v) {
                if !labels.iter().any(|l| l == t) {
                    labels.push(t.to_owned());
                }
            }
        }
        let mut hwids: Vec<String> = Vec::new();
        for v in cell_values(&["boards", "hwid"]) {
            for h in kb::hwids(&v) {
                if !hwids.iter().any(|x| x == h) {
                    hwids.push(h.to_owned());
                }
            }
        }
        let builds = builds
            .get("builds")
            .map(Value::items)
            .unwrap_or_default()
            .iter()
            .map(|b| FolderBuild {
                key: b.text("build").to_owned(),
                version: b.get("version").and_then(Value::as_str).map(str::to_owned),
                dsp: b
                    .get("dsp_programs")
                    .map(Value::items)
                    .unwrap_or_default()
                    .iter()
                    .map(|d| {
                        (
                            d.text("slot").to_owned(),
                            d.int("size").unwrap_or_default(),
                            d.text("code_id").to_owned(),
                        )
                    })
                    .collect(),
            })
            .collect();
        Folder {
            path,
            designator: sum.text("designator").to_owned(),
            aliases: texts("aliases"),
            names: texts("names"),
            family: sum.text("family").to_owned(),
            generation,
            nodes: texts("nodes"),
            radio: texts("radio"),
            main_asic: texts("main_asic"),
            pmic: texts("pmic"),
            scope: if crate::r#gen::emulation::out_of_scope(sum).is_some() {
                "out"
            } else {
                "in"
            }
            .to_owned(),
            scope_reason: crate::r#gen::emulation::out_of_scope(sum)
                .unwrap_or_default()
                .to_owned(),
            labels,
            hwids,
            connector: cell_values(&["parts", "connector"]),
            builds,
        }
    }
}

/// The catalog's folder of `designator` (or of a product type one of whose aliases it is).
///
/// # Errors
/// The facts cannot be read.
pub(crate) fn find_folder(root: &Path, designator: &str) -> Result<Option<Folder>> {
    let facts = ngfxe_catalog_facts::read(root)?;
    Ok(facts.folder_of(designator).map(|f| {
        Folder::read(
            format!("{}/{}", f.generation, f.folder),
            f.generation.clone(),
            &f.facts,
            &f.builds,
        )
    }))
}

/// The SoC lines by the names a catalog node gives them (`upp`) — the names their node crates take
/// (`ngfxe-node-upp`) — as the catalogue's capabilities name them.
pub(crate) const LINES: [(&str, ngfxe_desc::SocKind); 6] = [
    ("upp", ngfxe_desc::SocKind::Upp),
    ("wd2", ngfxe_desc::SocKind::Wd2),
    ("tiku", ngfxe_desc::SocKind::Tiku),
    ("omap1", ngfxe_desc::SocKind::Omap1),
    ("rap", ngfxe_desc::SocKind::Rap),
    ("mad", ngfxe_desc::SocKind::Mad),
];

/// The SoC line a product catalog node names (`upp`), as the catalogue's capabilities name it.
fn soc_of(node: &str) -> Option<ngfxe_desc::SocKind> {
    LINES.iter().find(|(n, _)| *n == node).map(|(_, s)| *s)
}

/// **What this build models of the folder**, kind by kind, in words: each node line, and the main die against the
/// enabled families' capabilities (`Catalogue::capabilities`: the node crate's revision rows, the family's
/// `Capabilities::silicon` and the part's `SiliconRev` agree, `ngfxe-assembly`'s `tests/capabilities.rs`).
pub(crate) fn modelled_words(f: &Folder) -> Vec<String> {
    let caps = ngfxe_catalogue::CATALOGUE.capabilities();
    let mut out = Vec::new();
    for n in &f.nodes {
        match soc_of(n) {
            Some(k) if caps.soc(k) => out.push(format!("the node `{n}`: a node crate of this build builds its line")),
            Some(_) => out.push(format!(
                "the node `{n}`: no node crate of this build builds its line: the phone runs only once one does (its \
                 family's start)"
            )),
            None => out.push(format!(
                "the node `{n}`: an auxiliary part, not a SoC line: its model comes with a change of its own"
            )),
        }
    }
    for asic in &f.main_asic {
        let id = die_id(asic);
        if caps.silicon(&id) {
            out.push(format!(
                "the die `{asic}` (`{id}`): its line's node crate has a revision row for it, and the family declares it"
            ));
        } else {
            out.push(format!(
                "the die `{asic}` (`{id}`): no block revision in this build — the phone runs once its `SiliconRev` in \
                 ngfxe-parts, its node crate's revision row and its family's `Capabilities::silicon` agree"
            ));
        }
    }
    // a power chip by its name's first word (`UEMK` → the model keys `uemk…`): what the enabled families' models answer
    let keys: Vec<&str> = ngfxe_catalogue::CATALOGUE
        .families
        .iter()
        .flat_map(|fam| fam.capabilities.models.iter().map(|k| k.0))
        .collect();
    for pmic in &f.pmic {
        let word = pmic.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
        let answered: Vec<&str> = keys.iter().copied().filter(|k| k.starts_with(word.as_str())).collect();
        if answered.is_empty() {
            out.push(format!(
                "the power chip `{pmic}`: no model of this build answers it by its name (the model keys {}): the \
                 phone runs once its backend is modelled",
                keys.join(", ")
            ));
        } else {
            out.push(format!(
                "the power chip `{pmic}`: a model of this build answers its name ({}); its companion literal and its \
                 setup are the board's to write",
                answered.join(", ")
            ));
        }
    }
    out
}
