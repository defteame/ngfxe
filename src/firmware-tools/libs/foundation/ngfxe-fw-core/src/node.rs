// SPDX-License-Identifier: MPL-2.0

//! Node identities: [`NodeId`], session-scoped.

use core::fmt;

/// A node of a session: monotonic, never reused; only `NodePath`s persist or cross a worker boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u64);

impl NodeId {
    /// The invalid id; in a [`Span`](crate::Span) written by node-free code it means "the reporting node", which the
    /// VFS rewrites when it collects the value (see the crate docs).
    pub const SELF: NodeId = NodeId(0);

    /// Whether this is [`NodeId::SELF`] (the invalid id).
    #[must_use]
    pub const fn is_self(self) -> bool {
        self.0 == 0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}
