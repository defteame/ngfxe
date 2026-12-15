// SPDX-License-Identifier: MPL-2.0

//! The GSM bands an RF die tunes, and the band plan (3GPP TS 45.005 §2): each band's carriers, the downlink frequency
//! of a channel and the channel of a frequency. Every die model of this crate reads it; what selects a band and how a
//! die's synthesiser reaches a carrier are each model's own ([`crate::helgo`]).

use ngfxe_emu_core::band::{self, Arfcns};

/// A GSM band a die receives in.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Band {
    /// P-GSM and E-GSM 900: the VCO at four times the channel.
    Gsm900,
    /// DCS 1800: the VCO at twice the channel.
    Dcs1800,
    /// PCS 1900: the VCO at twice the channel.
    Pcs1900,
}

impl Band {
    /// Its carriers, in runs (3GPP TS 45.005 §2), from `ngfxe_emu_core::band`, which the radio uses too
    /// (`ngfxe_gsm::band`).
    #[must_use]
    pub const fn arfcns(self) -> Arfcns {
        match self {
            Band::Gsm900 => band::GSM900,
            Band::Dcs1800 => band::DCS1800,
            Band::Pcs1900 => band::PCS1900,
        }
    }

    /// The VCO's multiple of the channel frequency: 4 in GSM900, 2 in the upper bands (SYSMOD p.40: "the VCO runs at 2×
    /// or 4× the channel frequency depending on band"; the reference channels) \[R\].
    #[must_use]
    pub const fn vco_multiple(self) -> u64 {
        match self {
            Band::Gsm900 => 4,
            Band::Dcs1800 | Band::Pcs1900 => 2,
        }
    }

    /// The duplex spacing, Hz: a channel's uplink lies this far below its downlink (3GPP TS 45.005 §2): 45 MHz in
    /// GSM900, 95 in DCS1800, 80 in PCS1900.
    #[must_use]
    pub const fn duplex_hz(self) -> u64 {
        match self {
            Band::Gsm900 => 45_000_000,
            Band::Dcs1800 => 95_000_000,
            Band::Pcs1900 => 80_000_000,
        }
    }

    /// The band's name in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Band::Gsm900 => "GSM900",
            Band::Dcs1800 => "DCS1800",
            Band::Pcs1900 => "PCS1900",
        }
    }
}

/// The downlink (RX) frequency of ARFCN `n` in `band`, Hz, or `None` when the band has no such channel (3GPP TS 45.005
/// §2) \[C\]: GSM900 935.0 + 0.2 n MHz for n 0–124 and 935.0 + 0.2 (n − 1024) for n 975–1023; DCS1800 1805.2 + 0.2 (n
/// − 512) for n 512–885; PCS1900 1930.2 + 0.2 (n − 512) for n 512–810. The runs are [`Band::arfcns`].
#[must_use]
pub const fn rx_hz(band: Band, n: u16) -> Option<u64> {
    if !band.arfcns().holds(n) {
        return None;
    }
    let n = n as u64;
    Some(match band {
        // E-GSM's channels, numbered down from 1024
        Band::Gsm900 if n >= 512 => 935_000_000 - 200_000 * (1024 - n),
        Band::Gsm900 => 935_000_000 + 200_000 * n,
        Band::Dcs1800 => 1_805_200_000 + 200_000 * (n - 512),
        Band::Pcs1900 => 1_930_200_000 + 200_000 * (n - 512),
    })
}

/// The ARFCN whose downlink frequency is `hz` in `band` ([`rx_hz`]'s inverse); `None` off the band's raster or its
/// runs.
#[must_use]
pub const fn arfcn(band: Band, hz: u64) -> Option<u16> {
    let n = match band {
        // E-GSM's 975–1023 lie below 935.0 MHz, numbered down from 1024; P-GSM's 0–124 from it, up from 0
        Band::Gsm900 if hz < 935_000_000 => match raster(935_000_000 - hz) {
            Some(k) if k >= 1 && k <= 512 => 1024 - k,
            _ => return None,
        },
        Band::Gsm900 => match raster(hz - 935_000_000) {
            Some(k) if k < 512 => k,
            _ => return None,
        },
        Band::Dcs1800 if hz >= 1_805_200_000 => match raster(hz - 1_805_200_000) {
            Some(k) if k < 512 => 512 + k,
            _ => return None,
        },
        Band::Pcs1900 if hz >= 1_930_200_000 => match raster(hz - 1_930_200_000) {
            Some(k) if k < 512 => 512 + k,
            _ => return None,
        },
        Band::Dcs1800 | Band::Pcs1900 => return None,
    };
    // below 1024: a whole ARFCN
    let n = n as u16;
    if band.arfcns().holds(n) { Some(n) } else { None }
}

/// The uplink (TX) frequency of ARFCN `n` in `band`, Hz: its downlink's ([`rx_hz`]) less the band's duplex spacing
/// ([`Band::duplex_hz`]); `None` when the band has no such channel.
#[must_use]
pub const fn tx_hz(band: Band, n: u16) -> Option<u64> {
    match rx_hz(band, n) {
        Some(hz) => Some(hz - band.duplex_hz()),
        None => None,
    }
}

/// The ARFCN whose uplink frequency is `hz` in `band` ([`tx_hz`]'s inverse); `None` off the band's raster or its runs.
#[must_use]
pub const fn arfcn_tx(band: Band, hz: u64) -> Option<u16> {
    arfcn(band, hz + band.duplex_hz())
}

/// Channels of 200 kHz in `offset` Hz, when it is a whole number of them.
const fn raster(offset: u64) -> Option<u64> {
    if offset.is_multiple_of(200_000) {
        Some(offset / 200_000)
    } else {
        None
    }
}
