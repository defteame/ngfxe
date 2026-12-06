// SPDX-License-Identifier: MPL-2.0

//! [`OpCtx`]: what an operation carries (progress, cancellation, limits, diagnostics, the privacy policy and the
//! key provider). Everything the core needs from the host arrives by injection.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::diag::Diagnostic;
use crate::error::Error;
use crate::limits::Limits;
use crate::node::NodeId;
use crate::privacy::{KeyMaterial, PrivacyPolicy};
use crate::vocab::CipherId;
use ngfxe_bytes::MaybeSendSync;

/// A stable progress stage id `"<family>.<step>"` (`zip.inflate`, `mscf.folder`, `dpc.lzma`, …).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stage(pub &'static str);

/// Receives progress; rate-limited by the caller to every 64 KiB.
pub trait Progress: MaybeSendSync {
    /// `done` of `total` units of `stage`.
    fn update(&self, stage: Stage, done: u64, total: Option<u64>);
}

/// Cooperative cancellation, the only cross-thread call; checked at ≤ 1 MiB of output
/// ([`PRODUCE_MAX`](crate::entry::PRODUCE_MAX)) or per record.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// A fresh, uncancelled flag.
    #[must_use]
    pub fn new() -> Self {
        Cancel::default()
    }

    /// Requests cancellation.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether cancellation was requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Receives diagnostics (public only).
pub trait DiagSink: MaybeSendSync {
    /// One diagnostic.
    fn emit(&self, d: Diagnostic);
}

/// Who or what a key is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeySubject<'a> {
    /// The node, when known.
    pub node: Option<NodeId>,
    /// A public hint for the surface (a package or member name).
    pub hint: Option<&'a str>,
}

/// Supplies user-held keys; surfaces fill it, the library never reads files for keys.
pub trait KeyProvider: MaybeSendSync {
    /// A key for `cipher`, if the user supplied one.
    fn key(&self, cipher: CipherId, subject: &KeySubject<'_>) -> Option<KeyMaterial>;
}

/// No progress reporting.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoProgress;

impl Progress for NoProgress {
    fn update(&self, _stage: Stage, _done: u64, _total: Option<u64>) {}
}

/// Drops every diagnostic (for tests and callers that collect nothing; the VFS collects into nodes).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDiags;

impl DiagSink for NoDiags {
    fn emit(&self, _d: Diagnostic) {}
}

/// Supplies no key.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoKeys;

impl KeyProvider for NoKeys {
    fn key(&self, _cipher: CipherId, _subject: &KeySubject<'_>) -> Option<KeyMaterial> {
        None
    }
}

/// The operation context; used by one thread at a time.
#[derive(Clone, Copy)]
pub struct OpCtx<'a> {
    /// Progress sink.
    pub progress: &'a dyn Progress,
    /// Cancellation flag.
    pub cancel: &'a Cancel,
    /// Limits.
    pub limits: &'a Limits,
    /// Diagnostic sink.
    pub diags: &'a dyn DiagSink,
    /// What may be revealed.
    pub privacy: &'a PrivacyPolicy,
    /// User-held keys.
    pub keys: &'a dyn KeyProvider,
}

impl OpCtx<'_> {
    /// Ticks progress and fails if cancelled (every cancel check also ticks progress).
    ///
    /// # Errors
    /// [`Error::Cancelled`].
    pub fn checkpoint(&self, stage: Stage, done: u64, total: Option<u64>) -> Result<(), Error> {
        self.progress.update(stage, done, total);
        if self.cancel.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Emits a diagnostic.
    pub fn emit(&self, d: Diagnostic) {
        self.diags.emit(d);
    }
}

impl core::fmt::Debug for OpCtx<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OpCtx")
            .field("cancelled", &self.cancel.is_cancelled())
            .field("limits", self.limits)
            .finish_non_exhaustive()
    }
}

/// Owns default context parts (no progress, a fresh cancel flag, the given limits, no diagnostics, redact-all
/// privacy, no keys unless given) and lends an [`OpCtx`] over them, for tests and the surfaces, which set the parts
/// they hold (a job's cancel flag, the web's limits, the user's keys).
#[derive(Default)]
pub struct DefaultCtx {
    /// The cancel flag.
    pub cancel: Cancel,
    /// The limits.
    pub limits: Limits,
    /// The privacy policy.
    pub privacy: PrivacyPolicy,
    /// The user-held keys offered to every operation; [`NoKeys`] when `None`.
    pub keys: Option<Arc<dyn KeyProvider>>,
}

impl core::fmt::Debug for DefaultCtx {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DefaultCtx")
            .field("cancel", &self.cancel)
            .field("limits", &self.limits)
            .field("privacy", &self.privacy)
            .field("keys", &self.keys.is_some())
            .finish()
    }
}

impl DefaultCtx {
    /// Defaults with `limits`.
    #[must_use]
    pub fn with_limits(limits: Limits) -> Self {
        DefaultCtx {
            limits,
            ..DefaultCtx::default()
        }
    }

    /// The context.
    #[must_use]
    pub fn ctx(&self) -> OpCtx<'_> {
        OpCtx {
            progress: &NoProgress,
            cancel: &self.cancel,
            limits: &self.limits,
            diags: &NoDiags,
            privacy: &self.privacy,
            keys: self.keys.as_deref().unwrap_or(&NoKeys),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::sync::Arc;

    use super::{DefaultCtx, KeyProvider, KeySubject, Stage};
    use crate::error::Error;
    use crate::privacy::{KeyMaterial, Privacy};
    use crate::vocab::CipherId;

    struct One;

    impl KeyProvider for One {
        fn key(&self, cipher: CipherId, _subject: &KeySubject<'_>) -> Option<KeyMaterial> {
            (cipher == CipherId::ZIPCRYPTO).then(|| KeyMaterial::new(Privacy::Secret, alloc::vec![1]))
        }
    }

    #[test]
    fn the_keys_given_are_offered_and_none_without() {
        let subject = KeySubject { node: None, hint: None };
        let none = DefaultCtx::default();
        assert!(none.ctx().keys.key(CipherId::ZIPCRYPTO, &subject).is_none());
        let given = DefaultCtx {
            keys: Some(Arc::new(One)),
            ..DefaultCtx::default()
        };
        assert_eq!(
            given
                .ctx()
                .keys
                .key(CipherId::ZIPCRYPTO, &subject)
                .map(|k| k.expose().to_vec()),
            Some(alloc::vec![1])
        );
        assert!(
            alloc::format!("{given:?}").contains("keys: true"),
            "never the keys themselves"
        );
    }

    #[test]
    fn checkpoint_observes_cancel() {
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        ctx.checkpoint(Stage("x.y"), 1, Some(2)).unwrap();
        d.cancel.cancel();
        assert_eq!(ctx.checkpoint(Stage("x.y"), 2, Some(2)), Err(Error::Cancelled));
        assert!(alloc::format!("{ctx:?}").contains("cancelled: true"));
    }
}
