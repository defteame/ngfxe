// SPDX-License-Identifier: MPL-2.0

//! The studio on real inputs, skipped with a message without them (`NGFXE_REQUIRE_CORPUS` makes a skip a failure):
//! each die of the cache (`NGFXE_CACHE`, else the user's `ngfxe` cache folder: the newest
//! `dies/<build>/r<N>/final.nor`) opens to its regions, passes every die check it answers, lists its files, each one's bytes
//! there at its node, and shows every byte of the stores a person's data is in: the PMM's records, the 3220's sector store,
//! and the 6230's NOR and NAND whole, whose stores are not read. An export is the die, byte for byte. An installer of `NGFXE_FIRMWARES` opens to its MCU container by a deep link.
//! Only counts, kinds and verdicts are asserted; no byte of firmware is kept.

#[cfg(all(feature = "engine", not(target_arch = "wasm32")))]
mod real {
    use std::time::{Duration, Instant};

    use ngfxe_fw_proto::die::RegionKind;
    use ngfxe_fw_proto::phone::PhoneStore;
    use ngfxe_fw_proto::{RootSpec, VerdictDto};
    use ngfxe_fw_studio::backend::local::LocalBackend;
    use ngfxe_fw_studio::model::explorer::{Dest, Explorer, RowKey, Sel};
    use ngfxe_fw_studio::model::hexpages::Byte;
    use ngfxe_fw_studio::model::paths::DeepLink;
    use ngfxe_testkit::corpus::Root;
    use ngfxe_testkit::trial::{self, Failed, Trial};

    /// The builds whose dies are mapped, each with whether it has a sector store.
    const BUILDS: [(&str, bool); 9] = [
        ("rh20-0408", false),
        ("rh20-0634", false),
        ("rm37-0310", false),
        ("rm37-0410", false),
        ("rm37-0420", false),
        ("rm37-0440", false),
        ("nhl4jx-v0541", false),
        ("npl5-v0317", false),
        ("rh37-v0622", true),
    ];
    /// The build whose media are not mapped.
    const UNREAD: &str = "rh12-v0550";
    /// What one look at the hex view asks for.
    const LOOK: u64 = 0x1_0000;

    fn settle(e: &mut Explorer) -> Result<(), Failed> {
        let t = Instant::now();
        let mut quiet = 0;
        while quiet < 3 {
            e.poll();
            if e.idle() {
                quiet += 1;
            } else {
                quiet = 0;
                std::thread::sleep(Duration::from_millis(2));
            }
            if t.elapsed() > Duration::from_secs(600) {
                return Err(Failed::from("the explorer did not settle"));
            }
        }
        Ok(())
    }

    /// Whether the selected row's bytes show as `file`'s: a look of [`LOOK`] bytes at each `step` of it.
    fn shown(c: &mut trial::Checks, e: &mut Explorer, file: &[u8], step: usize) -> Result<(), Failed> {
        let t = e
            .hex
            .target()
            .ok_or_else(|| Failed::from("no bytes to look at"))?
            .clone();
        for at in (0..t.len).step_by(step) {
            let end = (at + LOOK).min(t.len);
            e.want_bytes(at..end);
            settle(e)?;
            let same = (at..end).all(|o| e.hex.byte(o) == Byte::Data(file[(t.start + o) as usize]));
            c.ok(&format!("the bytes at 0x{:X} of the file", t.start + at), same)?;
        }
        Ok(())
    }

    /// The files of the image opened: each listed, the bytes of each at its node, and its records' pages.
    fn files(c: &mut trial::Checks, e: &mut Explorer, sectors: bool) -> Result<(), Failed> {
        let f = e
            .files()
            .and_then(|f| f.done())
            .ok_or_else(|| Failed::from("no files"))?
            .clone();
        c.ok("at rest", f.at_rest)?;
        c.eq("a volume", f.stores.iter().any(|s| s.store == PhoneStore::Fat), sectors)?;
        let counted: u32 = f.stores.iter().map(|s| s.files).sum();
        c.eq("no file deleted by a person", f.deleted, 0)?;
        c.eq("files listed", f.files.len(), (counted + f.older) as usize)?;
        c.ok("more than a few", f.files.len() > 40)?;
        for f in &f.files {
            e.want_preview(&f.path);
        }
        settle(e)?;
        let got = e.take_previews();
        c.eq("files read", got.len(), f.files.len())?;
        for (path, bytes) in got {
            let row = f.files.iter().find(|f| f.path == path);
            let size = row.map(|f| f.size).unwrap_or(u64::MAX);
            c.eq("a file's bytes", bytes.map(|b| b.len() as u64), Ok(size))?;
        }
        e.want_records();
        settle(e)?;
        let r = e
            .records()
            .and_then(|r| r.done())
            .ok_or_else(|| Failed::from("no records"))?;
        c.ok("records in pages", r.records.len() > 500 && r.pages.len() > 20)
    }

    /// The medium at `path`, whose stores are not read: its bytes all the same.
    fn unread(c: &mut trial::Checks, path: &std::path::Path) -> Result<(), Failed> {
        let file = std::fs::read(path).map_err(|e| Failed::from(e.to_string()))?;
        let mut e = Explorer::new(Box::new(LocalBackend::native(None, None).map_err(Failed::from)?));
        e.open(RootSpec::HostPath {
            path: path.display().to_string(),
        });
        settle(&mut e)?;
        e.select_row(0);
        shown(c, &mut e, &file, 0x10_0000)
    }

    /// The 6230's media.
    fn unread_trial() -> Trial {
        trial::on_die("real media of a phone not read yet: shown whole", UNREAD, false, |c| {
            let nor = ngfxe_testkit::corpus::die(UNREAD).ok_or_else(|| Failed::from("the die vanished"))?;
            unread(c, &nor)?;
            // the NAND is beside the die where the factory made it
            let nand = nor.with_extension("nand");
            if nand.is_file() {
                unread(c, &nand)?;
            }
            Ok(())
        })
    }

    /// A firmware test on `build`'s die (left out of the fast tier).
    fn die_trial(build: &'static str, sectors: bool) -> Trial {
        trial::on_die(
            &format!("real die {build}: regions, checks, bytes"),
            build,
            false,
            move |c| {
                let die = ngfxe_testkit::corpus::die(build).ok_or_else(|| Failed::from("the die vanished"))?;
                let mut e = Explorer::new(Box::new(LocalBackend::native(None, None).map_err(Failed::from)?));
                let path = die.display().to_string();
                let file = std::fs::read(&die).map_err(|e| Failed::from(e.to_string()))?;
                e.open(RootSpec::HostPath { path: path.clone() });
                settle(&mut e)?;
                let d = e.die(&path).ok_or_else(|| Failed::from("no die map"))?.clone();
                c.eq("kind", d.kind.as_str(), "die")?;
                c.eq("size", d.size, 16 << 20)?;
                for k in [RegionKind::Mcu, RegionKind::Hole, RegionKind::Ppm, RegionKind::Pmm] {
                    c.ok(&format!("a {k:?} region"), d.regions.iter().any(|r| r.kind == k))?;
                }
                for chk in &d.checks {
                    c.ok(
                        &format!("{} does not fail: {}", chk.id, chk.detail),
                        chk.verdict != VerdictDto::Fail,
                    )?;
                }
                let id = e
                    .node(&path)
                    .and_then(|n| n.identify.done())
                    .ok_or_else(|| Failed::from("not identified"))?;
                c.ok(
                    "identified as an MCU image",
                    id.mcu.as_ref().is_some_and(|m| m.e1.ident.starts_with("OK|")),
                )?;
                files(c, &mut e, sectors)?;
                // the stores a person's data is in, in the hex view
                let rows = |e: &Explorer, kind| {
                    let of = |r: &RowKey| matches!(r, RowKey::Region(_, k, _) if d.regions[*k].kind == kind);
                    (0..e.rows().len()).filter(|i| of(&e.rows()[*i])).collect::<Vec<_>>()
                };
                let store = rows(&e, RegionKind::Sectors);
                c.eq("a sector store", store.len(), usize::from(sectors))?;
                for row in rows(&e, RegionKind::Pmm).into_iter().chain(store) {
                    e.select_row(row);
                    shown(c, &mut e, &file, LOOK as usize)?;
                }
                e.select_row(0);
                let id = e.export(Dest::Download).ok_or_else(|| Failed::from("no export"))?;
                settle(&mut e)?;
                let out = e.take_finished();
                c.ok(
                    "the export is the file, byte for byte",
                    out.iter().any(|f| f.id == id && f.bytes == file),
                )?;
                c.ok("measured", e.timings.len() == 1)?;
                Ok(())
            },
        )
    }

    fn installer_trial() -> Trial {
        const REL: &str = "6220 RH-20/rh20_408.exe";
        trial::root_trial(
            "real installer: a deep link to its MCU container",
            Root::Firmwares,
            &[REL],
            |corpus, c| {
                let inst = corpus.path(REL).display().to_string();
                let mut e = Explorer::new(Box::new(LocalBackend::native(None, None).map_err(Failed::from)?));
                e.open_link(DeepLink::parse(&format!(
                    "{inst}#!/@overlay!/Disk1/@is/rh2040pra04.080"
                )));
                settle(&mut e)?;
                let target = format!("{inst}!/@overlay!/Disk1/@is/rh2040pra04.080");
                c.eq("selected", e.selection().cloned(), Some(Sel::Node(target.clone())))?;
                let n = e.node(&target).ok_or_else(|| Failed::from("no node"))?;
                let f = n
                    .record
                    .info
                    .as_ref()
                    .and_then(|i| i.format.as_ref())
                    .map(|f| f.id.clone());
                c.eq("format", f.as_deref(), Some("phoenix.a2"))?;
                let role = n
                    .identify
                    .done()
                    .and_then(|i| i.phoenix.as_ref())
                    .map(|p| p.role.clone());
                c.eq("role", role.as_deref(), Some("McuDct4"))?;
                c.ok("the set listed", e.rows().len() > 100)?;
                Ok(())
            },
        )
    }

    pub(crate) fn trials() -> Vec<Trial> {
        let mut v = Vec::new();
        for (b, sectors) in BUILDS {
            v.push(die_trial(b, sectors));
        }
        v.push(unread_trial());
        v.push(installer_trial());
        v
    }
}

#[cfg(all(feature = "engine", not(target_arch = "wasm32")))]
fn main() {
    ngfxe_testkit::trial::run_within_jobs(real::trials());
}

#[cfg(not(all(feature = "engine", not(target_arch = "wasm32"))))]
fn main() {}
