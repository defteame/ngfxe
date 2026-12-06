// SPDX-License-Identifier: MPL-2.0

//! The Java apps offered over the air, kept with the phone ([`OTA_DIR`]): the operator's server holds its suites in no
//! snapshot, so each suite the person offers and the server takes is written to the phone's folder (`<name>.jad`,
//! `<name>.jar`, by the name the server gave it) and offered again, without a word, each time the phone opens
//! ([`Launch::ota`](super::Launch::ota)), as `ngfxe run --ota-offer` offers its files at each run. The session answers
//! the offers in the order given: a person's answer is said, a kept suite's only logged (the session's line).

use std::collections::VecDeque;

use ngfxe_app_model::folder::{OTA_DIR, ota_name};
use ngfxe_app_model::ota::{JAD_MAX, JAR_MAX, answered};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::payload::OtaAnswer;
use ngfxe_emu_session::Session;
use ngfxe_hostlink::Endpoint;

use super::Phone;
use super::host::{Host, Job};

/// A suite kept in the phone's folder: its name there, its descriptor and its archive as the person gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptSuite {
    /// The name it is kept by (`Hello`: `ota/Hello.jad`, `ota/Hello.jar`).
    pub name: String,
    /// The descriptor.
    pub jad: Vec<u8>,
    /// The archive.
    pub jar: Vec<u8>,
}

impl KeptSuite {
    /// The suite kept as `name` with the files a host read (`None`: missing), if both are there within the operator's
    /// server's bounds; a file alone or too large is no suite.
    #[must_use]
    pub fn read(name: &str, jad: Option<Vec<u8>>, jar: Option<Vec<u8>>) -> Option<KeptSuite> {
        let (jad, jar) = (jad?, jar?);
        (jad.len() <= JAD_MAX && jar.len() <= JAR_MAX).then(|| KeptSuite {
            name: name.to_owned(),
            jad,
            jar,
        })
    }
}

/// The offers given to the session and not answered yet, oldest first: a person's carries its files, kept once the
/// server takes it; a kept suite's carries none.
#[derive(Debug, Default)]
pub(super) struct Offers {
    asked: VecDeque<Option<(Vec<u8>, Vec<u8>)>>,
}

impl Offers {
    /// The suites kept in the folder, given to the session `s` before its first slice where its network has an internet
    /// for the phone (`internet`); the names offered, or, without the internet, none.
    pub(super) fn again(&mut self, s: &mut Session, kept: Vec<KeptSuite>, internet: bool) -> Vec<String> {
        if !internet {
            return Vec::new();
        }
        kept.into_iter()
            .map(|k| {
                s.command(Command::OtaOffer { jad: k.jad, jar: k.jar });
                self.asked.push_back(None);
                k.name
            })
            .collect()
    }

    /// The person's suite, given to the session `s`.
    pub(super) fn offer(&mut self, s: &mut Session, jad: Vec<u8>, jar: Vec<u8>) {
        self.asked.push_back(Some((jad.clone(), jar.clone())));
        s.command(Command::OtaOffer { jad, jar });
    }
}

impl<E: Endpoint> Phone<E> {
    /// The suites the folder keeps, as the log says at the start: offered again, or kept and not offered where the
    /// phone's network has no internet for them.
    pub(super) fn say_kept(&self, h: &mut impl Host, kept: &[String], offered: &[String]) {
        if kept.is_empty() {
            return;
        }
        let at = format!("{}/{OTA_DIR}", self.dir);
        let line = if offered.is_empty() {
            format!(
                "ota       {} kept in {at}, not offered: the phone's network has no internet for them",
                kept.join(", ")
            )
        } else {
            format!("ota       {} kept in {at}, offered again", offered.join(", "))
        };
        self.log(h, vec![line]);
    }

    /// What the network made of an offer: a person's suite taken is kept in the folder (the archive first, so a
    /// descriptor is never kept without it) and the answer said; a kept suite's answer is the session's line alone; an
    /// offer this phone did not give (a replay's) is said as a person's.
    pub(super) fn ota_answered(&mut self, h: &mut impl Host, a: &OtaAnswer) {
        let offered = a.offered.as_ref().map(String::as_str).map_err(String::as_str);
        let files = match self.offers.asked.pop_front() {
            Some(None) => return,
            Some(Some(files)) => Some(files),
            None => None,
        };
        if let (Ok(url), Some((jad, jar))) = (offered, files)
            && let Some(name) = ota_name(url)
        {
            let at = format!("{}/{OTA_DIR}/{name}", self.dir);
            h.job(Job::Write {
                path: format!("{at}.jar"),
                bytes: jar,
            });
            h.job(Job::Write {
                path: format!("{at}.jad"),
                bytes: jad,
            });
        }
        Self::notice(h, answered(offered, self.face.browser_home.as_deref()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kept suite is both its files within the server's bounds.
    #[test]
    fn a_kept_suite_is_both_files_within_bounds() {
        let k = KeptSuite::read("Hello", Some(b"MIDlet-Name: Hello".to_vec()), Some(b"PK".to_vec()));
        assert_eq!(k.map(|k| k.name), Some(String::from("Hello")));
        assert!(KeptSuite::read("Hello", None, Some(b"PK".to_vec())).is_none());
        assert!(KeptSuite::read("Hello", Some(Vec::new()), None).is_none());
        assert!(KeptSuite::read("Big", Some(Vec::new()), Some(vec![0; JAR_MAX + 1])).is_none());
    }
}
