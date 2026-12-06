// SPDX-License-Identifier: MPL-2.0

//! The JSON lines `js/`'s drivers and `cargo xtask xlat-web` read, by key: a leg's result, a run's report, the gate's
//! findings. A float that is not finite is `null`.

use ngfxe_xlat_testkit::replay::Report;
use ngfxe_xlat_wasm::exec::Stats;
use serde_json::json;

/// A leg's result (the toy's, the 80 K preset's): `kind`, `ok` when nothing failed, `lines`, and `failed` when one did.
pub(crate) fn gate_json(kind: &str, lines: &[String], failed: Option<&str>) -> String {
    let mut v = json!({ "kind": kind, "ok": failed.is_none(), "lines": lines });
    if let Some(f) = failed {
        v["failed"] = json!(f);
    }
    v.to_string()
}

/// A run's report, with the wasm executor's counts when there is one.
pub(crate) fn report_json(mode: &str, r: &Report, exec: Option<&Stats>) -> String {
    let d = &r.dispatch;
    let mut v = json!({
        "mode": mode,
        "steps": r.steps,
        "instructions": r.instructions,
        "diverged": r.diverged,
        "mismatches": r.mismatches,
        "lead3": format!("{:016x}", r.lead3),
        "mem": format!("{:016x}", r.mem),
        "s": r.seconds,
        "ns_per_instr": r.seconds * 1e9 / r.instructions.max(1) as f64,
        "coverage": r.coverage(),
        "entries": d.entries,
        "linked": d.linked,
        "exits": d.exits,
        "translated": d.translated,
        "failed": d.failed,
        "blocks": r.blocks,
    });
    if let Some(e) = exec {
        v["exec"] = json!({
            "blocks": e.blocks,
            "oversize": e.oversize,
            "modules": e.modules,
            "functions": e.functions,
            "bytes": e.bytes,
            "failed": e.failed,
            "lower_s": e.lower_s,
            "compile_s": e.compile_s,
            "waited": e.waited,
            "largest": e.largest,
            "in_function": e.in_function,
            "across": e.across,
            "run_hops": e.run_hops,
            "hops": d.hops,
        });
    }
    if !r.first_mismatch.is_empty() {
        v["first_mismatch"] = json!(r.first_mismatch.join(" | "));
    }
    v.to_string()
}

/// The gate's findings over a world: `ok`, its time, its lines, and the first failure.
pub(crate) fn gate_result(world: &str, secs: f64, lines: &[String], result: &Result<(), String>) -> String {
    let mut v = json!({ "world": world, "ok": result.is_ok(), "s": secs, "lines": lines });
    if let Err(e) = result {
        v["failed"] = json!(e);
    }
    v.to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn read(line: &str) -> Value {
        assert!(!line.contains('\n'), "one line: {line}");
        serde_json::from_str(line).unwrap()
    }

    #[test]
    fn a_legs_lines_are_json_whatever_they_hold() {
        let lines = vec![
            String::from("a \"quote\", a \\ and a \u{1} control"),
            String::from("plain"),
        ];
        let v = read(&gate_json("toy", &lines, None));
        assert_eq!(v["kind"], "toy");
        assert_eq!(v["ok"], true);
        assert_eq!(v["lines"][0], lines[0].as_str());
        assert!(v.get("failed").is_none());
        let v = read(&gate_json("wide", &[], Some("step 3: \"x\" != \"y\"\n")));
        assert_eq!(
            (v["ok"].clone(), v["failed"].clone()),
            (Value::from(false), Value::from("step 3: \"x\" != \"y\"\n"))
        );
    }

    #[test]
    fn a_report_reads_back_by_key() {
        let mut r = Report {
            steps: 7,
            instructions: 0,
            lead3: 0xAB,
            seconds: f64::NAN,
            ..Report::default()
        };
        let v = read(&report_json("interp", &r, None));
        assert_eq!(v["mode"], "interp");
        assert_eq!(v["steps"], 7);
        assert_eq!(v["lead3"], "00000000000000ab");
        assert!(v["s"].is_null() && v["ns_per_instr"].is_null(), "not finite: null");
        assert_eq!(v["exits"], serde_json::json!([0, 0, 0]));
        assert!(v.get("exec").is_none() && v.get("first_mismatch").is_none());
        r.seconds = 0.5;
        r.first_mismatch = vec![String::from("pc \"0x1\""), String::from("ac\t2")];
        let v = read(&report_json("xlat", &r, Some(&Stats::default())));
        assert_eq!(v["s"], 0.5);
        assert_eq!(v["exec"]["hops"], 0);
        assert_eq!(v["first_mismatch"], "pc \"0x1\" | ac\t2");
    }

    #[test]
    fn the_gates_findings_read_back() {
        let lines = vec![String::from("coverage 91 %")];
        let v = read(&gate_result("w\"1", 1.25, &lines, &Ok(())));
        assert_eq!(
            (v["world"].clone(), v["ok"].clone(), v["s"].clone()),
            (Value::from("w\"1"), Value::from(true), Value::from(1.25))
        );
        assert!(v.get("failed").is_none());
        let v = read(&gate_result("w", 0.0, &[], &Err(String::from("snapshot \\ differs"))));
        assert_eq!(v["failed"], "snapshot \\ differs");
        assert_eq!(v["lines"], serde_json::json!([]));
    }
}
