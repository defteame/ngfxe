// SPDX-License-Identifier: MPL-2.0

//! The A/A calibration: **the same binary on both sides**, each class's rounds of paired ratios measuring only the
//! host's noise, and **each class's floor at its A/A 5th percentile**. A fixed floor does not work on a shared host,
//! where the median of seven paired ratios moves by several per cent from one run to the next, so each class gets the
//! floor its own spread allows, measured again when the host or the toolchain changes.
//!
//! **How a floor is used**: an A/B of a base commit against its head (`classes --base`) gates each class's paired
//! median (the median of its rounds' ratios) at that class's floor. The floor is the 5th percentile of single rounds'
//! ratios, and a median of several rounds spreads far less than one round, so a change that slowed nothing falls under
//! it much more rarely than one time in twenty [D: under independent rounds, a median of 7 falls below the single-round
//! 5th percentile only when 4 of its 7 rounds do, about 2 × 10⁻⁴]. The floor catches a slowdown larger than the host's
//! own noise; the deterministic proxy ([`crate::machine::Proxy`]) sees smaller ones exactly.
//!
//! **The file** (`<cache>/bench/aa-floors.json`, never in git: a host's measurement, not a fact) names the host, its
//! processors and the toolchain, so a floor measured elsewhere is known as such.

use std::fmt::Write as _;
use std::path::Path;

/// The format's name, the file's first key.
pub(crate) const FORMAT: &str = "ngfxe.bench.aa/1";

/// The quantile of the floor.
pub(crate) const FLOOR_QUANTILE: f64 = 0.05;

/// The `p`-quantile of `v` (0 ≤ p ≤ 1) by linear interpolation between the closest ranks — Hyndman and Fan's type 7,
/// R's and NumPy's default: with `v` sorted and h = (n − 1)·p, `v[⌊h⌋] + (h − ⌊h⌋)·(v[⌊h⌋ + 1] − v[⌊h⌋])`. NaN for
/// no samples; the one sample for one.
#[must_use]
pub(crate) fn quantile(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let h = (s.len() - 1) as f64 * p.clamp(0.0, 1.0);
    let lo = h.floor();
    let i = lo as usize;
    match s.get(i + 1) {
        Some(next) => s[i] + (h - lo) * (next - s[i]),
        None => s[i],
    }
}

/// One class's A/A: its rounds' paired ratios and what they give.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Calibration {
    /// The class.
    pub(crate) class: String,
    /// B / A of each round (the same binary both sides).
    pub(crate) ratios: Vec<f64>,
    /// Their median.
    pub(crate) median: f64,
    /// Their 5th percentile: **the class's floor**.
    pub(crate) p5: f64,
    /// Their 95th percentile.
    pub(crate) p95: f64,
    /// The least.
    pub(crate) min: f64,
    /// The greatest.
    pub(crate) max: f64,
}

impl Calibration {
    /// The calibration of `class` from its rounds' ratios.
    #[must_use]
    pub(crate) fn of(class: &str, ratios: &[f64]) -> Calibration {
        Calibration {
            class: class.to_owned(),
            ratios: ratios.to_vec(),
            median: quantile(ratios, 0.5),
            p5: quantile(ratios, FLOOR_QUANTILE),
            p95: quantile(ratios, 0.95),
            min: quantile(ratios, 0.0),
            max: quantile(ratios, 1.0),
        }
    }

    /// The class's floor (its A/A 5th percentile).
    #[must_use]
    pub(crate) fn floor(&self) -> f64 {
        self.p5
    }
}

/// Where and with what a calibration was measured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Host {
    /// The host's name (`COMPUTERNAME`, `HOSTNAME`).
    pub(crate) name: String,
    /// Its logical processors.
    pub(crate) cpus: usize,
    /// `rustc -V`.
    pub(crate) toolchain: String,
}

impl Host {
    /// This host, now.
    #[must_use]
    pub(crate) fn here() -> Host {
        let name = ["COMPUTERNAME", "HOSTNAME"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| String::from("unknown"));
        let toolchain = std::process::Command::new("rustc")
            .arg("-V")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map_or_else(
                || String::from("unknown"),
                |o| String::from_utf8_lossy(&o.stdout).trim().to_owned(),
            );
        Host {
            name,
            cpus: std::thread::available_parallelism().map_or(1, usize::from),
            toolchain,
        }
    }
}

/// The floors file for `cals`, measured on `host` with `rounds` rounds a class.
#[must_use]
pub(crate) fn to_json(host: &Host, rounds: usize, measured_unix: u64, cals: &[Calibration]) -> String {
    let classes: Vec<serde_json::Value> = cals
        .iter()
        .map(|c| {
            serde_json::json!({
                "class": c.class, "rounds": c.ratios.len(), "floor": c.floor(), "median": c.median, "p5": c.p5,
                "p95": c.p95, "min": c.min, "max": c.max, "ratios": c.ratios,
            })
        })
        .collect();
    let v = serde_json::json!({
        "format": FORMAT,
        "host": host.name,
        "cpus": host.cpus,
        "toolchain": host.toolchain,
        "rounds": rounds,
        "measured_unix": measured_unix,
        "quantile": FLOOR_QUANTILE,
        "classes": classes,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// A floors file read: the host it was measured on, and each class's floor.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Floors {
    /// Where and with what.
    pub(crate) host: Host,
    /// Each class's floor, by name.
    pub(crate) floors: std::collections::BTreeMap<String, f64>,
}

/// Reads a floors file's text.
///
/// # Errors
///
/// Not JSON, another format, a class without a floor.
pub(crate) fn from_json(text: &str) -> Result<Floors, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("the floors file: {e}"))?;
    if v["format"].as_str() != Some(FORMAT) {
        return Err(format!("the floors file is not {FORMAT}"));
    }
    let mut floors = std::collections::BTreeMap::new();
    for c in v["classes"].as_array().map_or(&[][..], Vec::as_slice) {
        let name = c["class"].as_str().ok_or("a class without a name")?;
        let f = c["floor"].as_f64().ok_or_else(|| format!("{name}: no floor"))?;
        floors.insert(name.to_owned(), f);
    }
    Ok(Floors {
        host: Host {
            name: v["host"].as_str().unwrap_or_default().to_owned(),
            cpus: v["cpus"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
            toolchain: v["toolchain"].as_str().unwrap_or_default().to_owned(),
        },
        floors,
    })
}

/// Reads the floors file at `path`.
///
/// # Errors
///
/// It cannot be read, or does not parse.
pub(crate) fn read(path: &Path) -> Result<Floors, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    from_json(&text)
}

/// The calibration's table (markdown).
#[must_use]
pub(crate) fn table(cals: &[Calibration]) -> String {
    let mut t = String::from(
        "| class | rounds | A/A median | floor (P5) | P95 | spread P95 − P5 | min | max |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for c in cals {
        let _ = writeln!(
            t,
            "| {} | {} | {:.3} | **{:.3}** | {:.3} | {:.3} | {:.3} | {:.3} |",
            c.class,
            c.ratios.len(),
            c.median,
            c.floor(),
            c.p95,
            c.p95 - c.p5,
            c.min,
            c.max
        );
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    /// Type 7 on hand-checked values: R's `quantile(c(1,2,3,4), 0.05)` is 1.15, `0.5` 2.5, `0.95` 3.85.
    #[test]
    fn quantiles_are_type_7() {
        let v = [4.0, 1.0, 3.0, 2.0];
        assert!(close(quantile(&v, 0.05), 1.15));
        assert!(close(quantile(&v, 0.5), 2.5));
        assert!(close(quantile(&v, 0.95), 3.85));
        assert!(close(quantile(&v, 0.0), 1.0) && close(quantile(&v, 1.0), 4.0));
        assert!(close(quantile(&[7.0], 0.05), 7.0));
        assert!(quantile(&[], 0.5).is_nan());
    }

    /// Twenty synthetic A/A rounds: the floor is the 5th percentile, between the two lowest ratios.
    #[test]
    fn the_floor_is_the_5th_percentile_of_the_rounds() {
        let ratios: Vec<f64> = (0..20).map(|k| 0.95 + 0.005 * f64::from(k)).collect();
        let c = Calibration::of("idle", &ratios);
        // h = 19 × 0.05 = 0.95: 0.950 + 0.95 × 0.005
        assert!(close(c.floor(), 0.95475), "{}", c.floor());
        assert!(close(c.median, 0.9975), "{}", c.median);
        assert!(close(c.min, 0.95) && close(c.max, 1.045));
        assert!(c.floor() > c.min && c.floor() < c.median);
        // the order of the rounds does not matter
        let mut rev = ratios.clone();
        rev.reverse();
        assert_eq!(Calibration::of("idle", &rev).floor(), c.floor());
        // one slow round in twenty moves the floor, not the median
        let mut noisy = ratios.clone();
        noisy[3] = 0.60;
        let n = Calibration::of("idle", &noisy);
        assert!(
            n.floor() < c.floor() && close(n.median, c.median),
            "{} {}",
            n.floor(),
            n.median
        );
    }

    #[test]
    fn the_file_round_trips() {
        let host = Host {
            name: String::from("h"),
            cpus: 8,
            toolchain: String::from("rustc 1.97.1"),
        };
        let cals = [
            Calibration::of("boot", &[1.0, 0.98, 1.01]),
            Calibration::of("idle", &[1.0, 0.9]),
        ];
        let f = from_json(&to_json(&host, 3, 1_790_000_000, &cals)).unwrap();
        assert_eq!(f.host, host);
        assert_eq!(f.floors.len(), 2);
        assert!(close(f.floors["boot"], cals[0].floor()));
        assert!(from_json("{\"format\": \"other\"}").is_err());
        assert!(
            table(&cals).contains("| boot | 3 | 1.000 | **0.982** |"),
            "{}",
            table(&cals)
        );
    }
}
