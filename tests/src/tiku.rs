// SPDX-License-Identifier: MPL-2.0

//! The 6230 (TIKU, `RH-12`) read from its packages in the library's zip: a package's MCU image decrypted and an
//! installer's bytes.
//!
//! Also what the boot trials share on 05.50: the memories and register spaces the reference maps, the entry, the early
//! initialisation's accesses and the ARM reference.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{NodeId, OpCtx};
use ngfxe_fw_facade::decrypt::{self, DecryptOpts};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_testkit::Corpus;
#[cfg(feature = "tiku")]
use ngfxe_testkit::Root;
use ngfxe_testkit::trial::Failed;
use serde_json::{Value, json};

use crate::fail;

/// The build the trials over a cable run on.
pub const BUILD: &str = "rh12-v0550";

/// A step its idle screen is there at: its start-up picture stands still for as long as another phone's idle screen does
/// where a trial looks for that.
pub const AT_REST: u64 = 400_000_000;

/// The keys that turn its infrared on, from the idle screen: Menu, Settings, Connectivity, Infrared (the scenarios have
/// no menu set of this family).
pub const INFRARED_ON: &str = "select down down down select down down down down down select down select";

/// The factory's die of [`BUILD`] and the NAND beside it, in the cache the trials take their dies from: made there by the
/// first boot if this machine's is not (`ngfxe factory build`), once a process. `None` after a loud skip without the
/// firmware.
///
/// # Panics
///
/// When the factory refuses, and when skips are failures.
#[cfg(feature = "tiku")]
#[must_use]
pub fn die_or_skip(test: &str) -> Option<PathBuf> {
    static MADE: std::sync::Once = std::sync::Once::new();
    let firmwares = Corpus::open(Root::Firmwares).unwrap_or_else(|e| panic!("{test}: {e}"));
    if firmwares.is_none() {
        crate::skip::skip(test, "NGFXE_FIRMWARES is not set");
        return None;
    }
    MADE.call_once(|| {
        let (code, out, err) = crate::session::in_process(&["factory", "build", BUILD]);
        assert_eq!(
            code, 0,
            "{test}: ngfxe factory build {BUILD}: {out}
{err}"
        );
    });
    crate::die_or_skip(test, BUILD)
}

/// The library's zip of the 6230's packages.
pub const ZIP: &str = "6230 RH-12.zip";

/// One of the 6230's packages in [`ZIP`].
#[derive(Clone, Copy, Debug)]
pub struct Package {
    /// The MCU software's version, as the trials name the build.
    pub version: &'static str,
    /// The installer's name in the zip.
    pub installer: &'static str,
    /// The MCU container's name in the installer.
    pub mcu: &'static str,
}

/// 05.50 (DP 172.0): the image the boot trials run.
pub const V05_50: Package = Package {
    version: "05.50",
    installer: "RH-12_dp_v_172.0_mcusw05.50.exe",
    mcu: "rh12_28_11005.500",
};
/// 04.44, the last of the first software line (DP 125.0).
pub const V04_44: Package = Package {
    version: "04.44",
    installer: "RH-12_dp_v_125.0_mcusw04.44.exe",
    mcu: "rh12_28_11004.440",
};
/// 03.14, the oldest (DP 64.0).
pub const V03_14: Package = Package {
    version: "03.14",
    installer: "RH-12_dp_v_64.0_mcusw03.14.exe",
    mcu: "rh12_28_11003.140",
};

/// The test bus's NOR: (base, size).
pub const NOR: (u32, u32) = (0x0000_0000, 0x0100_0000);
/// The test bus's SDRAM.
pub const SDRAM: (u32, u32) = (0x0A00_0000, 0x0080_0000);
/// The test bus's on-chip memory windows.
pub const WINDOWS: (u32, u32) = (0x0C00_0000, 0x0010_0000);
/// The test bus's on-chip RAM.
pub const IRAM: (u32, u32) = (0x0C10_0000, 0x0010_0000);
/// The test bus's memories.
pub const MEMORIES: [(u32, u32); 4] = [NOR, SDRAM, WINDOWS, IRAM];
/// The register spaces the reference maps (every access of the run falls in one).
pub const REGISTERS: [(u32, u32); 3] = [
    (0x0200_0000, 0x0080_0000),
    (0x0800_0000, 0x0010_0000),
    (0x0C20_0000, 0x03E0_0000),
];

/// The entry, as the on-chip boot stage hands over.
pub const ENTRY: u32 = 0x200;
/// Supervisor mode, IRQ and FIQ masked, ARM state.
pub const CPSR_AT_ENTRY: u32 = 0xD3;
/// The register accesses of the early initialisation, in order: `(write, size, address)`, as the reference lists them.
pub const EARLY: &[(bool, u8, u32)] = &[
    // the reset stub: CTSI's sleep state cleared through the C-DSP's window
    (true, 2, 0x0C30_8004),
    // BRAIN: the second triple's output read, changed, written
    (false, 4, 0x0C3A_0010),
    (true, 4, 0x0C3A_0010),
    // both DSPs parked: each DSPMIF's second control word, then two bits of the C-DSP's third
    (true, 2, 0x0C30_5504),
    (true, 2, 0x0C34_5504),
    (false, 2, 0x0C30_5506),
    (true, 2, 0x0C30_5506),
    // BRAIN + 0x70
    (true, 4, 0x0C3A_0070),
    // CTSI: the nine MCU mask-set registers, then the IRQ and FIQ masters (twice)
    (true, 2, 0x0C34_8008),
    (true, 2, 0x0C34_800C),
    (true, 2, 0x0C34_8010),
    (true, 2, 0x0C34_8014),
    (true, 2, 0x0C34_8018),
    (true, 2, 0x0C34_801C),
    (true, 2, 0x0C34_8020),
    (true, 2, 0x0C34_8154),
    (true, 2, 0x0C34_8158),
    (true, 2, 0x0C34_8024),
    (true, 2, 0x0C34_8028),
    (true, 2, 0x0C34_8024),
    (true, 2, 0x0C34_8028),
    // both interrupt controllers: every bank disabled, the nest counts cleared, the cascade inputs enabled
    (true, 4, 0x0C3A_100C),
    (true, 4, 0x0C3A_104C),
    (true, 4, 0x0C3A_108C),
    (true, 4, 0x0C3A_10CC),
    (true, 4, 0x0C3A_110C),
    (true, 4, 0x0C3A_114C),
    (true, 4, 0x0C3A_200C),
    (true, 4, 0x0C3A_204C),
    (true, 4, 0x0C3A_208C),
    (true, 4, 0x0C3A_20CC),
    (true, 4, 0x0C3A_210C),
    (true, 4, 0x0C3A_214C),
    (true, 4, 0x0C3A_1028),
    (true, 4, 0x0C3A_1068),
    (true, 4, 0x0C3A_1008),
    (true, 4, 0x0C3A_2008),
    (true, 4, 0x0C3A_10C8),
    (true, 4, 0x0C3A_20C8),
    // BRAIN: a set register twice, the first triple's set register
    (true, 4, 0x0C3A_00A4),
    (true, 4, 0x0C3A_00A4),
    (true, 4, 0x0C3A_0004),
    // GPIO: each bank's set, power-down and direction words
    (true, 4, 0x0C3C_700C),
    (true, 4, 0x0C3C_7018),
    (true, 4, 0x0C3C_7014),
    (true, 4, 0x0C3C_702C),
    (true, 4, 0x0C3C_7038),
    (true, 4, 0x0C3C_7034),
];

/// `p`'s MCU image, decrypted from its container in the installer in the zip, with Nokia's window checksum closing:
/// the plaintext and its flash address.
///
/// # Errors
/// A member the zip does not hold, the decryption's error, or a checksum that does not close.
pub fn decrypted(fw: &Corpus, p: &Package) -> Result<(Vec<u8>, u32), Failed> {
    in_zip(fw, |s, root, ctx| {
        let inst = ngfxe_fw_facade::package::find(s, root, p.installer, ctx).map_err(fail)?;
        let node = ngfxe_fw_facade::package::find(s, inst, p.mcu, ctx).map_err(fail)?;
        let out = decrypt::decrypt(s, node, &DecryptOpts::default(), ctx.limits).map_err(fail)?;
        if !decrypt::checksum_closes(&out.report) {
            return Err(fail(format!("{}: the window checksum does not close", p.version)));
        }
        Ok((out.plain, out.base))
    })
}

/// The installer `name`'s bytes, found in the zip.
///
/// # Errors
/// An installer the zip does not hold.
pub fn installer(fw: &Corpus, name: &str) -> Result<Vec<u8>, Failed> {
    in_zip(fw, |s, root, ctx| {
        let node = ngfxe_fw_facade::package::find(s, root, name, ctx).map_err(fail)?;
        ngfxe_fw_facade::package::bytes(s, node).map_err(fail)
    })
}

/// `f` on the zip opened in a facade session.
fn in_zip<T>(fw: &Corpus, f: impl FnOnce(&Session, NodeId, &OpCtx<'_>) -> Result<T, Failed>) -> Result<T, Failed> {
    let s = Session::new(Config::default(), HostServices::default()).map_err(fail)?;
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = ngfxe_fw_host::open_path(&s, &fw.path(ZIP), &ctx).map_err(fail)?;
    f(&s, root, &ctx)
}

/// The ARM reference, out of process: Unicorn 2's TI925T (`src/tiku/arm_ref.py`), run by the isolated Python that
/// `NGFXE_ARM_REF` names. Unset: no reference, and the trial leg that needs it skips loudly.
pub struct Reference {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Reference {
    /// Starts the reference; `None` without `NGFXE_ARM_REF`.
    ///
    /// # Errors
    /// The Python `NGFXE_ARM_REF` names does not start.
    pub fn start() -> Result<Option<Self>, Failed> {
        let Some(python) = std::env::var_os("NGFXE_ARM_REF") else {
            return Ok(None);
        };
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/tiku/arm_ref.py");
        let mut child = Command::new(python)
            .arg("-I")
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| fail(format!("NGFXE_ARM_REF: {e}")))?;
        let to = child.stdin.take().unwrap();
        let from = BufReader::new(child.stdout.take().unwrap());
        Ok(Some(Self { child, to, from }))
    }

    /// The reference's answer to the request `req` (`arm_ref.py` lists them), one JSON line each way.
    ///
    /// # Errors
    /// A pipe that fails, an answer that is no JSON, or the reference's `err`.
    pub fn ask(&mut self, req: &Value) -> Result<Value, Failed> {
        writeln!(self.to, "{req}").map_err(fail)?;
        let mut line = String::new();
        self.from.read_line(&mut line).map_err(fail)?;
        let v: Value = serde_json::from_str(&line).map_err(|e| fail(format!("the reference: {e}: {line}")))?;
        match v.get("err") {
            Some(Value::String(e)) => Err(fail(format!("the reference: {e}"))),
            _ => Ok(v),
        }
    }
}

impl Drop for Reference {
    fn drop(&mut self) {
        let _ = writeln!(self.to, "{}", json!({"op": "quit"}));
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_package_names_its_version() {
        for p in [V05_50, V04_44, V03_14] {
            assert!(p.installer.contains(&format!("_mcusw{}.", p.version)), "{p:?}");
            assert!(p.mcu.starts_with("rh12_28_110") && p.mcu.contains(p.version), "{p:?}");
        }
    }
}
