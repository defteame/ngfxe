// SPDX-License-Identifier: MPL-2.0

//! What an FM receiver's audio output carries, as a word ([`Output`]): for a board that wires the receiver to a chip of
//! another node, whose links carry no samples. A station's programme is a function of the time alone
//! ([`air::programme_at`]), so the node at the far end makes the sound itself from the word ([`stretch`]).

use ngfxe_sounds::Form;

use crate::air;

/// The voltage at either output for a programme's full scale, taken as the carrier's full deviation of 75 kHz, mV rms:
/// the part gives 75 mV at 22.5 kHz \[W: the TEA5767HN's data sheet\].
pub const FULL_SCALE_MV: u32 = 250;

/// Which of a station's two channels.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Channel {
    /// Both added, halved: the receiver gives mono, or the station does.
    Mono,
    /// The left one.
    Left,
    /// The right one.
    Right,
}

/// What an output carries: a station's programme.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Output {
    /// The station's place, counted low to high.
    pub station: u8,
    /// The channel.
    pub channel: Channel,
}

/// The word of an output that is silent.
pub const SILENT: u16 = 0;

impl Output {
    /// Its word: the station's place and one in the low byte, the channel above it.
    #[must_use]
    pub const fn word(self) -> u16 {
        (self.channel as u16) << 8 | (self.station as u16 + 1)
    }

    /// The output of `word`; `None` for [`SILENT`] and a word that names none.
    #[must_use]
    pub const fn of(word: u16) -> Option<Output> {
        let [channel, place] = word.to_be_bytes();
        let channel = match channel {
            0 => Channel::Mono,
            1 => Channel::Left,
            2 => Channel::Right,
            _ => return None,
        };
        match place.checked_sub(1) {
            Some(station) => Some(Output { station, channel }),
            None => None,
        }
    }
}

/// The words at the left and the right output of a receiver that plays station `playing`, in both channels where
/// `stereo` says so.
#[must_use]
pub fn words(playing: Option<usize>, stereo: bool) -> [u16; 2] {
    let Some(station) = playing.and_then(|i| u8::try_from(i).ok()) else {
        return [SILENT; 2];
    };
    let channels = if stereo {
        [Channel::Left, Channel::Right]
    } else {
        [Channel::Mono; 2]
    };
    channels.map(|channel| Output { station, channel }.word())
}

/// A stretch of one decoding: what an output carries from a time on, until the piece ends.
#[derive(Copy, Clone, Debug)]
pub struct Stretch {
    /// The piece's decoding, at [`air::RATE`].
    pub form: &'static Form,
    /// The place in it of the first sample.
    pub first: usize,
    /// How far the next is from it: 1, or 2 in a decoding of two channels.
    pub step: usize,
    /// How many there are.
    pub samples: u64,
}

/// What `output` carries from sample `at` of the air's time on; `None` for a station there is not.
#[must_use]
pub fn stretch(output: Output, at: u64) -> Option<Stretch> {
    let (piece, k) = air::programme_at(output.station.into(), at)?;
    let mono = air::piece_form(piece)?;
    let k0 = usize::try_from(k).ok()?;
    let samples = u64::from(mono.samples) - k;
    let of = |form, first, step| {
        Some(Stretch {
            form,
            first,
            step,
            samples,
        })
    };
    match (output.channel, air::piece_form_stereo(piece)) {
        (Channel::Left, Some(two)) => of(two, 2 * k0, 2),
        (Channel::Right, Some(two)) => of(two, 2 * k0 + 1, 2),
        _ => of(mono, k0, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_its_output() {
        for station in [0, 4, 254] {
            for channel in [Channel::Mono, Channel::Left, Channel::Right] {
                let o = Output { station, channel };
                assert_eq!(Output::of(o.word()), Some(o));
            }
        }
        assert_eq!([SILENT, 0x100, 0x301].map(Output::of), [None; 3]);
    }

    #[test]
    fn the_two_outputs_carry_a_channel_each() {
        let of = |w: [u16; 2]| w.map(|w| Output::of(w).map(|o| (o.station, o.channel)));
        assert_eq!(
            of(words(Some(0), true)),
            [Some((0, Channel::Left)), Some((0, Channel::Right))]
        );
        assert_eq!(of(words(Some(3), false)), [Some((3, Channel::Mono)); 2]);
        assert_eq!(words(None, true), [SILENT; 2]);
    }

    /// A stretch ends with its piece, and the next begins at the piece's start; the channels lie in turn.
    #[test]
    fn a_stretch_is_a_piece_s_rest() {
        let at = |channel, s| stretch(Output { station: 0, channel }, s).unwrap();
        let whole = at(Channel::Mono, 0);
        assert_eq!((whole.first, whole.step), (0, 1));
        let rest = at(Channel::Mono, whole.samples - 7);
        assert_eq!((rest.first as u64, rest.samples), (whole.samples - 7, 7));
        assert_eq!(at(Channel::Mono, whole.samples).first, 0, "round again");
        let (left, right) = (at(Channel::Left, 5), at(Channel::Right, 5));
        assert_eq!((left.first, left.step, right.first, right.step), (10, 2, 11, 2));
        assert_eq!(left.form.channels, 2);
        let none = Output {
            station: 5,
            channel: Channel::Mono,
        };
        assert!(stretch(none, 0).is_none());
    }
}
