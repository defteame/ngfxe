// SPDX-License-Identifier: MPL-2.0

//! The queue before sound plays, on disk: [`FILE`] in the configuration folder, one key: `queue_ms = 0` (off: the
//! desktop app's default), `400`, `800`, `1500` or `2000`. When a sound starts after a silence (no key pressed just
//! before: a key's own sounds are never delayed), it plays once that much of it is queued, so a tune, ring or melody
//! starts that much after its screen (longer while the machine runs slow) and the held queue rides out the machine's
//! slow stretches; a key cuts it short (skipping about the queue less 50 ms). The launcher's preference, never a
//! phone's option. A missing file, one that does not read, or a value not offered reads as off.

use std::path::Path;

use serde::{Deserialize, Serialize};

use ngfxe_app_proto::protocol::sound_ring::QUEUES_MS;

use crate::native::folders::write_atomic;

/// The file's name in the configuration folder.
pub const FILE: &str = "audio.toml";

/// The file's shape.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct AudioFile {
    /// The queue, milliseconds.
    #[serde(default)]
    queue_ms: u32,
}

/// The queue `text` holds: off unless it names one offered.
#[must_use]
pub fn from_toml(text: &str) -> u32 {
    toml::from_str::<AudioFile>(text)
        .ok()
        .map(|f| f.queue_ms)
        .filter(|ms| QUEUES_MS.contains(ms))
        .unwrap_or(0)
}

/// The file's text for a queue.
#[must_use]
pub fn to_toml(ms: u32) -> String {
    let mut s = String::from(
        "# ngfxe: the sound queued before it plays when it starts after a silence -- 0 (off, the default), 400, 800, \
         1500 or 2000 milliseconds: a tune starts that much after its screen (longer while the emulator runs slow), and the queue \
         carries it through the emulator's slow stretches. A key's own sounds are never delayed: a key cuts the queue \
         short, skipping what was queued (about this much less 50 ms). The launcher writes this file.\n",
    );
    s.push_str(&toml::to_string(&AudioFile { queue_ms: ms }).unwrap_or_default());
    s
}

/// The queue kept in the configuration folder `config`.
#[must_use]
pub fn read(config: &Path) -> u32 {
    std::fs::read_to_string(config.join(FILE)).map_or(0, |t| from_toml(&t))
}

/// Keeps a queue in the configuration folder `config` (through a temporary file and a rename).
///
/// # Errors
/// The host's; the message names the file.
pub fn save(config: &Path, ms: u32) -> Result<(), String> {
    write_atomic(&config.join(FILE), to_toml(ms).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_round_trips_and_anything_else_is_off() {
        for ms in QUEUES_MS {
            assert_eq!(from_toml(&to_toml(ms)), ms);
        }
        assert!(to_toml(800).contains("queue_ms = 800"));
        assert!(to_toml(2_000).contains("queue_ms = 2000"));
        for text in [
            "",
            "queue_ms = 300",
            "queue_ms = 2500",
            "queue_ms = 1.5",
            "queue_ms = \"800\"",
            "queue_ms = -1",
            "not toml [",
        ] {
            assert_eq!(from_toml(text), 0, "{text:?}");
        }
        // a folder not yet made, as a new phone's
        let scratch = ngfxe_testkit::scratch::TempDir::new("core-audiofile").unwrap();
        let d = scratch.path().join("phone");
        assert_eq!(read(&d), 0, "no folder, no file: off");
        save(&d, 400).unwrap();
        assert_eq!(read(&d), 400);
        save(&d, 1_500).unwrap();
        assert_eq!(read(&d), 1_500);
        save(&d, 0).unwrap();
        assert_eq!(read(&d), 0);
    }
}
