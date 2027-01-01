// SPDX-License-Identifier: MPL-2.0

//! The register's rows. Patterns are in TI's opcode notation (Table 6-1's letters, four bits a group: `E` the
//! parallel-enable bit, `x` a bit the decoder ignores); counts are sites in the vector reach and the table reach of
//! the families the crate docs name (A: 04.08 / 06.34; B: 03.10 / 04.10 / 04.20 / 04.40, whose counts agree).

use crate::{Entry, Evidence, Kind, Standing, Tag};

const fn ev(tag: Tag, source: &'static str, fact: &'static str) -> Evidence {
    Evidence { tag, source, fact }
}

/// Every row. The ids of the rows `ngfxe-isa-c55x` decodes or stops at are the ones its `Cite::Delta` and
/// `Cite::Tools` name.
pub const ENTRIES: &[Entry] = &[
    // -------------------------------------------------------------------------------------------------------------
    // Encodings the firmware uses that Table 6-1 does not assign
    Entry {
        id: "L3-MDP-K7",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "MOV k7, MDP05 and MOV k7, MDP67: the MOV k7, DPH family's codes 0x1 and 0x2",
        pattern: "0001 011E xxxx xkkk kkkk 0001 (MDP05); 0001 011E xxxx xkkk kkkk 0010 (MDP67)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "Table 6-1 assigns the family's codes 0x0 (DPH), 0x3 (PDP), 0x4-0x6 (BK03, BK47, BKC) \
                and 0x8-0xA (CSR, BRC0, BRC1): 0x1 and 0x2 are free",
            ),
            ev(
                Tag::C,
                "firmware",
                "every build's reset handler loads DPH, MDP05 and MDP67 in turn with codes 0x0, 0x1, \
                0x2, then reads its tables through the pages loaded",
            ),
            ev(
                Tag::C,
                "firmware",
                "vector reach: A 29 MDP05 + 24 MDP67, B 28 + 23; table reach: A 73 + 200, B 72 + 194",
            ),
            ev(
                Tag::C,
                "SPRS076O",
                "Table 3-9 names MMRs 0x2C MDP05 and 0x2D MDP67 beside 0x2B DPH",
            ),
            ev(
                Tag::R,
                "US6658578",
                "three 7-bit main data page pointers MDP, MDP05, MDP67",
            ),
            ev(
                Tag::R,
                "IDA65",
                "the C55x module decodes instructions that access MDP05 and MDP67",
            ),
        ],
        hypothesis: "the k7 field is the page, as DPH's; MDP05 pages AR0-AR5 (and CDP [U]), MDP67 pages AR6-AR7",
        test: "the bare boot: the reset handler reads its copy, fill and cinit tables through MDP05/MDP67 = 0x40/0x43 \
               and must find them; the row differential in the Lead3 page model",
        knob: "PageModel { Rev2, Lead3Mdp }, default Lead3Mdp",
    },
    Entry {
        id: "L3-MDP-LOAD",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "MOV Smem, MDP05 and MOV Smem, MDP67: the MOV Smem, DPH family's codes 0xD and 0xE",
        pattern: "1101 1100 AAAA AAAI 1101 xx10 (MDP05); 1101 1100 AAAA AAAI 1110 xx10 (MDP67)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "the 0xDC register loads assign code 0xC to DPH and 0xF to PDP: 0xD and 0xE are free",
            ),
            ev(
                Tag::C,
                "firmware",
                "vector reach: A 17 MDP05 + 8 MDP67, B 10 + 7; table reach: A 34 + 12, B 23 + 9; all \
                with an mmap qualifier in the vector reach of A (the 2024 analysis's 27 fallback lengths equal these)",
            ),
            ev(
                Tag::D,
                "SPRS076O",
                "the codes follow the MMR order DPH 0x2B, MDP05 0x2C, MDP67 0x2D",
            ),
        ],
        hypothesis: "loads the page register from memory; its length is the family's (3 bytes plus the operand's \
                     extension and qualifiers). A revision-2 core has the two codes with an effect of its own \
                     (R2-MDP-LOAD)",
        test: "the ISR runs' context restores: the page registers popped equal those pushed",
        knob: "PageModel { Rev2, Lead3Mdp }, default Lead3Mdp",
    },
    Entry {
        id: "R2-MDP-LOAD",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core the loads of MDP05 and MDP67 (L3-MDP-LOAD) set the pointers' own page parts, AR0H \
                to AR5H and AR6H and AR7H",
        pattern: "1101 1100 AAAA AAAI 1101 xx10 (MDP05); 1101 1100 AAAA AAAI 1110 xx10 (MDP67)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "a revision-2 pointer has its page in ARnH, and Table 6-1 leaves the two codes free; no TI text here \
                says what this core does with them",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the two film coders have 103 such loads, 47 in the decoder (4 of MDP05, 43 of MDP67) and 56 in the \
                encoder (52 and 4); no file has a constant for either register (L3-MDP-K7) or a store of one \
                (L3-MDP-STORE)",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "at 43 of the places (45 in the second phone) the pointer's low half alone is loaded behind the page \
                and the pointer is then used, and at eight of them, 4A6Ah to 4EB1h of the decoder's code, the whole of \
                XAR7 is read: with a page that stayed apart, or did nothing, the pointer would keep an older page",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "at 7B0Ah of the decoder AR6 is loaded first, MDP67 behind it and AR6 used then: the load moves a \
                pointer set already. No place wants an older page kept",
            ),
        ],
        hypothesis: "the word's bits 6-0 go to the page part of each pointer the register pages on the Lead3, in the \
                     execute phase, the low halves unchanged. The constants and the stores, which no code here has, \
                     stay no encodings of a revision-2 core and stop",
        test: "the core's tests/a_unit.rs (both orders, the whole pointer read); the decode and row differentials and \
               the mode matrices in the revision-2 model",
        knob: "PageModel { Rev2, Lead3Mdp }",
    },
    Entry {
        id: "L3-MDP-STORE",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "MOV MDP05, Smem and MOV MDP67, Smem: the MOV DPH, Smem family's codes 0xD and 0xE",
        pattern: "1110 0101 AAAA AAAI 1101 10xx (MDP05); 1110 0101 AAAA AAAI 1110 10xx (MDP67)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "MDP05 stores: 2 in every reach of both families; no MDP67 store is reached",
            ),
            ev(Tag::S, "SPRS076O", "the MDP67 code by symmetry with the loads"),
        ],
        hypothesis: "stores the page register; the MDP67 code is unexercised",
        test: "the ISR runs (the stores sit in context saves)",
        knob: "PageModel { Rev2, Lead3Mdp }, default Lead3Mdp",
    },
    Entry {
        id: "L3-NOP16",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "NOP_16: 0x5E 0x80 (0x5F 0x80 with E)",
        pattern: "0101 111E 1000 0000", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-344 lists NOP_16 (two bytes, a parallel-enable bit) with no opcode; the SWAP row \
                takes only second bytes whose top two bits are 0: the others are free",
            ),
            ev(
                Tag::C,
                "firmware",
                "four in the reset handler, as alignment padding before loads; vector reach A 5, B 7; \
                table reach A 130, B 104; no other 0x5E/0x5F second byte on any reached path",
            ),
            ev(
                Tag::C,
                "firmware",
                "alignment padding at the start of the DSP body on 29 of 30 images",
            ),
        ],
        hypothesis: "a two-byte no-operation",
        test: "the bare boot passes the reset handler's four",
        knob: "",
    },
    Entry {
        id: "R2-NOP16",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a revision-2 core has NOP_16 under the Lead3's opcode (L3-NOP16)",
        pattern: "0101 111E 1000 0000", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-344 lists NOP_16 for revision 2 with no opcode, and Table 6-1 leaves 5E 80 free",
            ),
            ev(
                Tag::C,
                "omap-firmware",
                "runs of 5E 80 stand on both sides of the power module's IDLE and at its wake-up's start, and single \
                ones between the instructions of hand-written code; the bytes behind each run are an instruction",
            ),
        ],
        hypothesis: "a two-byte no-operation",
        test: "the decode, row and program differentials in the revision-2 model",
        knob: "",
    },
    Entry {
        id: "L3-5E-FREE",
        kind: Kind::Stop,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "0x5E/0x5F with a second byte 1xxx xxxx outside NOP_16's (01xx xxxx is copr(k6), L3-COPR-K6)",
        pattern: "0101 111E 10xx xxxx except 1000 0000; 0101 111E 11xx xxxx", // not-a-model-name: opcode bit patterns
        evidence: &[ev(
            Tag::C,
            "firmware",
            "never on a reached path (vector or table reach, six builds)",
        )],
        hypothesis: "none",
        test: "stays a stop until a reached site needs it",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // The 0x88-0x8F heads: the soft-dual packets
    Entry {
        id: "L3-SD-FAMILY",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the heads 0x8A-0x8F: a soft-dual packet, two instructions in one encoding run as a parallel pair",
        pattern: "1000 1ooo XXXM MMYY YMMM oooo (a memory second, L3-SD-MEM); 1000 1ooo AAAA AAAI DDDD oooo (a MAR second, L3-SD-MAR)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.4: instructions with a memory operand have no parallel-enable bit and pair by soft-dual \
                parallelism when both operands are dual AR indirect (Xmem, Ymem); section 2.4.1: AADD, AMOV and ASUB \
                (TAx, TAy and k8, TAx) pair with any memory instruction, not limited to Xmem/Ymem; section 2.2: a pair \
                is at most six bytes and uses no 16- or 23-bit addressing constant; Table 6-1 gives soft-dual no opcode \
                and leaves 0x88-0x8F free, beside the dual-memory family 0x80-0x87",
            ),
            ev(
                Tag::C,
                "SPRU376",
                "Table 4-2 names a soft-dual encoding and bounds a pair at six bytes",
            ),
            ev(
                Tag::R,
                "US6658578",
                "FIG. 47 and section 5.7.2: the soft-dual class is a 5-bit tag, then the first opcode's bits 6-4, the \
                merged Xmem/Ymem field where a dual instruction keeps it (XXXM MMYY YMMM), the first opcode's bits 3-0; \
                the first opcode's most significant bit is dropped because memory instructions lie in 80h-FFh; there \
                is no code-size penalty (the packet is the two instructions' own lengths summed)",
            ),
            ev(
                Tag::C,
                "firmware",
                "read by L3-SD-LAYOUT, L3-SD-MEM and L3-SD-MAR, the table reach of each of the six builds is \
                self-consistent: no stop at 8A-8F, no branch target inside an instruction, no two decodes sharing a \
                byte, no target on a pair's second half, none in no store; A 04.08 holds 604 packets (8A 103, 8B 100, \
                8C 46, 8D 294, 8E 31, 8F 30; 519 with a memory second, 85 with a MAR second), A 06.34 605, each B \
                build 530 (462 and 68); every packet is four to six bytes (A 04.08: 154, 267, 183); none is followed \
                by an instruction whose parallel-enable bit is set, a 9Eh execute-conditionally or a qualifier",
            ),
            ev(
                Tag::C,
                "firmware",
                "the table reach grows from 124,271 to 135,912 instructions on A 04.08, from 124,367 to 136,033 on A \
                06.34 and from 106,062 to 117,100 on each B build; the vector reach from 37,964 to 38,351 (A 04.08)",
            ),
            ev(
                Tag::D,
                "firmware",
                "the heads' low three bits are the first opcode's bits 6-4: 8A-8C carry a two-byte first instruction \
                (Table 6-1's A0h-CFh rows), 8D-8E a three-byte one (D0h-EFh), 8F a four-byte one (F0h-FFh), so the \
                length rules L3-SD-8A, L3-SD-8D and L3-SD-8F derived from the firmware alone fall out, and 88h-89h \
                would carry an 80h-9Fh first instruction, where no row has its memory operand in byte 1 (L3-SD-88)",
            ),
        ],
        hypothesis: "byte 0 is 1000 1 and the first opcode's bits 6-4, byte 2's bits 3-0 its bits 3-0: the first \
                     instruction is the row (Table 6-1's or an adopted Lead3 row) whose opcode byte is 1 and those seven \
                     bits, with its memory operand in byte 1; byte 3 is the second instruction's opcode byte and \
                     selects the class, A0h-FFh a memory instruction (L3-SD-MEM), 10h-1Fh a MAR instruction \
                     (L3-SD-MAR); then the first's bytes after its operand byte, then the second's (L3-SD-LAYOUT). The \
                     two run as a parallel pair by the pipeline's phases (survey:dsp): both address stages on the \
                     registers before the packet, both execute stages on what the address stage leaves, one write a \
                     phase, the memory writes held to the packet's end; a stop in a packet is reported at the packet's \
                     address. A packet pairs with nothing before or after it. The forms this row does not decide stop \
                     (L3-SD-UNDECIDED). Revision 2 has the packets of its own rows (R2-SOFT-DUAL)",
        test: "tests/tests/dsp_soft_dual.rs: the six builds' table reach self-consistent with every reached packet \
               decoded, and the dataflow sites of L3-SD-LAYOUT, L3-SD-MEM and L3-SD-MAR; the decode differential, the row differential, the program differential and the mode matrices, the core \
               against the N-version reference, over the forms; the trace replay of the firmware's paths",
        knob: "",
    },
    Entry {
        id: "R2-SOFT-DUAL",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a revision-2 core has the soft-dual packets of its own rows, laid out as the Lead3's",
        pattern: "1000 1ooo XXXM MMYY YMMM oooo (a memory second, L3-SD-MEM); 1000 1ooo AAAA AAAI DDDD oooo (a MAR second, L3-SD-MAR)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.4 gives revision 2 soft-dual parallelism, and Table 6-1 gives it no opcode and leaves \
                0x88-0x8F free, as L3-SD-FAMILY quotes them",
            ),
            ev(
                Tag::C,
                "omap-firmware",
                "TI's own code generator writes them for this core: 8E 61 BB 14 08 10, in the clock module's start, is \
                MOV AC0, dbl(*AR3) || AADD #16, AR3 by the Lead3's layout, and the bytes behind it are RET",
            ),
            ev(
                Tag::C,
                "omap-firmware",
                "the code reached from the program's vectors, its start and its functions, read so, has no head \
                88h-8Fh without a packet and 147 packets: 53 with a memory second, 94 with a MAR one. 38 of the 94 \
                begin with the assembler's store of an extended register (R2-XA-STORE), none with a load of one, and \
                no memory second stands beside either",
            ),
            ev(
                Tag::D,
                "omap-firmware",
                "the store reads its register after the address phase, as L3-SD-MAR says: a copy loop's 8E 1C BB 14 B5 02, \
                MOV XAR3, dbl(@0Eh) || AADD #2, AR3 behind a load of XAR3 with that pointer, is the one place its \
                destination moves on",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "1,166 packets with a memory second and 821 with a MAR one (the second phone: 1,171 and 858). Before a \
                MAR 186 firsts are the assembler's store of an extended register and 24 are MOV dbl(Lmem), XAdst; \
                with a memory second AMAR Smem, XAdst is three times the first and twice the second, the assembler's \
                store twice the second",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "8E 43 8C EC EE 8E in the AAC decoder is AMAR *AR2, XAR6 || AMAR *AR7, XAR0 by the same layout: the \
                one place where its function, which saves XAR5 to XAR7 on entry, sets XAR6, beside XAR5 from XAR1 and \
                XAR7 from XAR3; before a call 8E E3 0C EC BE AE, AMAR *AR7, XAR3 || AMAR *AR6, XAR2, hands both \
                pointers on",
            ),
        ],
        hypothesis: "the packets are read and run as L3-SD-FAMILY says. A member is any row of revision 2's own \
                     reading that L3-SD-UNDECIDED does not refuse for its operand: the rows of an extended register \
                     are members, the assembler's store of one among them (R2-XA-STORE), before a MAR and beside a \
                     memory second alike. A row or an operand that only the Lead3 has is none, and stops",
        test: "the decode, row and program differentials and the mode matrices in the revision-2 model; the isa's and \
               the core's tests/soft_dual.rs",
        knob: "PageModel { Rev2, Lead3Mdp }",
    },
    Entry {
        id: "L3-SD-LAYOUT",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the second opcode first: after the three bytes come the second's opcode byte, the first's bytes after its \
                operand byte, then the second's",
        pattern: "",
        evidence: &[
            ev(
                Tag::R,
                "US6658578",
                "FIG. 47 draws, below the three bytes, the first instruction's data flow, the second opcode and the \
                second's data flow in that order (the reference's reading, survey:dsp: the first's bytes, then the \
                second opcode); the figure is a block diagram of the reorganised fields",
            ),
            ev(
                Tag::C,
                "firmware",
                "in that drawn order 75 of A 04.08's 89 8D packets the table reach met before the soft-dual decode \
                (and every 8F one) put a byte that is no memory instruction where the second opcode would be; with the \
                second opcode first every reached packet decodes; the image census had already found the byte three \
                past a head a memory-instruction head at 502 of 540 8D sites of the linear sweep's code blocks, where \
                the drawn order puts the first's data-flow byte",
            ),
            ev(
                Tag::D,
                "firmware",
                "the weighted-distance search of A 04.08 0x825853-0x825896 reads coherently only so: four 8D packets \
                SUB *AR4+, AC3, Tn || MOV *AR1-/*AR5+/*AR5-/*AR1+, AC3 form T0-T3 = x - c for the first codebook \
                entry and leave AR1 and AR5 where they began, then the block loop's four SUB *AR4+, AC3, Tn || MPYM \
                *AR2+/*AR2-/*AR6+/*AR6-, Tn, ACk weight the previous entry's differences (the pair's execute phase \
                reading Tn before the SUB writes it) while forming the next's, before SQR/SQA sum the squares and \
                MIN keeps the least",
            ),
            ev(
                Tag::D,
                "firmware",
                "the routine of the noise-floor receive run's second stop (A 04.08 0x8650B4, and at their own \
                addresses on the other builds) loops MPYMU *AR0+, T1, AC1 || MOV *AR1, T3; SUB AC1, T3; MOV T3, *AR1+ \
                (y = y - x k in place)",
            ),
        ],
        hypothesis: "the packet is byte 0, byte 1, byte 2, the second's opcode byte, the first instruction's bytes after \
                     its operand byte (none, one or two), then the second's bytes after its operand byte (a MAR \
                     second: its byte 1); where the patent's figure and the firmware differ in this order, the \
                     firmware's evidence rules (survey:dsp)",
        test: "as L3-SD-FAMILY",
        knob: "",
    },
    Entry {
        id: "L3-SD-MEM",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a memory second (A0h-FFh): the first's operand is an Xmem (byte 1's bits 7-2), the second's a Ymem (byte \
                1's bits 1-0 and byte 2's bits 7-4)",
        pattern: "1000 1ooo XXXM MMYY YMMM oooo", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.4: both operands must meet the dual AR indirect addressing constraints (*ARn, *ARn+, *ARn-, \
                *(ARn + T0/AR0), *(ARn - T0/AR0), *ARn(T0/AR0), *(ARn + T1), *(ARn - T1)); neither instruction may be \
                a high_byte()/low_byte() load or store (MOV [uns(]high_byte(Smem)[)], dst and its five kin) nor \
                BSET, BCLR or BNOT src, Smem nor BTSTSET, BTSTCLR or BTSTNOT k4, Smem, TCx; AMAR Smem pairs as any \
                memory instruction; the soft-dual mechanism cannot be applied to DELAY Smem (p. 5-150) nor to \
                MACM[R]Z [T3 = ]Smem, Cmem, ACx (p. 5-177); Table 6-2: the Xmem/Ymem modifier codes MMM",
            ),
            ev(
                Tag::R,
                "US6658578",
                "section 5.7: two single-memory instructions in parallel take the dual modes of Table 39, the first's \
                operand as the Xmem, the second's as the Ymem, ARMS configuring neither; one AR modified two different \
                ways is rejected, except *ARn or *ARn(DR0) beside another mode, which modifies it; section 5.7.4 and \
                Tables 43-44: a pair whose address-generator classes lie outside the soft-dual subset (memory to \
                memory, delay, stack) is discarded",
            ),
            ev(
                Tag::D,
                "firmware",
                "v2's discard path (A 04.08 0x01CD8F, A 06.34 0x01CDBB, B 0x019A49; the noise-floor receive run's \
                stop) is MOV T0, *AR0+ || MOV T1, *AR3+ at the end of a sixteen-pass local loop whose two loads read \
                MFIRXSR: the block's words go into the two eight-word circular FIR buffers (BSA01, BSA23, BK03 = 8) \
                the kernels read, and the packet's four bytes end at the path's RETCC",
            ),
            ev(
                Tag::D,
                "firmware",
                "the shared routine of the noise-floor receive run's second stop (A 04.08 0x865031, A 06.34 0x865134, \
                B 0x8522DD): MOV *AR3, AC1 || MOV AC0, *AR4+, then MOV AC1, *AR4+ and MOV #0, *AR4, AC0 having been \
                loaded from *AR2 -- a three-word record of *AR2, *AR3 and 0",
            ),
            ev(
                Tag::D,
                "firmware",
                "one pointer modified alike by both operands moves once, both members reading the one word \
                (L3-DUAL-ONE-MOD, as for a dual instruction): B 03.10 0x826442 and 0x82645C, MOV *AR5+ << #-3, AC0 || \
                MOV *AR5+, AC1 then AND #7 on AC1, split successive words into a word index and a bit index for the \
                call after, and 0x826470 splits the next word so with *AR5, *AR5, << #-2 and AND #3; read as two \
                modifications the first two would mix two words and skip one",
            ),
        ],
        hypothesis: "each operand is a dual AR indirect operand with Table 6-2's MMM codes (as for 80h-87h: ARMS changes \
                     none, C54CM = 1 reads AR0 for T0), its page and circular buffer the AR's; the first's is the Xmem, \
                     the second's the Ymem, both addresses formed from the registers before the packet and both pointer \
                     modifications made in the address phase, where L3-DUAL-ONE-MOD applies to the two as to a dual \
                     instruction's (one AR left at two values stops); a dbl() or dual() member accesses a long word and \
                     its pointer steps by 2; each member otherwise runs its row's semantics. An MMR reached through \
                     either operand, and the rows SPRU374G excludes (above) with the register-bit (Baddr) rows, the \
                     stack rows and the memory-to-memory Cmem moves, stop (L3-SD-UNDECIDED)",
        test: "as L3-SD-FAMILY; tests/tests/dsp_soft_dual.rs's dataflow sites",
        knob: "",
    },
    Entry {
        id: "L3-SD-MAR",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a MAR second (10h-1Fh): AADD, AMOV or ASUB by its code nibble, its TAy in byte 2's bits 7-4, its byte 1 \
                explicit; the first keeps its whole operand byte",
        pattern: "1000 1ooo AAAA AAAI DDDD oooo; 0001 cccc", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.4.1: AADD TAx, TAy; AADD k8, TAx; AMOV TAx, TAy; AMOV k8, TAx; ASUB TAx, TAy and ASUB k8, TAx \
                have no parallel-enable bit and pair with any memory instruction, not limited to Xmem/Ymem; chapter \
                5 (p. 5-3 on) gives each two opcodes 0001 010E FSSS xxxx FDDD cccc, 'the assembler selects the opcode \
                depending on the instruction position in a paralleled pair'; Table 6-1's code nibble: 0h/8h AADD, 1h/9h \
                AMOV, 2h/Ah ASUB TAx, TAy; 4h/Ch AADD, 5h/Dh AMOV, 6h/Eh ASUB k8, TAx",
            ),
            ev(
                Tag::C,
                "firmware",
                "at all 85 (A) and 68 (B) such packets of the table reach the second opcode is 0001 and one of those \
                twelve codes, never 0011, 0111, 1011 or 1111; a register form's byte is FSSS 0000; byte 2's bits 7-4 \
                name T0-T3 or AR0-AR6, never an accumulator; byte 1 read as the first's operand byte is an AR or CDP \
                indirect mode with no extension",
            ),
            ev(
                Tag::D,
                "firmware",
                "A 04.08 0x826404-0x826434, a four-pass local loop indexed by T1 (MOV T1, AC2; *AR3(T1); ADD #4, T1, \
                T0), advances T1 only in its last packet, MOV AC1, *AR6(T0) || AADD #1, T1: byte 2's 0101 is T1, and \
                byte 1 read whole is *AR6(T0), the loop's read-modify-write of *AR6(T0) (read as an Xmem it would be \
                *AR6-)",
            ),
            ev(
                Tag::D,
                "firmware",
                "A 04.08 0x8557CB and 0x8557D1 end a two-output FIR (an MPY and nine MACs through AR1 and AR2): MOV \
                rnd(HI(saturate(AC0 << T0))), *AR3+ || ASUB #6, AR1 and the same with AC1 and AR2 store the outputs \
                at successive words and take each input pointer back (read as an Xmem the operand would be *AR3 and \
                the second output would overwrite the first)",
            ),
            ev(
                Tag::D,
                "firmware",
                "A 04.08 0x8234E1-0x8234FB: MOV *AR0+, AR4 || ASUB #4, AR1; MOV *AR1+, T0 || AMOV AR4, AR3; MOV \
                *AR1+, T1 || ASUB T0, AR3; then two MOV *AR1+, T1 with ASUB T1, AR4 and ASUB T1, AR5, and ASUB T1, \
                AR2 -- four lags read in turn and four pointers set that many words back for the four-pointer MAC \
                loop after; A 04.08 0x823155 and 0x8231F1 form AR5 = AR2 + AR3 as MOV AR2, AR5 then MOV *AR7+, T2 || \
                AADD AR3, AR5, and as MOV *AR7, T2 || AMOV AR2, AR5 then AADD AR3, AR5",
            ),
        ],
        hypothesis: "byte 3 = 0001 cccc names the MAR row of Table 6-1 whose code nibble is cccc; its byte 1 (k8, or FSSS \
                     and four ignored bits) is the byte after the first's data-flow bytes, and its FDDD is byte 2's \
                     bits 7-4 -- the row as revision 2 writes it is 0001 0100 (E clear), byte 1, FDDD cccc. Byte 1 of the \
                     packet is the first instruction's own operand byte, in any of its row's modes but those with an \
                     extension (k16, K16, k23: SPRU374G section 2.2 bars them from a pair), as the row reads it alone \
                     (ARMS included). The MAR runs in the address phase on the registers before the packet (an \
                     address-phase second, survey:dsp), and the first's execute phase reads what it wrote; a MAR and \
                     the first's pointer modification writing one register stop (one write a phase); the code's \
                     position bit (bit 3) changes nothing [S]",
        test: "as L3-SD-FAMILY; tests/tests/dsp_soft_dual.rs's dataflow sites",
        knob: "",
    },
    Entry {
        id: "L3-SD-8A",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "0x8A, 0x8B, 0x8C: a two-byte first instruction (A0h-CFh), the packet 2 + the second's length",
        pattern: "1000 1010; 1000 1011; 1000 1100", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "across the four builds' linear sweeps, an E=1 instruction right after the proposed \
                boundary occurs at 4/212 (8A), 5/199 (8B), 3/111 (8C) sites under 2 + length, against 6-57 per head \
                under fixed lengths 2-7 (a soft-dual pair cannot take a third instruction in parallel)",
            ),
            ev(
                Tag::C,
                "firmware",
                "consecutive 8A instructions at a stride of five bytes around a 3-byte second \
                instruction (A 04.08 0x824367, 0x8243DA)",
            ),
            ev(
                Tag::D,
                "firmware",
                "L3-SD-FAMILY: the head's low bits give the first opcode A0h-CFh, Table 6-1's two-byte memory rows, and \
                the packet is the two instructions' lengths summed; 249 such packets on A 04.08, all decoded",
            ),
        ],
        hypothesis: "decided with L3-SD-FAMILY: the first instruction is two bytes (its opcode and its operand byte), \
                     so the packet is 2 + the second instruction's length (a MAR second: 3)",
        test: "as L3-SD-FAMILY",
        knob: "",
    },
    Entry {
        id: "L3-SD-8D",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "0x8D, 0x8E: a three-byte first instruction (D0h-EFh), the packet 3 + the second's length",
        pattern: "1000 1101; 1000 1110", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "an E=1 instruction right after the proposed boundary at 4/663 8D sites (3 + length) \
                against 20-168 under fixed lengths; 8E 1/79 against 6-28",
            ),
            ev(
                Tag::C,
                "firmware",
                "a MAC kernel (A 04.08 0x825853-0x825888) runs consecutive 8D instructions at \
                five-byte strides where the second instruction is two bytes and six-byte strides where it is three",
            ),
            ev(
                Tag::D,
                "firmware",
                "L3-SD-FAMILY: the head's low bits give the first opcode D0h-EFh, Table 6-1's three-byte memory rows; \
                294 8D and 31 8E packets on A 04.08, all decoded, 8E's with the second opcode first (L3-SD-LAYOUT)",
            ),
        ],
        hypothesis: "decided with L3-SD-FAMILY: the first instruction is three bytes, so the packet is 3 + the second \
                     instruction's length; the prefix's two bytes carry the operands (L3-SD-MEM, L3-SD-MAR)",
        test: "as L3-SD-FAMILY",
        knob: "",
    },
    Entry {
        id: "L3-SD-8F",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "0x8F: a four-byte first instruction (F0h-FFh), the packet 4 + the second's length",
        pattern: "1000 1111", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "an E=1 instruction after the boundary at 0/66 sites under 4 + length, 7/66 under 3 + \
                length, 15/66 under 2 + length",
            ),
            ev(
                Tag::C,
                "firmware",
                "the two 8F sites the vector reach meets (A 04.08 0x01E687, 0x01E69A) lead to CALLs \
                into no store under 3 + length and to mapped code under 4 + length",
            ),
            ev(
                Tag::D,
                "firmware",
                "L3-SD-FAMILY: the first opcode F0h-FFh is a four-byte memory row; 30 packets on A 04.08, all six bytes \
                (a two-byte memory second: SPRU374G section 2.2's limit)",
            ),
        ],
        hypothesis: "decided with L3-SD-FAMILY: the first instruction is four bytes, so the packet is 4 + the second \
                     instruction's length, which the six-byte limit makes two",
        test: "as L3-SD-FAMILY",
        knob: "",
    },
    Entry {
        id: "L3-SD-CONFLICTS",
        kind: Kind::Hypothesis,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the length rules' conflicts: a sub-form with another length (decided: the MAR second)",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "applied to the table reach of A 04.08 (203 soft-dual stops) the rules decode \
                all but 3 of the 8A-8D/8F sites and open 9,166 more instructions, but leave 3 targets inside another \
                instruction, 6 decodes starting inside another and 1 target in no store, and 12 8E, 2 0x89, 1 0x0B stops",
            ),
            ev(
                Tag::D,
                "firmware",
                "the rules read the second instruction whole from the byte three past the head; the packets whose \
                second opcode is 10h-1Fh are MAR seconds of three bytes whose FDDD sits in the prefix \
                (L3-SD-MAR), and the byte after an 8D-8F prefix is the second opcode (L3-SD-LAYOUT); read so, every \
                build's table reach is self-consistent, the 0x0B and 0x89 stops among the bytes no longer reached",
            ),
        ],
        hypothesis: "the sub-form this row foresaw is the MAR second (L3-SD-MAR), selected by the byte after the \
                     prefix; with the second opcode first (L3-SD-LAYOUT) no conflict remains on any build",
        test: "as L3-SD-FAMILY",
        knob: "",
    },
    Entry {
        id: "L3-SD-UNDECIDED",
        kind: Kind::Stop,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "the soft-dual forms the evidence does not decide: stop and report",
        pattern: "1000 1ooo",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.2 (six bytes, no 16- or 23-bit addressing constant in a pair), section 2.4 and pp. 5-150, \
                5-177 (the rows excluded from soft-dual parallelism)",
            ),
            ev(
                Tag::C,
                "SPRU371F",
                "Table 6-20: the Xmem of a dual write (the F address bus) and the Ymem of a dual read (the C address \
                bus) cannot reach an MMR",
            ),
            ev(
                Tag::R,
                "US6658578",
                "section 5.7 and Table 47: a soft-dual's Xmem is read on the D bus and written on the E bus, its Ymem \
                read on the C bus and written on the F or the E bus by the pair's classes -- not revision 2's dual \
                instructions' assignment",
            ),
            ev(
                Tag::C,
                "firmware",
                "none of these forms is in the vector or table reach of any build",
            ),
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.3: a pair uses both members' resources -- each operator once, two data-address and one \
                coefficient-address unit, two data-read, one coefficient-read and two data-write buses -- and a \
                combination beyond them is not supported; SPRU371F Table 1-3: a long-word read takes both data-read \
                buses, a long-word write both data-write buses",
            ),
            ev(
                Tag::C,
                "firmware",
                "no reached packet has a coef(Cmem) member, a long-word read beside another read or a long-word write \
                beside another write (the long-word packets are a long read beside a long write); packets such as \
                SUB *AR6-, T0, T0 || SUB *AR6-, AC0, AC0 and MOV *AR1 << #16, AC0 || MOV *AR2+ << #16, AC1 are \
                there, whose operators only Table 4-1, not yet typed, would judge",
            ),
        ],
        hypothesis: "the ISS stops at: (1) a second opcode byte outside 10h-1Fh and \
                     A0h-FFh; (2) a MAR code 0011, 0111, 1011 or 1111; (3) a first opcode with no row, or a listed Lead3 \
                     stop row (L3-XAR) as either instruction; (4) a packet over six bytes; (5) with a memory second, a \
                     member SPRU374G section 2.4 or pp. 5-150, 5-177 excludes (the six high_byte()/low_byte() loads \
                     and stores, BSET/BCLR/BNOT src, Smem, BTSTSET/BTSTCLR/BTSTNOT k4, Smem, TCx, DELAY Smem, MACM[R]Z), \
                     a register-bit row (a Baddr operand), a stack row (PSH/POP Smem or dbl(Lmem), PSH src, Smem, POP \
                     dst, Smem) or a memory-to-memory Cmem move (MOV Cmem, Smem and its three kin) -- the patent's \
                     classes outside its subset; (6) with a MAR second, a first whose operand byte has an extension, \
                     or DELAY or MACM[R]Z; (7) a member that changes the flow -- BCC L16, ARn_mod != #0, the one \
                     memory-head row that branches (the patent's P_MOD class; no build uses it in a packet); (8) an \
                     MMR reached through a memory-class operand (which buses a Lead3 soft-dual's operands take is \
                     open), but for the members' word reads, which both readings put on one bus each, the first's on \
                     the D bus (L3-SD-XMEM-MMR), the second's on the C bus (L3-SD-YMEM-MMR): the Xmem or the Ymem \
                     written, a long word through either. The \
                     decoder reports (1)-(7) as the head's unknown form. Open and not modelled: SPRU374G section 2.3's \
                     resource conflicts -- two coef(Cmem) members, a long-word access beside another in its direction, \
                     an operator twice -- which a packet runs through as its members' combined effect, as any pair \
                     does until Table 4-1 is typed (survey:dsp) [S]",
        test: "stays a stop until a reached site needs one",
        knob: "",
    },
    Entry {
        id: "L3-SD-XMEM-MMR",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a soft-dual packet's first member reads a memory-mapped register through its Xmem",
        pattern: "",
        evidence: &[
            ev(
                Tag::R,
                "US6658578",
                "section 5.7 and Table 47: a soft-dual's Xmem is read on the D bus (its Ymem on the C bus, its writes on \
                the E or the F bus by the pair's classes)",
            ),
            ev(
                Tag::C,
                "SPRU371F",
                "Table 6-20: of the buses revision 2's dual instructions take, the C bus (a dual read's Ymem) and the F \
                bus (a dual write's Xmem) cannot reach an MMR; the D bus, which carries a dual read's Xmem, reaches \
                them",
            ),
            ev(
                Tag::C,
                "tiku-firmware",
                "the A-DSP's video player, which the MCU loads as a clip plays: in the loop at 0x841081-0x8410A6, with \
                DP 0, MPYM @24h, T3, AC2 and ADD dual(@29h), T2, AC3 reach AC2L and AC3 through their MMRs, and the \
                packet MOV *AR0 << T1, AC0 || MOV AR4, *AR2+ at 0x8410A6 reads through AR0 = 0024h, AC2L's MMR, the \
                word the loop's MPYM reads",
            ),
            ev(
                Tag::D,
                "tiku-firmware",
                "the loop keeps a random state in AC2 (XOR AR7, AC2; MPYM @24h, T3, AC2) and takes its next value from \
                AC2L >> 13 through AR0, the dither of the pixels it clips and stores through AR2: the code wants the \
                register, which the D bus gives",
            ),
        ],
        hypothesis: "a word read through a soft-dual's first member's Xmem at an MMR's offset reads the register, as \
            revision 2's dual instructions' Xmem read on the D bus does and the patent's soft-dual reads do; a write \
            through the Xmem and a long word through it (a long read takes the C bus too) stay stops \
            (L3-SD-UNDECIDED (8)); the Ymem's read is L3-SD-YMEM-MMR's",
        test: "the core's tests/soft_dual.rs (a first member's word read of AC2L; an Xmem write and an Xmem long word \
            stop) and the reference's tests/soft_dual.rs (T0 = *AR2 with AR2 at AR0's MMR; an Xmem write stops); the \
            TIKU devices trial plays a recorded clip",
        knob: "",
    },
    Entry {
        id: "L3-SD-YMEM-MMR",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a soft-dual packet's second member reading a memory-mapped register through its Ymem is a bus error",
        pattern: "",
        evidence: &[
            ev(
                Tag::R,
                "US6658578",
                "section 5.7 and Table 47: a soft-dual's Ymem is read on the C bus; section 6 and Table 60: a dual \
                access to the memory-mapped registers is an error the CPU follows, its flag in IFR1 and its interrupt \
                taken where enabled, and the access completes",
            ),
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.7 and Table 6-20: the C bus, which carries a dual read's Ymem, cannot reach an MMR; the CPU \
                generates a bus-error interrupt and does not assure what the instruction does",
            ),
            ev(
                Tag::C,
                "wd2-firmware",
                "the DSP's program enables vector 24, and its handler writes a record and returns: the program goes on",
            ),
            ev(
                Tag::D,
                "wd2-firmware",
                "the routine that ends a tone reads its fade's step through the pointer the last tone set, by \
                MOV *AR2 << #-1, AC0 || MOV *AR2, T1. A tone message that starts with a rest ends a tone before the \
                first has begun: the pointer is still 0 and the packet reads MMR 03h. The value is used only while a \
                tone sounds, and the next tone sets the pointer first",
            ),
        ],
        hypothesis: "a word read through a soft-dual's second member's Ymem at an MMR's offset sets IFR1's bit 8, whose \
            interrupt the core takes where IER1 and INTM let it, and the packet completes; the word read is 0 [S], \
            which no source assures; the core tells its bus of each, for the log. A write through the Ymem and a long \
            word stay stops (L3-SD-UNDECIDED (8))",
        test: "the core's tests/soft_dual.rs (the interrupt taken, the interrupt masked, the value, a stalled packet, a \
            conditional repeat's end) and the reference's tests/soft_dual.rs; xlat_synth's mmr cases in lockstep; \
            wd2_restart's phone asked for its position before it has sounded a tone",
        knob: "",
    },
    Entry {
        id: "R2-YMEM-MMR",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core a dual instruction reading a memory-mapped register through its Ymem is a bus \
                error the program goes on from",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.7 and Table 6-20: the C bus, which carries a dual read's Ymem, cannot reach an MMR; the CPU \
                generates a bus-error interrupt and does not assure what the instruction does. Section 2.10.4.4: \
                CBERR is set, and BERRINTF in IFR1 by it",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the audio and video framework's edge filter goes through lists of pointers two at a time and one more \
                time for a list of odd length (2A82FAh-2A830Ah): MOV *AR2+, AR0, then AMAR *AR1 :: MPY *AR0+, \
                uns(*CDP), AC0 and two like it, run whatever the length; the store behind them is under XCCPART TC1, \
                the length's lowest bit",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "for a list of even length the pointer is whatever lies behind it, 0 as a film begins, and AR0 is the \
                Ymem: the filter reads data word 0, IER0, and drops the product",
            ),
        ],
        hypothesis: "a word read through a dual instruction's Ymem at an MMR sets CBERR and IFR1's bit 8, whose \
            interrupt the core takes where IER1 and INTM let it, and the instruction completes; the word read is 0 \
            [S], which no source assures (L3-SD-YMEM-MMR has the same for a soft-dual packet). A dual write's Xmem and a \
            Cmem at an MMR stay stops, and so does the Lead3's Ymem outside a packet",
        test: "the core's tests/stops.rs (the filter's instruction under each model) and the reference's \
            tests/addressing.rs; the row differential",
        knob: "",
    },
    Entry {
        id: "L3-SD-88",
        kind: Kind::Stop,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "0x88 and 0x89",
        pattern: "1000 1000; 1000 1001", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "never in the vector or table reach; in the linear sweep of code blocks 5 and 9 (A \
                04.08) against 177 and 164 in data blocks; the soft-dual rules reach two 0x89 sites (A)",
            ),
            ev(
                Tag::D,
                "US6658578",
                "read by FIG. 47 (L3-SD-FAMILY), the heads would carry a first opcode 80h-9Fh, where Table 6-1 has no \
                row with its memory operand in byte 1 (80h-87h are the dual-memory family, 90h-9Fh have no Smem): no \
                decode (the reference's reading, survey:dsp); with the decided layout the 0x89 sites are no longer \
                reached",
            ),
        ],
        hypothesis: "none (soft-dual forms with no first instruction, or data)",
        test: "stays a stop",
        knob: "",
    },
    Entry {
        id: "L3-0B",
        kind: Kind::Stop,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "0x0B (and 0x0A): between CALL L16 and RPT k16",
        pattern: "0000 101E", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(Tag::C, "SPRU374G", "Table 6-1 leaves 0x0A/0x0B unassigned"),
            ev(
                Tag::C,
                "firmware",
                "never in the vector or table reach; once the soft-dual lengths are applied, one site a \
                build (A 04.08 0x01E871, A 06.34 0x01E92F, B 03.10 0x01B38B), right after an XCC and followed by the \
                0x98 qualifier byte",
            ),
            ev(
                Tag::C,
                "firmware",
                "with the soft-dual decode adopted (L3-SD-FAMILY, survey:dsp) no build's vector or table reach meets \
                it: the site lay past a packet the length rules had read short (L3-SD-CONFLICTS)",
            ),
            ev(
                Tag::C,
                "dsp-census",
                "the 2024 analysis's one 0x0A stop followed its two-byte reading of 0xB9 (X-B9)",
            ),
        ],
        hypothesis: "none: an unassigned head no reached path meets",
        test: "stays a stop until a reached site needs it",
        knob: "",
    },
    Entry {
        id: "R2-LATER-FORMS",
        kind: Kind::Stop,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "eleven rows with a reserved bit set, in which the manual of revision 3 has other instructions",
        pattern: "0001 010E FSSS xxxx FDDD 0000 (AADD, and 1000); 0001 010E FSSS xxxx FDDD 0001 (AMOV, and 1001); 0001 010E FSSS xxxx FDDD 0010 (ASUB, and 1010); 1001 0010 xxxx xxSS (CALL); 1001 0100 xxxx xxxx (RESET); 1001 0101 0xxk kkkk (INTR); 1001 0101 1xxk kkkk (TRAP); 1101 0000 AAAA AAAI URDD xxmm (MACM with a delay, R the rounding)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "Table 6-1 prints x in these places, a reserved bit, and no page says what one that is set does",
            ),
            ev(
                Tag::C,
                "SWPU067E",
                "Table 6-1 prints other instructions in them: AADD, AMOV and ASUB between two extended registers under \
                0x14 (p. 6-3), two multiplies at once, two bytes longer, under 0x92, 0x94 and 0x95 (pp. 6-9, 6-10), a \
                multiply by an unsigned coefficient under 0xD0 (p. 6-11). It keeps the older rows beside them; of its \
                other lines none lies in a reserved bit of SPRU374G's",
            ),
            ev(
                Tag::C,
                "firmware",
                "none runs in the scenes of the sixteen phones, played with the stop: every key and a call on \
                nineteen builds, the two with an application engine in use, in their films and with songs; each \
                scene's lines are those of the core without it",
            ),
        ],
        hypothesis: "none: whether a core of revision 2 or the Lead3 ignores the bits or has the later instructions is \
                     not known, so either reading may be wrong. All of a row's reserved bits count. The core stops when \
                     it is about to run such an instruction, and not when it or the translator reads over the bytes; a \
                     machine may have it go on as SPRU374G's row and say so",
        test: "the isa's tests/later against both tables; the core's tests/later_forms.rs in both models; the reserved \
               bits' differential against the N-version reference; the firmware's scenes, which run with the stop",
        knob: "",
    },
    Entry {
        id: "L3-FREE-HEADS",
        kind: Kind::Stop,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "the other unassigned heads: 0x6B, 0x93, 0x97, 0xBA, 0xFD, 0xFE, 0xFF (and 0xB9, X-B9; 0x9B is copr(), \
                L3-COPR-QUAL)",
        pattern: "0110 1011; 1001 0011; 1001 0111; 1011 1010; 1111 1101; 1111 1110; 1111 1111", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "Table 6-1 leaves them unassigned (with 0A 0B 88-8F 9B B9: 19 heads)",
            ),
            ev(
                Tag::C,
                "firmware",
                "never in the vector or table reach of any build; in the linear sweep they are \
                hundreds each in data blocks and a handful in code blocks (A 04.08: 6B 1, 93 7, 97 5, 9B 3, BA 3, FD 8, \
                FE 7, FF 14), which data inside code blocks explains",
            ),
        ],
        hypothesis: "none",
        test: "stays a stop",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // Table 6-1 rows void on the Lead3, and the table's overlapping pairs
    Entry {
        id: "L3-XAR",
        kind: Kind::VoidRow,
        standing: Standing::Stop,
        tag: Tag::U,
        title: "the six extended-register rows: POPBOTH, PSHBOTH, MOV xsrc, xdst, AMAR Smem, XAdst, MOV dbl(Lmem), XAdst, \
                MOV XAsrc, dbl(Lmem)",
        pattern: "0101 000E XDDD 0100; 0101 000E XSSS 0101; 1001 0000 XSSS XDDD; 1110 1100 AAAA AAAI XDDD 1110; 1110 1101 AAAA AAAI XDDD 1111; 1110 1101 AAAA AAAI XSSS 0101", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "XARn, XSP, XSSP, XDP, XCDP are revision 2's 23-bit extended registers",
            ),
            ev(
                Tag::C,
                "firmware",
                "no reached instruction on any build uses one; the Lead3 pages with MDP/MDP05/MDP67 \
                (L3-MDP-K7)",
            ),
            ev(
                Tag::C,
                "isa-review",
                "the extended-register rows: two of them are the table's only overlapping pairs",
            ),
        ],
        hypothesis: "none: what these bytes do on the Lead3 is unknown",
        test: "stays a stop in PageModel::Lead3Mdp; decoded as revision 2 only in PageModel::Rev2 (the manuals' worked examples and the row differential)",
        knob: "PageModel { Rev2, Lead3Mdp }",
    },
    Entry {
        id: "L3-OVERLAP-SUB",
        kind: Kind::Overlap,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "SUB ACx, dbl(Lmem), ACy overlaps MOV XAsrc, dbl(Lmem) on a low nibble 0x5",
        pattern: "1110 1101 AAAA AAAI SSDD 010x / 1110 1101 AAAA AAAI XSSS 0101", // not-a-model-name: opcode bit patterns
        evidence: &[ev(
            Tag::C,
            "SPRU374G",
            "Table 6-1 p. 6-13; a pairwise check of all 393 rows finds this and \
            L3-OVERLAP-MOV, no other",
        )],
        hypothesis: "the more specific row (the extended-register one) wins, and is a stop on the Lead3 (L3-XAR)",
        test: "the encoding round trip lists the pair",
        knob: "",
    },
    Entry {
        id: "L3-OVERLAP-MOV",
        kind: Kind::Overlap,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "MOV dbl(Lmem), pair(TAx) overlaps MOV dbl(Lmem), XAdst on a low nibble 0xF",
        pattern: "1110 1101 AAAA AAAI FDDD 111x / 1110 1101 AAAA AAAI XDDD 1111", // not-a-model-name: opcode bit patterns
        evidence: &[ev(Tag::C, "SPRU374G", "Table 6-1 p. 6-13")],
        hypothesis: "as L3-OVERLAP-SUB",
        test: "the encoding round trip lists the pair",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // Candidates an earlier reading raised that are not deltas
    Entry {
        id: "X-78-1001",
        kind: Kind::Retired,
        standing: Standing::Retired,
        tag: Tag::C,
        title: "the 0x78 sub-code 1001 stop at 0x1D51C",
        pattern: "0111 1000 kkkk kkkk kkkk kkkk xxx1 001x", // not-a-model-name: opcode bit patterns
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "the byte is the tail of a seven-byte ADD #K16, *(#k23) at 0x01D512 (A 04.08) that \
            the 2024 analysis read as six bytes; no 0x78 form stops on any build's reached path",
        )],
        hypothesis: "not a delta: no row is needed",
        test: "none",
        knob: "",
    },
    Entry {
        id: "X-B9",
        kind: Kind::Retired,
        standing: Standing::Retired,
        tag: Tag::C,
        title: "0xB9 decoded as POP dbl(Smem)",
        pattern: "1011 1001", // not-a-model-name: opcode bit patterns
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "radare2 decoded the unassigned 0xB9 as two bytes; its one site (A 04.08 0x866620) \
            is reached only through a label counted from a branch's own end, not from its pair's",
        )],
        hypothesis: "not a delta: 0xB9 is unassigned and unreached (L3-FREE-HEADS)",
        test: "none",
        knob: "",
    },
    Entry {
        id: "X-RESET-FALLTHROUGH",
        kind: Kind::Retired,
        standing: Standing::Retired,
        tag: Tag::C,
        title: "the RESET at 0x1E21C and its 52-instruction fall-through",
        pattern: "1001 0100 xxxx xxxx", // not-a-model-name: opcode bit patterns
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "0x01E21C is the fourth byte of a BCC at 0x01E219 once the CMP before it is read as \
            seven bytes; no build reaches a RESET",
        )],
        hypothesis: "not a delta",
        test: "none",
        knob: "",
    },
    Entry {
        id: "X-UNMAPPED",
        kind: Kind::Retired,
        standing: Standing::Retired,
        tag: Tag::C,
        title: "the three branch targets in no store: 0xA55180, 0x2163D, 0x215F5",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "dsp-census",
                "each comes from a branch the 2024 analysis decoded inside a seven-byte k23 instruction",
            ),
            ev(
                Tag::C,
                "firmware",
                "the vector and table reaches of every build have no target in no store",
            ),
        ],
        hypothesis: "not memory the core lacks: decode errors",
        test: "none",
        knob: "",
    },
    Entry {
        id: "X-MDP-81",
        kind: Kind::Retired,
        standing: Standing::Retired,
        tag: Tag::C,
        title: "the 81st MDP-form move (a MOV k7, MDP05 at 0x43493B)",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "it lies inside a BCC at 0x434939; the 2024 analysis reached it only through a label counted \
            from a branch's own end",
        )],
        hypothesis: "not a site: the vector reach holds 80 MDP-form moves on 04.08",
        test: "none",
        knob: "",
    },
    Entry {
        id: "X-MMR-05",
        kind: Kind::Retired,
        standing: Standing::Retired,
        tag: Tag::C,
        title: "MMR 0x05 read and written inside the padded INTM sections (the P unit's critical-section trial)",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "Table 2-2: 00 0005h is 'Reserved (do not use this address)', between ST3_55 (0x04) and ST0's \
                alias (0x06)",
            ),
            ev(
                Tag::C,
                "firmware",
                "no reached instruction names data word 5: no mmap() operand, absolute address or k23 address at 5 in \
                the table reach of any build; what the critical-section trial met are direct operands @5 (342 in B \
                03.10's table reach), which it ran from a fresh core -- CPL = 0 and DP = 0, so @5 was MMR 0x05",
            ),
            ev(
                Tag::C,
                "firmware",
                "the same padded INTM sections (61 on A 04.08 and 06.34, 58 on B 03.10) run from a fresh core with \
                CPL = 1, the C context every ISR entry (ST1_55 = 0x0701) and main (0x0301) set (L3-ST1-LAYOUT): the \
                three sections a build that stop at MMR 0x05 with CPL = 0 (A 04.08 0x800DC2, 0x801693, 0x80C0AF; \
                B 03.10 0x80481F, 0x805117, 0x85353F) read a stack word there instead, and no section reaches MMR \
                0x05",
            ),
        ],
        hypothesis: "not a Lead3 register: MMR 0x05 stays reserved, and an access stops in both page models, as at \
                     0x1F and 0x50-0x5F",
        test: "none",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // MMRs
    Entry {
        id: "L3-MMR-2C",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "MMR 0x2C is MDP05",
        pattern: "",
        evidence: &[
            ev(Tag::C, "SPRS076O", "Table 3-9"),
            ev(
                Tag::C,
                "firmware",
                "mmap accesses: vector reach A 48, B 34; table reach A 105, B 86 — pushes and pops \
                around code that changes the page, dbl pushes and pops with 0x2D, loads from an accumulator's high half",
            ),
        ],
        hypothesis: "the core maps it onto the MDP05 page register",
        test: "the ISR runs' context save and restore",
        knob: "PageModel, default Lead3Mdp",
    },
    Entry {
        id: "L3-MMR-2D",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "MMR 0x2D is MDP67",
        pattern: "",
        evidence: &[
            ev(Tag::C, "SPRS076O", "Table 3-9"),
            ev(
                Tag::C,
                "firmware",
                "mmap accesses: vector reach A 8, B 7; table reach A 138, B 135",
            ),
        ],
        hypothesis: "the core maps it onto the MDP67 page register",
        test: "the ISR runs",
        knob: "PageModel, default Lead3Mdp",
    },
    Entry {
        id: "L3-MMR-37",
        kind: Kind::Mmr,
        standing: Standing::Open,
        tag: Tag::D,
        title: "MMR 0x37 acknowledges ST3_55's request bits 0, 1 and 13",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRS076O",
                "Table 3-9 names it BIOS, a data page pointer storage location",
            ),
            ev(
                Tag::C,
                "firmware",
                "mmap accesses: A 8 (04.08), 6 (06.34), B 6 — BTST of bits 0, 1 and 13, a BAND of bits \
                0-1, reads into a register; none writes it",
            ),
            ev(
                Tag::D,
                "firmware",
                "the idle routine sets ST3_55 bits 0-1 and waits for 0x37 & 3 == 3, clears them after \
                IDLE and waits for 0; the reset handler clears each and waits for its bit; init sets ST3_55 bit 13 \
                and waits for 0x37 bit 13 to clear",
            ),
        ],
        hypothesis: "a read-only status word: its bits 0, 1 and 13 follow ST3_55 bits 0, 1 and 13 once the UPP has \
                     acted on them (the delay [U])",
        test: "the bare boot (the reset handler's waits must end) and the machine's idle path",
        knob: "Lead3Acks { Immediate, Delayed(n) }, default Immediate [S]",
    },
    Entry {
        id: "L3-MMR-5C",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "MMR 0x5C (revision 2 reserves 0x50-0x5F)",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "no mmap access in the vector or table reach of any build; the 2024 analysis's one access was a decode \
                error inside a seven-byte instruction (the image census)",
            ),
            ev(
                Tag::C,
                "firmware",
                "an indirect read found by survey:dsp: the adaptive multi-rate's channel activation walks data words \
                0x00-0x70 through a table pointer still 0 (A 04.08 0x8520CC), 0x5C among them -- L3-MMR-RSVD",
            ),
        ],
        hypothesis: "under the Lead3 a read of 0x5C returns 0 and a write stops, as the rest of L3-MMR-RSVD's block \
                     (survey:dsp; the stop adopted, against the reference, for want of a use); revision 2's is \
                     R2-MMR-RSVD's",
        test: "L3-MMR-RSVD's",
        knob: "",
    },
    Entry {
        id: "L3-MMR-RSVD",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "MMRs 0x4E-0x5F (no SPH, no CDPH; revision 2's reserved block) read 0; a write stops",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "Table 2-2: 00 0050h-00 005Fh reserved (the core's MMR map, ngfxe-cpu-c55x::mmr, stopped there in both \
                page models)",
            ),
            ev(
                Tag::R,
                "US6658578",
                "Tables 26-28 (the stacks in page 0): no SPH, so 0x4E and, CDP paging through MDP, 0x4F name no \
                register under the Lead3 (L3-MMR-5C's reading, and the reference's)",
            ),
            ev(
                Tag::C,
                "firmware",
                "in a call with the adaptive multi-rate (A 04.08, the network assigning speech full rate version 3 in \
                MR122), the channel's activation (0x851FE7) takes a table pointer from the codec's table directory \
                (*(0xE4AB) + 1) that nothing has set yet, 0, into 0x83A1, and the first frame's handler (0x85201C: \
                RPTB over 57 words from that pointer, MOV *AR2, AC0 at 0x8520CC, AADD #2, AR2) expands data words \
                0x00-0x70 by even addresses into +-7 patterns: MMRs 0x4E and 0x50-0x5E among them; the machine stopped \
                at 0x4E (124,255,926 DSP instructions in)",
            ),
            ev(
                Tag::D,
                "firmware",
                "the phone's AMR call works, so the silicon does not stop there; with these reads 0 the call runs on, \
                the megacell's DMA loads the mode's overlays and the DSP's AMR decoder puts out 26.074's reference \
                speech bit for bit (survey:dsp's lle_codecs amr): the values read are not observable in that output",
            ),
        ],
        hypothesis: "a read of MMR 0x4E, 0x4F or 0x50-0x5F returns 0 under the Lead3 [S: the value not observable in \
                     the firmware's use, as L3-MMR-05's and L3-MMR-1F's]; no reached code writes them, so a write \
                     keeps the unknown-access stop; revision 2 keeps SPH and CDPH, and its reserved words are \
                     R2-MMR-RSVD's. Supersedes L3-MMR-5C's stop for reads",
        test: "the core's stop suite (an_unknown_mmr_stops_and_a_declared_one_does_not); the reference's Table 2-2 \
               trial; a call with the adaptive multi-rate in LLE mode (survey:dsp's lle_codecs amr)",
        knob: "",
    },
    Entry {
        id: "L3-RPTC-READ",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "RPTC (MMR 0x44) read by the instruction a single repeat repeats: the iterations left after this one; a \
            write stops",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-390: RPTC 'must not be accessed when it is being decremented in the repeat single mechanism' \
                (pp. 5-392, 5-395, 5-396 and 5-411 too); no page says what such an access reads",
            ),
            ev(
                Tag::C,
                "firmware",
                "the reset handler of the Series 30 builds whose DSP program the MCU unpacks (four read) copies by \
                records of source, destination and length until a length of 0. Their list holds two records and no such \
                end, so the loop takes the first row of the table behind it as a third: 0x8000 bytes from 0x80 to \
                0x2000, RPT CSR over a MOV of data words 0x40-0x403F to 0x1000-0x4FFF. Word 0x44 is RPTC",
            ),
            ev(
                Tag::D,
                "firmware",
                "the phones start, so the silicon does not stop there. The value stays unseen: the copy carries it \
                from word 0x1004 to four more (0x1FC4, 0x2F84, 0x3F44, 0x4F04), and up to the idle screen no code \
                reads one of the five before it is written again; a run in which that read answers another value is \
                the same to its end",
            ),
        ],
        hypothesis: "under the Lead3 the repeated instruction's read of RPTC returns the iterations left after the one \
                     it runs in [S: the firmware's use does not show the value]; its write keeps the stop, and so does \
                     either access under revision 2",
        test: "the core's tests/p_repeat.rs (rptc_read_through_its_mmr_under_a_single_repeat) and the reference's \
               tests/sequencer/repeat.rs (rptc_read_under_a_single_repeat); the start of a Series 30 build whose list \
               has no end",
        knob: "",
    },
    Entry {
        id: "L3-MMR-05",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "MMR 0x05 (reserved for test) reads 0; a write stops",
        pattern: "",
        evidence: &[
            ev(
                Tag::R,
                "US6658578",
                "Table 13 (the CPU's memory-mapped registers, mapped in each of the 128 main data pages): word \
                addresses 02-05 'Reserved for test'",
            ),
            ev(
                Tag::C,
                "SPRU371F",
                "Table 2-2: 00 0005h is 'Reserved (do not use this address)'",
            ),
            ev(
                Tag::C,
                "firmware",
                "the speech encoder's first open after power-on (A 04.08: after the voice recorder's E8/1C, its encode \
                driver 0x01F8AB) runs the encoder's reset (0x01F90E -> 0x4379B2) before it sets the codec's table \
                pointers (0x01F918 -> 0x438E2D, which writes the pointer at the tables' offset 0x12), and the reset's \
                DTX-history fill (0x83B61C: MOV *AR5(#12h), AR5, then RPTBLOCAL over RPT #9 MOV *AR5+, *AR4+, 8 x 10 \
                words) copies from that pointer while it is still 0: data words 0-9, MMRs 0x00-0x09 with 0x05 among \
                them -- an indirect read, which X-MMR-05's census of direct operands could not see; the machine \
                stopped there (pc 0x83B650, 111,460,136 DSP instructions in, within 7 K steps of the E8/1C's take)",
            ),
            ev(
                Tag::D,
                "firmware",
                "the phone's recorder works, so the silicon does not stop there; the ten words land in the DTX \
                history (26.073's dtx_enc_reset shape: 8 x 10 words, then 18 zeroed, the hangover 7, the elapsed \
                count 0x7FFF), which dtx_buffer overwrites frame by frame before the first SID can read it (seven \
                hangover frames and the eighth), and a homing frame's reset refills it from the set pointer: the value \
                read is never heard",
            ),
            ev(
                Tag::C,
                "firmware",
                "the forced ISR runs met the same read: vector 3's handler (A 04.08 0x01E2BE) walks eight words from \
                the pointer at data word 0x4C44, which the run from main's first IDLE leaves 0, so its reads (ADD \
                *AR2+, T1, AR1 at 0x01E321; B 03.10 0x01AE2B) are MMRs 0x00-0x07 and it stopped at 0x05 on the six \
                builds; with the row it runs to its RETI (0x01E365, 109 instructions), its port writes 20 -> 32, and \
                the reference replays it with no divergence (the goldens' v03 rows moved, survey:dsp)",
            ),
        ],
        hypothesis: "a read of MMR 0x05 returns 0 [S: the value is not observable in the firmware's use]; no reached \
                     code writes it, so a write keeps the unknown-access stop; X-MMR-05 (the padded INTM sections' \
                     direct operand @5, a stack word under CPL = 1) stays retired",
        test: "the core's stop suite (an_unknown_mmr_stops_and_a_declared_one_does_not); the voice recorder in LLE \
               mode (survey:dsp's lle_speech)",
        knob: "",
    },
    Entry {
        id: "L3-MMR-1F",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "MMR 0x1F (reserved) reads 0; a write stops",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "Table 2-2: 00 001Fh is reserved (the core's MMR map, ngfxe-cpu-c55x::mmr, has stopped there in both \
                page models)",
            ),
            ev(
                Tag::C,
                "firmware",
                "in a call with the enhanced full rate (B 03.10, the network assigning speech full rate version 2), \
                the speech code's correlation loop (0x041016-0x041039: RPTB over 38 rows, AR1 loaded 0x25 and each \
                row's inner RPTBLOCAL counted by BRC1 = AR1) moves AR1 down a row with MPYM *AR1-, *AR7+, AC0 \
                (0x04102D), and the next instruction loads AC0 afresh (0x041033: MOV *(AR4 + T1) << #16, AC0 :: MOV \
                HI(AC1 << T2), *(AR5 + T0)): its reads are data words 0x25 down to 0x00, the MMRs, 0x1F among them; \
                the machine stopped there (84,015,488 DSP instructions in, ST2_55 0x7000: AR1 linear)",
            ),
            ev(
                Tag::D,
                "firmware",
                "the product is never used -- AC0 is written again before any read of it -- so the value read is not \
                observable in the firmware's use; the phone's enhanced full rate works, so the silicon does not stop \
                there; with the row the call's uplink carries the enhanced full rate's frames, 45.003's CRC over \
                their 65 bits good (survey:dsp)",
            ),
        ],
        hypothesis: "a read of MMR 0x1F returns 0 [S: the value is not observable in the firmware's use, as \
                     L3-MMR-05's]; no reached code writes it, so a write keeps the unknown-access stop",
        test: "the core's stop suite (an_unknown_mmr_stops_and_a_declared_one_does_not); the reference's register \
               trial; a call with the enhanced full rate in LLE mode (survey:dsp's probe)",
        knob: "",
    },
    Entry {
        id: "R2-MMR-RSVD",
        kind: Kind::Mmr,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "on a revision-2 core the reserved MMRs (0x05, 0x1F, 0x2C, 0x2D, 0x50-0x5F) read 0; a write stops",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "Table 2-2 names them reserved, 'do not use this address', and says nothing of what an access does",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the two-stage rate converter of the audio framework's program (2AA784h) moves CDP by T0 with MPYM \
                *AR0, *(CDP + T0), AC0 at 2AA8E9h and clears AC0 two instructions on; AR0 holds the number of steps \
                its table goes on by (loaded at 2AA862h), 5 with the ringing tone of a call, so the other operand is \
                MMR 0x05 of page 0",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "the phone rings and plays music at 44.1 kHz through that converter, so the silicon does not stop \
                there and raises no bus error its software would answer; the number of steps goes with the rates, so \
                the other reserved words are as near as 0x05",
            ),
        ],
        hypothesis: "a read of a reserved MMR returns 0 on revision 2 [S: the value is not observable in the \
                     firmware's use], as on the Lead3 (L3-MMR-05, L3-MMR-1F, L3-MMR-RSVD); no code is known to write one, so a \
                     write keeps the unknown-access stop",
        test: "the core's stop suite (an_unknown_mmr_stops_and_a_declared_one_does_not, \
               a_multiply_may_move_a_pointer_past_a_reserved_register); the reference's Table 2-2 trial and its \
               register trial",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // Behaviours
    Entry {
        id: "L3-INTM-BIT10",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "INTM is ST1_55 bit 10, with the pre-2.2 window",
        pattern: "0100 011E 1010 0011 (BSET 10, ST1_55); 0100 011E 1010 0010 (BCLR 10, ST1_55)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "revision 2 puts INTM at bit 11 and M40 at bit 10; before revision 2.2 an interrupt \
                may be taken within the five instructions after an INTM set",
            ),
            ev(
                Tag::C,
                "firmware",
                "the reset handler sets bit 10 before anything else and pads it with four NOPs; sets \
                and clears: vector reach A 53/52, B 50/49; table reach A 68/65, B 65/63; bit 11 is never set or \
                cleared; 45 of A's 53 vector-reach sets are followed by exactly four NOPs",
            ),
            ev(
                Tag::C,
                "firmware",
                "every ISR entry writes ST1 = 0x0701, bit 10 set and bit 11 clear (L3-ST1-LAYOUT)",
            ),
            ev(Tag::C, "isa-review", "the status registers"),
        ],
        hypothesis: "bit 10 masks the maskable interrupts; the core takes the per-bit table (status::STATUS_BITS)",
        test: "the P unit's interrupt-injection test inside the firmware's critical sections",
        knob: "IntmWindow { Pre22, Rev22 }, default Pre22",
    },
    Entry {
        id: "L3-ST1-LAYOUT",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::D,
        title: "ST1_55 is not revision 2's: SXMD is bit 0, CPL bit 8, ARMS bit 9, INTM bit 10",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "revision 2 puts SXMD at ST1_55 bit 8, SATD 9, M40 10, INTM 11, CPL 14 (reset 0), C54CM 5 and \
                ASM 4-0, and ARMS at ST2_55 bit 15 (reset 0); CPL = 1 makes @k stack-relative, ARMS = 1 turns the \
                T1, pre-modify and bit-reverse operands into *ARn(short(#k))",
            ),
            ev(
                Tag::C,
                "firmware",
                "the words written whole into ST1 (table reach, A 04.08): 0x0701 at every ISR entry (11 sites), \
                0x0301 in main, 0x040D and 0x070D in ISR kernels, 0x002B (103) and 0x006B (27) in the codec library, \
                AND #0xF800 then OR #3 in compiled wrappers (12); the highest bit any sets is 10, and all but one \
                (MOV #0) set bit 0; family B's are the same, with OR #0x2A added",
            ),
            ev(
                Tag::D,
                "firmware",
                "SXMD is bit 0: all 24 clears of it (A; 23 in B) bracket unsigned work, 17 of them a SUBC division \
                loop with the bit set again right after (A 04.08 0x8672F2, 0x867307; B 03.10 0x85360E, 0x853623), the \
                others byte and mask arithmetic; the 32/16 division helper saves it first with BTST #0, mmap(@ST1), TC1 \
                (A 04.08 0x047E6D)",
            ),
            ev(
                Tag::D,
                "firmware",
                "CPL is not bit 14: nothing sets bit 14, yet ISR v09 (A 04.08 0x01E151) writes ST1 = 0x0701 and \
                DP = 0 and reaches the remainder helper (0x867305, through 0x421925, no status write between), which \
                reserves a stack word (AADD #-1, SP) and addresses it as @0; with CPL = 0 that would be data word 0, \
                IER0",
            ),
            ev(
                Tag::D,
                "firmware",
                "ARMS is not ST2_55 bit 15: no write sets it (every ISR entry and wrapper writes ST2_55 = 0, 66 sites \
                in A), yet compiled code reads coherently only with control-mode operands: A 04.08 0x42195D-0x421981 \
                shifts a six-word history by three through *AR3(short(#3)) and refills slots 3, 4 and 5; read with \
                DSP-mode operands (*AR3(T1), *+AR3, *-AR3) the same bytes overwrite the slots just filled and write \
                twelve words away; A 04.08 0x4242F4 (B 03.10 0x427DA2) multiplies the low word of a 32-bit stack \
                element at AR7 = SP + 2 as *AR7(short(#1)) and stores the product back through AR7, where DSP-mode \
                *(AR7 + T1) would first move AR7 by a sample shifted left by eight",
            ),
            ev(
                Tag::D,
                "firmware",
                "CPL is bit 8 and ARMS bit 9: the C-context words set exactly bits 0, 8 and 9 (with INTM); the \
                library routine at A 04.08 0x85EE43 clears bits 8 and 9, loads DP from a structure and reads DP-page \
                words; after BSET #9 at 0x85EF2F it reads @57h and @5 as the same words as before (the same flag test, \
                the same pointer), so bit 9 does not switch direct addressing; code that clears bit 9 relies on the \
                DSP-mode operands (0x850132 clears it, then stores through *(AR4 + T1) in a loop that steps AR4 by \
                T1 = 16 around a circular buffer, where the control-mode *AR4(short(#1)) would never advance AR4)",
            ),
            ev(
                Tag::C,
                "firmware",
                "bits 1-6 are arithmetic modes: bit 1 is set just before a multiply and cleared right after it, bit 3 \
                held through the shift and store that follow (A 04.08 0x42426B-0x42427A); bits 2 and 3 are in the ISR \
                kernels' words, bits 1, 3, 5 and 6 in the library's, bits 2-4 in an OR #0x1C (0x866ED1); bits 11-15 \
                are in no word and never set or cleared",
            ),
            ev(
                Tag::C,
                "firmware",
                "bit 11 (asked for M40): no constant ST1 word sets it, and the two register writes to ST1 restore a \
                saved value (0x828CCE) or OR in bits 2-4 (0x866ED4); nothing sets or clears it",
            ),
            ev(
                Tag::R,
                "US6658578",
                "the patent's ST1 layout (Table 22, read by the reference, survey:dsp): SXMD 0, SATD 1, M40 2, FRCT 3, \
                RDM 4, SMUL 5, SATA 6, CPL 8, ARMS 9, INTM 10 -- every ST1 position the firmware fixes (bits 0, 8, 9, \
                10) where the firmware's use places it, as are ST0's TC1 9, TC2 10, ACOV0 12, ACOV1 13, ST2's CDPLC \
                and ARnLC, and ST3's two idle requests at bits 1-0",
            ),
            ev(
                Tag::S,
                "reference-log",
                "each of the patent's names fits the firmware's use of its bit: bit 1 set just before a multiply and \
                cleared after it (SATD); bits 1, 3 and 5 set together around family B's multiplies (SATD, FRCT and \
                SMUL: the fractional saturating multiply of the ETSI operators); bits 2-4 set by OR #1Ch (M40, FRCT, \
                RDM); bit 6 toggled around rounded multiplies and address arithmetic (SATA)",
            ),
            ev(
                Tag::R,
                "US6658578",
                "Table 22 names bits 11-15 XCND, XCNA, ABORTI, EALLOW and DBGM (section 4.1.2): XCND and XCNA save a \
                pending execute-conditionally's context across an interrupt, 'can't be written by the user software', \
                are 'always read as 0 by the user software' and are set at reset; ABORTI and EALLOW are cleared at \
                reset, DBGM set -- so bit 11 resets to 1 (survey:dsp: the core's \
                value, which the N-version reference now takes); whether it reads as 0 and ignores writes on the \
                Lead3 is open (every ST1 word the firmware writes clears it, and none reads it alone)",
            ),
        ],
        hypothesis: "the Lead3's ST1_55 holds SXMD at bit 0, CPL at 8, ARMS at 9 and INTM at 10 (ARMS is not in \
                     ST2_55); bits 1-6 hold the arithmetic modes revision 2 keeps elsewhere in US 6,658,578's order -- \
                     SATD 1, M40 2, FRCT 3, RDM 4, SMUL 5, SATA 6 [S: the register's reading since the core met its \
                     reference, a delta source's layout that bears out every position the firmware fixes; the status \
                     table carries it], so RDM's and SATA's revision-2 positions (ST2_55 bit 10, ST3_55 bit 5) are \
                     vacated; the firmware leaves bits 11-15 at their reset values, bit 11's 1 [R: the patent's XCND, \
                     set at reset]",
        test: "(1) the bare boot and the ISR runs: the ISRs' C code and the run-time helpers run right only under this \
               layout (a division with an operand of 0x8000 or more decides SXMD, IER0 left alone decides CPL, the \
               history shift decides ARMS); (2) bits 1-6: the codec kernels' known answers under each assignment of \
               the arithmetic modes to them, the ETSI operators' saturation and fractional corners deciding",
        knob: "StatusLayout { Rev2, Lead3 }, default Lead3 (the core's); the manuals' worked examples and the row differential run in Rev2",
    },
    Entry {
        id: "L3-ST0-LAYOUT",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::D,
        title: "ST0_55 is not revision 2's: TC1 is bit 9, TC2 bit 10, AC0's overflow flag bit 12, AC1's bit 13",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "revision 2 puts ACOV1 at ST0_55 bit 9, ACOV0 10, CARRY 11, TC2 12, TC1 13, ACOV3 14, ACOV2 15, and \
                DP[15:7] in bits 8-0",
            ),
            ev(
                Tag::C,
                "firmware",
                "sets/clears (table reach A): bit 9 2/2, bit 10 25/28, bit 12 3/9, bit 13 0/1; bits 11, 14 and 15 are \
                never set or cleared; the vector reach sets or clears none",
            ),
            ev(
                Tag::D,
                "firmware",
                "TC2 is bit 10: the codec library clears bit 10, sets it under a condition and then branches on TC2 \
                (A 04.08 0x82DED5-0x82DEEF: BSET #10 paired with XCCPART AC1 == #0 and with XCCPART AC0 > #0, then BCC \
                TC2; 0x82AEAA-0x82AEBF: then BCC !TC2)",
            ),
            ev(
                Tag::D,
                "firmware",
                "TC1 is bit 9: a caller sets bit 9 before calling code that executes on XCC TC1 (A 04.08 0x8488AA and \
                0x848919 -> 0x8489FD), and a loop that stores on XCCPART TC1 starts after a BCLR of bit 9 (0x8434D0)",
            ),
            ev(
                Tag::D,
                "firmware",
                "bit 12 is AC0's overflow flag: the energy routines clear it before a sum of squares into AC0 (SQRM, \
                RPT SQAM) and read it after through the alias to choose a rescaled pass, restoring it as they found it \
                (A 04.08 0x826A1E-0x826A3D; 0x8216BC, 0x821952); bit 13 is cleared before a squared-distance loop that \
                accumulates in AC1 (0x82E4F9)",
            ),
            ev(
                Tag::C,
                "firmware",
                "an any-overflow test reads bits 12, 13, 14 and 15 of the alias 0x06 in turn (A 04.08 0x8268E0), and \
                the routine after it clears the four with AND #0x0FFF through the alias (0x826904): bits 12-15 are the \
                four overflow flags",
            ),
        ],
        hypothesis: "the Lead3's ST0_55 holds TC1 at bit 9, TC2 at 10, and the accumulators' overflow flags at 12-15 \
                     (AC0 at 12, AC1 at 13; AC2 and AC3 at 14/15 in an order [U]); CARRY is the one flag left, at bit \
                     11 [U]; DP[15:7] stays in bits 8-0 [U]",
        test: "the ISR runs and the codec runs: the energy routines' rescaled pass taken exactly when AC0 overflows; \
               the TC1 and TC2 branches after BSET/BCLR of bits 9 and 10",
        knob: "StatusLayout { Rev2, Lead3 }, default Lead3",
    },
    Entry {
        id: "L3-ALIAS-OPEN",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::D,
        title: "the protected alias 0x06 hides nothing the firmware reads or clears",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "at the C54x aliases 0x06, 0x07 and 0x1D a write to a protected bit has no effect and the bit reads 0 \
                (Figure 2-16: ST0_55 bits 13-15, ST1_55 bits 5 and 10, ST3_55 bits 5, 7 and 12-15)",
            ),
            ev(
                Tag::D,
                "firmware",
                "the any-overflow test reads ST0 bits 13, 14 and 15 through 0x06 (A 04.08 0x8268E0) and the routine \
                after it clears them there with AND #0x0FFF (0x826904); with revision 2's protection the test would \
                always read 0 for three of its four flags and the clear would leave them set",
            ),
            ev(
                Tag::U,
                "firmware",
                "the words written to ST1 through 0x07 set bits 5 and 10 (0x002B, 0x0701), but nothing yet shows \
                whether those writes take",
            ),
        ],
        hypothesis: "the Lead3's aliases are plain views of their registers (at least 0x06)",
        test: "the ISR runs: the any-overflow test answers true after an overflowing accumulation",
        knob: "AliasProtect { Rev2, None } (proposed), default None",
    },
    Entry {
        id: "L3-ST1-BIT5",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::U,
        title: "ST1_55 bit 5: an arithmetic mode family B's compiled code sets, not C54CM",
        pattern: "0100 011E 0101 0011 (BSET 5, ST1_55); 0100 011E 0101 0010 (BCLR 5, ST1_55)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "revision 2's C54CM (reset 1): with it set, *ARn(T0) and *(ARn +/- T0) index with AR0, BK03 serves \
                every AR, T2 mirrors ASM and block repeats use the level-0 registers only",
            ),
            ev(
                Tag::C,
                "firmware",
                "sets/clears: vector reach A 0/0, B 3/3; table reach A 7/1, B 61/59; B also ORs 0x2A into ST1 \
                (bits 1, 3, 5; 6 sites); both families' library words 0x002B and 0x006B set it; the ISR words and the \
                wrappers' AND #0xF800 clear it",
            ),
            ev(
                Tag::C,
                "firmware",
                "B sets it around compiled multiplies together with bits 1 and 3 where A's build of the same routine \
                sets bits 1 and 3 (and 6) only: the piecewise-linear interpolation (A 04.08 0x820218, B 03.10 \
                0x820225) and the 32 x 16 multiply (A 04.08 0x42426B, B 03.10 0x427D43)",
            ),
            ev(
                Tag::D,
                "firmware",
                "not C54CM: at B 03.10 0x82022A-0x82023A the code loads T0 with the slope table's base, reads \
                *AR2(T0) with bit 5 set, then loads T0 from AR0 (the intercept table's base) for the next read; with \
                C54CM's AR0-for-T0 rule the first load would be dead and the multiply would read the intercept table",
            ),
        ],
        hypothesis: "SMUL by US 6,658,578's mode order (L3-ST1-LAYOUT) [S]: saturation on multiplication, which B's \
                     compiler sets around fractional multiplies with bits 1 and 3 (SATD, FRCT) where A's build of the \
                     same routines does not; whether it changes these routines' values is [U]",
        test: "family B's codec known answers; its name falls out of L3-ST1-LAYOUT's test (2)",
        knob: "",
    },
    Entry {
        id: "L3-IDLE-ICR0",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::D,
        title: "an IDLE with ICR's CPU domain (bit 0) clear does not stop the core -- ICR = 0 among them",
        pattern: "0111 1010 xxxx xxxx xxxx xxxx xxxx 110x (IDLE)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::D,
                "firmware",
                "main's initialisation writes 0 to ICR (port 0x0001) and executes IDLE while \
                IER0 and IER1 are 0 (cleared by the reset handler, first set later in the same function) and INTM is \
                set: nothing maskable could end an idle, yet the code after it runs (A 04.08 0x84B9C1; every build)",
            ),
            ev(
                Tag::D,
                "firmware",
                "two IDLEs run with ICR's bit 0 clear and other bits kept or set: one reads ICR, clears bits 0 and 1, \
                writes it, idles and writes the value back at once (A 04.08 0x800249); one sets bit 1, clears bits 0 \
                and 4, idles and restores ICR at once (A 04.08 0x8849FC) -- code shaped to idle other domains while \
                the CPU runs on; the one IDLE that waits (0x882968, after the handshake's poll of MMR 0x37) follows \
                a write that sets bits 0-4 (survey:dsp's census of the IDLE sites)",
            ),
        ],
        hypothesis: "IDLE idles the domains ICR selects, the CPU only when bit 0 (TI's CPU domain on its C55x devices \
                     [S]) is set; with bit 0 clear the core continues, whatever the other domains' bits -- with \
                     none selected likewise (survey:dsp: the row's scope)",
        test: "the bare boot reaches main's first real IDLE past this one",
        knob: "IdleIcrZero { Continue, Stop }, default Continue",
    },
    Entry {
        id: "L3-IDLE-HANDSHAKE",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::D,
        title: "the idle handshake: ST3_55 bits 0-1 requested, MMR 0x37 bits 0-1 acknowledged",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "firmware",
            "the idle routine (A 04.08 0x01F4FF) sets bits 1 then 0, polls 0x37 & 3 == 3, \
            pads with NOPs, executes IDLE, clears bits 1 and 0, polls 0x37 & 3 == 0; v24's handler releases a pending \
            request the same way",
        )],
        hypothesis: "revision 2's SST/SMUL semantics do not apply to these bits on the Lead3",
        test: "the machine's idle path: the DSP reaches IDLE and wakes",
        knob: "Lead3Acks, default Immediate [S]",
    },
    Entry {
        id: "L3-CACLR-ACK",
        kind: Kind::Behaviour,
        standing: Standing::Open,
        tag: Tag::D,
        title: "the cache clear: ST3_55 bit 13 set, MMR 0x37 bit 13 polled until clear",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "init sets ST3_55 bit 14 then bit 13 and waits until 0x37 bit 13 reads 0 (A \
            04.08 0x01E943-0x01E955)",
            ),
            ev(
                Tag::C,
                "SPRU371F",
                "section 2.10.4.1: CACLR stays 1 until the flush \
            completes",
            ),
        ],
        hypothesis: "revision 2's CACLR protocol with the completion shown in 0x37",
        test: "the bare boot passes init's wait",
        knob: "Lead3Acks, default Immediate [S]",
    },
    Entry {
        id: "L3-CIRC-BSA",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "circular buffers start at BSAxx (not revision 1's BOFxx offsets)",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "dsp-seams",
                "section 2.2 asks whether the Lead3 has revision 1's BOFxx or revision 2's BSAxx",
            ),
            ev(Tag::R, "US6363470", "Table 1 pairs BOF01 and BOF67 with the pointers"),
            ev(
                Tag::D,
                "firmware",
                "the MDI ring code loads BSA23 = 0x6000 / BSA45 = 0x60FA with BK = 250 and indexes \
                the rings with the element cursors 0-249 as the AR, circular bit set: the address is BSA + AR, \
                revision 2's rule",
            ),
        ],
        hypothesis: "revision 2's circular addressing with the BSA registers",
        test: "the machine's MDI traffic (the first d2m post and m2d read land in the API RAM rings)",
        knob: "",
    },
    Entry {
        id: "L3-DUAL-ONE-MOD",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "an Xmem and a Ymem that leave one auxiliary register at one value move it once",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 3.4.2's note on the dual AR indirect operands rejects two different modifications of one \
                auxiliary register and allows one of the two unmodified; the same modification twice it does not name",
            ),
            ev(
                Tag::S,
                "SPRU374G",
                "section 1.4.2.6: a dual instruction's two halves name its one coefficient operand with one \
                modification (MAC *AR2+, *CDP+, AC0 :: MAC *AR3+, *CDP+, AC1), and CDP moves once -- the same \
                modification written in both halves as one, by analogy",
            ),
            ev(
                Tag::C,
                "firmware",
                "v4's circular FIR (A 04.08 0x01D37A, A 06.34 0x01D3A6, family B 0x019FF8) ends each sample with \
                MAC *AR4+, uns(*CDP), AC3 :: MAC *AR4+, uns(*CDP), AC0, the second member's AC0 dead; AR4 walks the \
                N + 1 feed-forward taps in a circular buffer of N + 1 and is back where it began after each sample \
                only if this instruction moves it by one",
            ),
            ev(
                Tag::D,
                "firmware",
                "survey:dsp's experiment on the six builds (tests/tests/dsp_dual_pointer.rs): with synthesised taps and \
                samples the kernel's output is the FIR of its taps in 24 of 24 samples when both members read one \
                word and AR4 advances once, in 3 of 24 when it advances twice",
            ),
            ev(
                Tag::D,
                "firmware",
                "a soft-dual packet's Xmem and Ymem likewise (L3-SD-MEM, survey:dsp): B 03.10 0x826442 and 0x82645C read \
                one word into both members with *AR5+ twice, then split it into a word index and a bit index, AR5 \
                advancing once a packet (0x826470 does the same with *AR5 twice)",
            ),
        ],
        hypothesis: "both members form their addresses from the register's one value, as every operand of an \
            instruction does, and both address units write the one result they computed: when the two results are one \
            value the register takes it once -- the same modification twice [D], two modifications that happen to meet \
            [S]; two members that leave one register at two values stop (the manual rejects them, and no evidence \
            reaches them), as does CDP modified by an Smem and a Cmem; a soft-dual packet's Xmem and Ymem \
            (L3-SD-MEM) follow the same rule; revision 2 has it too (R2-DUAL-ONE-MOD)",
        test: "tests/tests/dsp_dual_pointer.rs: the circular FIR against the FIR of its taps, per reading; the core's \
            tests/dual_pointer.rs and the reference's tests/addressing.rs by hand; the N-version suites the row differential and the program differential, \
            both sides",
        knob: "",
    },
    Entry {
        id: "R2-DUAL-ONE-MOD",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core too an Xmem and a Ymem that leave one auxiliary register at one value move it once",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 3.4.2's note: the assembler rejects two different modifications of one auxiliary register; \
                the same modification twice it does not name",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "five places in each phone: the narrowband AMR encoder's MPY *AR2+, *CDP, AC1 :: MPY *AR2+, *CDP, AC2 \
                and MAS *AR3-, *CDP, AC2 :: MAC *AR3-, *CDP, AC1 at 43A2h and 43A6h, the wideband encoder's second of \
                the two at 5212h and 5221h and its packet MPYM *AR3+, AC3, AC1 || MOV *AR3+, T3 at 4800h; none moves \
                one register two ways",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "both encoders form a[i] + a[n - i] and a[i] - a[n - i] of their predictor there (n = 11 and 16). The \
                wideband one takes a[i] by *AR2+ alone and a[n - i] by the dual *AR3-, eight times each: the two meet \
                in the middle only if AR3 moves once",
            ),
        ],
        hypothesis: "as L3-DUAL-ONE-MOD, a soft-dual packet's two operands among it; two members that leave one register \
            at two values stop, as does CDP modified by an Smem and a Cmem",
        test: "the core's tests/dual_pointer.rs and the reference's tests/addressing.rs in both models; the row and \
            program differentials; the encoder on the core against an open implementation of its standard, bit for bit",
        knob: "",
    },
    Entry {
        id: "L3-REV-CIRC",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a bit-reversed pointer configured circular moves with reverse carry, its buffer start added to the \
                address, its index held to no buffer",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.5.3.9's note to *(ARn + T0B/AR0B) and *(ARn - T0B/AR0B): 'ARn cannot be used as a circular \
                pointer. If ARn is configured in ST2_55 for circular addressing, the corresponding buffer start \
                address register value (BSAyy) is added to ARn, but ARn is not modified so as to remain inside a \
                circular buffer' (SPRU375G p. 3-10 alike); the operand's table above it: the address [BSAyy +] ARn, \
                ARn modified by T0 with reverse carry, 'see Note about circular addressing restriction'",
            ),
            ev(
                Tag::D,
                "SPRU371F",
                "the note's last clause reads two ways: ARn not modified at all, so that it stays inside its buffer -- \
                the reading the core's A unit and the reference both took -- or ARn not modified the way a circular \
                pointer is, kept inside a buffer, as its first sentence says ('cannot be used as a circular pointer') \
                and the table's step 2 does not except; the firmware below needs the second",
            ),
            ev(
                Tag::C,
                "firmware",
                "the FFT of the DSP's downlink speech processing, on the six builds (A 04.08 and 06.34 0x827274, its \
                bit-reversal loop 0x82729B-0x82729E; B 03.10, 04.10, 04.20 and 04.40 0x827376, 0x82739D-0x8273A0), \
                sets ST1_55 = 0x004B (ARMS = 0: DSP mode, L3-ST1-LAYOUT), loads BSA23 with its output buffer, sets \
                AR2LC and AR2 = 0, and copies its N complex words with MOV dbl(*AR1+), AC0 then MOV AC0, dbl(*(AR2 + \
                T0B)), T0 = N, before it sets BK03 for its butterflies: a bit-reversed copy only if AR2 moves -- with \
                the pointer unmodified every element lands on one word pair",
            ),
            ev(
                Tag::C,
                "firmware",
                "the same FFT's first call, in the boot (A 04.08 near step 70.5 M, N = 128, T0 = 80h): BK03 = 24 while \
                the bit-reversed index runs to 2N - 2 = 254, so no circular pointer's index rule can hold there (with \
                the pointer held to its buffer the ISS stopped at 0x82729E); the replay's calls have BK03 = 300 and \
                128 with 2N = 128",
            ),
            ev(
                Tag::C,
                "firmware",
                "survey:dsp's runs of the voice recorder's replay (A 04.08 and 06.34, LLE mode): with the pointer \
                unmodified the processing's frame after its inverse FFT is noise-like and saturated and the earpiece \
                carries a 20 ms-periodic sound (survey:dsp's open replay); with it moving, the frame after the inverse \
                FFT is the tone and the replay plays the recorded 1 kHz at 1000.00 Hz, on both builds",
            ),
            ev(
                Tag::D,
                "firmware",
                "the library configures the pointer circular only to have its buffer's start added to a bit-reversed \
                index -- the note's second reading: the Lead3 forms BSAyy + ARn, moves ARn with reverse carry and \
                holds its index to no buffer",
            ),
        ],
        hypothesis: "under the Lead3 *(ARn + T0B) and *(ARn - T0B) (AR0B when C54CM = 1) on a circular ARn address \
            BSAyy + ARn and modify ARn with reverse carry, as on a linear ARn; its index is held to no buffer (BK and \
            the circular index rules do not apply: the pointer is no circular pointer, only its BSAyy is added), BSAyy \
            + ARn past FFFFh still stops; revision 2 reads the note the same way (R2-REV-CIRC)",
        test: "the core's tests/addressing.rs and the reference's tests/addressing.rs (a bit-reversed circular pointer \
            under each model, and the FFT's copy at its boot call, failing without the row); tests/tests/lle_speech.rs \
            (the recorder's replay plays the tone the microphone heard)",
        knob: "",
    },
    Entry {
        id: "L3-CIRC-INDEX",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a circular pointer's index is held to no range: an unmoved pointer addresses BSAxx + pointer, a moved \
                one is corrected once",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.11.2 asks the programmer for a pointer inside its buffer ('load the selected pointer ... \
                with a value from 0 to (buffer size - 1)') and says nothing of what one outside it does",
            ),
            ev(
                Tag::R,
                "US6363470",
                "Table 2, the circular unit's algorithm: one sum of index and step, one comparison (with BKxx for a \
                step of 0 or more, with 0 for one below) and one correction by BKxx, with no condition on the index; \
                the address beside it: BOFxx plus 'the old content of the ARx register' for every addressing mode \
                that does not move its pointer first; its step S4 asks for a pointer inside the buffer 'before any \
                pointer modification occurs' only",
            ),
            ev(
                Tag::C,
                "firmware",
                "the speech coder of a voice recorder and its voice tags, in both of the phone's builds (06.04 and \
                06.20, the 8-tap lattice filter at 0x82EB5C): MACR.CR *AR7, *CDP+, AC1 :: MACR *AR0+, *CDP+, AC3 at \
                0x82EBA7 with AR7 = 29h, MDP67 = 0 and BSA67 = 0 set at the filter's entry, BK03 and BKC = 8 likewise, \
                BK47 not: it holds another routine's 32, so AR7's index, 41, is outside it",
            ),
            ev(
                Tag::C,
                "firmware",
                "the same read of *AR7 = 29h under .CR in a two-DSP die's firmware (05.50, its A-DSP at 0x820F17, run \
                as a call is answered), BK47 never written: a buffer of no words",
            ),
            ev(
                Tag::D,
                "firmware",
                "word 29h of page 0 is the MMR AC3H: the filter's state, which the second member accumulates in AC3 \
                and the first multiplies back, only if the address is BSA67 + AR7 itself",
            ),
            ev(
                Tag::C,
                "firmware",
                "with that address the same phone's recorder (06.20) plays a recording back as it went in: five tones \
                of 500 to 2,300 Hz within 2 Hz, in their order and at their half seconds; its voice tags and voice \
                commands are recognised, another word is not",
            ),
        ],
        hypothesis: "under the Lead3 a circular operand that leaves its pointer alone addresses BSAxx + pointer \
            whatever the pointer and BKxx hold, BKxx = 0 included [D]; one that moves or offsets it adds its step to \
            the index (the pointer's N low bits, 2^N the least above BKxx) and corrects once by BKxx, as Table 2 has \
            it, from any index [R]: a step the manual allows then always leaves an index of N bits; a move with BKxx \
            = 0, a step past the manual's bound and BSAxx + pointer past FFFFh still stop; revision 2 has a rule of \
            its own for the index (R2-CIRC-INDEX) and for a buffer of no words (R2-CIRC-ZERO)",
        test: "the core's tests/addressing.rs and the reference's tests/addressing.rs (a pointer outside its buffer, \
            unmoved and moved, under each model; the filter's read of AC3H), and the N-version suites' mode matrices \
            with indices outside the buffer",
        knob: "",
    },
    Entry {
        id: "R2-CIRC-ZERO",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core a circular pointer whose buffer has no words moves as a linear one",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.11.2 asks the programmer to load the buffer's size and says nothing of a size of 0",
            ),
            ev(
                Tag::R,
                "US6363470",
                "Table 2, the circular unit's algorithm: one sum of pointer and step, one comparison and one correction \
                by BKxx, which by 0 is none",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the narrowband AMR encoder has 13 instructions with .CR; at 11 of them BK03, BK47 and BKC are 0, as \
                each of its routines leaves them, and *(ARn + T0) or *(ARn - T0) is the operand. Its searches set AR2LC \
                and AR4LC as well with those sizes at 0 (2949h)",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "MOV.CR *(AR3 + T0) << #16, AC1 at 290Dh and the next one through AR4, T0 = 5: both pointers go to the \
                stack right behind them and come back at the loop's end, where nothing else moves them, and the loop \
                goes over every fifth sample only if the two instructions moved them by five",
            ),
        ],
        hypothesis: "with BKxx = 0 a circular pointer moves by its step over all its 16 bits, with BSAxx added to the \
            address and no rule on index or step. The Lead3 keeps its stop at a move with BKxx = 0 (L3-CIRC-INDEX)",
        test: "the core's tests/addressing.rs and the reference's tests/addressing.rs; the row differential and the \
            mode matrices, whose buffer sizes have 0 among them; the encoder on the core against an open \
            implementation of its standard, bit for bit",
        knob: "",
    },
    Entry {
        id: "R2-CIRC-INDEX",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core too a circular pointer's index is held to no range",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.11.2 asks the programmer for a pointer inside its buffer ('load the selected pointer ... \
                with a value from 0 to (buffer size - 1)') and says nothing of what one outside it does",
            ),
            ev(
                Tag::R,
                "US6363470",
                "Table 2, the circular unit's algorithm: one sum of index and step, one comparison and one correction \
                by BKxx, with no condition on the index",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the MP3 decoder's synthesis filter, in both phones' files: AR3LC and AR4LC set, BK03 = BK47 = 400h, \
                AR4 loaded with the ring's place; MOV AR4, AR3 and ADD T2, AR3 with T2 = 40h, a plain sum; then ASUB \
                T2, AR3 before the first access through AR3. The ring's place at a file's start is 3C0h, so ASUB finds \
                AR3 = 400h",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "the subtraction undoes the sum, and the filter means the ring's place: 400h - 40h with no correction, \
                as Table 2 has it",
            ),
        ],
        hypothesis: "revision 2 follows the Lead3's rule for the index (L3-CIRC-INDEX): an unmoved circular pointer \
            addresses BSAxx + pointer whatever the pointer and BKxx hold, a moved one is corrected once by BKxx from \
            any index. BSAxx + pointer past FFFFh still stops; the step's own rule is R2-CIRC-STEP",
        test: "the core's tests/addressing.rs and the reference's tests/addressing.rs (a pointer outside its buffer, \
            unmoved and moved, under each model), the core's tests/a_unit.rs (the filter's step); the mode matrices, \
            whose circular pointers lie outside their buffer in one state of four",
        knob: "",
    },
    Entry {
        id: "R2-CIRC-STEP",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core a step longer than the circular buffer is corrected once, as any other",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.11.2 asks the programmer for less ('make sure that the absolute value of that amount is \
                less than or equal to (buffer size - 1)') and says nothing of what more does",
            ),
            ev(
                Tag::R,
                "US6363470",
                "Table 2, the circular unit's algorithm: one sum of index and step, one comparison and one correction \
                by BKxx, with no condition on the step in it. The text asks for step registers 'lower than or equal to \
                the buffer size BKxx', and builds the new ARx 'from the modified virtual buffer index ... and the high \
                (15-N) bits of the old content': nothing on an index of more bits",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the MP3 decoder's synthesis filter, in both phones' files: AR2LC-AR5LC set, BK03 = BK47 = 400h, T0 = \
                80h, AR7 = 402h. Each round takes eight steps of T0 through every pointer, the whole ring, then moves \
                two of them by ASUB AR7 with 402h and, after ASUB #4h, AR7, the other two by ASUB AR7 with 3FEh",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "by Table 2 402h is two words back and 3FEh two words on, the two halves of a window filter's fold, \
                which go through the ring towards each other. Over the ring's 16 places the loops make the step of 402h \
                from the indices 2 to 3FEh only, so it always ends inside the ring",
            ),
        ],
        hypothesis: "under revision 2 a step of any length (an offset, a constant, T0, AR0, T1) is corrected once by \
            BKxx, whether that brings the index back into the buffer or leaves it outside. Where it leaves an index \
            below 0 or one of more than N bits (2^N the least above BKxx), which no program seen does and no source \
            decides [U], the core stops. The Lead3 stops at any step past BKxx (L3-CIRC-STEP)",
        test: "the core's tests/a_unit.rs (the filter's two steps from every place it takes them, the steps that leave \
            the ring, the stops) and tests/addressing.rs, the reference's tests/addressing.rs, and the N-version \
            suites' mode matrices with steps of up to twice the buffer",
        knob: "",
    },
    Entry {
        id: "R2-REV-CIRC",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "on a revision-2 core too a bit-reversed pointer configured circular moves with reverse carry, its \
                buffer start added to the address, its index held to no buffer",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.5.3.9's note to *(ARn + T0B/AR0B): 'If ARn is configured in ST2_55 for circular addressing, \
                the corresponding buffer start address register value (BSAyy) is added to ARn, but ARn is not modified \
                so as to remain inside a circular buffer', which reads two ways (L3-REV-CIRC)",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the complex FFT of the audio framework's program (2AEE52h) clears ARMS, sets AR1LC, loads BSA01 with \
                its output buffer, sets AR1 = 0 and copies its N complex words with MOV dbl(*AR4+), AC0 then MOV AC0, \
                dbl(*(AR1 + T0B)) (2AEE80h-2AEE83h), T0 = N, before it sets BK03 for its butterflies: the loop of the \
                Lead3's firmware with other registers",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "with AR1 unmodified every element lands on one word pair, the FFT of a single tone has nothing of the \
                tone, and what the loudspeaker's dynamic range control makes of any music is one 10 ms piece over and \
                over; with AR1 moving the FFT is the transform and the tone comes out as it went in",
            ),
        ],
        hypothesis: "on revision 2 *(ARn + T0B) and *(ARn - T0B) (AR0B when C54CM = 1) on a circular ARn address BSAyy \
            + ARn and modify ARn with reverse carry, as on a linear ARn; its index is held to no buffer, BSAyy + ARn \
            past FFFFh stops: the Lead3's rule (L3-REV-CIRC), read from the same note",
        test: "the core's tests/addressing.rs and the reference's tests/addressing.rs (a bit-reversed circular pointer \
            and the FFT's copy under each model); the row differential and the mode matrices, whose circular pointers \
            take every modifier",
        knob: "",
    },
    Entry {
        id: "L3-CIRC-STEP",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a programmed step may be the whole circular buffer, which brings the pointer back to where it was",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "section 6.11.2 asks the programmer for less ('make sure that the absolute value of that amount is \
                less than or equal to (buffer size - 1)') and says nothing of what more does",
            ),
            ev(
                Tag::R,
                "US6363470",
                "Table 2, the circular unit's algorithm: one sum of index and step, one comparison and one correction \
                by BKxx, with no condition on the step: a step of BKxx up reaches it and loses it again, one down \
                falls below 0 and gains it",
            ),
            ev(
                Tag::C,
                "firmware",
                "the text phone's sound code in a two-DSP die's firmware (05.50, its A-DSP at 0x8473BA): a ring of \
                BK47 = 29h words with its start, size, fill and write index in memory; the reader loads the write \
                index into AR4 and the fill into T0 and finds the oldest word by ASUB T0, AR4 (0x8473E3), with no \
                case for a full ring; as a call is answered with the text phone in use, the fill is 29h",
            ),
            ev(
                Tag::C,
                "firmware",
                "the same reader in a one-DSP die's firmware (06.34, 0x860786), which makes the step as the phone \
                rings with the text phone in use",
            ),
            ev(
                Tag::D,
                "firmware",
                "the oldest word of a full ring lies at its write index, which the one correction gives",
            ),
        ],
        hypothesis: "under the Lead3 a programmed step (an offset, a constant, T0, AR0, T1) of BKxx is corrected once \
            as any other, so the index stays; a longer one still stops; revision 2 has its own rule (R2-CIRC-STEP)",
        test: "the core's tests/a_unit.rs (the ring's reader at every fill to the full one, one more \
            stopping) and tests/addressing.rs, the reference's tests/addressing.rs, and the N-version suites' mode \
            matrices with steps of the whole buffer",
        knob: "",
    },
    Entry {
        id: "L3-PAIR-ONE-WORD",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a parallel pair whose two members write one data word in one phase with one value writes it once",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.2's rule for parallel instructions: 'A particular register or memory location can only be \
                written once per pipeline phase'; SPRU371F section 1.6's note: 'In the event of a dual data write to \
                the same address, the result is undefined'",
            ),
            ev(
                Tag::C,
                "firmware",
                "the downlink speech processing's clearing loop, on the six builds (A 04.08 and 06.34 0x827775-0x827777, \
                B 03.10, 04.10, 04.20 and 04.40 0x827877-0x827879): RPT CSR with CSR = 40h - 39h = 7, then MOV AC0, \
                *AR1+ || MOV AC0, *AR3-, AR1 = AR0 + 3Ah rising and AR3 = AR0 + 46h falling, AC0 = 0: the two pointers \
                meet at AR0 + 40h in the seventh iteration, where both members write that word with AC0 in one phase \
                -- at every pass of the loop, on a call's downlink whenever the far end's speech reaches the \
                processing's path through it (survey:dsp: B 03.10 with the far end playing 46.010's Seq05h, and with \
                the echo far end at a hang-up; the ISS stopped there both times)",
            ),
            ev(
                Tag::D,
                "firmware",
                "the loop clears the words 3Ah-46h of the processing's buffer from both ends at once (a band around \
                its transform's midpoint 40h): the code needs each word to end 0 and writes the meeting word with one \
                value from both members, so either member's write standing leaves the word as the code wants it; the \
                phone's own code does it in its calls, so the Lead3 does not fail on it",
            ),
        ],
        hypothesis: "under the Lead3 a pair's two members' writes of one data word in one phase that carry one value \
            write it once, the word taking the value (which member's write stands cannot be told apart); two values \
            stop, which stands being undocumented [U]; one member's own two writes of a word -- a lone instruction's \
            dual write too, SPRU371F section 1.6's undefined case -- stop, the evidence being the two members' (GPRS \
            in LLE mode); a memory-mapped register or a port written twice stops as before; revision 2 keeps the \
            manual's rule (undefined: a stop)",
        test: "the core's tests/pairs.rs and the reference's tests/sequencer.rs (a pair writing one word with one value \
            runs under the Lead3 and stops under revision 2; with two values it stops under both); \
            tests/tests/lle_codecs.rs (a call's downlink speech passes the processing's clearing loop)",
        knob: "",
    },
    Entry {
        id: "L3-PAIR-STATUS",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "a status bit both members of a parallel pair write in one phase takes the second member's value",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.2's rules for parallel instructions: 'When both instructions in a parallel pair modify a \
                status bit, the value of that status bit becomes undefined' -- undefined, not a violation: a register \
                or memory location written twice is the rule 'A particular register or memory location can only be \
                written once per pipeline phase', a status bit is not among them",
            ),
            ev(
                Tag::C,
                "firmware",
                "family B's L1, the frame work of its packet path (T3 = 23h, the PDCH's configuration type), runs \
                SFTL AC0, #1 || SFTL AR1, #-1 at 0x84D64F on 03.10, 04.10, 04.20 and 04.40 (the second's \
                parallel-enable bit set; family A has no such pair): both halves write CARRY in the execute phase, at \
                every PDCH frame of an uplink TBF (4 times in the attach, survey:dsp)",
            ),
            ev(
                Tag::C,
                "firmware",
                "CARRY is dead there: two instructions on, SUB AR1, T2 writes it (SPRU374G: SUB affects CARRY) with no \
                instruction between reading it",
            ),
            ev(
                Tag::D,
                "gprs-run",
                "section 4: the phone's own code runs the pair on every GPRS attach of the four builds, so the Lead3 \
                does not stop there; the core stopped (survey:dsp: the rule's stop in the program differential) and the attach with \
                it; looked past -- the halves performed, CARRY the second's -- the attach completes as family A's",
            ),
        ],
        hypothesis: "under the Lead3 a status bit both members of a pair write in one phase takes the second member's \
            value (the one written last in the program order) and the pair runs on, the pair-status tripwire counting \
            each occurrence; which value the silicon keeps is unmeasured -- the only site reached rewrites the bit \
            before any read, so no reached code can tell [S]; the rule's other writes (a register, DP's field) stop as \
            before; revision 2 keeps the manual's undefined value (a stop) but for CARRY (R2-PAIR-CARRY)",
        test: "the core's tests/pairs.rs and the reference's tests/sequencer.rs (the firmware's \
            SFTL pair, BSET || BCLR of one bit and a paired XCCPART's overflow test run under the Lead3 with the \
            second's value, the last two stopping under revision 2, and fail without the row); \
            tests/tests/lle_gprs.rs (family B's attach through the pair, no look past it, the tripwire counting it)",
        knob: "",
    },
    Entry {
        id: "R2-PAIR-CARRY",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "on a revision-2 core CARRY, written by both members of a parallel pair, takes the second member's value",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 2.2 calls the value of a status bit both instructions modify undefined, which is no refusal \
                of the pair, as L3-PAIR-STATUS quotes it",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the MP3 decoder pairs ADD AC1, AC0 and ADD AC2, AC0 with SFTL AR2, #1 (24 10 51 A0 at 2452h of its \
                code, 24 20 51 A0 at 24F5h); no other pair of the coders writes one status bit twice, CARRY or another",
            ),
            ev(
                Tag::C,
                "omap-firmware",
                "one pair more in the program: SFTL AR1, #1 || SFTL AC1, #0, AC2",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "CARRY is dead behind all three: on every path, branches and returns followed, an instruction writes it \
                before one reads it, so the code runs alike whichever value stands",
            ),
        ],
        hypothesis: "a revision-2 core runs a pair whose members both write CARRY in one phase, CARRY the second \
            member's, as the Lead3 does, the pair-status tripwire counting each; which value the silicon keeps is \
            unmeasured and no code here can tell [S]. Any other status bit written twice, alone or beside CARRY, stops",
        test: "the core's tests/pairs.rs and the reference's tests/sequencer/pairing.rs (the decoder's pair and the \
            Lead3's SFTL pair run with the second's CARRY; ACOVx, TC1 and CBERR written twice stop)",
        knob: "PageModel { Rev2, Lead3Mdp }",
    },
    Entry {
        id: "L3-STACK",
        kind: Kind::Behaviour,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the stacks: SP and SSP independent -- the context switches move both, pushes, pops and every other \
            write of SP move SP alone; vector 0's configuration bits 10 read so",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "SPRU371F",
                "Table 4-2: bits 29-28 of the reset vector select the stack configuration -- 00 dual 16-bit stack with \
                fast return, 01 dual with slow return, 10 the 32-bit stack with slow return, 11 reserved; section 4.1: \
                in the 32-bit configuration operations that modify SP modify SSP in the same way; Table 1-4: PUSH, \
                POP, RET and AADD #K8, SP modify SSP too in the 32-bit mode; in the dual configurations SSP moves only \
                in the automatic context switches (section 4.4)",
            ),
            ev(
                Tag::C,
                "firmware",
                "every build's vector records begin 6Ah: vector 0's bits 29-28 are 10, revision 2's 32-bit stack",
            ),
            ev(
                Tag::R,
                "US6658578",
                "section 4.15: the stack managed from two independent pointers, SP and SSP; interrupts, intr(), \
                trap() and call() push both, SP and SSP pre-decremented; push() pushes the data stack only (SP); \
                return() pops both, SP and SSP post-incremented; pop() pops the data stack only; a call's or an \
                interrupt's program counter split, PC[15:0] at SP, PC[23:16] at SSP; the dual pushes (dbl(push(ACx)), \
                push(dbl(Lmem)), push(src, Smem), push(src1, src2)) two words at SP-2 and SP-1; no stack \
                configuration is described",
            ),
            ev(
                Tag::C,
                "firmware",
                "the reset handler loads the two pointers a fixed distance apart, the system stack directly above the \
                data stack's top: SP 0x2D00, SSP 0x2D4B on family A (75 words), SP 0x2B54, SSP 0x2C16 on family B \
                (194 words); main's frame alone takes 518 words of the data stack (survey:dsp)",
            ),
            ev(
                Tag::C,
                "firmware",
                "A 04.08 in the machine under revision 2's 32-bit reading (survey:dsp): v10's handler (0x01DA42), taken \
                at step 13,595,765 inside the L1 function that later posts the search's answer, saved its context and \
                pushed its registers until SSP stood at 0x2CFF, below the 75 words; its call (0x01F288) wrote its \
                system word -- loop context 0, return bits 23-16 01h -- at 0x2CFB, the interrupted function's return \
                address on the data stack; 12.5 M steps later that function returned to 0x850001, mid-code, and the \
                core fetched from 0x000001 (A 06.34: the same return, an unrepeatable instruction under RPTCC) -- the \
                soft-dual work's frontier",
            ),
            ev(
                Tag::D,
                "firmware",
                "read so on the six builds (survey:dsp, 200 M steps each in the machine): the system stack's deepest \
                point is 16 of its 75 words on family A and 14 of 194 on family B; family A runs to the budget and \
                answers its band scans; family B's run keeps the soft-dual work's counts (windows, blocks, words, \
                answers)",
            ),
            ev(
                Tag::D,
                "firmware",
                "v27's handler (A 04.08 0x043E18) pushes five words on the data stack, then reads the word at SSP and \
                keeps its low byte for its record (0x043E30): the byte of a return address's bits 23-16 only if the \
                pushes left SSP where the interrupt's context save put it",
            ),
            ev(
                Tag::D,
                "bare-boot",
                "section 4.2: vectors 10 and 9 align SP around a call with a memory-mapped AND, AADD #1, SP and a \
                MOV TAx, SP, and return home for either parity of SP only if those writes move SSP alike -- none of \
                them does (AADD K8, SP moves SP alone)",
            ),
            ev(
                Tag::U,
                "US6658578",
                "the return's kind: the call, return and return_int pages keep the return address in LCRPC with CFCT \
                and push the previous LCRPC (a fast return, RETA), Table 70 and section 8.6 push the interrupted \
                PC itself (a slow return); v24's handler (A 04.08 0x043B19) stores RETA:CFCT in its bus error's \
                record; the machine's runs of A 04.08 are the same to the step under either return over 200 M steps \
                (survey:dsp): no reached code reads a stacked return address but through a return",
            ),
            ev(
                Tag::D,
                "firmware",
                "the smaller base band of the Series 30 phones keeps the fast return: in four of the five builds read \
                for it the reset handler copies 16 K words over both its stacks from inside a call (L3-RPTC-READ's \
                third record: words 0x1000-0x4FFF, SP 0x2B54 and SSP 0x2C16 among them) and returns, so the return \
                address was not on the stacks but in RETA and CFCT. Its die states so to the core \
                (C55xBus::vector_return)",
            ),
        ],
        hypothesis: "the Lead3's stack is the patent's: SP and SSP are two independent pointers; the automatic \
            context switches -- a call, an interrupt's entry, INTR and TRAP (one word on each stack for the return \
            address and its loop context, three for an interrupt's context), and the matching returns, RET, RETCC \
            and RETI -- move both, one word a slot; every push and pop moves SP alone, one word or two (the dual \
            pushes' two words both on the data stack); so does every other write of SP (AADD K8, SP, a load of SP, a \
            memory-mapped write); vector 0's bits 29-28 = 10, every build's, select it as revision 2's dual 16-bit \
            stack with slow return [D for the stacks, S for the return: revision 2's bit], or with fast return on a \
            die whose firmware shows it [D]; 00 and 01 keep revision 2's reading [S: no build sets them]; revision 2 \
            keeps the manuals' three configurations",
        test: "tests/tests/lle_machine.rs: family A past the soft-dual work's stop (its return into 0x850001); the \
            core's tests/p_flow.rs (the configurations each vector 0 selects; an interrupt deep in the stacks leaves \
            the interrupted function's return) and tests/smoke.rs; the reference's own tests; the trace replay of the six \
            builds' boots and handlers",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // Readings of the manuals the firmware settles
    Entry {
        id: "R2-XA-STORE",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "MOV XAsrc, dbl(Lmem) as TI's assembler writes it: the head 0xEB, not Table 6-1's 0xED",
        pattern: "1110 1011 AAAA AAAI XSSS 0101", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-320 and Table 6-1 p. 6-13 print the head 0xED, which SUB ACx, dbl(Lmem), ACy (SSDD 010x) matches \
                too (L3-OVERLAP-SUB); under 0xEB, MOV RETA, dbl(Lmem) takes the low nibble 01xx and leaves the high \
                one reserved",
            ),
            ev(
                Tag::C,
                "omap-firmware",
                "a store under 0xEB with the low nibble 0101 and a register's code of XSSS in the high one stands \
                beside a load under 0xED (MOV dbl(Lmem), XAdst) of the same address and register: \
                EB 31 B5 01 34 66, then ED 31 BF 01 34 66, in the memory manager's start; with the operand *(#k23) \
                the program's bytes hold 86 such stores and 512 such loads, and none under 0xED with the low nibble \
                0101",
            ),
            ev(
                Tag::D,
                "omap-firmware",
                "read as RETA's store, that pair loads the pointer with the caller's return address, and the start \
                writes through it into the program; read as XAR3's, it goes on",
            ),
        ],
        hypothesis: "a revision-2 core stores the 23-bit register XSSS names, its upper 9 bits 0, as p. 5-320 says of \
                the printed form; the printed form stays a row, for the manual's own examples, and the Lead3 is not \
                asked (L3-XAR: no reached instruction of its builds uses the extended registers)",
        test: "the encoding round trip in the revision-2 reading; the core's tests/a_unit.rs (the pair above)",
        knob: "PageModel { Rev2, Lead3Mdp }",
    },
    Entry {
        id: "L3-PAIR-SECOND",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the parallel-enable bit marks the second instruction of a pair",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "read so, none of A 04.08's 1,329 reached E-bit instructions breaks the pairing \
            rules; read as marking the first, 194 do (0 of 987 and 180 on B)",
        )],
        hypothesis: "an instruction whose E bit is set executes with the one before it",
        test: "the program differential (legal pairs), the P unit's tests",
        knob: "",
    },
    Entry {
        id: "L3-PAIR-LABELS",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a relative label counts from the end of the pair",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "of A 04.08's 99 CALLs that open a pair, counted from their own end 85 land on the \
            previous function's RET and 14 on no instruction; from the pair's end all 99 land on instruction starts, \
            87 on prologues",
        )],
        hypothesis: "the PC a relative branch adds to is the pair's end",
        test: "the P unit's tests, the program differential",
        knob: "",
    },
    Entry {
        id: "L3-XCC-9E",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the 9Eh XCC/XCCPART executes with the instruction before it and makes that instruction conditional",
        pattern: "1001 1110 0CCC CCCC (XCC); 1001 1110 1CCC CCCC (XCCPART)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "pp. 5-508, 5-511: XCC and XCCPART have three opcodes each, heads 96h, 9Eh and 9Fh, and 'the assembler \
                selects the opcode depending on the instruction position in a paralleled pair'; the placements are \
                alone, before a pair, paralleled with the conditional instruction, after a previous instruction, and \
                after a previous instruction and before a pair; section 2.5: their parallelism 'does not adhere' to \
                chapter 2's rules -- neither has a parallel-enable bit",
            ),
            ev(
                Tag::C,
                "SPRU376A",
                "Example 3-27, the compiler's output: 'XCCPART !TC1 || SUB T0, AR1' -- the placement paralleled with \
                the conditional instruction",
            ),
            ev(
                Tag::C,
                "firmware",
                "the table reach holds 2,120 (A 04.08), 2,123 (A 06.34) and 2,001 (each B build) 9Eh forms and no 9Fh \
                form (that survey's: the table reach of today finds one 9Fh a build, L3-XCC-9F); the instruction \
                before a 9Eh is never a program-control instruction, a pair's second member or longer than four bytes, \
                while the one after it is a branch, call, return, repeat or XCC -- none of which an XCC may make \
                conditional (SPRU374G p. 5-508) -- at 505, 506 and 473 sites; the instruction after a 96h (1,226 sites \
                on A 04.08, 1,138 on B 03.10) is never one, and no 96h is followed by an instruction whose enable bit \
                is set",
            ),
            ev(
                Tag::D,
                "firmware",
                "so a 9Eh is the placement paralleled with its conditional instruction, stored after that instruction: \
                the two make a legal pair of at most six bytes (SPRU374G section 2.2), and the 9Eh decides for the \
                instruction before it, as the codec library's BSET #10 paired with XCCPART reads (L3-ST0-LAYOUT); a \
                96h decides for the packet after it",
            ),
        ],
        hypothesis: "the decoder pairs a 9Eh with the instruction before it, no enable bit needed, and its condition \
                     decides for that instruction: XCC from the address phase, XCCPART from the execute phase; a 96h \
                     paired by an enable bit after it is unknown [U] -- no build uses one, and the ISS stops at it (a \
                     9Fh's placement: L3-XCC-9F)",
        test: "the image descent (the reached pairs), the program differential (the paired form in both page models), the P unit's tests",
        knob: "",
    },
    Entry {
        id: "L3-XCC-9F",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a 9Fh XCC/XCCPART pairs with the instruction before it and decides for the bundle after the pair",
        pattern: "1001 1111 0CCC CCCC (XCC); 1001 1111 1CCC CCCC (XCCPART)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "pp. 5-508 to 5-512: besides alone, before two paralleled instructions and paralleled with the \
                conditional instruction, XCC and XCCPART 'may be executed with a previous instruction' \
                (previous_instruction || XCC cond, then the conditional instruction) and 'with a previous instruction \
                and two paralleled instructions' (previous_instruction || XCC cond, then instruction_1 || \
                instruction_2); the assembler selects the opcode by the position in a paralleled pair, and the pages \
                do not say which opcode is which use",
            ),
            ev(
                Tag::C,
                "SPRU375G",
                "pp. 5-160, 5-161 and 5-163: the same five uses in the algebraic syntax, no opcode named for any",
            ),
            ev(
                Tag::C,
                "firmware",
                "the table reach holds one 9Fh in each of the six builds (and in the three later UPP builds), in the \
                same library routine: POP T2 paired with XCCPART TC1, then the pair MOV pair(HI(AC2)), dbl(*AR0) || \
                MOV #-1, T1; its loop body tests the same condition with a lone 96h (MOV *AR3, T2, then XCCPART TC1, \
                then a pair of the same kind); no recorded run reaches it",
            ),
            ev(
                Tag::C,
                "tiku-firmware",
                "fifteen 9Fh forms in clean code, none in either program's descent (three in an AAC decoder and seven \
                in a video encoder, met as they ran): the instruction before each is a legal first member of a pair \
                with it, the one after it never program control, and at seven the one after it is itself the first of \
                an enable-bit pair (MOV @2, AR4 || XCCPART TC1, then MOV AR3, *AR4 || MOV #0, AR0), which a pair with \
                the 9Fh could not also hold; the routine above compiled again, MOV *AR3, T2 || XCCPART TC1 (a 9Fh) \
                where the six builds have the lone 96h",
            ),
            ev(
                Tag::C,
                "tiku-firmware",
                "a run-length loop: ADD #1, T0 || XCCPART T1 != #0, then MOV pair(T0), dbl(*AR7) || MOV #-1, T0, then \
                MOV *AR2+, T1 || XCCPART T1 != #0, then ADD #2, AR7: the pointer moves exactly when a pair was stored \
                only if the second test reads the T1 the first read, before its partner loads the next; and an \
                absolute value: SUB AC0, T3 || XCC T0 < #0, then NEG T0, T0",
            ),
            ev(
                Tag::D,
                "tiku-firmware",
                "three sites decide it: the routine compiled twice (on A 06.34, ending at 0x843525, its loop body has \
                the lone 96h; on the TIKU build, flash 0xE4569C, MOV *AR3, T2 || XCCPART TC1 with a 9Fh), the \
                run-length loop (flash 0xE6EAC5 to 0xE6EAD3), whose second test must read T1 as its pair starts, and \
                the seven sites where an enable-bit pair follows the 9Fh (flash 0xE4569E, 0xE456BB, 0xE46E1F, \
                0xE6E2C5, 0xE6EAC7, 0xE6EAE9, 0xE6EC36), which rule out a 9Fh paired with the instruction it makes \
                conditional. So a 9Fh is the use 'with a previous instruction (and two paralleled instructions)': a \
                pair's second member whose partner runs whatever the condition, its condition read on the registers \
                the pair starts from, its verdict deciding for the bundle after the pair as a lone 96h's does",
            ),
        ],
        hypothesis: "the decoder pairs a 9Fh with the instruction before it, no enable bit needed; that instruction \
                     runs whatever the condition; the condition is evaluated on the state before the pair, as a \
                     9Eh's is; its verdict decides for the bundle after the pair as a lone 96h's does (XCC: not run; \
                     XCCPART: its address phase only; a pair: both members); 96h, 9Eh and 9Fh together cover the five \
                     uses",
        test: "the P unit's tests (a made-up program a case), the program differential's 9Fh shape (both page models)",
        knob: "",
    },
    Entry {
        id: "L3-K23-SEVEN",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "*(#k23) on a four-byte opcode makes a seven-byte instruction",
        pattern: "AAAA AAAI = 0011 0001 (*(#k23)): a 3-byte extension", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "section 3.2.2: a 3-byte extension, its most-significant bit discarded",
            ),
            ev(
                Tag::C,
                "dsp-census",
                "the reached code continues coherently after 29 such instructions (A 04.08); radare2 read \
                them as six bytes",
            ),
        ],
        hypothesis: "none: the manual's own rule",
        test: "the radare2 comparison records radare2's difference as a known category",
        knob: "",
    },
    Entry {
        id: "L3-MOV-HI-TA",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "MOV TAx, HI(ACx) loads the whole accumulator: TAx into bits 31-16, extended by SXMD, bits 15-0 \
                cleared",
        pattern: "0101 001E FSSS 00DD (SSS an auxiliary or temporary register)", // not-a-model-name: opcode bits
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-275 (SPRU375G p. 5-242, HI(ACx) = TAx): the instruction 'moves the content of the auxiliary or \
                temporary register (TAx) to the high part of the accumulator, ACx(31-16)', the register's 16 bits \
                'sign extended to 40 bits according to SXMD', an overflow detected by M40 into ACOVx and saturated by \
                SATD; the page names no value for ACx(15-0) and its example gives no before and after",
            ),
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-248: MOV dbl(Lmem), pair(HI(ACx)) 'loads the 16 highest bits of data memory operand (Lmem) to \
                the 16 highest bits of the accumulator' -- the same words -- and its example takes AC2 from \
                00 0200 FC00h to 00 3400 0000h: bits 15-0 cleared",
            ),
            ev(
                Tag::C,
                "firmware",
                "the table reach holds the row at 196 sites on each family A build and 184 on each family B build; \
                the compiler's idioms among them need bits 15-0 cleared: a 32-bit value built from its halves, \
                MOV TAx, HI(AC0) then ADD uns(Smem), AC0, AC0 (A 06.34 0x42716E, 0x862A69) or OR src, AC0 (A 06.34 \
                0x42CFE4, 0x83A1F7, 0x863FD4, 0x863FF5; B 03.10 0x851BF6, 0x851C17), and a fractional division, \
                MOV TAx, HI(AC0), RPT #14, SUBC Smem, AC0, AC0 (A 06.34 0x8243A7, 0x824476, 0x855247; B 03.10 \
                0x8244A9, 0x824578, 0x8475B7), whose quotient bits enter at bit 0",
            ),
            ev(
                Tag::D,
                "firmware",
                "survey:dsp in the machine on the six builds: with bits 15-0 kept, the MIDI synthesiser builds its song \
                descriptor's address as (high word << 16) + low word on top of the accumulator's stale low word \
                (A 06.34 0x862A69: 004Ch left by a tempo division, so data word 0x202756 is read for the descriptor at \
                0x20270A), finds zeros where the song's size should be, and answers the MIDI player with its failure \
                codes -- the load on family A (06.34's player re-opened every 0.32 s), the play on family B; with them \
                cleared the load and the play answer success on the six builds and the start-up tune plays",
            ),
        ],
        hypothesis: "ACx = TAx << 16: the register extended by SXMD into bits 39-16, bits 15-0 cleared, the overflow \
            detected by M40 into ACOVx and saturated by SATD as the page says -- in both page models (the manual's \
            text is revision 2's; the Lead3's compiled code settles its reading); an accumulator code in SSS stays \
            what the page allows (none)",
        test: "the core's unit/d vectors (p. 5-275 with a stale low word); the reference's own; \
            tests/tests/lle_melodies.rs: the six builds' MIDI load and play answered success, the MIDI player's answers \
            accepted by the MCU",
        knob: "",
    },
    Entry {
        id: "L3-MPYMU",
        kind: Kind::Clarification,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "MPYMU multiplies unsigned: Tx and Smem zero-extended to 17 bits, the 32-bit product zero-extended",
        pattern: "1101 0011 AAAA AAAI U%DD u1ss with u = 1", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "p. 5-335 (MPYM[R][U] [T3 = ]Smem, Tx, ACx; SPRU375G p. 5-266, ACx = rnd(uns(Tx * Smem))): the \
                multiplier's inputs are Tx and Smem 'sign extended to 17 bits', and the 32-bit result is extended to 40 \
                bits according to U, zero-extended with it; the example says the operands are multiplied and 'the \
                unsigned result' is stored",
            ),
            ev(
                Tag::C,
                "SPRU374G",
                "section 1.4.2.7: the operand modifier uns() makes one operand unsigned, while 'the instruction suffix \
                U is used when the whole operation is affected (MPYMU, CMPU, BCCU)' -- as CMPU compares both operands \
                unsigned; SPRU371F section 2.10.2.11: a MAC's 16-bit inputs are sign extended to 17 bits unless uns() \
                makes an operand unsigned",
            ),
            ev(
                Tag::C,
                "firmware",
                "the table reach holds 23 MPYMU sites on each family A build and 25 on each family B build; the C \
                runtime's 32-bit multiply forms the product of the operands' low words with MPYMU and adds the cross \
                products shifted by 16 (A 04.08 0x867385, A 06.34 0x867493: PSH AC1 || MOV AC0, T0; MPYM @0, AC0, AC0; \
                MAC AC1, T0, AC0, AC1; MPYMU @0, T0, AC0; ADD AC1 << #16, AC0; B 03.10 0x8535C5-0x8535D2 the same \
                with every partial product an MPYMU), exact only if the low words multiply as unsigned numbers; a \
                32-by-16 multiply (A 06.34 0x86006A, 0x86019C: MPYMU *AR1+, T0, AC2 on the low word, MPYM on the high, \
                ADD AC2 << #-16) likewise",
            ),
            ev(
                Tag::D,
                "firmware",
                "survey:dsp in the machine: with the inputs sign-extended, 04.08's start-up tune computes a voice's \
                playback rate as 0x10F33 x 0x83D4 >> 16 through that runtime and gets 0xFFFF8BA7 where 0x8BA7 is the \
                product (the low words' product off by 2^32 - 2^16 x 0x83D4's sign), divides it into a step of ~5,645 \
                samples a sample, and reads the voice's sample at data word 0x22BB6A, which nothing maps: the DSP stops \
                10 M steps into the tune (step 80,573,915); with them zero-extended the tune plays through",
            ),
        ],
        hypothesis: "with U (bit u = 1) the multiplier's two 17-bit inputs are Tx and Smem zero-extended -- the whole \
            multiplication unsigned, as the suffix's definition and the compiled runtime read it -- the product \
            (with FRCT's shift) taken to 32 bits and zero-extended to 40, rounding, overflow and saturation as the \
            page says; without U both inputs sign-extended as before; SMUL's saturation of -8000h x -8000h never \
            applies with U (both inputs positive); both page models",
        test: "the core's unit/d vectors (p. 5-335 with Tx = FFFFh; the runtime's low-word product); the reference's \
            own; tests/tests/lle_melodies.rs: 04.08's start-up tune played through with no stop",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // Memory
    Entry {
        id: "L3-MEM-VIEWS",
        kind: Kind::Memory,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "the flash windows: program byte 0x800000 + (flash - 0x01000000), data word 0x400000 + (flash - \
                0x01000000) / 2, big-endian",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "the reset handler, the vectors and every table read through these views on six \
            builds",
        )],
        hypothesis: "as stated",
        test: "the bare boot",
        knob: "",
    },
    Entry {
        id: "L3-MEM-INTERNAL",
        kind: Kind::Memory,
        standing: Standing::Open,
        tag: Tag::D,
        title: "internal RAM: data words 0x0060-0xFFFF and pages 0x02 (0x020000-0x023FFF), 0x20 (from 0x208000) and \
                0x21 (0x210000-0x21FFFF)",
        pattern: "",
        evidence: &[
            ev(
                Tag::C,
                "firmware",
                "the reset handler's zero-fill and paint (0x951B) cover A 0x80-0x5FFF, 0x7000-0xFFFF, \
                0x20080-0x23FFF, 0x208080-0x20FFFF, 0x210080-0x21FFFF; B 0x80-0x3FFF, 0x8000-0xDFFF, the same pages 2, \
                0x20, 0x21; code sections run at program bytes that are these words doubled (A 0x01CCEC, 0x042000, \
                0x046000, 0x417914, 0x420100, 0x420200, 0x00BED6)",
            ),
            ev(
                Tag::R,
                "dsp-seams",
                "a later DCT-4.5 Lead3 has 32 KB DARAM, 128 KB SARAM and 4 KB API RAM",
            ),
        ],
        hypothesis: "the DARAM/SARAM split and the unfilled words (A 0x6000-0x6FFF, B 0x4000-0x7FFF) are [U]; the \
                     firmware addresses nothing else",
        test: "the bare boot and the DSP on the machine (an access outside the declared ranges stops and reports)",
        knob: "DspFacts' internal-RAM field, [U] until the DSP runs on the machine",
    },
    Entry {
        id: "L3-CDP-PAGE",
        kind: Kind::Memory,
        standing: Standing::Open,
        tag: Tag::R,
        title: "CDP is paged by MDP (DPH), not MDP05",
        pattern: "",
        evidence: &[
            ev(
                Tag::R,
                "US6363470",
                "Table 1 gives CDP the data page pointer MDP, beside MDP05 for AR0-AR5 and MDP67 for AR6-AR7",
            ),
            ev(
                Tag::C,
                "firmware",
                "the firmware never names CDPH (MMR 0x4F); wherever the code loads the page registers before a CDP \
                 access in A 04.08's table reach, DPH and MDP05 hold the same value (0), and every ISR entry sets DPH, \
                 MDP05 and MDP67 to 0: no reached CDP access tells MDP from MDP05",
            ),
        ],
        hypothesis: "a CDP-indirect data access (Smem or the dual-MAC coefficient) is paged by MDP",
        test: "none the firmware offers yet: a tripwire in the core, an access through CDP while MDP differs from \
               MDP05, reports when the bare boot, the ISR runs or the DSP on the machine meets one",
        knob: "the page model's CDP page: MDP [R] (either reads the same wherever the firmware runs)",
    },
    Entry {
        id: "L3-MEM-API",
        kind: Kind::Memory,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "the API RAM is data words 0x6000-0x63F7 (MCU 0x05000000-0x050007EF)",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "dsp-census",
            "the MDI's two 250-word rings are circular buffers at 0x6000 and 0x60FA; of the four \
            cursor words after them the DSP writes exactly the m2d tail and the d2m head; it writes the frame counter's \
            halves at 0x6328/0x6329, where the MCU reads them (+0x650/+0x652); on all six builds",
        )],
        hypothesis: "DSP word 0x6000 + w is MCU byte 0x05000000 + 2w",
        test: "the DSP on the machine: the first d2m record reaches the MCU (device sync)",
        knob: "",
    },
    Entry {
        id: "L3-MEM-NOROM",
        kind: Kind::Memory,
        standing: Standing::Adopted,
        tag: Tag::C,
        title: "no program address outside the copied sections and the flash window",
        pattern: "",
        evidence: &[ev(
            Tag::C,
            "firmware",
            "the vector reach and the table reach of all six builds have no branch or call \
            target in no store",
        )],
        hypothesis: "no internal ROM the firmware calls",
        test: "the bare boot, the DSP on the machine (a fetch outside stops and reports)",
        knob: "",
    },
    // -------------------------------------------------------------------------------------------------------------
    // TI's hardware extensions for image and video (the TIKU A-DSP's video encoder): copr()
    Entry {
        id: "L3-COPR-QUAL",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "0x9B after an instruction: copr(), which makes it one of TI's hardware extensions' instructions",
        pattern: "1001 1011",
        evidence: &[
            ev(
                Tag::C,
                "SPRU098",
                "the extensions' instructions are ACy = copr(k8, ACx, Xmem, Ymem), ACx, ACy = copr(k8, ACx, ACy, \
                Xmem, Ymem, Cmem), ACy = copr(k8, ACx, ACy) with or without a parallel Lmem = ACz, and ACy = copr(k8, \
                ACx, Lmem) likewise; bits 7-5 of the code choose the extension (000 the pixel interpolation, 001 the \
                DCT/IDCT, 010 the motion estimation), bits 4-0 its work this cycle; appendix A's macros give each \
                cycle's code; no opcode is given",
            ),
            ev(
                Tag::R,
                "EP0992895A1",
                "three encodings: an 8-bit qualifier copr() after the instruction it qualifies, a 16-bit copr(k6) and a \
                24-bit Smem/Lmem = ACx, copr(); the qualifier's code is formed from four 2-bit fields of the qualified \
                instruction; a pair outside the data-flow tables executes as a no-operation",
            ),
            ev(
                Tag::C,
                "tiku-firmware",
                "in the A-DSP's code as a recording runs, 145 bytes 0x9B follow an instruction: 34 after MACM[R][40] \
                ... >> #16 (head 0x86, the row 010), 106 after the dual MAC MAS::MAC ... >> #16 (head 0x84, 00) and 5 \
                after MAS::MAS (head 0x85, 01), all in the four clusters of the extensions' code (0x817DC5-0x817E70, \
                0x818528-0x818B26, 0x81A37E-0x81A568, 0x823175-0x823220); none after any other row there",
            ),
            ev(
                Tag::D,
                "tiku-firmware",
                "read with the code 001 g u w U r for the MACM row and 01, the head's bit 0, u w g r for the two dual \
                MACs, each site's code is the one SPRU098's macro has at the same place: HWE_DCT_8x8 at 0x823175 \
                (0x24 0x26 0x27 0x25, then 0x24 at the head of each column, 0x22 at the last), HWE_IDCT_8x8 at \
                0x817DC5 (0x2d 0x29 0x28 0x2c, then 0x2d, 0x2a), HWE_ME_half_1 at 0x818924 (0x52, 0x43, 0x47, 0x46, \
                0x45, 0x40); the code takes the bits an extension has no use for: rounding, 40-bit, uns(), T3 =",
            ),
        ],
        hypothesis: "a copr()-qualified MACM[R][40] Xmem, Ymem, ACx >> #16, ACy is ACy = copr(k8, ACx, Xmem, Ymem) with k8 = \
                     001 g u w U r; a qualified dual MAC MAS::MAC (0x84, 00) or MAS::MAS (0x85, 01) is ACx, ACy = copr(k8, \
                     ACx, ACy, Xmem, Ymem, Cmem), ACx its first accumulator and ACy its second, with k8 = 01, the \
                     head's bit 0, u w g r; the instruction's own operation does not run; the qualifier on any other \
                     instruction is no data flow and executes as a no-operation",
        test: "the core's copr() tests (each data flow's operands and results); the TIKU devices trial records a clip, \
               which decodes to the picture the camera gave",
        knob: "",
    },
    Entry {
        id: "L3-COPR-K6",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "0x5E/0x5F 01kk kkkk: copr(k6), the second of a pair, which makes the instruction before it one of the \
                extensions'",
        pattern: "0101 111E 01kk kkkk", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::R,
                "EP0992895A1",
                "a 16-bit copr(k6), executed in parallel with the instruction it makes an extension instruction",
            ),
            ev(
                Tag::C,
                "tiku-firmware",
                "66 in the A-DSP's extensions' code, each with its parallel-enable bit, after ADD dbl(Lmem), AC0, AC1 \
                (46) or SQS AC0, AC1 (20); no 0x5E/0x5F with a second byte 01xx xxxx elsewhere in that code",
            ),
            ev(
                Tag::D,
                "SPRU098",
                "with k8 = k6 they are the pixel interpolation's routines of appendix A: the routine at 0x818525 is \
                BRC0 = #15 then copr(#0x0, AC0, dbl(*AR2+)), copr(#0x10, AC0, dbl(*AR3+)), copr(#0x11, AC0, AC1), \
                copr(#0x12, AC0, AC1), copr(#0x13, AC0, dbl(*AR2+)), as the macro writes them, and IDCT_8x8's \
                special copr(#0x2b, AC0, AC1) at 0x817E2E",
            ),
        ],
        hypothesis: "copr(k6) paired with ADD dbl(Lmem), ACx, ACy is ACy = copr(k6, ACx, dbl(Lmem)), with a 0x54-family \
                     row (ss ACx, dd ACy) ACy = copr(k6, ACx, ACy); any other partner is no data flow and the pair \
                     executes as a no-operation",
        test: "as L3-COPR-QUAL",
        knob: "",
    },
    Entry {
        id: "L3-COPR-STORE",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::S,
        title: "0xEB with bits 3-2 of its third byte 00: dbl(Lmem) = ACx, copr(), a long store beside one of the \
                extensions' instructions",
        pattern: "1110 1011 AAAA AAAI kkSS 00kk", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRU374G",
                "Table 6-1's 0xEB rows take the third byte's bits 3-2 as 01 (RETA), 10 and 11: 00 is free",
            ),
            ev(
                Tag::R,
                "EP0992895A1",
                "a 24-bit Smem/Lmem = ACx, copr(): a store whose partner is an extension instruction",
            ),
            ev(
                Tag::C,
                "tiku-firmware",
                "208 in the A-DSP's extensions' code: 126 first of a pair whose second is a 0x54-family row with its \
                enable bit (ADDRV, SQA, SQAR), 82 second of a soft-dual packet whose first is ADD dbl(Xmem), AC0, AC1",
            ),
            ev(
                Tag::D,
                "SPRU098",
                "with k8 the partner's last four bits (a 0x54-family row's OOO r, the ADD's 000 x) then the store's k \
                bits, they are the macros' ACy = copr(k8, ACx, ACy), dbl(Lmem) = ACz and copr(k8, ACx, dbl(Lmem)), \
                dbl(Lmem) = ACz: HWE_DCT_8x8's 0x20 0x21 0x33 0x32 at 0x823190, HWE_IDCT_8x8's 0x2f 0x2e 0x3a 0x3b at \
                0x817DE0, the pixel interpolation's 0x12, 0x13, 0x10, 0x11 from 0x81855A",
            ),
        ],
        hypothesis: "the store, then a 0x54-family row with its enable bit, is ACy = copr(k8, ACx, ACy), dbl(Lmem) = ACz \
                     (ACx and ACy the row's ss and dd, ACz the store's SS) with k8 = the row's OOO r and the store's k \
                     bits; a soft-dual packet of ADD dbl(Xmem), ACx, ACy and the store is ACy = copr(k8, ACx, \
                     dbl(Xmem)), dbl(Ymem) = ACz with k8 = the ADD's 000 x and the k bits; the store writes ACz as the \
                     pair begins; any other partner is no data flow and the pair executes as a no-operation",
        test: "as L3-COPR-QUAL",
        knob: "",
    },
    Entry {
        id: "R2-COPR",
        kind: Kind::Encoding,
        standing: Standing::Adopted,
        tag: Tag::D,
        title: "a revision-2 core with TI's hardware extensions beside it has the three encodings of copr(), as the \
                A-DSP has them",
        pattern: "1001 1011 (L3-COPR-QUAL); 0101 111E 01kk kkkk (L3-COPR-K6); 1110 1011 AAAA AAAI kkSS 00kk (L3-COPR-STORE)", // not-a-model-name: opcode bit patterns
        evidence: &[
            ev(
                Tag::C,
                "SPRS197D",
                "3.13: the C55x of the OMAP5910, the OMAP1510 as TI sells it to everybody, \"utilizes three powerful \
                hardware accelerator modules\": the DCT/iDCT, the motion estimation and the pixel interpolation",
            ),
            ev(
                Tag::C,
                "omap-coders",
                "the four picture and film coders hold 1,210 operations of the extensions, 1,227 in the second phone: \
                561 with the qualifier (85 of the MACM row, 476 of the two dual MACs), 445 with the store (219 before \
                a 0x54-family row, 226 in a packet with ADD dbl(Xmem), ACx, ACy) and 204 with copr(k6) (181 behind \
                ADD dbl(Lmem), ACx, ACy and 23 behind a 0x54-family row); no other file has one",
            ),
            ev(
                Tag::D,
                "omap-coders",
                "read by L3-COPR-QUAL, L3-COPR-K6 and L3-COPR-STORE every one of them is a data flow of SPRU098's with \
                a code of its three extensions, and no byte beside them is left without a row; the codes of the \
                transforms come in the order SPRU098's macros have them, as in the A-DSP's code",
            ),
        ],
        hypothesis: "the three are read and run as the Lead3's rows say, the operation the coprocessor's; an \
                     arrangement outside the data flows executes as a no-operation. A core with no coprocessor on its \
                     bus stops at each",
        test: "the core's tests/copr.rs in both models; the isa's tests/copr.rs; the coders' own transforms and sums \
               on the machine against plain arithmetic, then a film against a decoder",
        knob: "PageModel { Rev2, Lead3Mdp }",
    },
];
