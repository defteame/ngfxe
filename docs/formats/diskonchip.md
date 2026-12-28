<!-- SPDX-License-Identifier: MPL-2.0 -->

# DiskOnChips

A phone whose second processor starts from a DiskOnChip has its contents in one file beside its flash image: `final.nand`
beside a `final.nor`, `upp.nand` in a phone instance's `media` folder, `start.nand` in a replay's folder.

The file is one of two, told apart by its first bytes:

- the file below, which is what ngfxe writes;
- the raw contents: every block of the chip in order, each page of 512 bytes with its 16 spare ones behind it.

A chip has one floor of 2,048 blocks or two. A block is 64 pages, 33,792 bytes.

## The file

Most of a chip is erased (every byte `0xFF`), and a phone changes little of the rest. So the file has the chip as the phone was
made with it, only the blocks that hold something in their data or their spare bytes, and behind it what the phone changed. All
integers are little-endian.

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic `NGFXDISK` |
| 8 | 4 | version: 1 |
| 12 | 4 | the chip's blocks: 2,048 or 4,096 |
| 16 | 4 | `n`, the count of blocks that follow |
| 20 | 33,796 × `n` | the blocks in the chip's order, each its number (`u32`) and its 33,792 bytes |
| 20 + 33,796 × `n` | 8 | FNV-1a-64 of everything before it ([hash folds](hash-folds.md#fnv-1a-64-over-bytes)) |

A file whose first part is cut short, whose hash differs, whose blocks are out of order or that lists an erased one is refused.

That hash is the name of the chip as made. The raw contents have the same one, since it is worked out from the file they would
have. A snapshot holds only the blocks that differ from the chip as made, and that name, so it loads on a phone made with the
same chip and on no other.

## Additions

What the phone changes goes to the file's end. The file may go on with any number of additions, each:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `m`, the count of its blocks |
| 4 | | the blocks that changed, each its number and its bytes as above; a block that is erased now has bit 31 of its number set and no bytes |
| | 8 | FNV-1a-64 of the addition before it, begun from the hash that lies before the addition in the file |

They are laid over the chip in order. The first that is cut short or whose hash differs, and everything after it, is left out: it
is the rest of a write that was cut short, and the chip is as it was before that write. ngfxe adds 16 MiB at most, then writes the
file whole: the chip as made, unchanged, and one addition with every block that differs from it.

`ngfxe-card` reads and writes the file (`src/shared/libs/base/ngfxe-card`, its module `disk`).
