// SPDX-License-Identifier: MPL-2.0

//! The node's outcome (forcing, or only when known), its integrity, its facets, and the forcing snapshot
//! ([`Session::info`]).

use super::*;

impl Session {
    /// The node's outcome (forcing: probes and opens).
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a stale id; I/O errors reading the probe window.
    pub fn outcome(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<Outcome, Error> {
        let slot = self.slot(n)?;
        Ok(match &slot.cells.place {
            Place::Bytes => self.interp(&slot, None, ctx)?.outcome.clone(),
            Place::Given(ns) => ns.container.outcome(),
            Place::Dir(..) | Place::Empty => Outcome::Supported,
        })
    }

    /// The outcome when already known; `None` for a node not yet opened (never probes, never waits).
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a stale id.
    pub fn outcome_if_known(&self, n: NodeId) -> Result<Option<Outcome>, Error> {
        let slot = self.slot(n)?;
        Ok(match &slot.cells.place {
            Place::Bytes => lock(&slot.cells.interp).get(&None).map(|i| i.outcome.clone()),
            Place::Given(ns) => Some(ns.container.outcome()),
            Place::Dir(..) | Place::Empty => Some(Outcome::Supported),
        })
    }

    /// The node's integrity: its entry's checks and its container's.
    ///
    /// # Errors
    /// As [`Session::outcome`].
    pub fn integrity(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<Integrity, Error> {
        let slot = self.slot(n)?;
        let mut checks = slot.cells.entry_checks.clone();
        match &slot.cells.place {
            Place::Bytes => checks.extend(self.interp(&slot, None, ctx)?.checks.iter().cloned()),
            Place::Given(ns) => checks.extend(ns.container.checks().iter().cloned()),
            Place::Dir(..) | Place::Empty => {}
        }
        Ok(Integrity::from_checks(checks, None, false))
    }

    /// What the node offers: its bytes, when it has any, and a tree, when it lists children.
    fn facet_set(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<FacetSet, Error> {
        let slot = self.slot(n)?;
        let mut set = FacetSet::default();
        if slot.node.source.is_some() {
            set = set.with(FacetKind::Bytes);
        }
        let tree = match &slot.cells.place {
            Place::Bytes => self.interp(&slot, None, ctx)?.ns.is_some(),
            Place::Dir(..) | Place::Given(_) => true,
            Place::Empty => false,
        };
        if tree {
            set = set.with(FacetKind::Tree);
        }
        Ok(set)
    }

    /// A forcing snapshot of the node.
    ///
    /// # Errors
    /// As [`Session::outcome`].
    pub fn info(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<NodeInfo, Error> {
        let node = self.node(n)?;
        Ok(NodeInfo {
            format: self.interpretation(n, ctx)?,
            facets: self.facet_set(n, ctx)?,
            outcome: self.outcome(n, ctx)?,
            integrity: self.integrity(n, ctx)?,
            node,
        })
    }
}
