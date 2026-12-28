// SPDX-License-Identifier: MPL-2.0

//! The phone's streams, each a list with its format: what it sounds ([`SoundStream`]), hears ([`Microphone`]) and sees
//! ([`Camera`]). A node answers each as a list in its own order, and the machine concatenates its nodes' lists: a phone
//! may have two cameras on one node, or render sound on two nodes. The control side names an item by its index on its
//! node. The node states each format: the framework fixes no rate. What a person hears of two sound streams is both at
//! once ([`SoundSum`]).

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::PhoneIo;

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

/// The sound of a phone as one stream, whichever of its nodes sound: one stream alone as its node renders it, block for
/// block; two or more, which are at one rate, added sample for sample.
///
/// The nodes render to their own times, which may lie some samples apart. What one stream has past another waits for
/// it.
#[derive(Clone, Debug, Default)]
pub struct SoundSum {
    /// What each stream has past the sum, left and right.
    ahead: Vec<VecDeque<[i16; 2]>>,
    /// The sum's channels: the most a stream has.
    channels: u8,
}

impl SoundSum {
    /// Renders the sound of `nodes` to their time: `sink` gets the samples and their channels, 1, or 2 with the left
    /// first.
    pub fn render<N: PhoneIo>(&mut self, nodes: &mut [N], sink: &mut dyn FnMut(&[i16], u8)) {
        let streams: usize = nodes.iter().map(PhoneIo::sounds).sum();
        let alone = streams < 2;
        self.ahead.resize_with(if alone { 0 } else { streams }, VecDeque::new);
        self.channels = 1;
        let mut waits = self.ahead.iter_mut();
        for node in nodes.iter_mut() {
            for s in 0..node.sounds() {
                let channels = node.sound(s).map_or(1, |f| f.channels);
                self.channels = self.channels.max(channels);
                let Some(to) = waits.next() else {
                    node.render_sound(s, &mut |b| sink(b, channels));
                    continue;
                };
                node.render_sound(s, &mut |b| {
                    if channels == 2 {
                        to.extend(b.chunks_exact(2).map(|p| [p[0], p[1]]));
                    } else {
                        to.extend(b.iter().map(|&x| [x; 2]));
                    }
                });
            }
        }
        let n = self.ahead.iter().map(VecDeque::len).min().unwrap_or(0);
        self.give(n, sink);
    }

    /// The run ends: what a stream has past another's last sample, silence beside it.
    pub fn end(&mut self, sink: &mut dyn FnMut(&[i16], u8)) {
        let n = self.ahead.iter().map(VecDeque::len).max().unwrap_or(0);
        self.give(n, sink);
    }

    /// The phone went to another time: what waited belongs to the one before.
    pub fn clear(&mut self) {
        self.ahead.clear();
    }

    /// The next `n` samples of the sum.
    fn give(&mut self, n: usize, sink: &mut dyn FnMut(&[i16], u8)) {
        if n == 0 {
            return;
        }
        let mut sum = alloc::vec![[0i16; 2]; n];
        for ahead in &mut self.ahead {
            let k = n.min(ahead.len());
            for (sum, x) in sum.iter_mut().zip(ahead.drain(..k)) {
                *sum = [sum[0].saturating_add(x[0]), sum[1].saturating_add(x[1])];
            }
        }
        if self.channels == 2 {
            sink(sum.as_flattened(), 2);
        } else {
            let one: Vec<i16> = sum.iter().map(|p| p[0]).collect();
            sink(&one, 1);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A node with a sound stream of `.0` channels for each of `.1`, which renders those samples once, in blocks of up
    /// to four.
    struct Sounds(u8, Vec<Vec<i16>>);

    impl PhoneIo for Sounds {
        fn sounds(&self) -> usize {
            self.1.len()
        }
        fn sound(&self, i: usize) -> Option<SoundStream> {
            (i < self.1.len()).then_some(SoundStream {
                name: "sound",
                rate: 16_000,
                channels: self.0,
            })
        }
        fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
            for b in core::mem::take(&mut self.1[stream]).chunks(4) {
                sink(b);
            }
        }
    }

    /// The blocks `f` gives.
    fn blocks(f: impl FnOnce(&mut dyn FnMut(&[i16], u8))) -> Vec<(Vec<i16>, u8)> {
        let mut out = Vec::new();
        f(&mut |b, channels| out.push((b.to_vec(), channels)));
        out
    }

    /// A phone with one sounding node keeps its sound as that node renders it, whatever other nodes it has.
    #[test]
    fn one_stream_is_passed_on_block_for_block() {
        for channels in [1, 2] {
            let own: Vec<i16> = (0..10).map(|k| k * 3_001 - 9_000).collect();
            let node = |streams: usize| Sounds(channels, alloc::vec![own.clone(); streams]);
            let own_blocks = blocks(|sink| node(1).render_sound(0, &mut |b| sink(b, channels)));
            for mut nodes in [alloc::vec![node(1)], alloc::vec![node(1), node(0)]] {
                let mut sum = SoundSum::default();
                assert_eq!(blocks(|sink| sum.render(&mut nodes, sink)), own_blocks);
                assert_eq!(blocks(|sink| sum.end(sink)), []);
            }
        }
    }

    /// Two streams are added, a mono one on both sides, up to the full scale; what one has past the other waits for it.
    #[test]
    fn two_streams_are_heard_at_once() {
        let mut sum = SoundSum::default();
        let mut nodes = [
            Sounds(1, alloc::vec![alloc::vec![1, 2, 30_000]]),
            Sounds(2, alloc::vec![alloc::vec![10, -20, 30, -40]]),
        ];
        assert_eq!(
            blocks(|sink| sum.render(&mut nodes, sink)),
            [(alloc::vec![11, -19, 32, -38], 2)]
        );
        nodes[1].1[0] = alloc::vec![30_000, -30_000, 5, 6];
        assert_eq!(
            blocks(|sink| sum.render(&mut nodes, sink)),
            [(alloc::vec![i16::MAX, 0], 2)]
        );
        assert_eq!(blocks(|sink| sum.end(sink)), [(alloc::vec![5, 6], 2)]);
        let mut mono = [3, 4].map(|x| Sounds(1, alloc::vec![alloc::vec![x, x]]));
        assert_eq!(blocks(|sink| sum.render(&mut mono, sink)), [(alloc::vec![7, 7], 1)]);
    }

    /// What waited is gone once the phone went to another time.
    #[test]
    fn what_waited_is_forgotten() {
        let mut sum = SoundSum::default();
        let mut nodes = [
            Sounds(1, alloc::vec![alloc::vec![1, 2]]),
            Sounds(1, alloc::vec![Vec::new()]),
        ];
        assert_eq!(blocks(|sink| sum.render(&mut nodes, sink)), []);
        sum.clear();
        nodes[0].1[0] = alloc::vec![5];
        nodes[1].1[0] = alloc::vec![6];
        assert_eq!(blocks(|sink| sum.render(&mut nodes, sink)), [(alloc::vec![11], 1)]);
    }
}
