// SPDX-License-Identifier: MPL-2.0

//! A script's regions are in the coordinates of the firmware's frame (`ScnView`), not the view's. On a view that shows
//! a border round the frame, a region names the same pixels of the picture, hashes them alike and prints as the script
//! wrote it, so a script and its region checkpoints read the same on the frame and on the glass round it; a checkpoint
//! without a region takes the whole view, border and all. A region that does not fit the frame is refused even where
//! the view would hold it, and so is a frame that is not inside the view.

mod support;

use ngfxe_emu_core::Diag;
use ngfxe_emu_script::scenario::{Scenario, ScenarioIo, ScnStatus, ScnView};

use support::lines;

/// The frame: 8 x 4.
const FW: u16 = 8;
const FH: u16 = 4;
/// The border's grey.
const BORDER: u8 = 0xEE;

/// A picture, as a panel renders it: the frame, in a view `border` pixels wider on each side.
struct Picture {
    border: u16,
}

impl Picture {
    fn view(&self) -> ScnView {
        let b = self.border;
        ScnView {
            cols: FW + 2 * b,
            rows: FH + 2 * b,
            frame: [b, b, FW, FH],
        }
    }
}

impl ScenarioIo for Picture {
    fn render(&mut self, rgb: &mut [u8]) {
        let cols = usize::from(FW + 2 * self.border);
        let b = usize::from(self.border);
        for (i, px) in rgb.chunks_mut(3).enumerate() {
            let (x, y) = (i % cols, i / cols);
            let inside = (b..b + usize::from(FW)).contains(&x) && (b..b + usize::from(FH)).contains(&y);
            // the frame's own pattern: a value from its frame coordinates
            let v = if inside { ((x - b) + 8 * (y - b)) as u8 } else { BORDER };
            px.fill(v);
        }
    }
    fn key(&mut self, _name: &str, _down: bool, _out: &mut Vec<Diag>) -> bool {
        true
    }
}

const SCRIPT: &str = "screen top region=0,0,8,2 settle=0\n\
                      screen box region=2,1,4,3 still=2,1,4,3 settle=0\n\
                      mark corner region=7,3,1,1\n\
                      screen whole settle=0\n\
                      end\n";

/// The `SCN` lines of `SCRIPT` on `p`: polled until it ends.
fn run(p: &mut Picture) -> Vec<String> {
    let mut s = Scenario::parse_in(SCRIPT.as_bytes(), p.view(), &*p, "").expect("the script reads");
    let mut log = Vec::new();
    let mut t = 0;
    while s.running() && t < 100_000_000 {
        let mut out = Vec::new();
        let _ = s.poll(p, t, 1, &mut out);
        log.extend(lines(&out).into_iter().map(String::from));
        t += 1_000_000;
    }
    assert_eq!(s.status, ScnStatus::Pass, "{log:#?}");
    log.into_iter()
        .filter(|l| l.starts_with("SCN ok") || l.starts_with("SCN mark"))
        .collect()
}

/// A line without its step and wait: the checkpoint, its hash and its region.
fn said(line: &str) -> String {
    line.split_whitespace()
        .filter(|w| !w.starts_with("step=") && !w.starts_with("waited="))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_region_reads_the_frame_alike_with_a_border_round_it() {
    let framed = run(&mut Picture { border: 0 });
    let glass = run(&mut Picture { border: 1 });
    assert_eq!(framed.len(), 4, "{framed:#?}");
    assert_eq!(glass.len(), 4, "{glass:#?}");
    // the three region checkpoints: the same pixels, the same hash, named as the script wrote them
    for i in 0..3 {
        assert_eq!(said(&framed[i]), said(&glass[i]), "the same region");
    }
    assert!(glass[0].contains(" region=0,0,8,2 "), "{}", glass[0]);
    assert!(glass[2].contains(" region=7,3,1,1"), "{}", glass[2]);
    // the whole view takes the border too
    assert!(framed[3].contains(" region=0,0,8,4 "), "{}", framed[3]);
    assert!(glass[3].contains(" region=0,0,10,6 "), "{}", glass[3]);
    assert_ne!(
        said(&framed[3]),
        said(&glass[3].replace("0,0,10,6", "0,0,8,4")),
        "the border is hashed"
    );
}

#[test]
fn a_region_past_the_frame_is_refused_where_the_view_would_hold_it() {
    let p = Picture { border: 1 };
    let parse = |text: &str| Scenario::parse_in(text.as_bytes(), p.view(), &p, "").map(|_| ());
    // a column past the frame's eight, inside the view's ten
    assert_eq!(
        parse("screen x region=1,0,8,4\nend\n"),
        Err(String::from("scenario line 1: region outside the view"))
    );
    assert_eq!(
        parse("screen x still=0,0,8,5\nend\n"),
        Err(String::from("scenario line 1: still outside the view"))
    );
    assert_eq!(parse("screen x region=0,0,8,4 still=0,3,8,1\nend\n"), Ok(()));
    // a frame that is empty or not inside the view
    for frame in [[0, 0, 0, 4], [3, 1, 8, 4], [1, 3, 8, 4]] {
        let view = ScnView {
            cols: 10,
            rows: 6,
            frame,
        };
        assert_eq!(
            Scenario::parse_in(b"end\n", view, &p, "").map(|_| ()),
            Err(String::new()),
            "{frame:?}"
        );
    }
    // a view that is the frame is the default
    assert_eq!(ScnView::whole(10, 6).frame, [0, 0, 10, 6]);
}
