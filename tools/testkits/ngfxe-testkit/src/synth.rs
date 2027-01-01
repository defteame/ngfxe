// SPDX-License-Identifier: MPL-2.0

//! Synthetic fixtures, built in code from the measured formats. Each builder's docs name the measurement that validates
//! its spec; none shares code with the parser it feeds, but for one exception: [`dpc`] and [`sevenz`] encode LZMA with
//! `lzma-rust2`, whose decoder the parsers use, as writing an LZMA encoder here would gain nothing the real corpus does
//! not already check ([`dpc`]'s 434 streams). Nothing here is cut from firmware, and every placeholder that stands for
//! Nokia bytes (header blobs, banners) is synthetic.
//!
//! The DCT-4 containers: [`deflate`] (a reference DEFLATE encoder, stored and fixed-Huffman, with matches that reach
//! into a preset history), [`mszip`] and [`mscf`] (MS-CAB with MSZIP blocks whose matches cross block boundaries),
//! [`is_chunk`] (InstallShield chunk streams), [`dpc`] (DPcompactor LZMA `.dpc`), [`zip`], [`pe`] and [`pftw`] (PE
//! launchers with overlays, family A), [`phoenix`] (Phoenix TLV containers: every record type, the loaders), [`mcu`]
//! (DCT-4 MCU plaintext images, and the shape the machine's synthetic images carry) and [`crypt`] (the slow DCT4Crypt
//! reference); [`isc`] (InstallShield cabinet sets: split files, link aliases, placeholders, UTF-16 strings) and
//! [`launcher`] (the family-B/B′ record chains, and whole family-A and family-B installers around a set). The content
//! builders: [`ppm`] (PPM and UCP windows in both byte orders and header versions, with `FMAN` content lists) and
//! [`pmm`] (the PMM geometry tables of an MCU image, PMM page stores, FileManager objects and fragment indices, `.pm`
//! text). The BB5 builders: [`bb5`] (BB5 `B2` flash files: the BB5 token widths, data blocks, certificates with the
//! common header's digest in its three forms, hash tables, TOCs), [`symbian`] (EKA1/EKA2 core ROMs, ROFS and ROFx
//! images), [`sevenz`] (7z archives, copy- and LZMA-coded, with their CRCs) and [`care`] (the Care-era manifests: VPL,
//! signature file, DCP product and variant configurations). The DCT-3 builders ([`dct3`]): gzip members, ZipCrypto and
//! NFP packages, the Internet Archive's upload database, and the DCT-3 packages (FIASCO streams, version-header images,
//! NE and Freeman installers, WinZip and Wise self-extractors). [`tiku`]: the TIKU/WD2 cipher's slow reference, written
//! in the plaintext's domain, and TIKU MCU images and WD2 cores around it; [`wd2`]: a WD2 core whose ROM runs into its
//! second die and its variants (an EKA1 extension ROM each), as Phoenix files. And [`die`]: the parts of the synthetic
//! DCT-4 die the tools' tests share (an MCU image, a language pack, a `.pm`, the runs and the erase areas) and the
//! family-B installer that carries them — the die itself is assembled by the code under test. [`phone`]: a whole flash
//! image with a person's files on it, with [`fat`] (FAT12 and FAT16 volumes) and [`cnt`] (the sector store the 3220 keeps
//! one in), and [`lffs`], the drive a Series 60 phone keeps its `C:` on, [`series60`], the databases on it, and [`images`],
//! what a phone with a DiskOnChip starts from, and [`engine`], the flash files its application engine's disk is laid from.
//! [`rar`]: RAR 4 and RAR 5 containers around stored members and literal-only streams under one fixed, hand-built code — no compressor.

pub mod album;
pub mod bb5;
pub mod care;
pub mod cnt;
pub mod crypt;
pub mod dct3;
pub mod deflate;
pub mod die;
pub mod dpc;
pub mod engine;
pub mod fat;
pub mod images;
pub mod is_chunk;
pub mod isc;
pub mod launcher;
pub mod lffs;
pub mod little;
pub mod mcu;
pub mod mscf;
pub mod mszip;
pub mod nand;
pub mod pe;
pub mod pftw;
pub mod phoenix;
pub mod phone;
pub mod pmm;
pub mod ppm;
pub mod rar;
pub mod series60;
pub mod sevenz;
pub mod sim;
pub mod symbian;
pub mod tiku;
pub mod wd2;
pub mod zip;
