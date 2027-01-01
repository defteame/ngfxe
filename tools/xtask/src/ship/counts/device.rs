// SPDX-License-Identifier: MPL-2.0

//! The trials on an Android device joined to this computer, a virtual one on a Mac for one (`counts make --android
//! DEVICE`, the name `adb devices` gives it): the programs, the phones' images they take and the built-in sounds are
//! brought into a folder of their own there ([`DIR`]), each trial runs in it, and its counts are fetched. The folder is
//! removed before and after.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::util::process::clean;

/// The folder on the device: programs run out of `/data/local/tmp` alone.
const DIR: &str = "/data/local/tmp/ngfxe-counts";

/// What the device must call its processor: the library is for it, and its counts.
const PROCESSOR: &str = "arm64-v8a";

pub(super) struct Device {
    name: String,
}

impl Device {
    /// The device `name`, its folder emptied.
    ///
    /// # Errors
    ///
    /// `adb` isn't here, or it knows no such device, or the device has another processor.
    pub(super) fn new(name: &str) -> Result<Device> {
        let d = Device { name: name.to_owned() };
        let processor = d.said("getprop ro.product.cpu.abi")?;
        if processor != PROCESSOR {
            bail!("counts: the device {name} has a processor {processor}, not {PROCESSOR}");
        }
        d.said(&format!("rm -rf {DIR} && mkdir -p {DIR}"))?;
        Ok(d)
    }

    fn adb(&self, args: &[&str]) -> Command {
        let mut c = clean("adb");
        c.args(["-s", &self.name]).args(args).stdin(Stdio::null());
        c
    }

    /// What the device's shell says to `line`.
    fn said(&self, line: &str) -> Result<String> {
        ended(
            &mut self.adb(&["shell", line]),
            &format!("`{line}` on the device {}", self.name),
        )
    }

    /// Brings `what`, a file or a folder, into the folder `to` of [`DIR`].
    ///
    /// # Errors
    ///
    /// `adb` fails.
    pub(super) fn bring(&self, what: &Path, to: &str) -> Result<()> {
        let to = format!("{DIR}/{to}");
        self.said(&format!("mkdir -p {to}"))?;
        let mut c = self.adb(&["push"]);
        c.arg(what).arg(format!("{to}/"));
        ended(&mut c, &format!("bringing {} to the device", what.display())).map(drop)
    }

    /// Runs the trial `c`, as it would run here, with the images of `dies` named by their places on the device, and
    /// fetches its counts into `dir`, a folder of `raws`. How it ended.
    ///
    /// # Errors
    ///
    /// `adb` fails, or the trial left nothing.
    pub(super) fn run(&self, c: &Command, dies: &Path, raws: &Path, dir: &Path) -> Result<std::process::ExitStatus> {
        let there = there(dir, raws).with_context(|| format!("{} is no trial's folder", dir.display()))?;
        let (home, counts) = (format!("{DIR}/home/{there}"), format!("{DIR}/raw/{there}"));
        let line = format!(
            "mkdir -p {home} {counts} && cd {DIR} && chmod 755 programs/* && HOME={home} TMPDIR={home} \
             LLVM_PROFILE_FILE={counts}/%m.profraw {}",
            line(c, dies)?
        );
        let st = self
            .adb(&["shell", &line])
            .stdout(Stdio::null())
            .status()
            .context("cannot run adb")?;
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let mut pull = self.adb(&["pull", &format!("{counts}/.")]);
        ended(pull.arg(dir), &format!("fetching the counts of {there}"))?;
        Ok(st)
    }

    /// Removes the folder on the device.
    ///
    /// # Errors
    ///
    /// `adb` fails.
    pub(super) fn done(&self) -> Result<()> {
        self.said(&format!("rm -rf {DIR}")).map(drop)
    }
}

/// What `c` wrote, run to its end as `what`.
fn ended(c: &mut Command, what: &str) -> Result<String> {
    let out = c
        .output()
        .context("cannot run adb (Android's platform-tools, on the PATH)")?;
    if !out.status.success() {
        bail!("counts: {what} failed: {}", crate::util::process::merged(&out).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The place of `path` under `base`, as Android writes one.
fn there(path: &Path, base: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path.strip_prefix(base).ok()?.iter().map(|p| p.to_str()).collect();
    parts.map(|p| p.join("/")).filter(|p| !p.is_empty())
}

/// The image among `c`'s words, its folder in `dies`: what the device needs of them.
pub(super) fn images(c: &Command, dies: &Path) -> Option<PathBuf> {
    let under = c.get_args().map(Path::new).find(|a| a.starts_with(dies))?;
    under.parent().map(Path::to_path_buf)
}

/// `c` as a line for the device's shell: its program out of `programs`, an image of `dies` out of `dies`, each word in
/// quotes.
fn line(c: &Command, dies: &Path) -> Result<String> {
    let program = Path::new(c.get_program()).file_name().and_then(|n| n.to_str());
    let mut out = format!("./programs/{}", program.context("a trial has no program")?);
    for a in c.get_args() {
        let word = match there(Path::new(a), dies) {
            Some(image) => format!("dies/{image}"),
            None => a.to_str().context("a trial's word is no text")?.to_owned(),
        };
        out.push_str(&format!(" '{}'", word.replace('\'', r"'\''")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{images, line, there};
    use std::path::Path;
    use std::process::Command;

    #[test]
    fn a_trial_is_a_line_for_the_devices_shell_with_its_images_there() {
        let dies = Path::new("cache").join("dies");
        let die = dies.join("a-phone").join("r2");
        let mut c = Command::new(Path::new("built").join("scene_speed"));
        c.arg(die.join("final.nor"))
            .args(["--call-in", "7:+1555", "--keys", "it's"]);
        assert_eq!(
            line(&c, &dies).unwrap(),
            r"./programs/scene_speed 'dies/a-phone/r2/final.nor' '--call-in' '7:+1555' '--keys' 'it'\''s'"
        );
        assert_eq!(images(&c, &dies), Some(die));
        assert_eq!(images(&Command::new("scene_speed"), &dies), None);
    }

    #[test]
    fn a_trials_folder_has_the_same_name_on_the_device() {
        let raws = Path::new("raw");
        assert_eq!(
            there(&raws.join("upp").join("scene-3"), raws).as_deref(),
            Some("upp/scene-3")
        );
        assert_eq!(there(raws, raws), None);
        assert_eq!(there(Path::new("elsewhere"), raws), None);
    }
}
