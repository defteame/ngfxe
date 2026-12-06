// SPDX-License-Identifier: MPL-2.0

//! The user's NFP key (secret) and its provider, the diagnostics counter, and the context a walk runs in.

use super::*;

impl KeyProvider for UserKey {
    fn key(&self, cipher: CipherId, _subject: &KeySubject<'_>) -> Option<KeyMaterial> {
        (cipher == CipherId::ZIPCRYPTO).then(|| KeyMaterial::new(Privacy::Secret, self.0.expose().to_vec()))
    }
}

/// The key, when the variable is set; an error (never naming the file's content) when it cannot be read.
pub(super) fn user_key() -> Result<Option<Arc<UserKey>>, String> {
    let Some(p) = std::env::var_os(KEY_VAR).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let mut b = std::fs::read(&p).map_err(|e| format!("{KEY_VAR}: {}", e.kind()))?;
    while b.last().is_some_and(|c| *c == b'\n' || *c == b'\r') {
        b.pop();
    }
    if b.is_empty() {
        return Err(format!("{KEY_VAR}: the file is empty"));
    }
    Ok(Some(Arc::new(UserKey(KeyMaterial::new(Privacy::Secret, b)))))
}

impl DiagSink for DiagCount {
    fn emit(&self, d: Diagnostic) {
        if let Ok(mut m) = self.0.lock() {
            *m.entry(d.code.to_string()).or_default() += 1;
        }
    }
}

impl DiagCount {
    pub(super) fn take(&self) -> BTreeMap<String, usize> {
        self.0.lock().map(|m| m.clone()).unwrap_or_default()
    }
}

pub(super) fn with_ctx<T>(keys: Option<&UserKey>, diags: &DiagCount, f: impl FnOnce(&OpCtx<'_>) -> T) -> T {
    let d = DefaultCtx::default();
    let privacy = PrivacyPolicy::redact_all();
    let none = NoKeys;
    let ctx = OpCtx {
        progress: &NoProgress,
        cancel: &d.cancel,
        limits: &d.limits,
        diags,
        privacy: &privacy,
        keys: match keys {
            Some(k) => k,
            None => &none,
        },
    };
    f(&ctx)
}
