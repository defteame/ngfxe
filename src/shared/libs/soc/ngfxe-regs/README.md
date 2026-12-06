<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-regs

The SoCs' register maps both tracks read: the UPP8M's 22 MMIO blocks (`upp8m::BLOCKS`: base, size, name), as the
firmware's own access-control table states them [C:fw]. A `no_std` library of the `soc-leaf` layer with no dependency,
below the node crates and the tools: the UPP node decodes its blocks from it, and the DSP analysis (`ngfxe-fw-analyze`)
and the A/B (`ngfxe-parity`) name with it the block an access goes to. A map that only one track reads stays with
that track.
