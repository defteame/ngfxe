// SPDX-License-Identifier: MPL-2.0

//! The bench runs the machine `ngfxe run` runs: `ngfxe-bench same` on the 6230's idle, its call and its recorder, each
//! state made by both programs from power-on with the same presses and options (the call's with the network's call at
//! 420 M), and a stretch of each class from it, byte for byte. A firmware run of minutes: the long tier's row
//! `bench-same` builds `ngfxe` with the feature tiku and names it in `NGFXE_SAME_CLI`; the 6230's die comes from
//! `ngfxe factory`'s cache. Without either the trial fails: it is never a silent pass.
//!
//! And `ngfxe-bench exact` compares its two machines at the same steps while the phone sleeps, with every speed switch
//! of the 6230's node off in the one: a sleep skip then has another length.

use std::process::Command;

/// The classes: each held state reached from power-on by presses, and a stretch of each class from it.
const CLASSES: &str = r#"
[held.tiku-idle]
build = "rh12-v0550"
steps = "420M"

[held.tiku-call]
build = "rh12-v0550"
steps = "540M"
keys = ["500M:send"]
prep = ["--call-in", "420M:+15551234"]

[held.tiku-recorder]
build = "rh12-v0550"
steps = "940M"
keys = ["430M:select", "460M:down", "470M:down", "480M:down", "490M:down", "500M:down", "520M:select", "560M:down",
        "570M:down", "580M:down", "590M:down", "610M:select", "650M:select", "870M:rsk", "920M:down", "930M:down"]

[class.tiku-idle]
title = "idle"
build = "rh12-v0550"
held = "tiku-idle"
args = ["--dsp", "lle"]
steps = "26M"

[class.tiku-call]
title = "call"
build = "rh12-v0550"
held = "tiku-call"
args = ["--dsp", "lle"]
steps = "52M"

[class.tiku-recorder]
title = "recorder: Play"
build = "rh12-v0550"
held = "tiku-recorder"
args = ["--dsp", "lle"]
steps = "52M"
keys = ["+10M:select"]
"#;

/// The bench's and the command line's states and stretches are byte-identical for idle, the call and the recorder.
#[test]
#[ignore = "a firmware run of minutes: the long tier's row `bench-same` runs it, NGFXE_SAME_CLI naming the ngfxe it built"]
fn the_bench_runs_the_machine_the_command_line_runs() {
    let cli = ngfxe_host::roots::process_env("NGFXE_SAME_CLI")
        .expect("NGFXE_SAME_CLI names no built ngfxe (the row builds one)");
    let dir = ngfxe_testkit::scratch::TempDir::new("bench-same").expect("a scratch folder");
    let file = dir.path().join("classes.toml");
    std::fs::write(&file, CLASSES).expect("the classes' file written");
    let status = Command::new(env!("CARGO_BIN_EXE_ngfxe-bench"))
        .arg("same")
        .arg("--classes")
        .arg(&file)
        .arg("--ngfxe")
        .arg(&cli)
        .status()
        .expect("the bench runs");
    assert!(
        status.success(),
        "ngfxe-bench same: {status} (the lines above name what differs, or what is missing: the 6230's die in the cache)"
    );
}

/// The idle screen, four points 26 M steps apart. The phone sleeps at the third with the switches off and as built, and
/// its skips cross the point.
const SLEEPS: &str = r#"
[held.tiku-idle]
build = "rh12-v0550"
steps = "420M"

[class.tiku-idle]
title = "idle"
build = "rh12-v0550"
held = "tiku-idle"
args = ["--dsp", "lle"]
steps = "104M"
"#;

/// Every speed switch of the 6230's node (`ngfxe_node_tiku::levers`) that is on as built.
const SWITCHES: &str = "dsp-sample,mcu-stretch,dsp-batch,mcu-xlat,dsp-xlat,mcu-wait,mcu-lead,dsps-apart,quiet-ports,\
                        mcu-quiet,quiet-writes,kept-dues,ctsi-edges,phase-marks,grid-window";

/// At every point both machines of `exact` stand at the point's step, a sleeping phone's too, and are the same.
#[test]
#[ignore = "a firmware run of minutes: the long tier's row `bench-same` runs it, NGFXE_SAME_CLI naming the ngfxe it built"]
fn exact_compares_a_sleeping_phone_at_the_points_steps() {
    let cli = ngfxe_host::roots::process_env("NGFXE_SAME_CLI")
        .expect("NGFXE_SAME_CLI names no built ngfxe (the row builds one)");
    let dir = ngfxe_testkit::scratch::TempDir::new("bench-exact").expect("a scratch folder");
    let file = dir.path().join("classes.toml");
    std::fs::write(&file, SLEEPS).expect("the classes' file written");
    let out = Command::new(env!("CARGO_BIN_EXE_ngfxe-bench"))
        .args(["exact", "--only", "tiku-idle", "--points", "4", "--against"])
        .arg(format!("--tiku-off {SWITCHES}"))
        .arg("--classes")
        .arg(&file)
        .arg("--ngfxe")
        .arg(&cli)
        .output()
        .expect("the bench runs");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains("4 of 4 snapshot(s) byte-identical;"),
        "ngfxe-bench exact: {}\n{said}{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}
