<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-lffs

The log-structured drive a Series 60 phone keeps its `C:` on, in 64 KiB blocks of NOR flash (the 7610's and the 6600's).
Nothing is rewritten in place: a new entry is appended to the block being filled, the old one's state bits are cleared, and a
block of old entries is copied without them into the spare block and erased. A `fw-formats` library (`no_std`, bounded:
hostile bytes give a `Fault`, never a panic).

`find` tells where a drive lies in a flash image. `Drive::open` reads it whole or says why not (`Fault`): each block's
checksum, each block number once, each entry's checksums and state, each file's record and all its bytes. A drive taken while
the phone moved a block, or a damaged one, is never read in part. One write under way at the drive's newest place is no
fault: it is left out, and its file says so (`Node::writing`). An entry that no file here needs can be lost too, and then the
phone does not start: the files are given, and `Drive::damaged` says so.

The format is measured, not documented: on the two phones' own drives as the emulator keeps them, some 200 different ones,
among them drives in the middle of a file being copied, after hundreds of clean-ups, and after a write that was cut off. Each
file a phone had copied came out byte for byte.
