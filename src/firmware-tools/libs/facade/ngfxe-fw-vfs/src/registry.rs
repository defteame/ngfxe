// SPDX-License-Identifier: MPL-2.0

//! The registry: explicit and ordered (no distributed slices), assembled by the facade from each family's `formats()`
//! and `set_formats()`. Candidates rank by confidence, then priority, then registration order. A format whose decoder
//! is compiled out stays registered and opens to `Unsupported{missing_feature}` itself (the 7z reader does); a family
//! compiled out whole registers nothing.

use std::collections::BTreeSet;
use std::fmt;

use ngfxe_fw_core::format::{Candidate, Format, Probe, SetFormat};
use ngfxe_fw_core::{Error, FormatId};

/// The registered handlers, in registration order.
pub struct Registry {
    formats: Vec<Box<dyn Format>>,
    sets: Vec<Box<dyn SetFormat>>,
}

impl fmt::Debug for Registry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registry")
            .field("formats", &self.formats.iter().map(|x| x.id()).collect::<Vec<_>>())
            .field("sets", &self.sets.iter().map(|x| x.id()).collect::<Vec<_>>())
            .finish()
    }
}

/// A probe result with its ranking keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    /// The candidate.
    pub candidate: Candidate,
    /// The format's priority.
    pub priority: i16,
    /// The format's registration index.
    pub order: usize,
}

/// Builds a [`Registry`].
#[derive(Default)]
pub struct RegistryBuilder {
    formats: Vec<Box<dyn Format>>,
    sets: Vec<Box<dyn SetFormat>>,
}

impl fmt::Debug for RegistryBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistryBuilder")
            .field("formats", &self.formats.len())
            .finish_non_exhaustive()
    }
}

impl RegistryBuilder {
    /// Adds formats, in order.
    #[must_use]
    pub fn with(mut self, formats: Vec<Box<dyn Format>>) -> Self {
        self.formats.extend(formats);
        self
    }

    /// Adds set formats, in order.
    #[must_use]
    pub fn with_sets(mut self, sets: Vec<Box<dyn SetFormat>>) -> Self {
        self.sets.extend(sets);
        self
    }

    /// The registry.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] when a format or set format id is registered twice.
    pub fn build(self) -> Result<Registry, Error> {
        let mut seen = BTreeSet::new();
        let ids = self
            .formats
            .iter()
            .map(|f| f.id())
            .chain(self.sets.iter().map(|s| s.id()));
        for id in ids {
            if !seen.insert(id) {
                return Err(Error::InvalidArg {
                    what: "a handler id registered twice",
                });
            }
        }
        Ok(Registry {
            formats: self.formats,
            sets: self.sets,
        })
    }
}

impl Registry {
    /// A builder.
    #[must_use]
    pub fn builder() -> RegistryBuilder {
        RegistryBuilder::default()
    }

    /// The registered format ids, in order.
    #[must_use]
    pub fn format_ids(&self) -> Vec<FormatId> {
        self.formats.iter().map(|f| f.id()).collect()
    }

    /// The format registered as `id`.
    #[must_use]
    pub fn format(&self, id: FormatId) -> Option<&dyn Format> {
        self.formats.iter().find(|f| f.id() == id).map(AsRef::as_ref)
    }

    /// The format whose id reads `id`.
    #[must_use]
    pub fn format_named(&self, id: &str) -> Option<&dyn Format> {
        self.formats.iter().find(|f| f.id().as_str() == id).map(AsRef::as_ref)
    }

    pub(crate) fn sets(&self) -> &[Box<dyn SetFormat>] {
        &self.sets
    }

    /// Runs every format's probe and ranks the candidates: confidence descending, then priority descending, then
    /// registration order.
    #[must_use]
    pub fn probe(&self, p: &Probe<'_>) -> Vec<Ranked> {
        let mut out = Vec::new();
        for (order, f) in self.formats.iter().enumerate() {
            let mut cands = Vec::new();
            f.probe(p, &mut cands);
            out.extend(cands.into_iter().map(|candidate| Ranked {
                candidate,
                priority: f.priority(),
                order,
            }));
        }
        rank(&mut out);
        out
    }

    /// Runs one format's probe (a forced candidate).
    #[must_use]
    pub fn probe_one(&self, id: FormatId, p: &Probe<'_>) -> Option<Ranked> {
        let (order, f) = self.formats.iter().enumerate().find(|(_, f)| f.id() == id)?;
        let mut cands = Vec::new();
        f.probe(p, &mut cands);
        let mut ranked: Vec<Ranked> = cands
            .into_iter()
            .map(|candidate| Ranked {
                candidate,
                priority: f.priority(),
                order,
            })
            .collect();
        rank(&mut ranked);
        ranked.into_iter().next()
    }
}

/// Sorts by confidence descending, priority descending, registration order ascending.
pub fn rank(c: &mut [Ranked]) {
    c.sort_by(|a, b| {
        b.candidate
            .confidence
            .cmp(&a.candidate.confidence)
            .then(b.priority.cmp(&a.priority))
            .then(a.order.cmp(&b.order))
    });
}
