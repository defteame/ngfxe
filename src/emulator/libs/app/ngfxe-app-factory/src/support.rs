// SPDX-License-Identifier: MPL-2.0

//! The factory's table as the protocol carries it: the catalogue's support table (`ngfxe_catalogue::support`,
//! re-exported by the factory: its rows of every model, build and form) mapped field for field onto the protocol's
//! types (`ngfxe_app_proto::support`). A field added on one side and not the other fails to compile here, where someone
//! decides what the page is sent.

use ngfxe_app_proto::library::Trial;
use ngfxe_app_proto::support::{
    BuildSupport, DieSupport, EngineFiles, FileRole, FormSupport, ModelSupport, PackageFile, RevisionSupport, Support,
};
use ngfxe_emu_factory::support as table;

/// The factory's table ([`table::table`]), as the protocol carries it.
#[must_use]
pub fn support() -> Support {
    from_table(table::table())
}

/// A table of the catalogue's, as the protocol carries it.
#[must_use]
pub fn from_table(t: table::Support) -> Support {
    Support {
        models: t.models.into_iter().map(model).collect(),
        forms: t.forms.into_iter().map(form).collect(),
    }
}

/// A model's row: its revisions and its builds (a version no build registers among them:
/// `ngfxe_emu_factory::personal::unlisted_rows`).
#[must_use]
pub fn model(m: table::ModelSupport) -> ModelSupport {
    ModelSupport {
        product: m.product,
        model: m.model,
        also: m.also,
        skin: m.skin,
        revisions: m.revisions.into_iter().map(revision).collect(),
        builds: m.builds.into_iter().map(build).collect(),
    }
}

/// What a file is for in a build.
#[must_use]
pub const fn role(r: table::FileRole) -> FileRole {
    match r {
        table::FileRole::Installer => FileRole::Installer,
        table::FileRole::VariantInstaller => FileRole::VariantInstaller,
        table::FileRole::LoaderPackage => FileRole::LoaderPackage,
        table::FileRole::ProductFile => FileRole::ProductFile,
        table::FileRole::FlashFile => FileRole::FlashFile,
    }
}

/// How far the emulator's trials know an image: the catalogue's mark ([`table::trial`]).
#[must_use]
pub const fn trial(t: table::Trial) -> Trial {
    match t {
        table::Trial::NotTrialled => Trial::NotTrialled,
        table::Trial::NotTested => Trial::NotTested,
        table::Trial::NotFullyTested => Trial::NotFullyTested,
    }
}

fn revision(r: table::RevisionSupport) -> RevisionSupport {
    RevisionSupport {
        board: r.board,
        name: r.name,
        title: r.title,
        runs: r.runs,
        why: r.why,
    }
}

fn build(b: table::BuildSupport) -> BuildSupport {
    BuildSupport {
        build: b.build,
        firmware: b.firmware,
        boards: b.boards,
        files: b.files.into_iter().map(file).collect(),
        no_content: b.no_content,
        nai: b.nai,
        package_files: b.package_files,
        engine: b.engine.map(engine),
        die: b.die,
        dies: b.dies.into_iter().map(die).collect(),
        dsp: b.dsp,
        trial: b.trial.map(trial),
    }
}

fn engine(e: table::EngineFiles) -> EngineFiles {
    EngineFiles {
        modem: e.modem,
        core: e.core,
        variant: e.variant,
        user_disk: e.user_disk,
        loader: e.loader,
    }
}

fn file(f: table::PackageFile) -> PackageFile {
    PackageFile {
        role: role(f.role),
        name: f.name,
        what: f.what,
        format: f.format,
        optional: f.optional,
    }
}

fn die(d: table::DieSupport) -> DieSupport {
    DieSupport {
        id: d.id,
        sha256: d.sha256,
        product_file: d.product_file,
        runs_fully_with: d.runs_fully_with,
    }
}

fn form(f: table::FormSupport) -> FormSupport {
    FormSupport {
        id: f.id,
        taken: f.taken,
        words: f.words,
        names: f.names,
        holds: f.holds,
        instead: f.instead,
        examples: f.examples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table the protocol carries is the catalogue's, field for field: the same JSON.
    #[test]
    fn the_protocol_carries_the_catalogues_table() {
        let theirs = serde_json::to_value(table::table()).unwrap();
        let ours = serde_json::to_value(support()).unwrap();
        assert_eq!(ours, theirs);
        assert!(!support().models.is_empty());
    }

    /// The models the gateway lists for the web app's opt-in counts are the phones the apps offer, those of the families
    /// with modules of their own among them, each by the word of its name with its number (`Nokia 6220` → `6220`): a
    /// phone the list leaves out would be counted as `other`. So is one of a family with no phone in a release yet, which
    /// is not listed (`ngfxe_catalogue::held::UNRELEASED`).
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "a test: it reads the families' tables from the source tree"
    )]
    fn the_gateway_counts_every_phone_offered_by_name() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../hosting/apps/ngfxe-gateway/contract.json")).unwrap();
        let listed: Vec<&str> = contract["counts"]["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m.as_str().unwrap())
            .collect();
        let table = support();
        // the families with modules of their own: `firmware-<family>.json` each, beside the table's `firmware.json`
        let tables = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ngfxe-core/src/generated");
        let families: Vec<serde_json::Value> = std::fs::read_dir(tables)
            .unwrap()
            .map(|f| f.unwrap())
            .filter(|f| {
                let name = f.file_name().to_string_lossy().into_owned();
                let family = name.strip_prefix("firmware-").and_then(|n| n.strip_suffix(".json"));
                family.is_some_and(|f| !ngfxe_catalogue::held::UNRELEASED.contains(&f))
            })
            .map(|f| serde_json::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap())
            .collect();
        assert!(!families.is_empty(), "no family's table");
        let own = families
            .iter()
            .flat_map(|t| t["models"].as_array().unwrap())
            .map(|m| m["model"].as_str().unwrap());
        let mut offered: Vec<&str> = table
            .models
            .iter()
            .map(|m| m.model.as_str())
            .chain(own)
            .map(|m| {
                let mut words = m.split(' ');
                words.find(|w| w.contains(|c: char| c.is_ascii_digit())).unwrap_or(m)
            })
            .collect();
        offered.sort_unstable();
        offered.dedup();
        assert_eq!(
            listed, offered,
            "counts.models in the gateway's contract.json (left) is the list of phones the apps offer (right); change it \
             there, then run `cargo xtask gen ts`"
        );
    }
}
