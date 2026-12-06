// SPDX-License-Identifier: MPL-2.0

//! [`Limits`]: what an operation may consume. Limits refuse, never truncate
//! silently; a refused node gets an outcome and a `LIM` diagnostic, and the rest of the graph is unaffected.

use crate::Error;

/// The resource limits of an operation, carried by its context ([`OpCtx`](crate::OpCtx)); a session's configuration
/// holds them too, for its budget and the reads made without a context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Format descents (`!` boundaries); views do not count.
    pub max_depth: u32,
    /// Entries per container.
    pub max_entries: u64,
    /// Materialised bytes per node.
    pub node_bytes: u64,
    /// Materialised bytes per session.
    pub session_bytes: u64,
    /// Decoder working set per operation (dictionaries, whole-folder buffers), charged before allocating.
    pub decoder_working_set: u64,
    /// Expansion ratio (output ÷ compressed input) above which a solid stream warns.
    pub expansion_warn: u32,
    /// Expansion ratio above which a solid stream is refused.
    pub expansion_error: u32,
}

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

impl Limits {
    /// The desktop defaults.
    #[must_use]
    pub const fn desktop() -> Self {
        Limits {
            max_depth: 32,
            max_entries: 1_000_000,
            node_bytes: 4 * GIB,
            session_bytes: 16 * GIB,
            decoder_working_set: 2 * GIB,
            expansion_warn: 1_000,
            expansion_error: 10_000,
        }
    }

    /// The web defaults (1 GiB per session, 512 MiB working set, an estimate).
    #[must_use]
    pub const fn web() -> Self {
        Limits {
            session_bytes: GIB,
            decoder_working_set: 512 * MIB,
            ..Limits::desktop()
        }
    }

    /// Refuses a container of `n` entries above [`max_entries`](Limits::max_entries).
    ///
    /// # Errors
    /// [`Error::Limit`] named `max_entries`, the field's name.
    pub fn check_entries(&self, n: u64) -> Result<(), Error> {
        if n > self.max_entries {
            return Err(Error::Limit {
                what: "max_entries",
                limit: self.max_entries,
                needed: n,
            });
        }
        Ok(())
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits::desktop()
    }
}

#[cfg(test)]
mod tests {
    use super::Limits;
    use crate::Error;

    #[test]
    fn defaults() {
        let d = Limits::default();
        assert_eq!(d.max_depth, 32);
        assert_eq!(d.decoder_working_set, 2 << 30);
        assert_eq!(Limits::web().session_bytes, 1 << 30);
        assert_eq!(Limits::web().max_entries, d.max_entries);
    }

    #[test]
    fn entries_above_the_limit_are_refused() {
        let few = Limits {
            max_entries: 3,
            ..Limits::default()
        };
        assert_eq!(few.check_entries(3), Ok(()));
        assert_eq!(
            few.check_entries(4),
            Err(Error::Limit {
                what: "max_entries",
                limit: 3,
                needed: 4
            })
        );
    }
}
