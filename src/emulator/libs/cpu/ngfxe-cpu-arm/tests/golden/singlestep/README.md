<!-- SPDX-License-Identifier: MPL-2.0 -->

# SingleStepTests: the recorded results

What the ARM cores do on [SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI) (MIT; 45 files of
50,000 vectors). The reference leg is mGBA's own ARM7TDMI core, its C code built little-endian, recorded [C:run].
`tests/singlestep.rs` holds `mgba::Arm7tdmi` to it (the same per-file results, the same failing vectors with the same
first mismatch) and the architecture core (`Arm`) to its own recorded results. No file here holds a vector's contents.

| File | What |
|---|---|
| `ref-leg-files.tsv` | one row per data file: excluded or not, the vectors run and failed at both tiers, the `r15` values normalised |
| `ref-leg-90k-failing.tsv` | the 5,279 failing vectors of the 90 k tier: `file`, `index` (0-based), `reason` |
| `MANIFEST.tsv` | the size, lines and SHA-256 of the files kept outside git |
| `arch-files.tsv` | the architecture core's results, one row per data file, at 90 k and at 2.25 M |
| `arch-digests.tsv` | the SHA-256 of the architecture core's failing vectors at each tier |

Kept outside git and pinned by `MANIFEST.tsv`: the reference leg's raw dumps (`file index opcode reason got want`,
which hold vectors' contents) and logs, and the 2.25 M tier's failing vectors (`ref-leg-full-failing.tsv`, read from
the cache's `golden/singlestep/` folder; without it the long tier compares the counts and the dump's digest).

`reason` is the first mismatch: `gpr` (r0–r14 of the active bank), `r15`, `cpsr`, `spsr`, `banked` (an inactive bank
or an SPSR the mode does not own), or a data transaction's `txn-kind`, `txn-addr`, `txn-data`, `txn-short` or
`txn-left`. Fetches and cycles are not compared, as the suite's own caveats advise.

## The result

| Tier | Vectors | Failed | Files that pass |
|---|---|---|---|
| 90 k (the first 2,000 of each file) | 90,000 | 5,279 | 31 of 45 |
| 2.25 M (all 50,000 of each file) | 2,250,000 | 130,867 | 31 of 45 |

Every failure is in one of 14 excluded files; the 31 others pass at both tiers, and the 90 k failures are exactly the
2.25 M ones with `index` below 2,000 [C:run].

## The architecture core

The architecture core fetches each instruction as it executes it. Every vector it fails that the reference leg passes
is one of its three differences from the mGBA core, each an UNPREDICTABLE form where it follows the architecture rather
than the ARM7TDMI's pipeline [C:run] (vectors at 90 k / 2.25 M):

| Difference | Vectors |
|---|---|
| `MRS` to r15: a branch to the PSR's value (mGBA writes r15 without a refill) | 51 / 1,290 |
| `MSR` to the CPSR's control field changing T: the next instruction in the new state | 7 / 306 |
| `MULS`/`MLAS` leave C as it was (ARMv5's rule; the ARM7TDMI's multiplier leaves its own) | 130 / 3,824 |

It passes 1,185 / 28,955 of the reference leg's failing vectors: mGBA's quirks it does not have. The TI925T variant
runs every vector the same except the coprocessor file's `p15` ones, which its CP15 answers.
