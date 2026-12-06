// SPDX-License-Identifier: MPL-2.0

//! Naming an address: which device a DR4T record's access went to.
//!
//! [`Regions::upp8m`] is the UPP8M's 22 register blocks — `ngfxe-regs`' `upp8m::BLOCKS`, the rows the node decodes —
//! and the windows the runner maps around them: the trace window the node's (`ngfxe-node-upp`'s
//! `devs::OSMO_TRACE_WINDOW`), the others the node's build's literals, which it exports nowhere, here by the names the
//! A/B prints. That is enough to name every MMIO access of the UPP boards' machines \[C\], and every build the A/B runs
//! is a UPP board's (`tests/scenarios/builds.toml`); a TIKU board's trace would be named by its own node's map
//! (`ngfxe-node-tiku`'s `map::BLOCKS`), which no A/B run takes.

use ngfxe_node_upp::devs::OSMO_TRACE_WINDOW;
use ngfxe_regs::upp8m;

/// One named window.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Region {
    /// Its first address.
    base: u32,
    /// Its size in bytes.
    size: u32,
    /// Its name.
    name: &'static str,
}

impl Region {
    fn contains(&self, addr: u32) -> bool {
        addr.wrapping_sub(self.base) < self.size
    }
}

/// A table of named windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Regions {
    regions: Vec<Region>,
}

/// The runner's windows around the blocks: the NOR die and its raw alias (the die's size at most 64 MiB), the OSMO
/// trace window, the MDI API window, the two small RAM windows, the SRAM.
const RUNNER_WINDOWS: [(u32, u32, &str); 7] = [
    (0x0100_0000, 0x0400_0000, "nor"),
    (0x0900_0000, 0x0400_0000, "flash-alias"),
    (OSMO_TRACE_WINDOW.0, OSMO_TRACE_WINDOW.1, "osmo"),
    (0x0500_0000, 0x0000_0400, "mdi-win"),
    (0x0510_0000, 0x0000_1000, "w-05100000"),
    (0x0700_0000, 0x0000_2000, "w-07000000"),
    (0x0300_0000, 0x0010_0004, "sram"),
];

impl Regions {
    /// The UPP8M table: the blocks, then the runner's windows.
    #[must_use]
    pub(crate) fn upp8m() -> Regions {
        Regions {
            regions: upp8m::BLOCKS
                .iter()
                .chain(RUNNER_WINDOWS.iter())
                .map(|&(base, size, name)| Region { base, size, name })
                .collect(),
        }
    }

    /// The smallest window holding `addr`.
    #[must_use]
    pub(crate) fn name(&self, addr: u32) -> Option<&str> {
        self.regions
            .iter()
            .filter(|r| r.contains(addr))
            .min_by_key(|r| r.size)
            .map(|r| r.name)
    }
}

#[cfg(test)]
mod tests {
    use super::Regions;

    #[test]
    fn names_the_blocks() {
        let r = Regions::upp8m();
        assert_eq!(r.name(0x0601_0112), Some("CTSI"));
        assert_eq!(r.name(0x0601_012E), None, "one past the CTSI's window");
        assert_eq!(r.name(0x0610_0010), Some("BRAIN"));
        assert_eq!(r.name(0x0100_0100), Some("nor"));
        assert_eq!(r.name(0x0400_0010), Some("osmo"));
        assert_eq!(r.name(0x0000_0000), None);
    }
}
