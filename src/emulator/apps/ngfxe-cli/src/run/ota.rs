// SPDX-License-Identifier: MPL-2.0

//! A Java app offered over the air from the command line: `--ota-offer FILE.jad` gives the operator the suite (its
//! descriptor, and the archive beside it that its `MIDlet-Jar-URL` names by its last part) at
//! `http://apps.operator/<name>.jad` (`ngfxe-ipnet`'s `apps`), as `Command::OtaOffer` before the first slice, logged
//! whole so a replay needs no file. The phone's own browser fetches it and its own installer takes it. A session that
//! restores a snapshot offers its suites again: the offer is the operator's and in no snapshot.

use ngfxe_app_model::ota::{JAD_MAX, JAR_MAX};
use ngfxe_content::manifest::{Attributes, Grammar};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_session::Session;
use ngfxe_host::files::{self, ReadError};

/// The suites still to offer, in the order given.
#[derive(Debug)]
pub(crate) struct Ota {
    due: Vec<Command>,
}

/// One `--ota-offer` value: its suite as a command, or why not.
fn one(path: &str) -> Result<Command, String> {
    let read = |p: &str, max: u64, what: &str| {
        files::read(p, Some(max)).map_err(|e| match e {
            ReadError::Unread(n) => format!("--ota-offer {path}: its {what} {p} is {n} bytes, more than {max}"),
            ReadError::Missing | ReadError::CannotOpen => format!("--ota-offer {path}: cannot open its {what} {p}"),
        })
    };
    let jad = read(path, JAD_MAX as u64, "descriptor")?;
    let attrs =
        Attributes::parse(&jad, Grammar::Jad).map_err(|e| format!("--ota-offer {path}: the descriptor: {e}"))?;
    let url = attrs
        .get("MIDlet-Jar-URL")
        .filter(|u| !u.is_empty())
        .ok_or_else(|| format!("--ota-offer {path}: the descriptor names no archive (MIDlet-Jar-URL)"))?;
    let name = url.rsplit(['/', '\\']).next().unwrap_or(url);
    let beside = std::path::Path::new(path)
        .parent()
        .map_or_else(|| std::path::PathBuf::from(name), |d| d.join(name));
    let jar = read(&beside.display().to_string(), JAR_MAX as u64, "archive")?;
    Ok(Command::OtaOffer { jad, jar })
}

/// The suites read, or why not; `None` when none is given. `internet`: whether the session's network has an internet
/// for the phone (a GPRS cell with the operator's internet, or the host's).
pub(crate) fn parse(values: &[String], internet: bool) -> Result<Option<Box<Ota>>, String> {
    if values.is_empty() {
        return Ok(None);
    }
    if !internet {
        return Err(String::from(
            "--ota-offer: the suite is offered by the network's operator, so the phone needs its internet (--net \
             gprs=1,internet=operator)",
        ));
    }
    let due = values.iter().map(|v| one(v)).collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Box::new(Ota { due })))
}

impl Ota {
    /// The suites, given to the session (once, before the first slice).
    pub(crate) fn give(&mut self, s: &mut Session) {
        for c in self.due.drain(..) {
            s.command(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_proto::api::Command;
    use ngfxe_testkit::scratch::TempDir;

    use super::one;

    /// A descriptor saved with a byte-order mark is offered; one with a line that has no colon is refused.
    #[test]
    fn a_descriptor_is_read_as_the_install_flow_reads_it() {
        let d = TempDir::new("cli-ota-jad").unwrap();
        d.write("GPS.jar", b"PK").unwrap();
        let ok = d
            .write("GPS.jad", b"\xEF\xBB\xBFMIDlet-Jar-URL: http://example.com/GPS.jar\r\n")
            .unwrap();
        assert!(matches!(one(&ok.to_string_lossy()), Ok(Command::OtaOffer { jar, .. }) if jar == b"PK"));
        let bad = d.write("bad.jad", b"MIDlet-Jar-URL: GPS.jar\nno colon\n").unwrap();
        let bad = bad.to_string_lossy();
        assert_eq!(
            one(&bad).unwrap_err(),
            format!("--ota-offer {bad}: the descriptor: line 2 is not \"Name: value\"")
        );
    }
}
