// SPDX-License-Identifier: MPL-2.0

//! One owner per phone across the origin's tabs: a Web Lock per phone folder (`navigator.locks`, [`PhoneDir::lock`]),
//! taken before any of the phone's files is opened and held for the phone's life. Two pages running the same phone (a
//! second tab, a restored tab beside a new one) would each write its folder; with the lock only one does.
//!
//! - Asked at start ([`acquire`]): granted at once, or retried every [`AGAIN_MS`] for at most [`WAIT_MS`] (a tab the
//!   browser killed releases its locks a moment after its worker ends, this tab a phone it stopped once its files are
//!   closed); then refused.
//! - Taken over: another tab's page steals the lock (its Take over: `steal`), and this one's request ends in an
//!   `AbortError`: its phone stops at once, writing nothing more into the folder, and its page is told
//!   ([`super::library::taken_over`]).
//! - Let go ([`Owned::let_go`]) when the phone closes, its files closed first.
//! - A change to the folder of a phone that does not run (its memory card) has a lock of its own ([`claim`],
//!   [`PhoneDir::change_lock`]): refused while another tab runs the phone, and a power-on waits for its end. The phone's
//!   own lock always means that the phone runs, as the pages read it. Deleting a phone, resetting it and *Clear all data*
//!   are such changes, refused before anything goes. A change nobody asked for (a write cut short
//!   finished as the phones are listed) leaves a phone just taken over from this tab alone too ([`claim_unasked`]).
//! - What a tab writes into a phone's folder by itself while the phone runs, starts or closes there (the keeper's files,
//!   a start's, a state kept later on, the options, the list of the files that came with it) is written with the change's
//!   lock held too, from the look whether the phone is still this tab's to the end of the write ([`hold`]); a start holds
//!   it from its first look at the folder until the phone runs ([`acquire`]). So a write already on its way when another
//!   tab takes the phone over ends before that tab's start reads the folder, and none begins after. Within a tab the
//!   lock is shared: its own writes keep their own order.
//! - The tab a phone is taken from hears of it only once its step is over, and the system can put a page to sleep in
//!   the middle of one. What the phone writes in that step, and what a woken tab goes on with, is held to the folder's
//!   mark where no open file keeps the two apart (IndexedDB:
//!   [`Store::claim`](ngfxe_app_shell::web::store::Store::claim)): a start marks the folder as its tab's before it
//!   reads anything there ([`acquire`]), and no write of another tab goes in after that. The tab refused learns by it
//!   that the phone was taken over, if it has not heard yet. A tab with a version of the app from before the mark
//!   neither leaves one nor looks for it.
//!
//! An engine without Web Locks runs the phone unowned.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use js_sys::{Function, Object, Promise, Reflect};
use ngfxe_app_model::command::Notice;
use ngfxe_app_model::store::layout::{self, PhoneDir};
use ngfxe_app_shell::web::store::Claim;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use super::Shared;

/// How long a power-on waits for a phone another context holds, milliseconds (a killed tab's lock going).
pub(super) const WAIT_MS: f64 = 30_000.0;

/// How long after a refusal a power-on asks again, milliseconds.
const AGAIN_MS: i32 = 50;

/// How long a change to a phone's folder waits for a tab that runs the phone, milliseconds (one that ended, its lock going).
pub(super) const CLAIM_MS: f64 = 2_000.0;

/// How long a power-on waits for another tab's writes into the folder before it says so, milliseconds.
const SAY_MS: f64 = 3_000.0;

/// What a power-on says once it has waited [`SAY_MS`] for another tab's writes into the phone's folder.
const STILL_WRITING: &str = "Another tab is still writing this phone's files. It starts here once they are written.";

/// Why a phone another tab has open is neither deleted nor reset, said after its name (`Kitchen was not deleted: …`).
pub(super) const OPEN_ELSEWHERE: &str = "it is open in another tab. Close it there, then try again.";

/// How long after a refusal [`claim`] asks again, milliseconds.
const CLAIM_AGAIN_MS: i32 = 50;

/// How long after a refusal [`hold`] asks again, milliseconds: what refused it is most often this tab's own request, on
/// its way.
const HOLD_AGAIN_MS: i32 = 10;

/// A phone's lock held ([`acquire`], [`claim`]): let go by [`Owned::release`] or [`Owned::let_go`], or with it.
pub(super) struct Owned {
    /// The lock's name.
    name: String,
    /// What resolves the promise the lock is held by; none where the engine has no Web Locks.
    release: RefCell<Option<Function>>,
    /// The request, which ends once the lock is let go; none where the engine has no Web Locks.
    request: Option<Promise>,
    /// Taken over by another tab ([`Owned::stolen`]).
    stolen: Rc<Cell<bool>>,
    /// The phone's folder marked as this tab's ([`acquire`]).
    mark: Option<Claim>,
}

impl Owned {
    /// Where the engine has no Web Locks: nothing to let go.
    fn unlocked(name: &str) -> Owned {
        Owned {
            name: name.to_owned(),
            release: RefCell::new(None),
            request: None,
            stolen: Rc::default(),
            mark: None,
        }
    }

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

    /// The lock let go, and gone once this answers: whoever asks next finds it free.
    pub(super) async fn let_go(self) {
        self.release();
        if let Some(r) = self.request.clone() {
            // refused where it was taken over meanwhile: gone all the same
            let _ = JsFuture::from(r).await;
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        self.release();
    }
}

/// The global scope's `navigator.locks`, where the engine has them.
fn locks() -> Option<JsValue> {
    let nav = Reflect::get(&js_sys::global(), &JsValue::from_str("navigator")).ok()?;
    Reflect::get(&nav, &JsValue::from_str("locks"))
        .ok()
        .filter(|l| !l.is_undefined() && !l.is_null())
}

/// Until this tab holds no phone it stopped (`letting_go`), and writes nothing more into the folder of `dir` ([`hold`]), whose
/// phone neither runs nor starts here: its files on their way to its folder, then its lock. Never asked by one who holds
/// the folder; its writes are waited for [`WAIT_MS`] at most.
async fn own_gone(w: &Shared, dir: &PhoneDir) {
    let start = js_sys::Date::now();
    let writes = || {
        let wb = w.borrow();
        let ours = wb.owned.as_ref().is_some_and(|o| o.name == dir.lock());
        let held = |(p, h): &(String, Weak<Owned>)| *p == dir.path && h.strong_count() > 0;
        !ours && wb.writing.iter().any(held)
    };
    while w.borrow().letting_go > 0 || (writes() && js_sys::Date::now() - start < WAIT_MS) {
        super::library::sleep_ms(CLAIM_AGAIN_MS).await;
    }
}

/// Whether another context of this browser holds the phone of `dir`, which does not run here; `false` where the engine
/// cannot say.
pub(super) async fn held(w: &Shared, dir: &PhoneDir) -> bool {
    own_gone(w, dir).await;
    held_now(dir).await
}

/// Whether any context of this browser, this one too, holds the phone of `dir` now; `false` where the engine cannot say.
pub(super) async fn held_now(dir: &PhoneDir) -> bool {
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
    let name = JsValue::from_str(&dir.lock());
    Reflect::get(&state, &JsValue::from_str("held")).is_ok_and(|held| {
        js_sys::Array::is_array(&held)
            && js_sys::Array::from(&held)
                .iter()
                .any(|l| Reflect::get(&l, &JsValue::from_str("name")).is_ok_and(|n| n == name))
    })
}

/// Whether another context of this browser holds the phone of `dir` now, asked once; `false` where the engine cannot
/// say.
pub(super) async fn elsewhere(w: &Shared, dir: &PhoneDir) -> bool {
    let ours = w.borrow().owned.as_ref().is_some_and(|o| o.name == dir.lock());
    !ours && held_now(dir).await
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
        name: name.to_owned(),
        release: RefCell::new(held.borrow_mut().take()),
        request: Some(req),
        stolen: Rc::clone(flag),
        mark: None,
    }))
}

/// The lock `name`, asked for every `again` ms for up to `wait` ms: `Some` once it is held (or the engine has none),
/// `None` when another context still holds it then.
///
/// # Errors
/// The engine's, when asking.
async fn within(
    name: &str,
    (wait, again): (f64, i32),
    stolen: &Rc<dyn Fn()>,
    flag: &Rc<Cell<bool>>,
) -> Result<Option<Owned>, String> {
    let Some(locks) = locks() else {
        return Ok(Some(Owned::unlocked(name)));
    };
    let start = js_sys::Date::now();
    loop {
        if let Some(o) = try_once(&locks, name, stolen, flag).await? {
            return Ok(Some(o));
        }
        if js_sys::Date::now() - start >= wait {
            return Ok(None);
        }
        super::library::sleep_ms(again).await;
    }
}

/// What a power-on got ([`acquire`]).
pub(super) enum Start {
    /// The phone's lock, held for its life, and its folder's, held until it runs.
    Ours(Owned, Rc<Owned>),
    /// Another context runs the phone.
    Runs,
    /// Another context still writes into its folder.
    Writes,
}

/// The phone of `dir` owned: once its lock is held, or the engine has none; not when another context still holds it after
/// [`WAIT_MS`]. A change to its folder under way ([`claim`]), or a write another tab had begun ([`hold`]), ends first,
/// waited for as long and said after [`SAY_MS`]: none begins once the folder's lock is held. A later steal ends the phone
/// ([`super::library::taken_over`]).
///
/// # Errors
/// The engine's, when asking.
pub(super) async fn acquire(w: &Shared, dir: &PhoneDir) -> Result<Start, String> {
    let w2 = Rc::clone(w);
    let flag: Rc<Cell<bool>> = Rc::default();
    let flag2 = Rc::clone(&flag);
    let dir2 = dir.clone();
    // heard once, of the lock or by the folder's mark, whichever comes first
    let stolen: Rc<dyn Fn()> = Rc::new(move || {
        if flag2.replace(true) {
            return;
        }
        w2.borrow_mut().taken = Some((dir2.clone(), js_sys::Date::now()));
        super::library::taken_over(&w2);
    });
    let Some(mut own) = within(&dir.lock(), (WAIT_MS, AGAIN_MS), &stolen, &flag).await? else {
        return Ok(Start::Runs);
    };
    let mut files = hold(w, dir, SAY_MS).await;
    if files.is_none() {
        super::notice(w, Notice::info(STILL_WRITING));
        files = hold(w, dir, WAIT_MS - SAY_MS).await;
    }
    let Some(files) = files else {
        return Ok(Start::Writes);
    };
    // nothing of another tab's is written there after this; a storage too full for the mark starts the phone without
    if let Some(store) = super::library::store_of(w) {
        let beside = layout::config_file(layout::LAUNCHER_FILE);
        match store.claim(&dir.path, &beside, move || stolen()).await {
            Ok(mark) => own.mark = mark,
            Err(e) => super::host::noted("the phone's mark", &e),
        }
    }
    // this tab's own again
    if !own.stolen() && taken(w, dir) {
        w.borrow_mut().taken = None;
    }
    Ok(Start::Ours(own, files))
}

/// The folder of `dir` held for a write of this tab's own, until the last of this tab's holders lets go: `None` when
/// another context holds it after `wait` ms (a phone starting there, or changed). What it is held for looks first
/// whether the phone is still this tab's, then writes. An engine that has no Web Locks, or fails when asked, refuses
/// nothing.
pub(super) async fn hold(w: &Shared, dir: &PhoneDir, wait: f64) -> Option<Rc<Owned>> {
    let start = js_sys::Date::now();
    loop {
        let shared = w
            .borrow()
            .writing
            .iter()
            .find(|(p, _)| *p == dir.path)
            .and_then(|(_, h)| h.upgrade());
        if shared.is_some() {
            return shared;
        }
        match change(dir, 0.0).await {
            Ok(Some(own)) => {
                let own = Rc::new(own);
                let mut wb = w.borrow_mut();
                wb.writing.retain(|(_, h)| h.strong_count() > 0);
                wb.writing.push((dir.path.clone(), Rc::downgrade(&own)));
                return Some(own);
            }
            Ok(None) => {}
            Err(_) => return Some(Rc::new(Owned::unlocked(&dir.change_lock()))),
        }
        if js_sys::Date::now() - start >= wait {
            return None;
        }
        super::library::sleep_ms(HOLD_AGAIN_MS).await;
    }
}

/// Whether another tab took the phone of `dir` over from this one less than [`WAIT_MS`] ago: it is starting it, or runs
/// it.
pub(super) fn taken(w: &Shared, dir: &PhoneDir) -> bool {
    matches!(&w.borrow().taken, Some((d, at)) if d == dir && js_sys::Date::now() - at < WAIT_MS)
}

/// The lock of a change to the folder of `dir`, asked for for up to `wait` ms ([`within`]).
///
/// # Errors
/// The engine's, when asking.
async fn change(dir: &PhoneDir, wait: f64) -> Result<Option<Owned>, String> {
    let stolen: Rc<dyn Fn()> = Rc::new(|| {});
    within(&dir.change_lock(), (wait, CLAIM_AGAIN_MS), &stolen, &Rc::default()).await
}

/// The folder of `dir`, whose phone does not run here, held for a change to it: `None` when another context still runs the
/// phone, or changes the folder, after `wait` ms. An engine that has no Web Locks, or fails when asked, refuses nothing,
/// as at a power-on. Let go by [`Owned::let_go`] once the change is done.
pub(super) async fn claim(w: &Shared, dir: &PhoneDir, wait: f64) -> Option<Owned> {
    // what this tab still writes there is no other tab's: not counted
    own_gone(w, dir).await;
    let start = js_sys::Date::now();
    loop {
        let left = wait - (js_sys::Date::now() - start);
        let own = change(dir, left)
            .await
            .unwrap_or_else(|_| Some(Owned::unlocked(&dir.change_lock())))?;
        // asked with the change's lock held: a power-on takes the phone's first, then waits for this one
        if !held(w, dir).await {
            return Some(own);
        }
        own.let_go().await;
        if js_sys::Date::now() - start >= wait {
            return None;
        }
        super::library::sleep_ms(CLAIM_AGAIN_MS).await;
    }
}

/// [`claim`] without a wait, for a change nobody asked for: `None` too for a phone another tab took over from this one
/// less than [`WAIT_MS`] ago. Its lock is free between the steal and that tab's own request.
pub(super) async fn claim_unasked(w: &Shared, dir: &PhoneDir) -> Option<Owned> {
    if taken(w, dir) {
        return None;
    }
    claim(w, dir, 0.0).await
}
