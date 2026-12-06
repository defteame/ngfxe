// SPDX-License-Identifier: MPL-2.0

//! Which machine behaviour a kept phone's state was last written under. The core writes [`FILE`] into a phone's folder
//! whenever a phone that keeps its state opens (the number of the machine it opened, its node kind's), and the
//! launcher's model lists the kept phones whose file names another behaviour than their board's in this core (the
//! driver's `behaviour_of`), or that have none, so the web app warns at start and offers to keep the phone or start it
//! afresh from its image (`ngfxe_app_proto::library::Model::kept_behaviours`).
//!
//! A file of its own because the newest replay log's header, which records the behaviour too, would link the replay
//! log's decoder into the machine module (+18 KB brotli) for one number.

/// The file, in a phone's folder.
pub const FILE: &str = ngfxe_app_model::folder::MACHINE_FILE;

/// What a phone kept by an ngfxe that wrote no [`FILE`] is listed with: its behaviour not recorded.
pub const UNRECORDED: u32 = 0;

/// The file's text for behaviour `b`.
#[must_use]
pub fn text(b: u32) -> String {
    format!(
        "# ngfxe: the machine behaviour this phone's kept state was last written under (the web app writes this \
         file)\nmachine_behaviour = {b}\n"
    )
}

/// The behaviour the file's text names, if it names one.
#[must_use]
pub fn parse(text: &str) -> Option<u32> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "machine_behaviour")
            .then(|| v.trim().parse().ok())
            .flatten()
    })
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
        assert_eq!(parse(&text(4)), Some(4));
        assert_eq!(other(Some(&text(4)), 4), None, "this core's own");
        assert_eq!(other(Some(&text(3)), 4), Some(3), "an older ngfxe's");
        assert_eq!(other(None, 4), Some(UNRECORDED), "kept before the file was written");
        assert_eq!(other(Some("garbage"), 4), Some(UNRECORDED));
        assert_eq!(parse("machine_behaviour=12"), Some(12));
    }
}
