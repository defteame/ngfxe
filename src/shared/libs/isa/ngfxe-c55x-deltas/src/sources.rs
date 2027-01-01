// SPDX-License-Identifier: MPL-2.0

//! The sources the rows cite. TI's documents are read, never committed: each is pinned by the URL and
//! the SHA-256 of the copy read; a different copy is a different document until compared. The earlier editions the
//! register's search found are pinned the same way, with what they could and could not show.

use crate::Source;

/// Every source a row may cite.
pub const SOURCES: &[Source] = &[
    Source {
        id: "SPRU371F",
        title: "TMS320C55x DSP CPU Reference Guide, revision F (Feb 2004)",
        at: "https://www.ti.com/lit/ug/spru371f/spru371f.pdf",
        sha256: "43a9461ba20be87cb4ce212e633fb78b892ff2f02131820581777e198d88f40a",
        note: "the revision-2 CPU: registers, status bits (section 2.10), the protected aliases, pipeline, interrupts",
    },
    Source {
        id: "SPRU374G",
        title: "TMS320C55x DSP Mnemonic Instruction Set Reference Guide, revision G (Oct 2002)",
        at: "https://www.ti.com/lit/ug/spru374g/spru374g.pdf",
        sha256: "68d02c16f6dccbe51aadf3aa1a72d6ae7ba4cf6cdb9238d8a7506dba76500445",
        note: "Table 6-1 (393 opcode rows), Table 6-2, chapter 5's per-instruction opcodes, section 2 (parallelism, \
               soft-dual), section 3.2 (k23)",
    },
    Source {
        id: "SPRU375G",
        title: "TMS320C55x DSP Algebraic Instruction Set Reference Guide, revision G (Oct 2002)",
        at: "https://www.ti.com/lit/ug/spru375g/spru375g.pdf",
        sha256: "07e4dac7a703c1f63158c81e2112d13491eb2fcaa07aa39da7d4ce1847190b33", // not-a-model-name: a document hash
        note: "its own Table 6-1: the same opcodes, a second reading of every row's fixed bits",
    },
    Source {
        id: "SPRU376A",
        title: "TMS320C55x DSP Programmer's Guide, revision A",
        at: "https://www.ti.com/lit/ug/spru376a/spru376a.pdf",
        sha256: "2f302a593d73f77c680831b9296c5f52f03f7d31de730f6d615e631d3b1db513",
        note: "programming rules, pipeline cases",
    },
    Source {
        id: "SPRU376",
        title: "TMS320C55x DSP Programmer's Guide, preliminary draft (April 2000)",
        at: "https://web.archive.org/web/20240601122842/https://perso.esiee.fr/~baudoing/CD/DocsTi/pdf/spru376.pdf",
        sha256: "bb9f929b1471be102cc3708d5c2c8f15d7440d6630d640ec64d2097e71d943f4",
        note: "a delta source: Table 4-2 names a soft-dual encoding and its rules (dual-AR operands, a pair of at most \
               six bytes) without giving its opcode; a second archived copy (www-s.ti.com, captured 2000-08-15, \
               SHA-256 c055027c0e4ab2114e803a27dfca51e2edee91990ddc012db9b99b33a3883c00) holds the same text",
    },
    Source {
        id: "SPRU371C",
        title: "TMS320C55x DSP CPU Reference Guide, preliminary draft revision C (May 2000)",
        at: "https://web.archive.org/web/20000815071303id_/http://www-s.ti.com:80/sc/psheets/spru371c/spru371c.pdf",
        sha256: "bd3a0d4fa738663d60fb26e89933cefaed83ab1c644dc3ab4e03f0ff755ef165",
        note: "the earliest CPU guide the register's search found: it already describes the revision-2 model \
               (XAR0-XAR7, XDP, BSAxx, INTM at ST1_55 bit 11), so no public edition documents the Lead3's MDP model",
    },
    Source {
        id: "SPRU374C",
        title: "TMS320C55x DSP Mnemonic Instruction Set Reference Guide, revision C (captured 2000-08-15)",
        at: "https://web.archive.org/web/20000815071332id_/http://www-s.ti.com:80/sc/psheets/spru374c/spru374c.pdf",
        sha256: "a62e0e2d68b6befc41a6ebdd34ca242fd453225c1fdbaef48bc1b2a87533609d",
        note: "the only earlier edition of the opcode guide the archive holds; the capture stops at 1 MiB and no page \
               of it can be read, so it contributes nothing yet (SPRU375C, captured the same day, likewise: \
               3b20f74451d7c486e4d8711ca5dd00a9eac2e8e8b38418366e55bdb4bd752a85)",
    },
    Source {
        id: "SWPU067E",
        title: "C55x v3.x CPU Mnemonic Instruction Set Reference Guide, revision E (June 2009)",
        at: "https://www.ti.com/lit/ug/swpu067e/swpu067e.pdf",
        sha256: "553ab2b3ec723cbaa4e1e383fcde81832088f8d70d5ae165d8795164eb57d524",
        note: "the instructions of revision 3, a later core than any here: its Table 6-1 shows which bits SPRU374G \
               reserves were given a meaning since; no row is read by it",
    },
    Source {
        id: "SPRS076O",
        title: "TMS320VC5510/5510A Fixed-Point Digital Signal Processors data manual, revision O (Sep 2007)", // not-a-model-name: a TI chip number
        at: "https://www.ti.com/lit/gpn/TMS320VC5510A", // not-a-model-name: a TI chip number
        sha256: "1d8caa4e6dca4faa7cbd84bbb1429eb2eafb92a07b682b300cf131a413e62aff",
        note: "a delta source: Table 3-9's VC5510/5510A column names MMR 0x2C MDP05, 0x2D MDP67 and 0x37 BIOS", // not-a-model-name: a TI chip number
    },
    Source {
        id: "SPRZ008O",
        title: "TMS320VC5510/5510A silicon errata, revision O", // not-a-model-name: a TI chip number
        at: "https://www.ti.com/lit/er/sprz008/sprz008.pdf",
        sha256: "f6e8f92a4ef87d474bdd41192170d2cd894fc2117d7ba02f1737e41668fdde9d",
        note: "no earlier edition is in the web archive's index (searched for the register); none of its items names a \
               Lead3 delta",
    },
    Source {
        id: "SPRU599D",
        title: "TMS320C55x Instruction Set Simulator Technical Reference, revision D (April 2005)",
        at: "https://www.ti.com/lit/ug/spru599d/spru599d.pdf",
        sha256: "c58808c24be5d601571a198705f8cdb799128a1f2d7a217a0f445ecd1d1a31b7",
        note: "TI's simulators model CPU revisions 2.2 and 3.0 only",
    },
    Source {
        id: "US6658578",
        title: "TI patent US 6,658,578 (priority 1998-10-06)",
        at: "https://patents.google.com/patent/US6658578B1",
        sha256: "",
        note: "a facts-only source: three 7-bit main data page pointers MDP, MDP05, MDP67 select one of 128 pages; \
               Table 22's ST1 layout, whose mode order (SATD, M40, FRCT, RDM, SMUL, SATA from bit 1) the register \
               takes as its [S] reading of ST1_55 bits 1-6 (L3-ST1-LAYOUT); FIG. 47 and section 5.7 (Tables 39, \
               43-47), the soft-dual encoding and its address generation, read from the published PDF's drawing sheet \
               30 (L3-SD-FAMILY); section 6 and Table 60, which interrupt a dual access to the MMR bank raises \
               (L3-SD-YMEM-MMR)",
    },
    Source {
        id: "US6363470",
        title: "TI patent US 6,363,470",
        at: "https://patents.google.com/patent/US6363470B1",
        sha256: "",
        note: "a facts-only source: Table 1 gives each pointer its circular bit, data page pointer, buffer offset and \
               size: AR0-AR5 ST2[0-5] and MDP05, AR6-AR7 ST2[6-7] and MDP67, CDP ST2[8] and MDP; BOF01, BOF23, BOF45, \
               BOF67, BOFC; BK03 (AR0-AR3), BK47 (AR4-AR7), BKC",
    },
    Source {
        id: "SPRU098",
        title: "TMS320C55x Hardware Extensions for Image/Video Applications Programmer's Reference, preliminary (Feb \
                2002)",
        at: "https://www.ti.com/lit/pdf/spru098",
        sha256: "485a92437f4afc7989ae47f8c534e8dd2ed645ef429396eb8a9986f4be6bc491",
        note: "the copr() instructions of the DCT/IDCT, motion estimation and pixel interpolation extensions: their \
               algebraic syntax, each extension's 8-bit codes and their order, and its macros' source (appendix A); \
               no opcode, and no extension's arithmetic beyond its formulas",
    },
    Source {
        id: "SPRS197D",
        title: "OMAP5910 dual-core processor data manual",
        at: "https://www.ti.com/lit/pdf/sprs197",
        sha256: "d4170f323ba34a3c86fd979a7c611032a99bb72228a43c38e5262ed23aa7ff00",
        note: "the chip a revision-2 core sits in here, by its name on the open market: which hardware extensions its \
               C55x has (3.13)",
    },
    Source {
        id: "EP0992895A1",
        title: "TI patent application EP 0 992 895 A1 (hardware accelerators for a DSP)",
        at: "https://patents.google.com/patent/EP0992895A1",
        sha256: "",
        note: "a facts-only source, read as the page's text (the PDF was refused): three copr() encodings, a 16-bit \
               copr(k6), an 8-bit qualifier copr() and a 24-bit Smem/Lmem = ACx, copr(); the 8-bit code formed from \
               four 2-bit fields of the qualified instruction (the bit map garbled in the text); a code an extension \
               does not take executes as a no-operation",
    },
    Source {
        id: "US6930689B1",
        title: "TI patent US 6,930,689 (hardware extensions for image and video processing)",
        at: "https://patents.google.com/patent/US6930689B1",
        sha256: "",
        note: "a facts-only source: the DCT/IDCT's 18-bit coefficients 1/(2cos(k pi/32)), 18 x 18-bit multiplies on a \
               28-bit datapath with rounding adders; the motion estimation's error recurrence over 8-bit pixels with \
               16-bit errors, three operators pipelined by the distance; the pixel interpolation's half-pel sums with \
               the +1/2 LSB rounding",
    },
    Source {
        id: "IDA65",
        title: "Hex-Rays IDA 6.5 release notes",
        at: "https://hex-rays.com/products/ida/news/6_5/",
        sha256: "",
        note: "a facts-only source: the C55x module decodes instructions that access the deprecated registers MDP05 \
               and MDP67",
    },
    Source {
        id: "dsp-seams",
        title: "full DSP emulation: what it needs and the seams to reserve (the Lead3 deltas, the port map, the opcode map)",
        at: "survey:dsp",
        sha256: "",
        note: "the Lead3 deltas, the port map and the opcode map, as corrected by the rows here",
    },
    Source {
        id: "isa-review",
        title: "the Lead3's instruction set read against TI's documents: the status registers, conformance, numbers and \
                clean room",
        at: "survey:dsp",
        sha256: "",
        note: "the status registers, the 2024 analysis, the extended-register rows, MDP05 and MDP67, the delta inventory, \
               v27's stubs",
    },
    Source {
        id: "dsp-census",
        title: "the Lead3 DSP images of the six builds: facts, descent, census",
        at: "survey:dsp",
        sha256: "",
        note: "the reconciliation with the 2024 analysis, the four facts of the instruction stream, the census, the MDI",
    },
    Source {
        id: "reference-log",
        title: "the N-version reference of the Lead3 core: the conformance log",
        at: "survey:dsp",
        sha256: "",
        note: "US 6,658,578's status layout read against the firmware's use of each bit (the reference's reading of \
               the patent); the conflicts between the sources",
    },
    Source {
        id: "bare-boot",
        title: "the Lead3 boots alone: the bare boot, its ISRs, LSD1 and the trace replay",
        at: "survey:dsp",
        sha256: "",
        note: "vectors 10 and 9 return home only if no write of SP but the stack operations moves SSP (AADD K8, SP \
               moves SP alone)",
    },
    Source {
        id: "gprs-run",
        title: "GPRS through the DSP's own code: the PDCH, DSP_GPRS and the attach",
        at: "survey:dsp",
        sha256: "",
        note: "family B's packet path reaches a pair both of whose halves write CARRY (03.10 0x84D64F), where the core \
               stopped; the trial's look past it; the attach completing beyond it",
    },
    Source {
        id: "tiku-firmware",
        title: "the TIKU build's two DSP programs, read at test time (never in the tree)",
        at: "NGFXE_CACHE/dies",
        sha256: "",
        note: "the A-DSP's and the C-DSP's programs as their loaders leave them, and their flash in place; sites from \
               a linear sweep of clean code and from the run-time memory of two sessions, not executions",
    },
    Source {
        id: "wd2-firmware",
        title: "the WD2 builds' DSP program, read at test time (never in the tree)",
        at: "NGFXE_CACHE/dies",
        sha256: "",
        note: "the program as its loader leaves it, and its run-time memory in the runs a row's evidence names",
    },
    Source {
        id: "omap-firmware",
        title: "an OMAP1510 phone's DSP program, read at test time (never in the tree)",
        at: "NGFXE_CACHE/dies",
        sha256: "",
        note: "a revision-2 core's program, the only one here: the program as its loader leaves it; counts are byte \
               windows over the whole image, not reached sites",
    },
    Source {
        id: "omap-coders",
        title: "the speech, music and picture coders an OMAP1510 phone loads into the same DSP, read apart from the \
                tests (never in the tree)",
        at: "the phone's own files",
        sha256: "",
        note: "17 program files of one phone and 21 of a second, most of them the same; counts are of the first's \
               instructions in a linear listing of each file's code, not executions",
    },
    Source {
        id: "firmware",
        title: "the six target builds' DSP images, read at test time (never in the tree)",
        at: "NGFXE_CACHE/dies",
        sha256: "",
        note: "family A: 04.08, 06.34; family B: 03.10, 04.10, 04.20, 04.40 (the crate docs name the families); counts \
               are from the vector reach (the image census) and the table reach (the register's survey), sites not \
               executions",
    },
];
