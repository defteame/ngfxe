// SPDX-License-Identifier: MPL-2.0

//! The phone's streams, each a list with its format: what it sounds ([`SoundStream`]), hears ([`Microphone`]) and sees
//! ([`Camera`]). A node answers each as a list in its own order, and the machine concatenates its nodes' lists: a phone
//! may have two cameras on one node, or render sound on two nodes. The control side names an item by its index on its
//! node. The node states each format: the framework fixes no rate.

/// One of a node's sound streams, rendered for a person to hear
/// ([`PhoneIo::render_sound`](super::PhoneIo::render_sound)) at its own format: 16-bit samples, interleaved by
/// channel.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SoundStream {
    /// Its name on its node (`"mix"`).
    pub name: &'static str,
    /// Its rate, samples a second.
    pub rate: u32,
    /// Its channels (1: mono; 2: stereo, left first).
    pub channels: u8,
}

/// A live microphone's counters.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct MicStats {
    /// Samples pushed.
    pub pushed: u64,
    /// Pushes that found the queue dry after it had started: a gap of silence.
    pub underruns: u64,
    /// Samples of silence put before the pushed ones (a start's cushion and the gaps).
    pub silence: u64,
    /// Samples dropped because the queue ran past twice its target.
    pub trimmed: u64,
}

/// One of a node's microphones as it is now: its format (which the host's sound is converted to before
/// [`PhoneIo::mic_push`](super::PhoneIo::mic_push)), whether it hears the host's live sound, whether the phone listens,
/// and the live stream's fill and counters.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Microphone {
    /// Its name on its node (`"mic"`).
    pub name: &'static str,
    /// Its rate, samples a second (the speech codec's 8 kHz on the modelled phones).
    pub rate: u32,
    /// Its channels.
    pub channels: u8,
    /// It hears the host's live sound (pushed in guest time), not a sound of its own.
    pub live: bool,
    /// The phone listens to it now (a call, a recorder or a voice tag): when live sound is taken in.
    pub listening: bool,
    /// Samples queued in the live stream ahead of the machine's time.
    pub ahead: u64,
    /// The live stream's counters.
    pub stats: MicStats,
}

/// One of a node's cameras: its sensor's raster, which a scene is rendered to
/// ([`PhoneIo::set_camera_scene`](super::PhoneIo::set_camera_scene)).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Camera {
    /// Its name on its node (`"camera"`).
    pub name: &'static str,
    /// Pixels across.
    pub width: u16,
    /// Pixels down.
    pub height: u16,
}
