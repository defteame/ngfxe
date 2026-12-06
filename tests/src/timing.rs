// SPDX-License-Identifier: MPL-2.0

//! The cost model's scan knobs: a DSP timing or a network for an LLE trial's machine, in place of the trial's own.
//!
//! `NGFXE_LLE_TIMING` sets the DSP timing, for scans of the memory side's parameters. Its value is a list of
//! `key=value` over LLE mode's own timing ([`DspTiming::UPP8M`]): `nor` (master ticks for a random 16-bit NOR access),
//! `burst` (a further word of a NOR burst), `shared` (a shared RAM access), `cache` (`none`, `nor`, `ext`), `bypass`
//! (`0`, `1`); or one of the names `upp8m`, `uncached` ([`DspTiming::UPP8M_UNCACHED`]), `none`
//! ([`DspTiming::NONE`]). Unset: the trial's own timing.
//!
//! `NGFXE_LLE_NET=1` puts the default cell on the air (`VnetCell::default()`, `AirConfig::default()`) in a trial that
//! runs with no network, such as `lle_codec`'s start-up beep, which family A plays during its power-on FCCH search.
//! Unset or `0`: the trial's own.
//!
//! A trial's pins hold for its own machine only: under either knob, what it prints is scan data and its checks may
//! fail.

use ngfxe_node_upp::lle::one_fabric::{CacheRegions, DspTiming};

/// The network knob's variable.
const NET_VAR: &str = "NGFXE_LLE_NET";

/// Whether the environment asks for the default cell on the air.
///
/// # Panics
///
/// A value other than `0` or `1`: a scan with a typo must not run the trial's own machine unnoticed.
#[must_use]
pub fn net_from_env() -> bool {
    match std::env::var(NET_VAR).ok().as_deref().map(str::trim) {
        None | Some("" | "0") => false,
        Some("1") => true,
        Some(v) => panic!("{NET_VAR}: `{v}`: 0 or 1"),
    }
}

/// The timing knob's variable.
const VAR: &str = "NGFXE_LLE_TIMING";

/// The timing `spec` names, or why not.
fn parse(spec: &str) -> Result<DspTiming, String> {
    let mut t = DspTiming::UPP8M;
    for item in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match item {
            "upp8m" => t = DspTiming::UPP8M,
            "uncached" => t = DspTiming::UPP8M_UNCACHED,
            "none" => t = DspTiming::NONE,
            _ => {
                let (k, v) = item
                    .split_once('=')
                    .ok_or_else(|| format!("{VAR}: `{item}` is not key=value"))?;
                let n = || v.parse::<u32>().map_err(|e| format!("{VAR}: `{item}`: {e}"));
                match k {
                    "nor" => t.nor = n()?,
                    "burst" => t.nor_burst = n()?,
                    "shared" => t.shared = n()?,
                    "bypass" => t.bypass = n()? != 0,
                    "cache" => {
                        t.cache = match v {
                            "none" => CacheRegions::None,
                            "nor" => CacheRegions::Nor,
                            "ext" => CacheRegions::External,
                            _ => return Err(format!("{VAR}: `{item}`: none, nor or ext")),
                        };
                    }
                    _ => return Err(format!("{VAR}: `{item}`: no such key")),
                }
            }
        }
    }
    Ok(t)
}

/// The timing the environment names, if any.
///
/// # Panics
///
/// A value the knob cannot read: a scan with a typo must not run LLE mode's own timing unnoticed.
#[must_use]
pub fn from_env() -> Option<DspTiming> {
    let v = std::env::var(VAR).ok().filter(|v| !v.trim().is_empty())?;
    match parse(&v) {
        Ok(t) => Some(t),
        Err(e) => panic!("{e}"),
    }
}

/// `own`, unless the environment names another.
#[must_use]
pub fn or(own: DspTiming) -> DspTiming {
    from_env().unwrap_or(own)
}
