// SPDX-License-Identifier: MPL-2.0

//! An LST1 trace of the MCU re-executed, and two traces compared (`ngfxe trace replay|diff`). The replay runs on the
//! machine's ARM core with mGBA's quirks; every record must come out of the core again. An access in a silent window
//! (the SoC's or the caller's) is lost, not refused.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_bytes::ByteStream;
use ngfxe_cpu_arm::mgba::lst1::{Replay, ReplayError};
use ngfxe_cpu_arm::{Arm7tdmiBe32, Arm7tdmiLe, CoreVariant};
use ngfxe_desc::Endian;

pub use ngfxe_cpu_arm::mgba::lst1::ReplayStats;
pub use ngfxe_cpu_arm::mgba::lst1cmp::{Lst1Compare, Lst1Diff, Lst1Rec, Unreadable, Which, compare};

/// Replays the trace from `src` on the core in `endian` order, up to `steps` instructions; returns its counts and how
/// the core and the trace parted (`None`: every record matched). The SoC's silent windows and `extra` are decoded but
/// silent.
///
/// # Errors
///
/// The trace does not read as LST1.
pub fn replay<S: ByteStream>(
    src: S,
    extra: &[(u32, u32)],
    endian: Endian,
    steps: Option<u64>,
) -> Result<(ReplayStats, Option<String>), String> {
    let mut silent = soc_windows();
    silent.extend_from_slice(extra);
    match endian {
        Endian::Be32 => run::<Arm7tdmiBe32, S>(src, &silent, steps),
        Endian::Le => run::<Arm7tdmiLe, S>(src, &silent, steps),
    }
}

/// The SoC's silent windows: the UPP's trace window, with `node-upp`.
fn soc_windows() -> Vec<(u32, u32)> {
    #[cfg(feature = "node-upp")]
    let windows = crate::lst1_silent_windows().to_vec();
    #[cfg(not(feature = "node-upp"))]
    let windows = Vec::new();
    windows
}

fn run<V: CoreVariant, S: ByteStream>(
    src: S,
    silent: &[(u32, u32)],
    steps: Option<u64>,
) -> Result<(ReplayStats, Option<String>), String> {
    let mut rp = match Replay::<V, _>::open(src, silent) {
        Ok(r) => r,
        Err(ReplayError::Format(e)) => return Err(e.to_string()),
        Err(e @ ReplayError::Diverged(_)) => return Ok((ReplayStats::default(), Some(e.to_string()))),
    };
    let r = rp.run(steps);
    let stats = rp.stats();
    match r {
        Ok(()) => Ok((stats, None)),
        Err(ReplayError::Format(e)) => Err(e.to_string()),
        Err(e @ ReplayError::Diverged(_)) => Ok((stats, Some(e.to_string()))),
    }
}
