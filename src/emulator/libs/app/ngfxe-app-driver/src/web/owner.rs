// SPDX-License-Identifier: MPL-2.0

//! One owner per phone across the origin's tabs: a Web Lock per phone folder (`navigator.locks`, [`name`]), taken
//! before any of the phone's files is opened and held for the phone's life. Two pages running the same phone (a second
//! tab, a restored tab beside a new one) would each write its folder; with the lock only one does.
//!
//! - Asked at start ([`acquire`]): granted at once, or retried every half second for at most [`WAIT_MS`] (a tab the
//!   browser killed releases its locks a moment after its worker ends); then refused.
//! - Taken over: another tab's page steals the lock (its Take over: `steal`), and this one's request ends in an
//!   `AbortError`: its phone stops at once, writing nothing more into the folder, and its page is told
//!   ([`super::library::taken_over`]).
//! - Released ([`Owned::release`]) when the phone closes, its files closed first.
//!
//! An engine without Web Locks runs the phone unowned.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use super::Shared;

/// How long a power-on waits for a phone another context holds, milliseconds (a killed tab's lock going).
pub(super) const WAIT_MS: f64 = 30_000.0;

/// The lock of a phone's folder (the page asks the same name: its Take over).
#[must_use]
pub(super) fn name(folder: &str) -> String {
    format!("ngfxe-phone:{folder}")
}

/// A phone's lock held ([`acquire`]): let go by [`Owned::release`], once.
pub(super) struct Owned {
    /// What resolves the promise the lock is held by; none where the engine has no Web Locks.
    release: RefCell<Option<Function>>,
    /// Taken over by another tab ([`Owned::stolen`]).
    stolen: Rc<Cell<bool>>,
}

impl Owned {
    /// Whether another tab took the lock over, while the phone was still opening too (its start then stops before the
    /// phone runs).
    pub(super) fn stolen(&self) -> bool {
        self.stolen.get()
    }

    /// The lock let go.
    pub(super) fn release(&self) {
        if let Some(f) = self.release.borrow_mut().take() {
            let _ = f.call0(&JsValue::NULL);
        }
    }
}

/// The global scope's `navigator.locks`, where the engine has them.
fn locks() -> Option<JsValue> {
    let nav = Reflect::get(&js_sys::global(), &JsValue::from_str("navigator")).ok()?;
    Reflect::get(&nav, &JsValue::from_str("locks"))
        .ok()
        .filter(|l| !l.is_undefined() && !l.is_null())
}

/// Whether another context of this browser holds the phone of `folder` now; `false` where the engine cannot say.
pub(super) async fn held(folder: &str) -> bool {
    let Some(locks) = locks() else { return false };
    let Some(query) = Reflect::get(&locks, &JsValue::from_str("query"))
        .ok()
        .and_then(|f| f.dyn_into::<Function>().ok())
    else {
        return false;
    };
    let Some(asked) = query.call0(&locks).ok().and_then(|p| p.dyn_into::<Promise>().ok()) else {
        return false;
    };
    let Ok(state) = JsFuture::from(asked).await else {
        return false;
    };
    let name = JsValue::from_str(&name(folder));
    Reflect::get(&state, &JsValue::from_str("held")).is_ok_and(|held| {
        js_sys::Array::is_array(&held)
            && js_sys::Array::from(&held)
                .iter()
                .any(|l| Reflect::get(&l, &JsValue::from_str("name")).is_ok_and(|n| n == name))
    })
}

/// One request for `name`, if it is free: `Some` when granted (a steal shows in `stolen()`), `None` when another
/// context holds it.
async fn try_once(
    locks: &JsValue,
    name: &str,
    stolen: &Rc<dyn Fn()>,
    flag: &Rc<Cell<bool>>,
) -> Result<Option<Owned>, String> {
    let request: Function = Reflect::get(locks, &JsValue::from_str("request"))
        .ok()
        .and_then(|f| f.dyn_into().ok())
        .ok_or("no navigator.locks.request")?;
    let options = Object::new();
    let _ = Reflect::set(&options, &JsValue::from_str("ifAvailable"), &JsValue::TRUE);
    let held: Rc<RefCell<Option<Function>>> = Rc::default();
    let mut answered: Option<Function> = None;
    let granted = Promise::new(&mut |ok, _| answered = Some(ok));
    let answered = answered.ok_or("no promise")?;
    let held2 = Rc::clone(&held);
    let callback = wasm_bindgen::closure::Closure::once_into_js(move |lock: JsValue| -> JsValue {
        if lock.is_null() {
            let _ = answered.call1(&JsValue::NULL, &JsValue::FALSE);
            return Promise::resolve(&JsValue::UNDEFINED).into();
        }
        // held until `Owned::release` resolves it
        let hold = Promise::new(&mut |ok, _| *held2.borrow_mut() = Some(ok));
        let _ = answered.call1(&JsValue::NULL, &JsValue::TRUE);
        hold.into()
    });
    let req: Promise = request
        .call3(locks, &JsValue::from_str(name), &options, &callback)
        .map_err(|e| ngfxe_app_shell::web::store::js_err(&e))?
        .dyn_into()
        .map_err(|_| "navigator.locks.request answered no promise".to_owned())?;
    // stolen: the request's promise ends in an AbortError
    let stolen = Rc::clone(stolen);
    let on_end = wasm_bindgen::closure::Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| {
        let abort = Reflect::get(&e, &JsValue::from_str("name"))
            .ok()
            .and_then(|n| n.as_string())
            .is_some_and(|n| n == "AbortError");
        if abort {
            stolen();
        }
    });
    let _ = req.catch(&on_end);
    // called at most once, when (if ever) the request ends in a refusal: kept for it
    on_end.forget();
    let got = JsFuture::from(granted)
        .await
        .map_err(|e| ngfxe_app_shell::web::store::js_err(&e))?;
    Ok(got.as_bool().unwrap_or(false).then(|| Owned {
        release: RefCell::new(held.borrow_mut().take()),
        stolen: Rc::clone(flag),
    }))
}

/// The phone of `folder` owned: `Some` once its lock is held (or the engine has none), `None` when another context
/// still holds it after [`WAIT_MS`]. A later steal ends the phone ([`super::library::taken_over`]).
///
/// # Errors
/// The engine's, when asking.
pub(super) async fn acquire(w: &Shared, folder: &str) -> Result<Option<Owned>, String> {
    let Some(locks) = locks() else {
        return Ok(Some(Owned {
            release: RefCell::new(None),
            stolen: Rc::default(),
        }));
    };
    let w2 = Rc::clone(w);
    let flag: Rc<Cell<bool>> = Rc::default();
    let flag2 = Rc::clone(&flag);
    let stolen: Rc<dyn Fn()> = Rc::new(move || {
        flag2.set(true);
        super::library::taken_over(&w2);
    });
    let name = name(folder);
    let start = js_sys::Date::now();
    loop {
        if let Some(o) = try_once(&locks, &name, &stolen, &flag).await? {
            return Ok(Some(o));
        }
        if js_sys::Date::now() - start >= WAIT_MS {
            return Ok(None);
        }
        super::library::sleep_ms(500).await;
    }
}
