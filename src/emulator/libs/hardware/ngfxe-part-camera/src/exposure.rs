// SPDX-License-Identifier: MPL-2.0

//! The night setting of the camera modules: a longer exposure. A picture takes [`Exposure::periods`] of the others'
//! times, so there are fewer a second, and its cells gather up to that many times the light. The M-X module can be
//! told to take no longer than its scene asks for ([`Exposure::taken`]).
//!
//! No scene here has a light of its own to measure: at the usual exposure the picture is the scene as it comes. At the
//! longer one the module's own light control goes on until the picture's mean light is [`TARGET`]'s, or the exposure is
//! at its longest: a dark scene is brightened the most, one that is bright enough stays as it is \[S: the target;
//! D: the control, which the maker's TCM8210MD has, "auto luminance control", its Ver. 2.07 of June 2003, page 1\].

/// The mean light the longer exposure goes for, as the value of an even grey that has it \[S\].
pub const TARGET: u32 = 176;
/// The light of the usual exposure, in the parts [`Exposure::expose`] counts in.
pub const ONE: u32 = 256;

/// How long a module exposes.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Exposure {
    /// Within a picture's own time.
    #[default]
    Usual,
    /// Over this many pictures' times.
    Long(u32),
}

impl Exposure {
    /// The times of a usual picture that one takes.
    #[must_use]
    pub const fn periods(self) -> u32 {
        match self {
            Exposure::Usual => 1,
            Exposure::Long(n) => n,
        }
    }

    /// The times of a usual picture that one of `rgb`, a scene as it comes, takes where they are only the most it may:
    /// one more for each whole part of light it lacks \[S\].
    #[must_use]
    pub fn taken(self, rgb: &[u8]) -> u32 {
        match self {
            Exposure::Usual => 1,
            Exposure::Long(most) => gain(mean_light(rgb), most) / ONE,
        }
    }

    /// Exposes `rgb`, a scene as it comes: brightens it as the longer exposure does. Returns the light given, in parts
    /// of [`ONE`].
    pub fn expose(self, rgb: &mut [u8]) -> u32 {
        let Exposure::Long(most) = self else {
            return ONE;
        };
        let light = gain(mean_light(rgb), most);
        if light != ONE {
            let mut to = [0u8; 256];
            for (v, t) in (0u32..).zip(&mut to) {
                *t = (v * v * light / ONE).isqrt().min(255) as u8;
            }
            for v in rgb {
                *v = to[usize::from(*v)];
            }
        }
        light
    }
}

/// The mean light of `rgb`: a value's square, as near a display's curve as whole numbers need, green counted as much as
/// the other two \[S\].
fn mean_light(rgb: &[u8]) -> u32 {
    let light = |v: u8| u64::from(v) * u64::from(v);
    let sum: u64 = rgb
        .chunks_exact(3)
        .map(|p| light(p[0]) + 2 * light(p[1]) + light(p[2]))
        .sum();
    sum.checked_div((rgb.len() / 3 * 4) as u64).unwrap_or(0) as u32
}

/// The light to give a picture of mean light `mean`, in parts of [`ONE`]: up to [`TARGET`]'s, `most` times at most.
const fn gain(mean: u32, most: u32) -> u32 {
    let most = most * ONE;
    match (TARGET * TARGET * ONE).checked_div(mean) {
        Some(g) if g < ONE => ONE,
        Some(g) if g < most => g,
        _ => most,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// A dark picture gets all the light of the longer exposure, twice the value for four times the light; one of
    /// middling light as much as the target asks for; a bright one, and any at the usual exposure, none.
    #[test]
    fn the_dark_is_lifted_and_the_bright_left() {
        let grey = |e: Exposure, v: u8| {
            let mut p = vec![v; 300];
            let light = e.expose(&mut p);
            assert!(p.iter().all(|&x| x == p[0]));
            (light, p[0])
        };
        assert_eq!(grey(Exposure::Long(4), 40), (4 * ONE, 80));
        assert_eq!(grey(Exposure::Long(4), 0), (4 * ONE, 0));
        assert_eq!(grey(Exposure::Long(4), 128), (484, 176));
        assert_eq!(grey(Exposure::Long(4), 200), (ONE, 200));
        assert_eq!(grey(Exposure::Usual, 40), (ONE, 40));
        assert_eq!((Exposure::Usual.periods(), Exposure::Long(4).periods()), (1, 4));
    }

    /// As many pictures' times as the light a scene lacks: all in the dark, one where it is bright enough.
    #[test]
    fn a_picture_takes_as_long_as_its_light() {
        let taken = |e: Exposure, v: u8| e.taken(&vec![v; 300]);
        let long = Exposure::Long(4);
        assert_eq!([0, 40, 100, 125, 128, 200].map(|v| taken(long, v)), [4, 4, 3, 1, 1, 1]);
        assert_eq!((taken(Exposure::Long(3), 40), taken(Exposure::Usual, 40)), (3, 1));
    }
}
