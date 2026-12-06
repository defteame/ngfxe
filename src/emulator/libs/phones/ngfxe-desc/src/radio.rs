// SPDX-License-Identifier: MPL-2.0

//! Radio systems and bands: a product speaks a **set** of radio systems (`Product::radio`), and a board transmits in
//! the bands its PA/FEM part covers (`Board::bands`).
//!
//! The catalogue's `radio()` runs a product when the world serves at least one system it speaks, names those it serves
//! only in part (EGPRS as GPRS), and refuses a product none of whose systems the world serves (a CDMA or TDMA phone is
//! never booted into GSM). Its `modelled()` refuses a board none of whose bands a radio model tunes. The cell's band
//! does not come from the board (the world's default cell is P-GSM 900, ARFCN 62).

use crate::digest::digest_keys;
use crate::fact::FactValue;

/// A radio system a product speaks (the air interface and its data bearer).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum RadioSystem {
    /// GSM: circuit-switched speech and data.
    Gsm,
    /// GPRS: GSM's packet data.
    Gprs,
    /// EGPRS (EDGE): GPRS with 8-PSK coding.
    Egprs,
    /// WCDMA (UMTS FDD).
    Wcdma,
    /// cdmaOne, IS-95.
    CdmaIs95,
    /// D-AMPS, IS-136.
    TdmaIs136,
    /// AMPS, the analogue system.
    Amps,
}

impl FactValue for RadioSystem {}

impl RadioSystem {
    /// The system as the documents write it.
    pub const fn name(self) -> &'static str {
        match self {
            RadioSystem::Gsm => "GSM",
            RadioSystem::Gprs => "GPRS",
            RadioSystem::Egprs => "EGPRS",
            RadioSystem::Wcdma => "WCDMA",
            RadioSystem::CdmaIs95 => "CDMA IS-95",
            RadioSystem::TdmaIs136 => "TDMA IS-136",
            RadioSystem::Amps => "AMPS",
        }
    }
}

/// A band a board transmits in (the GSM bands of 3GPP TS 45.005).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Band {
    /// GSM 850.
    Gsm850,
    /// P-GSM 900 (ARFCN 1–124).
    Pgsm900,
    /// E-GSM 900 (P-GSM with ARFCN 0 and 975–1023).
    Egsm900,
    /// DCS 1800.
    Dcs1800,
    /// PCS 1900.
    Pcs1900,
}

impl FactValue for Band {}

impl Band {
    /// The band as the documents write it.
    pub const fn name(self) -> &'static str {
        match self {
            Band::Gsm850 => "GSM 850",
            Band::Pgsm900 => "P-GSM 900",
            Band::Egsm900 => "E-GSM 900",
            Band::Dcs1800 => "DCS 1800",
            Band::Pcs1900 => "PCS 1900",
        }
    }
}

// The machine digest's keys (`crate::digest`).

digest_keys!(Band {
    Gsm850 => "gsm-850",
    Pgsm900 => "p-gsm-900",
    Egsm900 => "e-gsm-900",
    Dcs1800 => "dcs-1800",
    Pcs1900 => "pcs-1900",
});
