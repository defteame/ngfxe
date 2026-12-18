// SPDX-License-Identifier: MPL-2.0

//! The queue before sound plays, on disk: [`FILE`] in the configuration folder, one key: `queue_ms = 0` (off: the
//! desktop app's default), `400`, `800`, `1500` or `2000`. When a sound starts after a silence (no key pressed just
//! before: a key's own sounds are never delayed), it plays once that much of it is queued, so a tune, ring or melody
//! starts that much after its screen (longer while the machine runs slow) and the held queue rides out the machine's
//! slow stretches; a key cuts it short (skipping about the queue less 50 ms). `adaptive = true`: the sound at once, in
//! step with the picture, while the machine keeps up, the queue armed by its first slowdown and let go again once it
//! keeps up. The launcher's preference, never a phone's option. A missing file, one that does not read, or a value not
//! offered reads as off, not adaptive.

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
    /// Adaptive (`ngfxe_app_proto::protocol::Command::AudioQueue`'s `adaptive`).
    #[serde(default)]
    adaptive: bool,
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

/// Whether the queue `text` holds is adaptive: no unless it says so and names a queue offered.
#[must_use]
pub fn adaptive_from_toml(text: &str) -> bool {
    toml::from_str::<AudioFile>(text)
        .ok()
        .is_some_and(|f| f.adaptive && QUEUES_MS.contains(&f.queue_ms))
}

/// The file's text for a queue.
#[must_use]
pub fn to_toml(ms: u32, adaptive: bool) -> String {
    let mut s = String::from(
        "# ngfxe: the sound queued before it plays when it starts after a silence -- 0 (off, the default), 400, 800, \
         1500 or 2000 milliseconds: a tune starts that much after its screen (longer while the emulator runs slow), and the queue \
         carries it through the emulator's slow stretches. A key's own sounds are never delayed: a key cuts the queue \
         short, skipping what was queued (about this much less 50 ms). The launcher writes this file.\n",
    );
    s.push_str(&toml::to_string(&AudioFile { queue_ms: ms, adaptive }).unwrap_or_default());
    s
}

/// The queue kept in the configuration folder `config`.
#[must_use]
pub fn read(config: &Path) -> u32 {
    std::fs::read_to_string(config.join(FILE)).map_or(0, |t| from_toml(&t))
}

/// Whether the queue kept in the configuration folder `config` is adaptive.
#[must_use]
pub fn read_adaptive(config: &Path) -> bool {
    std::fs::read_to_string(config.join(FILE)).is_ok_and(|t| adaptive_from_toml(&t))
}

/// Keeps a queue in the configuration folder `config` (through a temporary file and a rename).
///
/// # Errors
/// The host's; the message names the file.
pub fn save(config: &Path, ms: u32, adaptive: bool) -> Result<(), String> {
    write_atomic(&config.join(FILE), to_toml(ms, adaptive).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_round_trips_and_anything_else_is_off() {
        for ms in QUEUES_MS {
            assert_eq!(from_toml(&to_toml(ms, false)), ms);
        }
        assert!(to_toml(800, false).contains("queue_ms = 800"));
        assert!(to_toml(2_000, true).contains("queue_ms = 2000"));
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
        save(&d, 400, false).unwrap();
        assert_eq!(read(&d), 400);
        save(&d, 1_500, true).unwrap();
        assert_eq!((read(&d), read_adaptive(&d)), (1_500, true));
        save(&d, 0, false).unwrap();
        assert_eq!((read(&d), read_adaptive(&d)), (0, false));
        // adaptive only with a queue offered
        assert!(!adaptive_from_toml("queue_ms = 2500\nadaptive = true"));
        assert!(adaptive_from_toml("queue_ms = 800\nadaptive = true"));
    }
}
