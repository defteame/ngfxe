/* SPDX-License-Identifier: MPL-2.0
 *
 * mgba_tables.c -- the reference of ../decode_classes.rs: mGBA's ARM and Thumb dispatch tables, named, generated
 * from a copy of mGBA's core not in this repository (MPL-2.0, Copyright (c) Jeffrey Pfau, each file's years as its
 * header gives them at upstream commit 9a36d65767a0ea21616b4d602e2b31eb875b2f18: include/mgba/internal/arm/
 * emitter-arm.h 2013-2024; include/mgba-util/dllexports.h 2013-2020; include/mgba/core/cpu.h 2013-2016; 2013-2014
 * the other files it compiles -- src/arm/arm.c, isa-arm.c and isa-thumb.c; include/mgba/internal/arm/arm.h,
 * emitter-inlines.h, emitter-thumb.h, isa-arm.h, isa-inlines.h, isa-thumb.h and macros.h; include/mgba-util/
 * common.h).  Not built by cargo: it compiles those sources, so it runs where a copy of them is, and the test
 * pins the SHA-256 of what it writes.
 *
 *   (an MSVC x64 developer prompt; MGBA = that copy's directory; ENDIAN = the byte-order define of the local
 *   patches the copy it was run on carried, here set little-endian)
 *   cl /nologo /Od /Zc:preprocessor /D%ENDIAN%=1 ^
 *      /I %MGBA%\include /I %MGBA%\src\arm mgba_tables.c
 *   mgba_tables.exe <out-dir>
 *
 * It writes, with LF line ends:
 *   mgba-arm-classes.tsv    65,536 lines  cond  index  lut  name   -- every ARM table index (bits 27:20 and 7:4 of
 *                                         the opcode) under every condition: `lut` is ARMStep's conditionLut entry
 *                                         (the NZCV values that pass), `name` the handler _armTable holds, or NEVER
 *                                         when no flags pass (cond = NV)
 *   mgba-thumb-classes.tsv  65,536 lines  halfword  name           -- the handler _thumbTable[halfword >> 6] holds
 *
 * The names are the emitter's own (DECLARE_ARM_EMITTER_BLOCK, DECLARE_THUMB_EMITTER_BLOCK) with the prefix
 * dropped: the table is expanded a second time with DECLARE_INSTRUCTION_* stringising its NAME, and every pair of
 * indices that share a name is checked to share the function pointer in the real table too.
 */
#include "arm.c"
#include "isa-arm.c"
#include "isa-thumb.c"

#undef DECLARE_INSTRUCTION_ARM
#define DECLARE_INSTRUCTION_ARM(EMITTER, NAME) #NAME
static const char *const armNames[0x1000] = { DECLARE_ARM_EMITTER_BLOCK(_) };

#undef DECLARE_INSTRUCTION_THUMB
#define DECLARE_INSTRUCTION_THUMB(EMITTER, NAME) #NAME
static const char *const thumbNames[0x400] = { DECLARE_THUMB_EMITTER_BLOCK(_) };

static FILE *open_out(const char *dir, const char *name)
{
    char path[1024];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    FILE *f = fopen(path, "wb");
    if (!f) {
        fprintf(stderr, "mgba_tables: cannot write %s\n", path);
        exit(1);
    }
    return f;
}

int main(int argc, char **argv)
{
    if (argc != 2) {
        fprintf(stderr, "usage: mgba_tables <out-dir>\n");
        return 2;
    }
    int bad = 0;
    for (int i = 0; i < 0x1000; i++) {
        if (!armNames[i]) { fprintf(stderr, "arm %03X: no name\n", i); bad = 1; continue; }
        for (int j = 0; j < i; j++)
            if (strcmp(armNames[i], armNames[j]) == 0 && _armTable[i] != _armTable[j]) {
                fprintf(stderr, "arm %03X/%03X: one name, two handlers\n", j, i);
                bad = 1;
            }
    }
    for (int i = 0; i < 0x400; i++) {
        if (!thumbNames[i]) { fprintf(stderr, "thumb %03X: no name\n", i); bad = 1; continue; }
        for (int j = 0; j < i; j++)
            if (strcmp(thumbNames[i], thumbNames[j]) == 0 && _thumbTable[i] != _thumbTable[j]) {
                fprintf(stderr, "thumb %03X/%03X: one name, two handlers\n", j, i);
                bad = 1;
            }
    }
    if (bad)
        return 1;

    FILE *a = open_out(argv[1], "mgba-arm-classes.tsv");
    for (unsigned cond = 0; cond < 16; cond++)
        for (unsigned i = 0; i < 0x1000; i++)
            fprintf(a, "%X\t%03X\t%04X\t%s\n", cond, i, conditionLut[cond],
                    conditionLut[cond] ? armNames[i] : "NEVER");
    fclose(a);

    FILE *t = open_out(argv[1], "mgba-thumb-classes.tsv");
    for (unsigned h = 0; h < 0x10000; h++)
        fprintf(t, "%04X\t%s\n", h, thumbNames[h >> 6]);
    fclose(t);
    return 0;
}
