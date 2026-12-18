<!-- SPDX-License-Identifier: MPL-2.0 -->

# Memory cards

A phone's memory card is one file beside its flash image: `upp.mmc` in a phone instance's `media` folder, `final.mmc`
beside a `final.nor`, `start.mmc` in a replay's folder. A phone with no such file has no card in. The
[6230](../reference/phones.md) has a slot; the file is ignored for a phone that has none.

The file is one of two, told apart by its first bytes:

- the card's file below, which is what ngfxe writes;
- a raw image: every sector of the card in order, as a card reader and `dd` make one. One of a size that no card has is made
  larger by empty sectors.

A card has whole sectors of 512 bytes, 1 MiB to 1 GiB of them.

## The card's file

A card is mostly empty, so its file has only the pieces of 4,096 bytes that are not all zero. All integers are
little-endian.

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic `NGFXCARD` |
| 8 | 4 | version: 1 |
| 12 | 4 | the card's sectors |
| 16 | 4 | `n`, the count of pieces |
| 20 | 4 | the password's length in bytes, 0 for none, 16 at most |
| 24 | 16 | the password, zeros after it |
| 40 | 4,100 × `n` | the pieces in the card's order, each its number (`u32`, its place on the card divided by 4,096) and its 4,096 bytes |
| 40 + 4,100 × `n` | 8 | FNV-1a-64 of everything before it ([hash folds](hash-folds.md#fnv-1a-64-over-bytes)) |

A file that is cut short before that, whose hash differs or whose pieces are out of order is refused: the phone starts with no card
in, and the file is moved aside, not deleted.

## Additions

While a phone runs, what it changes on the card goes to the file's end, so that a full card is not written again for one photo.
The file may go on with any number of additions, each:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `m`, the count of its pieces |
| 4 | 4 | the password's length, as above |
| 8 | 16 | the password |
| 24 | 4,100 × `m` | the pieces that changed, each as above; here one may be all zero |
| 24 + 4,100 × `m` | 8 | FNV-1a-64 of the addition before it, begun from the hash that lies before the addition in the file |

They are laid over the card in order. The first that is cut short or whose hash differs, and everything after it, is left out: it
is the rest of a write that was cut short, and the card is as it was before that write. ngfxe adds 4 MiB at most, then writes the
file whole. On the desktop an addition changes with the rest of the phone's kept state, all of it or none; in a browser it follows
the state's record.

The password is the one a phone sets for the card in its menu. The card itself asks the phone for it. It keeps nobody from
reading the file, and a raw image has none.

`ngfxe-card` reads and writes the file (`src/shared/libs/base/ngfxe-card`).
