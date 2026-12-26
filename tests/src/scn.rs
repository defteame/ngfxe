// SPDX-License-Identifier: MPL-2.0

//! The scripted user on a trial's own machine, and the scenarios' scripts it runs there.
//!
//! The script is expanded against the scenarios' definitions ([`expanded`]), read against the machine's board as the
//! session reads it, and polled as the session polls it (every 262,144 steps); the rig's runner keeps the rest.
//!
//! [`run`] runs a scenario's first phase on the LLE machine at a DSP timing the trial chooses, against the goldens'
//! checkpoint hashes (`tests/golden/scenarios/`). The session offers only LLE mode's own timing (`UPP8M`), so
//! `ngfxe scenario run --dsp lle` cannot run the comparison machine; this can.

use std::collections::BTreeMap;

use ngfxe_assembly::{AnyNode, Assembled, keypad_of};
use ngfxe_emu_core::surface::{HostEvent, HostKind, PhoneIo};
use ngfxe_emu_core::{Diag, DiagEvent, NodeId, StepNode};
use ngfxe_emu_machine::{Cadence, Fire, Flow, MachineEvent, RunStop, Runner};
use ngfxe_emu_script::keys;
use ngfxe_emu_script::scenario::{Board, Scenario, ScenarioIo, ScnStatus, ScnView};
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_part_display::dcs16::dcs16_panel_by_name;
use ngfxe_part_display::panel::{panel_by_name, parallel_panel_by_name};
use ngfxe_scenarios::defs::{self, Defs};
use ngfxe_scenarios::shards;
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::trial::Failed;

use crate::rig::{Keeping, Rig};
use crate::{fail, read_image};

/// A run's longest budget, steps (the phases ask for 10¹⁰; `sms-out` ends at 1.8 G on the comparison machine).
const MAX_STEPS: u64 = 3_000_000_000;

/// The scenarios' definitions in `tests/scenarios/`, as the scenario runner reads them.
///
/// # Errors
///
/// A file that does not read, or the first definition error.
pub fn definitions() -> Result<Defs, String> {
    defs::load_dir(&repo_root().join("tests").join("scenarios"))
}

/// The families' own definitions, each in its folder `tests/scenarios/<family>/` with a `scenarios.toml` of its own (a
/// family in no default bundle: its builds are no builds of [`definitions`]), by the family's name.
///
/// # Errors
///
/// A folder or file that does not read, or the first definition error.
pub fn families() -> Result<Vec<(String, Defs)>, String> {
    let at = repo_root().join("tests").join("scenarios");
    let mut names: Vec<String> = std::fs::read_dir(&at)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|e| format!("{}: {e}", at.display()))?
        .iter()
        .filter(|e| e.path().join("scenarios.toml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| {
            let d = defs::load_dir(&at.join(&n)).map_err(|e| format!("{n}: {e}"))?;
            Ok((n, d))
        })
        .collect()
}

/// `script` expanded for `build` (`defs::expand`: `use NAME` becomes the macro's variant for the build or its menu
/// set).
///
/// # Errors
///
/// The definitions do not read, they have no build `build`, or the script does not expand (a macro the build's menu
/// set lacks).
pub fn expanded(script: &str, build: &str) -> Result<Vec<String>, String> {
    let d = definitions()?;
    let b = d.build(build).ok_or_else(|| format!("no build {build}"))?;
    defs::expand(script, &d.regions, &b.menus, build)
}

/// The view a script is read against on `board`, as a session reads it on the board's machine: the screen its UI
/// node's main display shows (the view fact), with the firmware's frame in it (the display's `LcdView::frame_rect`),
/// where the script's regions start: the whole view on a panel that has no frame of its own (the WD2 phones').
/// `None` for a board whose main display records no view.
#[must_use]
pub fn view_of(board: &ngfxe_desc::Board) -> Option<ScnView> {
    let (part, v) = board.ui_node.roles().find_map(|(part, role)| match role {
        ngfxe_desc::Role::Display { view: Some(v) } => v.value().map(|v| (part, v)),
        _ => None,
    })?;
    let Some(ngfxe_desc::PartRef::Panel(fitted)) = part.fit.default_part() else {
        return None;
    };
    let model = fitted.model.value()?.0;
    if dcs16_panel_by_name(model).is_some() {
        return Some(ScnView::whole(v.cols, v.rows));
    }
    let panel = panel_by_name(model).or_else(|| parallel_panel_by_name(model))?;
    let lcd = ngfxe_part_display::LcdView {
        org_row: v.org_row,
        org_col: v.org_col,
        rows: v.rows,
        cols: v.cols,
    };
    Some(ScnView {
        cols: v.cols,
        rows: v.rows,
        frame: lcd.frame_rect(&panel.frame),
    })
}

/// A region of the firmware's frame (`X,Y,W,H`, a script's coordinates) in the pixels of `board`'s whole view, as a
/// screenshot has them: offset by the frame's place in the view ([`view_of`]).
///
/// # Panics
///
/// A region that is not four numbers, or a board with no view.
#[must_use]
pub fn in_view(board: &ngfxe_desc::Board, region: &str) -> String {
    let n: Vec<u16> = region
        .split(',')
        .map(|t| {
            t.trim()
                .parse()
                .unwrap_or_else(|_| panic!("a region's number: {region}"))
        })
        .collect();
    assert_eq!(n.len(), 4, "a region: {region}");
    let [fx, fy, _, _] = view_of(board).unwrap_or_else(|| panic!("{}: no view", board.id)).frame;
    format!("{},{},{},{}", fx + n[0], fy + n[1], n[2], n[3])
}

/// The scripted user's view of the machine at one poll, the session's without screenshots or plugs.
struct Io<'a> {
    nodes: &'a mut [AnyNode],
    /// The machine's nodes by their ids on the board, in its order: what routes a key.
    ids: &'a [&'static str],
    pad: &'static ngfxe_desc::Keypad,
}

impl ScenarioIo for Io<'_> {
    fn render(&mut self, rgb: &mut [u8]) {
        if let Some(d) = self.nodes.iter().find_map(|n| n.display(0)) {
            let _ = d.rgb888(rgb);
        }
    }
    fn key(&mut self, name: &str, down: bool, out: &mut Vec<Diag>) -> bool {
        keys::window_key(self.nodes, self.pad, self.ids, name, down, out)
    }
    fn key_known(&self, name: &str) -> bool {
        self.pad.key(name).is_some()
    }
    fn powered(&self) -> Option<bool> {
        self.nodes.first().map(StepNode::powered)
    }
}

/// The trial's runner: the rig's for every cadence but the scenario's poll, which runs the scripted user; the engine's
/// lines kept, and the network's (`NET`) with `keep_net`.
struct ScnRunner {
    rig: Keeping,
    scn: Scenario,
    pad: &'static ngfxe_desc::Keypad,
    /// The machine's nodes by their ids on the board, for the scripted user's keys.
    ids: Vec<&'static str>,
    /// Keep the network's `NET` lines among the engine's.
    keep_net: bool,
    lines: Vec<String>,
}

fn text(d: &Diag) -> Option<String> {
    match d {
        Diag::Line { text, .. } => Some(text.clone()),
        _ => None,
    }
}

impl Runner<AnyNode> for ScnRunner {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        if f.cadence != Cadence::Scenario {
            return self.rig.fire(nodes, f);
        }
        let fb = nodes.iter().find_map(|n| n.display(0)).map_or(0, |d| d.generation());
        let mut out = Vec::new();
        let st = self.scn.poll(
            &mut Io {
                nodes,
                ids: &self.ids,
                pad: self.pad,
            },
            f.steps,
            fb,
            &mut out,
        );
        self.lines.extend(out.iter().filter_map(text));
        if st == ScnStatus::Running { Flow::Go } else { Flow::End }
    }
    fn scenario_running(&self) -> bool {
        self.scn.running()
    }
    fn diag(&mut self, node: NodeId, d: &DiagEvent) {
        if self.keep_net
            && let Diag::Line { text, .. } = &d.diag
            && text.starts_with("NET ")
        {
            self.lines.push(text.clone());
        }
        self.rig.diag(node, d);
    }
    fn event(&mut self, e: &MachineEvent<'_>) {
        self.rig.event(e);
    }
}

/// What the scripted user's run gave ([`run_script`]).
pub(crate) struct Ran {
    /// Its verdict.
    pub(crate) status: ScnStatus,
    /// Its `SCN` lines (and the network's `NET` lines, where kept) in order, its final verdict's included.
    pub(crate) lines: Vec<String>,
    /// How the run ended.
    pub(crate) stop: RunStop,
    /// The machine's resets (step, reason).
    pub(crate) resets: Vec<(u64, String)>,
}

/// Reads `lines` (an expanded script) against `a`'s board and runs the scripted user on `a` for at most `budget`
/// steps; `keep_net` keeps the network's `NET` lines among the engine's.
///
/// # Errors
///
/// The board has no keypad or no panel, or the script does not read against them.
pub(crate) fn run_script(a: &mut Assembled, lines: &[String], budget: u64, keep_net: bool) -> Result<Ran, Failed> {
    let board = a.resolved.board;
    let pad = keypad_of(board).ok_or_else(|| fail("no keypad"))?;
    let read = Board {
        pad,
        connectors: board.connectors,
    };
    // the view the session reads a script against: the panel's, with the firmware's frame in it
    let view = a
        .machine
        .display(0)
        .map(|(_, d)| {
            let (cols, rows) = d.size();
            ScnView {
                cols,
                rows,
                frame: d.frame_rect(),
            }
        })
        .ok_or_else(|| fail("no panel"))?;
    let scn = Scenario::parse_in(lines.join("\n").as_bytes(), view, &read, "").map_err(fail)?;
    let mut r = Box::new(ScnRunner {
        rig: Keeping::default(),
        scn,
        pad,
        ids: a.surface.nodes().to_vec(),
        keep_net,
        lines: Vec::new(),
    });
    let stop = a.machine.run(&mut *r, budget);
    let mut out = Vec::new();
    let powered_off = !a.machine.powered();
    let status = r.scn.finish(a.machine.steps(), powered_off, &mut out);
    let ScnRunner { rig, mut lines, .. } = *r;
    lines.extend(out.iter().filter_map(text));
    Ok(Ran {
        status,
        lines,
        stop,
        resets: rig.resets,
    })
}

/// `script` expanded for `build` ([`expanded`]) and run by the scripted user on `a` from where it stands, for at most
/// `budget` steps more: its verdict and its `SCN` lines. The machine is built with the scenario's cadence
/// (`Rig::scenario`).
///
/// # Errors
///
/// The script does not expand, or does not read against `a`'s board.
pub fn walk(a: &mut Assembled, build: &str, script: &str, budget: u64) -> Result<(ScnStatus, Vec<String>), Failed> {
    let lines = expanded(script, build).map_err(fail)?;
    let until = a.machine.steps().saturating_add(budget);
    let ran = run_script(a, &lines, until, false)?;
    Ok((ran.status, ran.lines))
}

/// What a scenario's run gave.
pub struct Outcome {
    /// The scripted user's verdict.
    pub status: ScnStatus,
    /// Its `SCN` lines and the network's `NET` lines, in order.
    pub lines: Vec<String>,
    /// Each log pattern of the phase, and whether a line matched it.
    pub logs: Vec<(String, bool)>,
    /// Checkpoints the golden has no hash for (none expected).
    pub unpinned: Vec<String>,
    /// The machine's resets (step, reason).
    pub resets: Vec<(u64, String)>,
    /// How the run ended.
    pub stop: String,
}

/// `ngfxe run --dsp lle` on `image` for a phase: the one fabric, the default cell, the strict watchdog, the built-in
/// landmark set unless `plain`, the scenario's poll on, no MDI transcript, LLE mode at `timing`.
fn machine(image: &[u8], plain: bool, timing: DspTiming) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        strict: true,
        net: Some(ngfxe_vnet::VnetCell::default()),
        landmarks: !plain,
        scenario: true,
        timing: Some(timing),
        ..Rig::lle()
    }
    .machine(image)?)
}

/// Scenario `name`'s first phase on `build`, with LLE mode at `timing`, against the goldens.
pub fn run(build: &str, name: &str, timing: DspTiming) -> Result<Outcome, Failed> {
    let d = definitions().map_err(fail)?;
    let g = shards::load_repo(&repo_root()).map_err(fail)?;
    let s = d.scenario(name).ok_or_else(|| fail(format!("no scenario {name}")))?;
    let b = d.build(build).ok_or_else(|| fail(format!("no build {build}")))?;
    let phase = s.phases.first().ok_or_else(|| fail("no phase"))?;
    let script = defs::script_for(phase, &b.menus, build).map_err(fail)?;
    let lines = defs::expand(script, &d.regions, &b.menus, build).map_err(fail)?;
    let gold: BTreeMap<String, Vec<String>> = g.for_run(s, build);
    let (lines, unpinned) = defs::with_expect(&lines, &gold);
    let image = read_image(build)?;
    let mut a = machine(&image, s.plain, timing)?;
    // the phase's host events (`--sms-in AT:FROM:TEXT`, AT in steps with the runner's `M`)
    let mut args = phase.args.iter();
    while let Some(opt) = args.next() {
        let v = args.next().filter(|_| opt == "--sms-in");
        let v = v.ok_or_else(|| fail(format!("the phase's option {opt} is not the trial's")))?;
        let mut it = v.splitn(3, ':');
        let (at, from, body) = (
            it.next().unwrap_or_default(),
            it.next().unwrap_or_default(),
            it.next().unwrap_or_default(),
        );
        let at: u64 = at
            .strip_suffix('M')
            .and_then(|m| m.parse::<u64>().ok())
            .map(|m| m * 1_000_000)
            .ok_or_else(|| fail(format!("--sms-in {v}")))?;
        let sms = HostEvent {
            at,
            kind: HostKind::Sms,
            from,
            text: body,
        };
        if !a.machine.node_mut(0).world().host_event(&sms) {
            return Err(fail("the host's script is full"));
        }
    }
    let ran = run_script(&mut a, &lines, phase.steps.min(MAX_STEPS), true)?;
    let logs = defs::log_for(phase, &b.menus, build)
        .iter()
        .map(|p| {
            let hit = defs::log_regex(p).is_ok_and(|re| ran.lines.iter().any(|l| re.is_match(l)));
            (p.clone(), hit)
        })
        .collect();
    Ok(Outcome {
        status: ran.status,
        lines: ran.lines,
        logs,
        unpinned,
        resets: ran.resets,
        stop: match ran.stop {
            RunStop::Ended => "the scenario ended it".to_owned(),
            s => format!("{s:?}"),
        },
    })
}
