// SPDX-License-Identifier: MPL-2.0

//! Command opcodes, status bits, CFI addresses and manufacturer codes.
//!
//! The opcodes come from RH-20's 04.08 image, each at the RAM address its doc names (the flash driver runs from RAM:
//! `flash = 0x016E29B4 + (ram - 0x200)`).

// --- AMD / JEDEC -------------------------------------------------------------------------------------------------

/// First unlock cycle's data \[C\] RAM 0x06B4, 0x08A4, 0x0974.
pub const AMD_UNLOCK1: u16 = 0x00AA;
/// Second unlock cycle's data \[C\] RAM 0x06C2, 0x08B6, 0x0986.
pub const AMD_UNLOCK2: u16 = 0x0055;
/// Autoselect \[C\] RAM 0x06C8.
pub const AMD_AUTOSELECT: u16 = 0x0090;
/// Program \[C\] RAM 0x08C8.
pub const AMD_PROGRAM: u16 = 0x00A0;
/// Erase setup \[C\] RAM 0x0998.
pub const AMD_ERASE_SETUP: u16 = 0x0080;
/// Sector erase, and erase resume \[C\] RAM 0x09C8, 0x09FC.
pub const AMD_ERASE_SECTOR: u16 = 0x0030;
/// Chip erase \[D\]: the JEDEC pair of 0x30; RH-20 never chip-erases.
pub const AMD_ERASE_CHIP: u16 = 0x0010;
/// Erase suspend \[C\] RAM 0x09DC.
pub const AMD_SUSPEND: u16 = 0x00B0;
/// Reset \[C\] RAM 0x0718, 0x0894, 0x096E.
pub const AMD_RESET: u16 = 0x00F0;
/// Set the configuration register \[C\]: the configuration-register scripts.
pub const AMD_SET_CFGREG: u16 = 0x00C0;

/// The command-cycle address mask: the seven unlock addresses in the corpus reduce, modulo the low eleven word address
/// bits, to the pair below \[C\].
pub const AMD_CMD_MASK: u32 = 0x07FF;
/// The first unlock cycle's word address after the mask.
pub const AMD_UNLOCK_ADDR1: u32 = 0x0555;
/// The second unlock cycle's word address after the mask.
pub const AMD_UNLOCK_ADDR2: u32 = 0x02AA;

/// Data# polling \[C\] RAM 0x0844 / 0x085A.
pub const DQ7: u16 = 0x0080;
/// The toggle bit \[D\] JEDEC; RH-20 polls DQ7.
pub const DQ6: u16 = 0x0040;
/// Timeout \[C\] RAM 0x0850.
pub const DQ5: u16 = 0x0020;
/// Sector-erase timer closed \[D\] JEDEC; unread.
pub const DQ3: u16 = 0x0008;
/// Toggles on reads of the erasing or erase-suspended sector \[D\] JEDEC.
pub const DQ2: u16 = 0x0004;

// --- Intel / Sharp Extended Command Set ---------------------------------------------------------------------------

/// Read array \[C\] RAM 0x0654, 0x0D36.
pub const INTEL_READ_ARRAY: u16 = 0x00FF;
/// Read identifier \[C\] RAM 0x065E.
pub const INTEL_READ_ID: u16 = 0x0090;
/// CFI query \[C\] RAM 0x068C.
pub const INTEL_CFI_QUERY: u16 = 0x0098;
/// Read status \[C\] RAM 0x0E18, 0x0EBC.
pub const INTEL_READ_STATUS: u16 = 0x0070;
/// Clear status \[C\] RAM 0x0BBE, 0x0EA8.
pub const INTEL_CLEAR_STATUS: u16 = 0x0050;
/// Block erase setup \[C\] RAM 0x0DFC.
pub const INTEL_ERASE_SETUP: u16 = 0x0020;
/// Confirm, and resume \[C\] RAM 0x0E00, 0x0E46.
pub const INTEL_CONFIRM: u16 = 0x00D0;
/// Program \[C\] RAM 0x0D66, 0x153C.
pub const INTEL_PROGRAM1: u16 = 0x0040;
/// Program, the second opcode \[C\] RAM 0x1538, 0x155A.
pub const INTEL_PROGRAM2: u16 = 0x0010;
/// Buffered program \[C\] RAM 0x0C48.
pub const INTEL_WRITE_BUFFER: u16 = 0x00E8;
/// Erase suspend \[C\] RAM 0x0E14.
pub const INTEL_SUSPEND: u16 = 0x00B0;
/// Lock setup \[C\] RAM 0x0A5A, 0x0E94.
pub const INTEL_LOCK_SETUP: u16 = 0x0060;
/// Lock set \[C\] hw_conf script 0x016E0F14.
pub const INTEL_LOCK_SET: u16 = 0x0001;
/// Lock clear \[C\] hw_conf script 0x016E0F14.
pub const INTEL_LOCK_CLEAR: u16 = 0x00D0;
/// Set the read configuration register \[C\] hw_conf script 0x016E0F14.
pub const INTEL_SET_RCR: u16 = 0x0003;

/// SR.7 ready \[C\]: RH-20's poll at RAM 0x0BB0 tests it.
pub const SR_READY: u16 = 0x0080;
/// SR.6 erase suspended \[C\] RAM 0x0E22.
pub const SR_ERASE_SUSP: u16 = 0x0040;
/// SR.5 erase error \[D\] (the split of the 0x3A mask by the command that sets it).
pub const SR_ERASE_ERR: u16 = 0x0020;
/// SR.4 program error \[D\].
pub const SR_PROGRAM_ERR: u16 = 0x0010;
/// SR.3 VPP low \[C\].
pub const SR_VPP_LOW: u16 = 0x0008;
/// SR.2 program suspended; the die models no program suspend and never sets it.
pub const SR_PROGRAM_SUSP: u16 = 0x0004;
/// SR.1 locked \[C\].
pub const SR_LOCKED: u16 = 0x0002;
/// The error mask RH-20's poll tests: `movs r2,#0x3a` at RAM 0x0BB8 \[C\].
pub const SR_ERROR_MASK: u16 = 0x003A;

// --- CFI ------------------------------------------------------------------------------------------------------------

/// Where the Primary Extended Query table sits, as a CFI word address. The firmware follows the pointer (\[C\] ×2), so
/// any value works; 0x40 keeps the PRI table clear of the geometry block.
pub const CFI_PRI_WORD: u32 = 0x0040;
/// The extended device id's CFI word: P + 0x3D, where both RH-20 builds and TriX's independent model take it \[C\].
pub const CFI_EXT_WORD: u32 = CFI_PRI_WORD + 0x3D;
/// The modelled query window, in words.
pub const CFI_WORDS: u32 = 0x0080;
/// CFI primary command set: Intel \[D\] the JEP137 list.
pub const CFI_PRI_INTEL: u16 = 0x0001;
/// CFI primary command set: AMD \[D\].
pub const CFI_PRI_AMD: u16 = 0x0002;

/// Both register planes repeat every 256 bytes.
pub const PLANE_MASK: u32 = 0x00FF;

// --- manufacturers in RH-20's accept tables (JEDEC JEP106 bank 1) ----------------------------

/// AMD / Spansion \[C\] 06.34's primary.
pub const MFR_AMD: u16 = 0x0001;
/// Fujitsu \[C\] 04.08 row 15.
pub const MFR_FUJITSU: u16 = 0x0004;
/// ST / Numonyx \[C\] 04.08 rows 8, 9.
pub const MFR_ST: u16 = 0x0020;
/// Intel \[C\] 04.08 rows 5-7, 16-19.
pub const MFR_INTEL: u16 = 0x0089;
/// Samsung \[C\] 04.08 rows 10-14, 20-28.
pub const MFR_SAMSUNG: u16 = 0x00EC;
