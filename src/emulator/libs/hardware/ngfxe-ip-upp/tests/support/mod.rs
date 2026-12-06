// SPDX-License-Identifier: MPL-2.0

//! What this crate's device tests share: the bench every block is driven on.

use ngfxe_device_bench::Bench;
use ngfxe_ip_upp::clock;

/// A bench named `name` whose accesses happen at the context's `now`, in node ticks of [`clock::MASTER_PER_TICK`]
/// master ticks, as `clock::time` times an access on the UPP node.
pub(crate) fn bench(name: &'static str) -> Bench {
    Bench::new(name).ticks(clock::MASTER_PER_TICK)
}
