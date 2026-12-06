// SPDX-License-Identifier: MPL-2.0

//! Facets: the typed capabilities a node offers.
//!
//! [`FacetKind`] is the fixed coarse set views dispatch on, and a node's [`FacetSet`] is a bitset over it: what a node
//! offers, which the VFS states and a container's views declare.

/// The coarse facet kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum FacetKind {
    /// Every node: its bytes.
    Bytes = 0,
    /// Containers, directories, set views: children.
    Tree = 1,
    /// Phoenix, IFX, ROM sets, dies: an address space.
    AddressSpace = 2,
}

/// Lists every [`FacetKind`] variant into `$m!` (the facade's list of every facet is made from it); its completeness
/// is proven below.
#[macro_export]
macro_rules! facet_kind_variants {
    ($m:ident) => {
        $m! { Bytes, Tree, AddressSpace }
    };
}

macro_rules! check_facet_kind_list {
    ($($v:ident),*) => {
        #[allow(dead_code)]
        fn _facet_kind_list_is_complete(k: FacetKind) {
            match k { $(FacetKind::$v => {}),* }
        }
    };
}
facet_kind_variants!(check_facet_kind_list);

/// A set of [`FacetKind`]s: what a node *can* offer once opened, without computing any facet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FacetSet(u16);

impl FacetSet {
    /// No facet.
    pub const EMPTY: FacetSet = FacetSet(0);

    /// The set with `kind` added.
    #[must_use]
    pub const fn with(self, kind: FacetKind) -> FacetSet {
        FacetSet(self.0 | (1 << kind as u8))
    }

    /// The union.
    #[must_use]
    pub const fn union(self, other: FacetSet) -> FacetSet {
        FacetSet(self.0 | other.0)
    }

    /// Whether `kind` is in the set.
    #[must_use]
    pub const fn contains(self, kind: FacetKind) -> bool {
        self.0 & (1 << kind as u8) != 0
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The raw bits.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }
}

impl FromIterator<FacetKind> for FacetSet {
    fn from_iter<I: IntoIterator<Item = FacetKind>>(iter: I) -> Self {
        iter.into_iter().fold(FacetSet::EMPTY, FacetSet::with)
    }
}

#[cfg(test)]
mod tests {
    use super::{FacetKind, FacetSet};

    #[test]
    fn sets() {
        let s: FacetSet = [FacetKind::Bytes, FacetKind::Tree].into_iter().collect();
        assert!(s.contains(FacetKind::Tree));
        assert!(!s.contains(FacetKind::AddressSpace));
        assert!(s.with(FacetKind::AddressSpace).contains(FacetKind::AddressSpace));
        assert!(FacetSet::EMPTY.is_empty());
    }
}
