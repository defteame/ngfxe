// SPDX-License-Identifier: MPL-2.0

//! The host side of the verbs: inputs opened (a host path, or a VFS path into one), outputs written (with the rules in
//! the crate docs), the corpus root (`NGFXE_CORPUS`), and the user's NFP key offered to every operation.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{CipherId, Error, IoError, KeyMaterial, KeyProvider, KeySubject, NodeId, OpCtx, Privacy};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_host::roots::{self, Root};

use crate::{Ctx, exit_of};

/// An opened input: its session, its node, and the text it was named by.
pub(crate) struct Opened {
    /// The session (the node lives as long as it does).
    pub(crate) session: Session,
    /// The node.
    pub(crate) node: NodeId,
    /// The input as given.
    pub(crate) label: String,
}

/// The user's keys for one run (secret): the NFP ZipCrypto password, the one line of the file `--nfp-key-file` or
/// `NGFXE_NFP_KEY_FILE` names. Held in memory only as `KeyMaterial` (wiped on drop); never printed, logged or written.
/// The archive layer takes it only when it matches the known fingerprint and every member's check byte, so a wrong key
/// decrypts nothing.
#[derive(Default)]
pub(crate) struct Keys {
    nfp: Option<KeyMaterial>,
}

impl KeyProvider for Keys {
    fn key(&self, cipher: CipherId, _subject: &KeySubject<'_>) -> Option<KeyMaterial> {
        let k = self.nfp.as_ref()?;
        (cipher == CipherId::ZIPCRYPTO).then(|| KeyMaterial::new(Privacy::Secret, k.expose().to_vec()))
    }
}

impl Keys {
    /// The run's keys: the NFP key from the file `flag` names, else from the file `NGFXE_NFP_KEY_FILE` names; none
    /// when neither is given.
    ///
    /// # Errors
    /// A line naming the flag or variable, the file and the host's error kind (never the file's content) when the file
    /// cannot be read or holds no key.
    pub(crate) fn load(flag: Option<&Path>) -> Result<Keys, String> {
        let (name, path) = match flag {
            Some(p) => ("--nfp-key-file", p.to_path_buf()),
            None => match roots::env_path("NGFXE_NFP_KEY_FILE") {
                Some(v) => ("NGFXE_NFP_KEY_FILE", v),
                None => return Ok(Keys::default()),
            },
        };
        let mut b =
            std::fs::read(&path).map_err(|e| format!("{name}: {} cannot be read ({})", path.display(), e.kind()))?;
        while b.last().is_some_and(|c| *c == b'\n' || *c == b'\r') {
            b.pop();
        }
        if b.is_empty() {
            return Err(format!("{name}: {} holds no key", path.display()));
        }
        Ok(Keys {
            nfp: Some(KeyMaterial::new(Privacy::Secret, b)),
        })
    }

    /// `e` as a line, noting when the NFP key given was not accepted (a ZipCrypto key is still required).
    pub(crate) fn explain(&self, e: &Error) -> String {
        let zipcrypto = match e {
            Error::KeyRequired { cipher, .. } => *cipher == CipherId::ZIPCRYPTO,
            Error::Io(IoError::KeyRequired { cipher }) => *cipher == CipherId::ZIPCRYPTO.0,
            _ => false,
        };
        if zipcrypto && self.nfp.is_some() {
            format!("{e} (the NFP key given was not accepted: its fingerprint is not the known key's)")
        } else {
            e.to_string()
        }
    }
}

/// The defaults for one operation, the run's `keys` offered to every format.
pub(crate) fn ctx(keys: &Arc<Keys>) -> DefaultCtx {
    DefaultCtx {
        keys: Some(Arc::<Keys>::clone(keys)),
        ..DefaultCtx::default()
    }
}

/// Opens `arg`: a host path, or `HOST!/inner/path` resolved through the session's formats.
///
/// # Errors
/// [`Error::NotFound`] for a host file that is not there; the host's failure to open it; the resolution's
/// (`NotFound` for a missing segment).
pub(crate) fn open(arg: &str, cx: &OpCtx<'_>) -> Result<Opened, Error> {
    let session = Session::new(Config::default(), HostServices::default())?;
    let (host, inner) = match arg.find("!/") {
        Some(i) => (arg.get(..i).unwrap_or(arg), arg.get(i..)),
        None => (arg, None),
    };
    if !Path::new(host).is_file() {
        return Err(Error::NotFound);
    }
    let root = ngfxe_fw_host::open_path(&session, Path::new(host), cx)?;
    let node = match inner {
        Some(rest) => {
            let name = session.path_of(root)?.as_str().to_owned();
            session.resolve(&format!("{name}{rest}"), cx)?
        }
        None => root,
    };
    Ok(Opened {
        session,
        node,
        label: arg.to_owned(),
    })
}

/// An input's bytes, whole: `arg` opened ([`open`], the run's keys offered) and read; else its line on stderr
/// (`ngfxe-fw: ARG: …`) and the facade error's exit code.
pub(crate) fn read_input(cx: &mut Ctx<'_>, arg: &str) -> Result<Vec<u8>, u8> {
    let d = ctx(&cx.keys);
    let c = d.ctx();
    open(arg, &c)
        .and_then(|o| ngfxe_fw_facade::package::bytes(&o.session, o.node))
        .map_err(|e| cx.fail(exit_of(&e), &format!("{arg}: {e}")))
}

/// A host file's bytes, or a line saying why not.
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether `path` (or the directory it would be created in) lies inside a git work tree.
pub(crate) use ngfxe_fw_host::in_git_tree;
/// Writes `bytes` to `path`: the tools' export write (`ngfxe_fw_host::write_file`).
pub(crate) use ngfxe_fw_host::write_file;

/// The corpus root: the flag, else `NGFXE_CORPUS`, else the default beside the repository (`roots::flag_or_resolve`);
/// `Ok(None)` when it is simply absent.
///
/// # Errors
/// A line for a flag or a variable naming no directory.
pub(crate) fn corpus_root(flag: Option<&Path>) -> Result<Option<PathBuf>, String> {
    roots::flag_or_resolve(flag, Root::Corpus)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ngfxe_fw_core::{CipherId, KeySubject, Privacy};
    use ngfxe_testkit::scratch::TempDir;

    use super::{Keys, ctx};

    const SUBJECT: KeySubject<'static> = KeySubject {
        node: None,
        hint: Some("archive.zip.nfp"),
    };

    #[test]
    fn the_nfp_key_is_the_files_one_line_offered_for_zipcrypto_only() {
        let t = TempDir::new("fw-cli-keys").unwrap();
        let f = t.path().join("nfp.key");
        std::fs::write(&f, b"not-the-key\r\n").unwrap();
        let keys = Arc::new(Keys::load(Some(&f)).unwrap());
        let d = ctx(&keys);
        let c = d.ctx();
        let k = c.keys.key(CipherId::ZIPCRYPTO, &SUBJECT).unwrap();
        assert_eq!(k.expose(), b"not-the-key", "the line, its line end dropped");
        assert_eq!(k.class(), Privacy::Secret);
        assert!(
            c.keys.key(CipherId::DCT4CRYPT, &SUBJECT).is_none(),
            "offered for ZipCrypto only"
        );
        let none = Arc::new(Keys::default());
        assert!(ctx(&none).ctx().keys.key(CipherId::ZIPCRYPTO, &SUBJECT).is_none());
    }

    #[test]
    fn a_zipcrypto_key_still_required_says_the_key_given_was_not_accepted() {
        use ngfxe_fw_core::{Error, IoError};
        let t = TempDir::new("fw-cli-keys").unwrap();
        let f = t.path().join("nfp.key");
        std::fs::write(&f, b"not-the-key").unwrap();
        let given = Keys::load(Some(&f)).unwrap();
        let none = Keys::default();
        let zip = Error::KeyRequired {
            node: None,
            cipher: CipherId::ZIPCRYPTO,
        };
        let io = Error::Io(IoError::KeyRequired { cipher: "zipcrypto" });
        let other = Error::KeyRequired {
            node: None,
            cipher: CipherId::DCT4CRYPT,
        };
        assert_eq!(none.explain(&zip), zip.to_string(), "no key given: the error as it is");
        for e in [&zip, &io] {
            let s = given.explain(e);
            assert!(s.starts_with(&e.to_string()) && s.contains("was not accepted"), "{s}");
            assert!(!s.contains("not-the-key"), "never the key");
        }
        assert_eq!(given.explain(&other), other.to_string(), "another cipher");
    }

    #[test]
    fn a_key_file_that_cannot_serve_is_named_never_read_out() {
        let t = TempDir::new("fw-cli-keys").unwrap();
        let f = t.path().join("empty.key");
        std::fs::write(&f, b"\r\n").unwrap();
        let e = Keys::load(Some(&f)).err().unwrap();
        assert!(e.starts_with("--nfp-key-file: ") && e.ends_with("holds no key"), "{e}");
        let absent = t.path().join("absent.key");
        let e = Keys::load(Some(&absent)).err().unwrap();
        assert!(e.contains("cannot be read"), "{e}");
    }
}
