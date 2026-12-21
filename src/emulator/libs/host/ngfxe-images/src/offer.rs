// SPDX-License-Identifier: MPL-2.0

//! The offer every frontend shows: images grouped per model, one row per image (a hardware revision's firmware) with
//! what the die cache holds of it, whether it fits this ngfxe, and the [`Action`] to offer. The web app's twin of these
//! rules is `src/emulator/libs/app/ngfxe-core/src/images/rules.ts`.
//!
//! Fitting: a die is made by one factory revision and one machine behaviour (`FACTORY_REV` and `MACHINE_BEHAVIOUR`,
//! the die cache key's two versions). An image of another factory revision goes to its own `r<N>` folder; one of
//! another machine behaviour runs, but this ngfxe's factory would make it anew (a golden move lies between). Both are
//! shown with a note, never hidden.

use serde::{Deserialize, Serialize};

use crate::manifest::{Image, Manifest};

/// What this ngfxe makes dies with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct This {
    /// The factory's revision (`FACTORY_REV`).
    pub factory: u32,
    /// The machine-behaviour version (`MACHINE_BEHAVIOUR`).
    pub machine_behaviour: u32,
}

/// A lay procedure with a pair of its own: its revision, and its machines' behaviour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lay {
    /// The procedure's id, as an entry names it ([`Image::procedure`]).
    pub procedure: String,
    /// What this ngfxe makes its dies with.
    #[serde(flatten)]
    pub by: This,
}

/// What this ngfxe makes every die with: one pair for the images of one medium, and one for each lay procedure with
/// its own. A frontend that runs no such machine names no lay, and is offered none of their images
/// ([`crate::listing::Reads`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ours {
    /// For an image that names no procedure.
    #[serde(flatten)]
    pub this: This,
    /// The procedures with a pair of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lays: Vec<Lay>,
}

impl From<This> for Ours {
    fn from(this: This) -> Ours {
        Ours { this, lays: Vec::new() }
    }
}

impl Ours {
    /// The pair `img` is judged by: its procedure's, where it names one.
    #[must_use]
    pub fn of(&self, img: &Image) -> This {
        self.lays
            .iter()
            .find(|l| l.procedure == img.procedure)
            .map_or(self.this, |l| l.by)
    }

    /// Whether `img` was made by this ngfxe's factory revision and machine behaviour.
    #[must_use]
    pub fn made(&self, img: &Image) -> bool {
        self.of(img)
            == This {
                factory: img.factory,
                machine_behaviour: img.machine_behaviour,
            }
    }
}

/// What the die cache holds of an image's build at its factory revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Local {
    /// No die.
    Absent,
    /// This very die.
    Here,
    /// Another die of the build (made here from other inputs, or another image).
    Other {
        /// Its SHA-256, as its stamp gives it.
        sha256: String,
    },
}

/// Whether an image was made by this ngfxe's factory revision and machine behaviour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Fit {
    /// Made by this ngfxe's factory revision and machine behaviour.
    Same,
    /// Another factory revision.
    OtherFactory {
        /// The image's.
        theirs: u32,
        /// This ngfxe's.
        ours: u32,
    },
    /// Another machine behaviour.
    OtherMachine {
        /// The image's.
        theirs: u32,
        /// This ngfxe's.
        ours: u32,
    },
}

/// What a frontend offers for a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// Fetch it into the die cache.
    Download,
    /// Fetch it over the other die of its build.
    Replace,
    /// It is in the die cache: start it.
    PowerOn,
}

/// One image as a frontend shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// The manifest's id.
    pub id: String,
    /// The factory's build.
    pub build: String,
    /// The type designator.
    pub product: String,
    /// The marketing name.
    pub model: String,
    /// The MCU SW version.
    pub firmware: String,
    /// The identity block's date.
    pub firmware_date: String,
    /// The board: the hardware revision.
    pub board: String,
    /// Its title.
    pub board_title: String,
    /// Its HWID, where known.
    pub hwid: Option<String>,
    /// The factory's revision.
    pub factory: u32,
    /// The machine behaviour.
    pub machine_behaviour: u32,
    /// When the die was made.
    pub made: String,
    /// The die's size, every medium of it.
    pub size: u64,
    /// What comes down (the gzip members' sizes).
    pub download: u64,
    /// What the die cache holds.
    pub local: Local,
    /// Whether it fits this ngfxe.
    pub fit: Fit,
    /// The entry's `notes` (empty: none), shown under its firmware.
    #[serde(default)]
    pub notes: String,
    /// How many other media its die has; absent for none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub media: usize,
    /// The lay procedure that made it, where that procedure has a pair of its own ([`Image::procedure`]); absent for
    /// one judged by the one pair.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub procedure: String,
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde gives a reference")]
const fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Row {
    /// The row of an image.
    #[must_use]
    pub fn of(img: &Image, this: This, local: Local) -> Row {
        let fit = if img.factory != this.factory {
            Fit::OtherFactory {
                theirs: img.factory,
                ours: this.factory,
            }
        } else if img.machine_behaviour != this.machine_behaviour {
            Fit::OtherMachine {
                theirs: img.machine_behaviour,
                ours: this.machine_behaviour,
            }
        } else {
            Fit::Same
        };
        Row {
            id: img.id.clone(),
            build: img.build.clone(),
            product: img.product.clone(),
            model: img.model.clone(),
            firmware: img.firmware.clone(),
            firmware_date: img.firmware_date.clone(),
            board: img.board.clone(),
            board_title: img.board_title.clone(),
            hwid: img.hwid.clone(),
            factory: img.factory,
            machine_behaviour: img.machine_behaviour,
            made: img.made.clone(),
            size: img.size(),
            download: img.download(),
            local,
            fit,
            notes: img.notes.clone(),
            media: img.media.len(),
            procedure: img.procedure.clone(),
        }
    }

    /// The hardware revision, for people: `board (HWID h)`.
    #[must_use]
    pub fn revision(&self) -> String {
        match &self.hwid {
            Some(h) => format!("{} (HWID {h})", self.board),
            None => format!("{} (HWID not known)", self.board),
        }
    }

    /// The firmware, for people: `V 04.08 (date)`.
    #[must_use]
    pub fn firmware_text(&self) -> String {
        if self.firmware_date.is_empty() {
            format!("V {}", self.firmware)
        } else {
            format!("V {} ({})", self.firmware, self.firmware_date)
        }
    }

    /// What the die cache holds, for people.
    #[must_use]
    pub fn state(&self) -> &'static str {
        match self.local {
            Local::Absent => "not downloaded",
            Local::Here => "in the cache",
            Local::Other { .. } => "another flash image of this build is in the cache",
        }
    }

    /// Why it does not fit this ngfxe, or `None` when it does.
    #[must_use]
    pub fn note(&self) -> Option<String> {
        match self.fit {
            Fit::Same => None,
            // it goes to this ngfxe's own folder (`crate::cache`)
            Fit::OtherFactory { theirs, ours } if !self.procedure.is_empty() => Some(format!(
                "made by factory revision {theirs}; this ngfxe's is {ours}: it runs, and this ngfxe's factory would \
                 make it anew"
            )),
            Fit::OtherFactory { theirs, ours } => Some(format!(
                "made by factory revision {theirs}; this ngfxe's is {ours} (kept in its own r{theirs} folder)"
            )),
            Fit::OtherMachine { theirs, ours } => Some(format!(
                "made by machine behaviour {theirs}; this ngfxe's is {ours}: it runs, and this ngfxe's factory would \
                 make it anew"
            )),
        }
    }

    /// Whether it fits this ngfxe.
    #[must_use]
    pub fn fits(&self) -> bool {
        self.fit == Fit::Same
    }

    /// What to offer.
    #[must_use]
    pub fn action(&self) -> Action {
        match self.local {
            Local::Absent => Action::Download,
            Local::Here => Action::PowerOn,
            Local::Other { .. } => Action::Replace,
        }
    }
}

/// A download as a frontend shows it, beside its row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Transfer {
    /// Coming down.
    Running {
        /// Bytes the partial file holds.
        done: u64,
        /// Bytes the file has.
        total: u64,
        /// Where it resumed (0: from the start).
        resumed: u64,
    },
    /// Checked and installed.
    Done,
    /// Failed: why (nothing was installed).
    Failed {
        /// Why.
        why: String,
    },
    /// Cancelled (its partial file stays: the next download resumes it).
    Cancelled,
}

impl Transfer {
    /// Whether it is still coming down.
    #[must_use]
    pub fn running(&self) -> bool {
        matches!(self, Transfer::Running { .. })
    }

    /// For people: the progress (`4.2 MiB of 12.1 MiB (34 %)`) or the outcome.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Transfer::Running { done, total, resumed } if *resumed > 0 => {
                format!("{}, resumed at {}", progress_text(*done, *total), size_text(*resumed))
            }
            Transfer::Running { done, total, .. } => progress_text(*done, *total),
            Transfer::Done => "downloaded".to_owned(),
            Transfer::Failed { why } => format!("failed: {why}"),
            Transfer::Cancelled => "cancelled (a later download resumes it)".to_owned(),
        }
    }

    /// The fraction come down, 0 to 1 (1 when not running).
    #[must_use]
    pub fn fraction(&self) -> f32 {
        match self {
            Transfer::Running { done, total, .. } if *total > 0 => {
                (done.saturating_mul(1000) / total).min(1000) as f32 / 1000.0
            }
            Transfer::Running { .. } => 0.0,
            _ => 1.0,
        }
    }
}

/// The rows of one model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    /// The marketing name.
    pub model: String,
    /// The type designator.
    pub product: String,
    /// Its images: by board (the hardware revision), then firmware, then id.
    pub rows: Vec<Row>,
}

impl Group {
    /// The group's heading: `model (product)`.
    #[must_use]
    pub fn title(&self) -> String {
        format!("{} ({})", self.model, self.product)
    }
}

/// A version's sort key: its numbers (leading letters dropped: `a4.08` is 4.08), then the text.
fn version_key(v: &str) -> (Vec<u32>, String) {
    let digits = v.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let nums = digits
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(u32::MAX))
        .collect();
    (nums, v.to_owned())
}

/// The offer of a manifest: one group per model, sorted by name; `local` says what the die cache holds of each image.
#[must_use]
pub fn offer(m: &Manifest, ours: &Ours, local: &dyn Fn(&Image) -> Local) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for img in &m.images {
        let row = Row::of(img, ours.of(img), local(img));
        match groups
            .iter_mut()
            .find(|g| g.model == img.model && g.product == img.product)
        {
            Some(g) => g.rows.push(row),
            None => groups.push(Group {
                model: img.model.clone(),
                product: img.product.clone(),
                rows: vec![row],
            }),
        }
    }
    for g in &mut groups {
        g.rows.sort_by(|a, b| {
            a.board
                .cmp(&b.board)
                .then_with(|| version_key(&a.firmware).cmp(&version_key(&b.firmware)))
                .then(b.factory.cmp(&a.factory))
                .then(b.machine_behaviour.cmp(&a.machine_behaviour))
                .then_with(|| a.id.cmp(&b.id))
        });
    }
    groups.sort_by(|a, b| a.model.cmp(&b.model).then_with(|| a.product.cmp(&b.product)));
    groups
}

/// One line about an offer: `N images of M models, K in the cache`.
#[must_use]
pub fn summary(groups: &[Group]) -> String {
    let rows: Vec<&Row> = groups.iter().flat_map(|g| &g.rows).collect();
    let here = rows.iter().filter(|r| r.local == Local::Here).count();
    format!(
        "{} image{} of {} model{}, {here} in the cache",
        rows.len(),
        if rows.len() == 1 { "" } else { "s" },
        groups.len(),
        if groups.len() == 1 { "" } else { "s" },
    )
}

/// A size for people: `12.3 MiB`, `512 KiB`, `900 B` (binary units, one decimal for MiB, rounded down).
#[must_use]
pub fn size_text(n: u64) -> String {
    const KIB: u64 = 1 << 10;
    const MIB: u64 = 1 << 20;
    if n >= MIB {
        format!("{}.{} MiB", n / MIB, (n % MIB) * 10 / MIB)
    } else if n >= KIB {
        format!("{} KiB", n / KIB)
    } else {
        format!("{n} B")
    }
}

/// A download's progress for people: `4.2 MiB of 12.1 MiB (34 %)`.
#[must_use]
pub fn progress_text(done: u64, total: u64) -> String {
    let pct = done.saturating_mul(100).checked_div(total).unwrap_or(0).min(100);
    format!("{} of {} ({pct} %)", size_text(done), size_text(total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::{image, manifest, two_media};

    const THIS: This = This {
        factory: 3,
        machine_behaviour: 2,
    };

    #[test]
    fn rows_group_per_model_and_sort_by_revision_then_firmware() {
        let mut m = manifest(&["ab12-0100"]);
        let mut b = image("ab12-0634");
        b.firmware = "6.34".into();
        b.board = "ab12-0200".into();
        m.upsert(b);
        let mut c = image("ab12-0408");
        c.firmware = "a4.08".into();
        m.upsert(c);
        let mut other = image("cd34-0310");
        other.model = "Another Phone".into();
        other.product = "CD-34".into();
        m.upsert(other);
        let here = |img: &Image| {
            if img.build == "ab12-0408" {
                Local::Here
            } else {
                Local::Absent
            }
        };
        let g = offer(&m, &THIS.into(), &here);
        assert_eq!(
            g.iter().map(Group::title).collect::<Vec<_>>(),
            ["Another Phone (CD-34)", "Test Phone (AB-12)"]
        );
        let ids: Vec<&str> = g[1].rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            ["ab12-0100-r3-m2", "ab12-0408-r3-m2", "ab12-0634-r3-m2"],
            "01.00 < a4.08, then the board"
        );
        assert_eq!(g[1].rows[1].action(), Action::PowerOn);
        assert_eq!(g[1].rows[0].action(), Action::Download);
        assert_eq!(g[1].rows[0].revision(), "ab12-0100 (HWID 0100)");
        assert_eq!(g[1].rows[0].firmware_text(), "V 01.00 (01-01-26)");
        assert_eq!(summary(&g), "4 images of 2 models, 1 in the cache");
    }

    #[test]
    fn fit_and_state_are_said() {
        let mut img = image("ab12-0100");
        let row = Row::of(&img, THIS, Local::Absent);
        assert!(row.fits() && row.note().is_none());
        img.machine_behaviour = 1;
        let row = Row::of(&img, THIS, Local::Other { sha256: "d".repeat(64) });
        assert_eq!(row.fit, Fit::OtherMachine { theirs: 1, ours: 2 });
        assert!(row.note().unwrap().contains("machine behaviour 1"));
        assert_eq!(row.action(), Action::Replace);
        assert_eq!(row.state(), "another flash image of this build is in the cache");
        img.factory = 4;
        let row = Row::of(&img, THIS, Local::Here);
        assert_eq!(row.fit, Fit::OtherFactory { theirs: 4, ours: 3 });
        let json = serde_json::to_string(&row).unwrap();
        assert!(
            json.contains(r#""fit":{"kind":"other-factory","theirs":4,"ours":3}"#),
            "{json}"
        );
        assert!(json.contains(r#""local":{"kind":"here"}"#), "{json}");
    }

    /// A die of two media is judged by its lay's own pair, its size and download are all its media's, and one another
    /// revision made is said without a folder of its own.
    #[test]
    fn a_die_of_two_media_is_judged_by_its_lay() {
        let mut img = two_media("ab12-0200");
        (img.factory, img.machine_behaviour) = (7, 9);
        let ours = Ours {
            this: THIS,
            lays: vec![Lay {
                procedure: "test-lay".into(),
                by: This {
                    factory: 7,
                    machine_behaviour: 9,
                },
            }],
        };
        assert!(ours.made(&img) && ours.made(&image("ab12-0100")));
        assert!(!Ours::from(THIS).made(&img), "by the one pair it would never fit");
        let row = Row::of(&img, ours.of(&img), Local::Absent);
        assert!(row.fits() && row.note().is_none());
        assert_eq!((row.size, row.download, row.media), (6144, 160, 1));
        img.factory = 6;
        let row = Row::of(&img, ours.of(&img), Local::Absent);
        assert_eq!(
            row.note().unwrap(),
            "made by factory revision 6; this ngfxe's is 7: it runs, and this ngfxe's factory would make it anew"
        );
        // one medium: the one pair, whatever the lays
        assert_eq!(ours.of(&image("ab12-0100")), THIS);
        let json = serde_json::to_string(&Row::of(&image("ab12-0100"), THIS, Local::Absent)).unwrap();
        assert!(
            !json.contains("media"),
            "an image of one medium's row is as it was: {json}"
        );
    }

    #[test]
    fn transfers_for_people() {
        let t = Transfer::Running {
            done: 5 << 20,
            total: 10 << 20,
            resumed: 0,
        };
        assert!(t.running());
        assert_eq!(t.text(), "5.0 MiB of 10.0 MiB (50 %)");
        assert!((t.fraction() - 0.5).abs() < 1e-6);
        let r = Transfer::Running {
            done: 6 << 20,
            total: 10 << 20,
            resumed: 2 << 20,
        };
        assert_eq!(r.text(), "6.0 MiB of 10.0 MiB (60 %), resumed at 2.0 MiB");
        assert!(!Transfer::Done.running());
        assert!((Transfer::Cancelled.fraction() - 1.0).abs() < 1e-6);
        assert_eq!(
            serde_json::to_string(&Transfer::Failed { why: "x".into() }).unwrap(),
            r#"{"kind":"failed","why":"x"}"#
        );
    }

    #[test]
    fn sizes_and_progress_for_people() {
        assert_eq!(size_text(900), "900 B");
        assert_eq!(size_text(512 * 1024 + 7), "512 KiB");
        assert_eq!(size_text(16 << 20), "16.0 MiB");
        assert_eq!(size_text((12 << 20) + (3 << 20) / 10 + 1), "12.3 MiB");
        assert_eq!(progress_text(0, 0), "0 B of 0 B (0 %)");
        assert_eq!(progress_text(5 << 20, 10 << 20), "5.0 MiB of 10.0 MiB (50 %)");
    }
}
