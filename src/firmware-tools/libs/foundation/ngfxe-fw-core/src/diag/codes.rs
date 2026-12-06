// SPDX-License-Identifier: MPL-2.0

//! The diagnostic code registry: one block per family, codes never reused.
//!
//! Number ranges within a family (recommended): `0001–0999` structure and parsing, `1000–1999` integrity checks,
//! `2000–2999` identity and semantics, `3000–3999` extraction and writing, `9000–9999` internal consistency. A code is
//! here when some reader emits it; a new format adds its family's codes here, append-only.

crate::diag_codes! {
    // ---- IO: byte sources ----
    IO0001 = (IO, 1) Error "unexpected end of data: the input is shorter than its structure says";

    // ---- LIM: limits refuse, never truncate ----
    LIM0001 = (LIM, 1) Error "decoder working set exceeds the limit";
    LIM0002 = (LIM, 2) Error "nesting depth limit reached: the node is not descended";
    LIM0003 = (LIM, 3) Error "entries per container exceed the limit: the container lists nothing";
    LIM0004 = (LIM, 4) Warning "expansion ratio above the warning threshold";

    // ---- REG: registry execution ----
    REG0001 = (REG, 1) Warning "ambiguous candidates within 10 confidence points";
    REG0002 = (REG, 2) Warning "a candidate failed to open; the next candidate is tried";
    REG0003 = (REG, 3) Error "a container that contains itself (ancestor loop)";
    REG0004 = (REG, 4) Info "a forced candidate was used";
    REG0005 = (REG, 5) Error "a forced candidate is not registered or does not apply";

    // ---- SET: set formats and member resolution ----
    SET0001 = (SET, 1) Warning "a set member is missing: only the files that need it are unreadable";
    SET0002 = (SET, 2) Warning "an ambiguous case-insensitive member match";

    // ---- PE: executables and launcher overlays ----
    PE0001 = (PE, 1) Warning "PE anomaly: a zero-size section at EOF, a garbled section name or a section past EOF (a modified launcher; never fatal)";
    PE0002 = (PE, 2) Info "no overlay: the image ends where the file ends";
    PE0003 = (PE, 3) Warning "the Security directory does not lie after the image: the overlay runs to EOF";
    // The DCT-3 installers (Freeman reports under PE, the zip and Wise self-extractors)
    PE0101 = (PE, 101) Info "Freeman: table records with a size that name no member of this package (not stored here)";
    PE0102 = (PE, 102) Warning "Freeman: the package does not end with its last stored member (a download cut short)";
    PE0103 = (PE, 103) Info "Freeman: zero padding between package members";
    PE0201 = (PE, 201) Warning "Wise: the stream chain stops before the end of the overlay";
    PE1001 = (PE, 1001) Warning "Wise: a stream's CRC-32 differs from the one after it";

    // ---- IS: InstallShield launchers and cabinet sets ----
    IS0001 = (IS, 1) Error "InstallShield header volume does not validate (signature, descriptor or tables)";
    IS0002 = (IS, 2) Warning "a link alias chain has a cycle or leaves the file table: the alias is not listed";
    IS0003 = (IS, 3) Info "invalid placeholders (flag 8, no data offset or no name) are not listed";
    IS0004 = (IS, 4) Info "URL pseudo-directories dropped: their files are listed at the set's root";
    IS0005 = (IS, 5) Warning "a file needs a data volume that is missing: only that file is unreadable";
    IS0007 = (IS, 7) Warning "an obfuscated InstallShield file (flag 2) is not decoded";
    IS0008 = (IS, 8) Warning "a split file's volume headers do not account for its size";
    IS0101 = (IS, 101) Warning "the launcher's record chain ends short of the overlay (a truncated download)";
    IS0102 = (IS, 102) Warning "the launcher's record chain stops before the end of the overlay";
    IS0201 = (IS, 201) Warning "ScgCabSize: the settings blob's cabinet size disagrees with the cabinet";

    // ---- CAB: MS-CAB ----
    CAB0101 = (CAB, 101) Warning "cabinet truncated: cbCabinet exceeds the bytes left; members inside the decoded prefix are salvaged";
    CAB0103 = (CAB, 103) Info "a file continued from or into another cabinet (PREV/NEXT) is not listed";
    CAB0104 = (CAB, 104) Warning "CFDATA checksum mismatch (the block still inflates)";
    CAB0105 = (CAB, 105) Error "bad CK signature in an MSZIP block";
    CAB0106 = (CAB, 106) Warning "a file lies outside its folder's output";

    // ---- ZIP: zip archives ----
    ZIP0002 = (ZIP, 2) Info "an encrypted member (ZipCrypto): a key is required to read it";
    ZIP0003 = (ZIP, 3) Warning "a member uses a compression method this build cannot decode";

    // ---- SZ: 7z archives ----
    SZ0001 = (SZ, 1) Warning "a 7z block's coders cannot be decoded here (BCJ2, encryption, another method): its members are listed, not read";

    // ---- RAR: RAR archives ----
    RAR0001 = (RAR, 1) Info "an encrypted RAR member: a password is required to read it, and none is taken";
    RAR0002 = (RAR, 2) Warning "a RAR member this build does not read (RAR 1.5 and 2.x's coders, a later RAR's, a link): listed, not read";
    RAR0003 = (RAR, 3) Info "a RAR member split across volumes: listed, not read (one volume is read)";

    // ---- FLS: Phoenix flash containers ----
    FLS0001 = (FLS, 1) Warning "the header's token count N differs from the tokens walked (FlsTokenCount)";
    FLS0002 = (FLS, 2) Warning "the token walk does not land exactly on 5 + L";
    FLS0003 = (FLS, 3) Error "an unknown record type: the walk stops at its offset (never a byte scan)";
    FLS0004 = (FLS, 4) Warning "the record walk does not end exactly at the end of the file";
    FLS0005 = (FLS, 5) Warning "records of one space overlap or do not ascend";
    FLS0006 = (FLS, 6) Info "an erase-only file: no records, the C8 areas name what to wipe (a maintenance package)";
    FLS0007 = (FLS, 7) Warning "a token's value is shorter than its field needs";
    FLS1001 = (FLS, 1001) Warning "FlsHeaderSum: a record header's one's-complement sum differs";
    FLS1002 = (FLS, 1002) Warning "FlsDataSum: a record's two's-complement data sum differs";

    // ---- BT: embedded Bluetooth images ----
    BT0001 = (BT, 1) Warning "a Bluetooth chunk (0x20) without a group announced by 0x21 or 0x26";
    BT1001 = (BT, 1001) Warning "BtLenXor: a Bluetooth group's length or XOR differs from its 0x21/0x26 record";

    // ---- APE: zero-token Symbian disk records (0x28) ----
    APE1001 = (APE, 1001) Warning "Rec28DataSum: a 0x28 record's header or data sum differs";

    // ---- BB5: BB5 flash files ----
    BB50001 = (BB5, 1) Info "a BB5 certificate record (0x5D): shown, never verified";
    BB51001 = (BB5, 1001) Warning "Bb5Xor16: a BB5 record's XOR16 data sum differs";

    // ---- CRY: ciphers ----
    CRY0001 = (CRY, 1) Warning "unmapped C3 algorithm token";
    CRY0002 = (CRY, 2) Error "refused by the plaintext guard";
    CRY0004 = (CRY, 4) Warning "a key candidate failed a verification oracle and was refused";

    // ---- DP: Data-Package semantics ----
    DP0001 = (DP, 1) Info "an INI line is neither a section, a key nor a comment: kept as text";
    DP0002 = (DP, 2) Note "a key repeats within an INI section: the first value is used";
    DP0601 = (DP, 601) Warning "a VPL Crc value is not a CRC-32 in hex: that file's VplCrc32 check is not applicable";
}
