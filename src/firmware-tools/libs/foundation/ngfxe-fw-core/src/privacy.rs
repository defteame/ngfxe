// SPDX-License-Identifier: MPL-2.0

//! The privacy classes (public, private, unit data and secret) and the redaction hooks.
//!
//! Classification is per field or record plus provenance, never per format. Redaction happens where a value leaves
//! its holder, driven by a [`PrivacyPolicy`] ([`Sensitive::reveal`]); the types here make an accident
//! unlikely: a [`Sensitive`] value prints only its class and length, and [`KeyMaterial`] cannot be printed at all.

use alloc::vec::Vec;
use core::fmt;

use crate::error::Error;
use crate::node::NodeId;
use crate::outcome::Guard;

/// A privacy class, ordered public < private < unit data < secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Privacy {
    /// Public: structure, sizes, offsets, versions, product types, hashes, diagnostics. Shown and exported.
    Public,
    /// Firmware: payload bytes, recovered basecodes, host paths. Shown locally; exported only on explicit extract;
    /// never in logs, snapshots, goldens, crash reports or shareable catalogues.
    Private,
    /// Unit and provisioning data: IMEI, PM payloads, calibration. Redacted by default; revealed per command or
    /// node only.
    UnitData,
    /// Credentials: keys, passwords, `.psw` lists. Never printed, displayed, indexed, logged, serialised or exported.
    Secret,
}

impl fmt::Display for Privacy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Privacy::Public => "public",
            Privacy::Private => "private",
            Privacy::UnitData => "unit data",
            Privacy::Secret => "secret",
        })
    }
}

/// Which classified values an operation may reveal. A secret is never revealable; unit data only by an explicit grant
/// for the whole operation (a surface that reveals one node grants it for that node's request).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyPolicy {
    reveal_unit_data: RevealUnitData,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum RevealUnitData {
    #[default]
    Nothing,
    Everything,
}

impl PrivacyPolicy {
    /// Reveals nothing above private (the default).
    #[must_use]
    pub fn redact_all() -> Self {
        PrivacyPolicy::default()
    }

    /// Reveals unit data for this whole command (`--reveal`).
    #[must_use]
    pub fn reveal_unit_data_everywhere() -> Self {
        PrivacyPolicy {
            reveal_unit_data: RevealUnitData::Everything,
        }
    }

    /// Whether a value of `class` may be shown verbatim.
    #[must_use]
    pub fn reveals(&self, class: Privacy) -> bool {
        match class {
            Privacy::Public | Privacy::Private => true,
            Privacy::UnitData => match &self.reveal_unit_data {
                RevealUnitData::Nothing => false,
                RevealUnitData::Everything => true,
            },
            Privacy::Secret => false,
        }
    }
}

/// A classified value that never prints or serialises by accident: `Debug` shows class and length only; there is no
/// `Display`; the value is reachable only through [`Sensitive::reveal`].
pub struct Sensitive<T> {
    class: Privacy,
    value: T,
}

impl<T> Sensitive<T> {
    /// Wraps `value` with its class.
    pub const fn new(class: Privacy, value: T) -> Self {
        Sensitive { class, value }
    }

    /// The class.
    pub const fn class(&self) -> Privacy {
        self.class
    }

    /// The value, when `policy` reveals this class; `node` names the value's node in the refusal.
    ///
    /// # Errors
    /// [`Error::Rejected`] with [`Guard::Privacy`] for secret always and for unit data without a grant.
    pub fn reveal(&self, policy: &PrivacyPolicy, node: Option<NodeId>) -> Result<&T, Error> {
        if policy.reveals(self.class) {
            Ok(&self.value)
        } else {
            Err(Error::Rejected {
                node,
                guard: Guard::Privacy,
            })
        }
    }
}

impl<T: AsRef<[u8]>> fmt::Debug for Sensitive<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} redacted, len={}>", self.class, self.value.as_ref().len())
    }
}

/// Key material (secret or private): no `Debug`, no `Display`, no `Clone`, overwritten with zeros on drop (`zeroize`:
/// the whole buffer the bytes came in, by writes the compiler keeps), and reachable only through
/// [`KeyMaterial::expose`]. Recovered DCT4 basecodes are private (a decrypt report may carry them); user-supplied keys
/// and passwords are secret.
pub struct KeyMaterial {
    class: Privacy,
    bytes: Vec<u8>,
}

impl KeyMaterial {
    /// Wraps key bytes of `class` (private or secret): the buffer itself, never a copy (a copy would leave the bytes
    /// behind it unwiped).
    #[must_use]
    pub fn new(class: Privacy, bytes: Vec<u8>) -> Self {
        KeyMaterial { class, bytes }
    }

    /// The class.
    #[must_use]
    pub const fn class(&self) -> Privacy {
        self.class
    }

    /// The key length in bytes (public).
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether the key is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The key bytes; the name marks every use for review.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for KeyMaterial {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.bytes);
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::{KeyMaterial, Privacy, PrivacyPolicy, Sensitive};

    #[test]
    fn reveal_rules() {
        let p = PrivacyPolicy::redact_all();
        assert!(p.reveals(Privacy::Private));
        assert!(!p.reveals(Privacy::UnitData));
        let all = PrivacyPolicy::reveal_unit_data_everywhere();
        assert!(all.reveals(Privacy::UnitData));
        assert!(!all.reveals(Privacy::Secret), "no reveal exists for secret");
    }

    #[test]
    fn sensitive_values_print_only_class_and_length() {
        let s = Sensitive::new(Privacy::Secret, vec![1u8, 2, 3]);
        assert_eq!(format!("{s:?}"), "<secret redacted, len=3>");
        assert!(s.reveal(&PrivacyPolicy::reveal_unit_data_everywhere(), None).is_err());
        let p2 = Sensitive::new(Privacy::UnitData, vec![9u8]);
        assert!(p2.reveal(&PrivacyPolicy::redact_all(), None).is_err());
        assert_eq!(
            p2.reveal(&PrivacyPolicy::reveal_unit_data_everywhere(), None).unwrap(),
            &vec![9u8]
        );
    }

    #[test]
    fn key_material_is_opaque() {
        let k = KeyMaterial::new(Privacy::Secret, vec![0xAB, 0xCD]);
        assert_eq!(k.len(), 2);
        assert_eq!(k.expose(), &[0xAB, 0xCD]);
        assert_eq!(k.class(), Privacy::Secret);
    }

    /// Key material keeps the very buffer it is given: a copy (a `Vec` with room to spare made a boxed slice, moved to
    /// a buffer of its length) would free the bytes it left behind unwiped.
    #[test]
    fn key_material_keeps_the_buffer_it_is_given() {
        let mut v = Vec::with_capacity(4096);
        v.extend_from_slice(b"not-the-key");
        let at = v.as_ptr();
        let k = KeyMaterial::new(Privacy::Secret, v);
        assert_eq!(k.expose().as_ptr(), at, "the same buffer");
        assert_eq!(k.expose(), b"not-the-key");
    }
}
