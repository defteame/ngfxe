// SPDX-License-Identifier: MPL-2.0

//! The studio on real inputs, skipped with a message without them (`NGFXE_REQUIRE_CORPUS` makes a skip a failure):
//! each die of the cache (`NGFXE_CACHE`, else the user's `ngfxe` cache folder: the newest
//! `dies/<build>/r<N>/final.nor`) opens to its regions, passes every die check it answers, and keeps its PMM's record
//! data masked until revealed; an installer of `NGFXE_FIRMWARES` opens to its MCU container by a deep link. Only
//! counts, kinds and verdicts are asserted; no byte of firmware is kept.

#[cfg(all(feature = "engine", not(target_arch = "wasm32")))]
mod real {
    use std::time::{Duration, Instant};

    use ngfxe_fw_proto::die::RegionKind;
    use ngfxe_fw_proto::{RootSpec, VerdictDto};
    use ngfxe_fw_studio::backend::local::LocalBackend;
    use ngfxe_fw_studio::model::explorer::{Explorer, RowKey, Sel};
    use ngfxe_fw_studio::model::hexpages::Byte;
    use ngfxe_fw_studio::model::paths::DeepLink;
    use ngfxe_testkit::corpus::Root;
    use ngfxe_testkit::trial::{self, Failed, Trial};

    /// The six target builds.
    const BUILDS: [&str; 6] = [
        "rh20-0408",
        "rh20-0634",
        "rm37-0310",
        "rm37-0410",
        "rm37-0420",
        "rm37-0440",
    ];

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

    /// A firmware test on `build`'s die (left out of the fast tier).
    fn die_trial(build: &'static str) -> Trial {
        trial::on_die(
            &format!("real die {build}: regions, checks, masks"),
            build,
            false,
            move |c| {
                let die = ngfxe_testkit::corpus::die(build).ok_or_else(|| Failed::from("the die vanished"))?;
                let mut e = Explorer::new(Box::new(LocalBackend::native(None).map_err(Failed::from)?));
                let path = die.display().to_string();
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
                // the PMM's first category: its record data masked, then revealed
                let row = e
                    .rows()
                    .iter()
                    .position(|r| matches!(r, RowKey::Region(_, k, _) if d.regions[*k].kind == RegionKind::Pmm))
                    .ok_or_else(|| Failed::from("no PMM row"))?;
                e.select_row(row);
                e.want_bytes(0..0x1_0000);
                settle(&mut e)?;
                let masked = (0..0x1_0000u64).filter(|o| e.hex.byte(*o) == Byte::Masked).count();
                c.ok("record data masked", masked > 0)?;
                e.set_reveal(&path, true);
                e.want_bytes(0..0x1_0000);
                settle(&mut e)?;
                let masked = (0..0x1_0000u64).filter(|o| e.hex.byte(*o) == Byte::Masked).count();
                c.eq("masked once revealed", masked, 0)?;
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
                let mut e = Explorer::new(Box::new(LocalBackend::native(None).map_err(Failed::from)?));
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
        for b in BUILDS {
            v.push(die_trial(b));
        }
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
