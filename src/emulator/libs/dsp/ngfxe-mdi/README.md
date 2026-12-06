<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-mdi

The MDI mailbox's codec and the DSP programs' message vocabulary: the window's geometry from the DSP program's
layout, the ring and the record layer, the transcript, its file and the tap; the resources and message ids, and DSPMIF's
control words. Layer `wire`, `no_std`, pure: everything takes the backing store as a buffer, so a test runs it on a
plain array.

The rings keep the mailbox's three rules [C]: a producer advances only its own cursor, a record may straddle the
wrap, and one slot of each ring stays free. The transcript is written from the API RAM whatever is behind the mailbox;
its file is what `--mdi-transcript` writes and `--dsp replay:FILE` reads.

None of it is snapshot state: the window's counters are the `mdi` section's, in `ngfxe-ip-upp`.

Design: [the MDI boundary](../../../../../docs/architecture/processors-and-dsp.md#the-mdi-boundary).
