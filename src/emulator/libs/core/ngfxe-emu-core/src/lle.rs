// SPDX-License-Identifier: MPL-2.0

//! LLE mode's parts: what a model holds for LLE mode beside its HLE state (a device's DSP half, the fabric's DSP views
//! and bank windows, the RHEA bus), as an `Option<LlePart<T>>` that is `None` in HLE mode.
//!
//! With the feature `dsp-lle` a part is a [`Box`](alloc::boxed::Box); `ngfxe-emu-session` turns the feature on for
//! every native frontend. Without it (the web's machine module; its LLE module has it) [`LlePart<T>`] is
//! [`Absent<T>`], a type with no value: every `Option<LlePart<T>>` is `None`, the compiler drops what a model does with
//! the part, and the HLE path is the same code in both builds.
//!
//! **No model tests the feature** (`docs/architecture/overview.md#family-feature-rule`: features select, never
//! behaviour inside a model). A model holds `Option<LlePart<T>>`, makes a part with [`part`], builds what only LLE mode
//! uses with [`build`], and reads a part as a box (`as_deref`, `as_deref_mut`). A build without LLE mode refuses LLE
//! mode (naming `--dsp`) before any model is asked for a part; there [`build`] refuses with [`NoLle`] and [`part`]
//! panics.

use core::convert::Infallible;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;
use core::ops::{Deref, DerefMut};

/// Whether this build has LLE mode (the feature `dsp-lle`).
pub const DSP_LLE: bool = cfg!(feature = "dsp-lle");

/// An LLE-mode part a model holds: a [`Box`](alloc::boxed::Box) in a build with LLE mode.
#[cfg(feature = "dsp-lle")]
pub type LlePart<T> = alloc::boxed::Box<T>;

/// An LLE-mode part a model holds: [`Absent`], with no value, in a build without LLE mode.
#[cfg(not(feature = "dsp-lle"))]
pub type LlePart<T> = Absent<T>;

/// The part `x`, held: `Some` of it in a box in a build with LLE mode.
///
/// # Panics
///
/// In a build without LLE mode: a model is asked for a part only in LLE mode, which such a build refuses first.
#[inline]
#[track_caller]
#[must_use]
pub fn part<T>(x: T) -> Option<LlePart<T>> {
    #[cfg(feature = "dsp-lle")]
    {
        Some(alloc::boxed::Box::new(x))
    }
    #[cfg(not(feature = "dsp-lle"))]
    {
        let _ = x;
        panic!("{}", NoLle)
    }
}

/// What `f` builds for LLE mode alone (the fabric's plan), held as a part. In a build without LLE mode `f` is neither
/// called nor compiled and the build refuses; its `Ok` has no value there, so neither has what is made of it.
///
/// # Errors
///
/// `f`'s refusal; [`NoLle`] in a build without LLE mode.
#[inline]
pub fn build<T, E: From<NoLle>>(f: impl FnOnce() -> Result<T, E>) -> Result<LlePart<T>, E> {
    #[cfg(feature = "dsp-lle")]
    {
        f().map(alloc::boxed::Box::new)
    }
    #[cfg(not(feature = "dsp-lle"))]
    {
        let _ = f;
        Err(E::from(NoLle))
    }
}

/// A build without LLE mode was asked for something only LLE mode has.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NoLle;

impl fmt::Display for NoLle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LLE mode is not in this build (the feature dsp-lle: the web's machine module leaves it out)")
    }
}

impl core::error::Error for NoLle {}

/// An LLE-mode part in a build without LLE mode: a type with no value. It reads as a box does, so a model's code is the
/// same in both builds; its methods can never be called.
pub struct Absent<T>(Infallible, PhantomData<T>);

impl<T> Deref for Absent<T> {
    type Target = T;
    fn deref(&self) -> &T {
        match self.0 {}
    }
}

impl<T> DerefMut for Absent<T> {
    fn deref_mut(&mut self) -> &mut T {
        match self.0 {}
    }
}

impl<T> Clone for Absent<T> {
    fn clone(&self) -> Self {
        match self.0 {}
    }
}

impl<T> fmt::Debug for Absent<T> {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {}
    }
}

impl<T> PartialEq for Absent<T> {
    fn eq(&self, _: &Self) -> bool {
        match self.0 {}
    }
}

impl<T> Eq for Absent<T> {}

impl<T> Hash for Absent<T> {
    fn hash<H: Hasher>(&self, _: &mut H) {
        match self.0 {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Refused(NoLle);

    impl From<NoLle> for Refused {
        fn from(n: NoLle) -> Self {
            Refused(n)
        }
    }

    #[test]
    fn a_part_is_held_where_lle_mode_is_built_and_nothing_is_where_it_is_not() {
        let built = build(|| Ok::<u32, Refused>(7));
        if DSP_LLE {
            assert_eq!(built.as_deref(), Ok(&7));
            assert_eq!(part(3u8).as_deref(), Some(&3));
        } else {
            assert_eq!(built.err(), Some(Refused(NoLle)));
            assert_eq!(size_of::<Option<LlePart<[u64; 64]>>>(), 0, "no part: always None");
        }
    }
}
