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

## The volumes on it

The chip's own software lays volumes over the blocks, so that no block wears out before the others. ngfxe reads two of them
as the phone sees them: the one with the images its second processor starts, and the drive the phone keeps its files on. The
rules below were read off chips that the flash loaders of the 9500 and the 7710 laid from their packages.

A unit is two blocks, one of each plane: block 2`u` and 2`u` + 1 of unit `u`. It has 128 cells of 512 bytes. Cell `n` is page
`n` / 2 of the first block where `n` is even, of the second where it is odd. Beside a cell stand, in its spare bytes:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | bits 0 to 6: the sector the cell holds, counted in the unit |
| 1 | 1 | `0xB8`: the cell is in use |
| 2 | 2 | in cell 0 alone: the number of the unit in its volume |
| 4 | 2 | in cell 0 alone: the unit it goes on from, counted from the volume's first, or `0xFFFF` |

A sector that is written again goes to the unit's next free cells, and when there are none, to a unit that goes on from this
one. So a sector is in the newest unit of its number that holds it, in the last such cell. One that no cell holds was never
written, and the phone reads it as zeros.

One unit of each floor starts with `CNAND` and a zero byte. Its first cell names up to two volumes, in the rows at `0x3C` and
`0x74`:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | the volume's units on this floor, 0 where the row is blank |
| 0x14 | 4 | its first unit, counted over the chip; 0 where it began on the floor before |
| 0x18 | 4 | its last unit; 0 where it goes on on the next floor |

The phone's drive is the volume that begins with a boot sector: a FAT volume without a partition table. A phone makes it at its
first start. `ngfxe-card` reads the volumes (its module `volumes`), and never writes them.

## The images a phone starts from

The other volume begins with a directory of 1 KiB, and has a second copy of it 16 KiB on:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `0x12345678` |
| 4 | 4 | the sum of the directory from offset 8 to its end |
| 0x0C | 4 | the directory's length |
| 0x28 | 4 | the count of its rows |
| 0x34 | 0x28 × rows | the rows, one for each image |

A row:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | the image's id |
| 4 | 4 | its place in the volume |
| 8 | 4 | its sectors |
| 0x0C | 4 | its length |
| 0x10 | 4 | the sum of its bytes |
| 0x14 | | its name |

The sums are Adler-32s that begin at 0, not at 1. `ngfxe-card` reads the directory (its module `images`).

The phone's drive Z: is made of four of the images, which `ngfxe-fw-media` lays over each other as the phone does:

| Id | Image |
|---|---|
| 2 | the core ROM, packed |
| 3 | the extension ROM, packed, of the phone's first language; one for another language has id 0x21 or a later one. Its folders name the files of both ROMs |
| 5 | the core's ROFS, which lies as it is |
| 6 | the ROFx with the files of all its languages, which lies as it is. Its folders name the files of the ROFS too. The 7710 has none |

The files of the ROMs and those of the ROFS are one tree: a folder can have files of both.
