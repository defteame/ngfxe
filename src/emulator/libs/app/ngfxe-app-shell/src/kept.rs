// SPDX-License-Identifier: MPL-2.0

//! What a kept phone's folder says of its state ([`FILE`]), written as the phone opens and with every write of the state,
//! in one with it:
//!
//! - **Which machine behaviour it was last written under** (the number of the machine that ran, its node kind's). The
//!   launcher's model lists the kept phones whose file names another behaviour than their board's in this core (the
//!   driver's `behaviour_of`), or that have none, so the web app warns at start and offers to keep the phone or start it
//!   afresh from its image (`ngfxe_app_proto::library::Model::kept_behaviours`).
//! - **Whether the phone has yet to get the operator's settings** (`ngfxe_emu_session::Session::settings_due`). The
//!   network sends them by itself once, to a new phone; one closed before they reached it is sent them the next time it
//!   starts ([`crate::launch::plan`]). A phone kept by an ngfxe that did not write this has had them.
//!
//! A file of its own because the newest replay log's header, which records the behaviour too, would link the replay
//! log's decoder into the machine module (+18 KB brotli) for one number.

/// The file, in a phone's folder.
pub const FILE: &str = ngfxe_app_model::folder::MACHINE_FILE;

/// What a phone kept by an ngfxe that wrote no [`FILE`] is listed with: its behaviour not recorded.
pub const UNRECORDED: u32 = 0;

/// The file's text for behaviour `b`, and for a phone that has yet to get the operator's settings (`settings_due`).
#[must_use]
pub fn text(b: u32, settings_due: bool) -> String {
    let due = if settings_due { "settings_due = true\n" } else { "" };
    format!(
        "# ngfxe: the machine behaviour this phone's kept state was last written under, and whether the operator's \
         settings have yet to reach it (ngfxe writes this file)\nmachine_behaviour = {b}\n{due}"
    )
}

/// The file of a phone made from the memory in a snapshot, for the one it took from the phone the snapshot is of
/// (`found`, its text): its state is written now, under `ours`, whichever version the snapshot is from, so its start
/// asks nothing. What that phone had yet to get, it has too.
#[must_use]
pub fn made_from_a_snapshot(found: Option<&str>, ours: u32) -> String {
    text(ours, settings_due(found))
}

/// The value of `key` in the file's text.
fn value<'t>(text: &'t str, key: &str) -> Option<&'t str> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim())
    })
}

/// The behaviour the file's text names, if it names one.
#[must_use]
pub fn parse(text: &str) -> Option<u32> {
    value(text, "machine_behaviour")?.parse().ok()
}

/// Whether the file (`found`, its text) says that the phone has yet to get the operator's settings.
#[must_use]
pub fn settings_due(found: Option<&str>) -> bool {
    found.and_then(|t| value(t, "settings_due")) == Some("true")
}

/// What the launcher lists a kept phone with: `None` when its state was written under `ours`; else the behaviour it was
/// written under (`found`, the file's), or [`UNRECORDED`] when the folder has no readable file.
#[must_use]
pub fn other(found: Option<&str>, ours: u32) -> Option<u32> {
    match found.and_then(parse) {
        Some(b) if b == ours => None,
        Some(b) => Some(b),
        None => Some(UNRECORDED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_phone_says_which_behaviour_wrote_it_and_one_that_does_not_is_listed_as_unrecorded() {
        assert_eq!(parse(&text(4, false)), Some(4));
        assert_eq!(other(Some(&text(4, true)), 4), None, "this core's own");
        assert_eq!(other(Some(&text(3, false)), 4), Some(3), "an older ngfxe's");
        assert_eq!(other(None, 4), Some(UNRECORDED), "kept before the file was written");
        assert_eq!(other(Some("garbage"), 4), Some(UNRECORDED));
        assert_eq!(parse("machine_behaviour=12"), Some(12));
    }

    #[test]
    fn a_phone_made_from_a_snapshot_is_this_core_s_own_whichever_wrote_the_phone_it_is_of() {
        for (found, due) in [
            (None, false),
            (Some(text(3, false)), false),
            (Some(text(3, true)), true),
        ] {
            let made = made_from_a_snapshot(found.as_deref(), 4);
            assert_eq!(other(Some(&made), 4), None, "{found:?}");
            assert_eq!(settings_due(Some(&made)), due, "{found:?}");
        }
    }

    #[test]
    fn a_kept_phone_says_whether_the_operator_s_settings_have_yet_to_reach_it() {
        assert!(settings_due(Some(&text(4, true))));
        assert!(!settings_due(Some(&text(4, false))));
        let older = "# ngfxe: the machine behaviour this phone's kept state was last written under (the web app writes \
                     this file)\nmachine_behaviour = 4\n";
        assert_eq!(parse(older), Some(4));
        assert!(!settings_due(Some(older)), "kept by an ngfxe that did not say");
        assert!(!settings_due(None), "kept before the file was written");
    }
}
