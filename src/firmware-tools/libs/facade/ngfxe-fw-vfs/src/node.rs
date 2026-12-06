// SPDX-License-Identifier: MPL-2.0

//! Nodes: the immutable record a session hands out, its kind and its origin.

use std::ops::Range;
use std::sync::Arc;

use ngfxe_fw_core::entry::Name;
use ngfxe_fw_core::format::Candidate;
use ngfxe_fw_core::{CodecId, FacetSet, Integrity, NodeId, Outcome, Privacy, Source, XformId};

use crate::path::NodePath;

/// What created a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// An opened source.
    Root,
    /// A container's entry (a file or a directory).
    Entry,
    /// A synthetic child: a container view or a set view.
    View,
    /// Another entry's bytes under another name.
    Alias,
}

/// Where a node's bytes come from, relative to the node whose bytes contain them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A root: the name it was opened under (private: a host path is shown locally, never exported).
    Root {
        /// The host name.
        host: Box<str>,
    },
    /// Byte-mappable 1:1 at `offset` of `parent`'s bytes.
    Window {
        /// The node whose bytes contain this node's.
        parent: NodeId,
        /// The offset in them.
        offset: u64,
    },
    /// Decoded from `input` of `parent`'s bytes (not byte-mappable).
    Decoded {
        /// The node whose bytes were decoded.
        parent: NodeId,
        /// The codec.
        codec: CodecId,
        /// The compressed range.
        input: Range<u64>,
    },
    /// `parent`'s bytes transformed, at the same offsets.
    Transformed {
        /// The node transformed.
        parent: NodeId,
        /// The transform.
        xform: XformId,
    },
    /// Assembled from parts: `(part node, part range, offset in this node)`.
    Assembled {
        /// The parts.
        parts: Vec<(NodeId, Range<u64>, u64)>,
    },
    /// The same bytes as `target`.
    Alias {
        /// The node aliased.
        target: NodeId,
    },
    /// No bytes of its own (a directory, a set view).
    None,
}

/// A node's immutable record: shareable and readable without locks. Lazily computed state (interpretation,
/// outcome, integrity, children) is behind the session's forcing accessors.
#[derive(Clone)]
pub struct Node {
    /// Session-scoped, monotonic, never reused.
    pub id: NodeId,
    /// The node it is listed under.
    pub parent: Option<NodeId>,
    /// What created it.
    pub kind: NodeKind,
    /// Its name (raw bytes kept exactly).
    pub name: Name,
    /// Its bytes; `None` for directories and set views.
    pub source: Option<Source>,
    /// Where its bytes come from.
    pub origin: Origin,
    /// Its class from provenance, fixed at creation: private for a root; a child's is its container's, or its entry's
    /// own where that is higher. Nothing raises it later.
    pub privacy: Privacy,
    /// Its canonical path.
    pub path: NodePath,
    /// Format descents from its root.
    pub depth: u32,
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("len", &self.source.as_ref().map(|s| s.len()))
            .field("privacy", &self.privacy)
            .finish_non_exhaustive()
    }
}

/// A forcing snapshot of a node.
#[derive(Clone, Debug)]
pub struct NodeInfo {
    /// The record.
    pub node: Arc<Node>,
    /// The chosen interpretation.
    pub format: Option<Candidate>,
    /// What it can offer.
    pub facets: FacetSet,
    /// Its outcome.
    pub outcome: Outcome,
    /// Its integrity.
    pub integrity: Integrity,
}

/// One page of a node's children: views first, then entries in container order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildPage {
    /// Children in total.
    pub total: u64,
    /// The first child's position.
    pub offset: u64,
    /// The page.
    pub ids: Arc<[NodeId]>,
}
