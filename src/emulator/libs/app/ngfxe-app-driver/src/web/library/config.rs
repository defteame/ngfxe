// SPDX-License-Identifier: MPL-2.0

//! The page's hello and the configuration the core keeps: the key map (`keymap.ini`, read as the web reads it and
//! applied by the core) and the launcher's memory (`gui.toml`: the options last used).

use ngfxe_app_model::command::{Notice, PhoneCmd};
use ngfxe_app_model::gateway::{NO_RELAY_GATEWAY, relay_socket};
use ngfxe_app_model::keymap::{self, Targets};
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_model::recent::Recent;
use ngfxe_app_proto::protocol::{Capability, Event, PROTOCOL, StorageSilence, StoreChoice, envelope};

use super::scan::{phone_dir, refresh, row};
use super::{store_of, written};
use crate::dsp;
use crate::web::{Extras, Shared, answer_to, kick_keeper, notice, owner, post, post_on, take_audio_port};
use ngfxe_app_model::store::layout::{self, KEYMAP_BEFORE_FILE, KEYMAP_FILE, LAUNCHER_FILE};
use ngfxe_app_shell::web::phones::record_of;
use ngfxe_app_shell::web::store::Store;

/// Where the key map is kept, for people.
const KEYMAP_PLACE: &str = "keymap.ini, in this browser's storage";
/// Where this core runs, for people ([`Event::Ready`]'s `host`): the worker, and which of the two modules it loaded.
const HOST: &str = if dsp::AVAILABLE {
    "the ngfxe web core, in its worker: the LLE module (the phone's own DSP code on the emulated Lead3)"
} else {
    "the ngfxe web core, in its worker: the machine module (a stand-in does the DSP's work)"
};

/// Why the options of a phone another tab took over from this one are not kept.
const NOT_OURS: &str = "This phone is open in another tab now. Change its options there.";

/// A row's options kept (its Configure sheet's Save, *View › Look*): its folder's `options.toml`, and the last used. A
/// write the storage refuses is reported in plain words and names the phone (`Notice::options_not_kept`), as the desktop's
/// core does, so the page ends that phone's Save as not kept.
///
/// A phone's folder is found by its key, never by a listing: as a phone stops, the library is listed beside this request,
/// and the page starts the phone again with the options of that listing. A listing made here would wait for the stopped
/// phone's lock ([`crate::web::owner::claim`]), and the options would be written after that listing has read them.
pub(super) async fn remember(w: &Shared, key: &str, options: PhoneOptions) {
    let Some(store) = store_of(w) else { return };
    // the running phone's own, whatever its folder takes or whether it is there
    if let Some(d) = phone_dir(key) {
        written(w, &d.options_path(), options.to_toml().as_bytes());
    }
    let dir = match phone_dir(key) {
        Some(d) if record_of(&store, &d).await.is_some() => Some(d),
        _ => Box::pin(row(w, &store, key)).await.map(|(_, d)| d),
    };
    // the folder held from the look whether the phone is still this tab's to the end of the write: a tab that takes it over
    // meanwhile starts it with these options, and one that has it already keeps its own
    let held = match &dir {
        Some(dir) => owner::hold(w, dir, owner::CLAIM_MS).await,
        None => None,
    };
    let lost = match &dir {
        Some(dir) => held.is_none() || (owner::taken(w, dir) && owner::held_now(dir).await),
        None => false,
    };
    if lost {
        notice(w, Notice::options_not_kept(key, NOT_OURS));
    } else if let Some(dir) = dir
        && let Err(e) = store.write(&dir.options_path(), options.to_toml().as_bytes()).await
    {
        let mut why = crate::web::host::plain(&dir.options_path(), &e);
        // the file it was to replace did not survive the try (`Store::write`)
        if e.contains("lost") {
            why.push_str(", and the options kept before are lost");
        }
        notice(w, Notice::options_not_kept(key, why));
    }
    drop(held);
    w.borrow_mut().recent.defaults = options;
    save_recent(w).await;
}

pub(super) async fn hello(
    w: &Shared,
    protocol: u32,
    macos: bool,
    choice: StoreChoice,
    links: String,
    internet: ngfxe_app_model::internet::InternetWay,
    x: Extras,
) {
    if let Err(message) = envelope::check_hello(protocol) {
        post(w, Event::Error { message });
        return;
    }
    {
        let mut wb = w.borrow_mut();
        wb.keys.set_macos(macos);
        wb.links = links;
    }
    if let Some(port) = x.port {
        take_audio_port(w, port, x.memory);
    }
    // what the storage does not answer is said from here on: this start too may wait for it for good
    let port = w.borrow().services.port.clone();
    let silent = move |silent| post_on(&port, &Event::StorageSilent(StorageSilence { silent }), None);
    let store = match Store::connect(choice, silent).await {
        Ok(s) => s,
        Err(e) => {
            notice(w, Notice::error(format!("Storage unavailable: {e}")));
            Store::Memory(ngfxe_app_shell::storage::MemoryStorage::new())
        }
    };
    w.borrow_mut().store = Some(store.clone());
    // what nothing reads any more (an earlier version's, a removal cut short)
    crate::web::storage::tidy(&store).await;
    crate::web::skins::reload(w, &store).await;
    // the internet through this computer: the way the page's environment names (a relay, hosted or local, or none), as
    // a capability or its reason. The gateway is asked without holding the start: its answer follows `Ready`
    // (`Event::Gateway`), and earlier requests wait for it
    let (off, relay_off, socket) = match crate::web::internet::target(&internet) {
        Ok(url) => {
            crate::web::internet::start(&w.borrow().services.gateway, url);
            match relay_socket(url) {
                Some(ws) => (None, None, ws),
                None => (None, Some(NO_RELAY_GATEWAY.to_owned()), String::new()),
            }
        }
        Err(why) => (Some(why.clone()), Some(why), String::new()),
    };
    w.borrow_mut().services.internet_off.clone_from(&off);
    // a phone's own connections: the gateway's relay WebSocket, unless its answer says it carries none
    let gateway = std::rc::Rc::clone(&w.borrow().services.gateway);
    w.borrow_mut().services.relay = crate::web::relay::Relay::new(relay_off.clone(), socket, gateway);
    let mut capabilities = Capability::WEB.to_vec();
    let mut unavailable = Vec::new();
    // the host links: off on a hosted site (an empty `links`: the page's `env.json`'s `links: null`)
    if w.borrow().links.is_empty() {
        capabilities.retain(|c| *c != Capability::HostLinks);
        unavailable.push(ngfxe_app_proto::protocol::Unavailable {
            capability: Capability::HostLinks,
            reason: ngfxe_app_model::env::LINKS_OFF.to_owned(),
        });
    }
    match off {
        None => {
            capabilities.push(Capability::Internet);
            capabilities.sort_unstable();
        }
        Some(reason) => unavailable.push(ngfxe_app_proto::protocol::Unavailable {
            capability: Capability::Internet,
            reason,
        }),
    }
    // the relay: in the browser the site's gateway's, where it carries one
    match relay_off {
        None => {
            capabilities.push(Capability::Relay);
            capabilities.sort_unstable();
        }
        Some(reason) => unavailable.push(ngfxe_app_proto::protocol::Unavailable {
            capability: Capability::Relay,
            reason,
        }),
    }
    post(
        w,
        Event::Ready {
            protocol: PROTOCOL,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            storage: store.kind().to_owned(),
            host: HOST.to_owned(),
            capabilities,
            dsp: None,
            audio_queue: None,
            audio_adaptive: None,
            unavailable,
            resume: None,
        },
    );
    // an installed skin package a built-in one hides: kept, and said, with the way to show it again
    let hidden = ngfxe_app_shell::skin::hidden(&w.borrow().skins);
    for line in hidden {
        notice(w, Notice::info(line));
    }
    // the key map: the web's built-in text the first time, and that with a person's own lines for one that an earlier
    // version wrote
    let keymap_file = layout::config_file(KEYMAP_FILE);
    let text = match store.read(&keymap_file).await {
        Ok(Some(b)) => keymap::kept(String::from_utf8_lossy(&b).into_owned()),
        _ => {
            let t = keymap::web_default_text();
            let _ = store.write(&keymap_file, t.as_bytes()).await;
            t
        }
    };
    use_keymap(w, text, None);
    if let Ok(Some(b)) = store.read(&layout::config_file(LAUNCHER_FILE)).await {
        w.borrow_mut().recent = Recent::from_toml(&String::from_utf8_lossy(&b));
    }
    Box::pin(refresh(w)).await;
    Box::pin(crate::web::skins::library(w)).await;
    kick_keeper(w);
    // what a page closed before left unpacked
    super::starts::pack_soon(w, super::starts::OPENED_MS);
}

/// Reads key-map text as the web reads it, checked against `targets` (the running phone's keys), and uses it when it
/// has no error (the running phone too); the page gets the text and the bindings either way.
pub(super) fn use_keymap(w: &Shared, text: String, targets: Option<&Targets>) {
    // the shell's `Keys::read`, both hosts' one rule (a stored map with errors at the start leaves the built-in one)
    let read = w.borrow_mut().keys.read(text.clone(), targets, KEYMAP_PLACE);
    if let Some(map) = read.map
        && w.borrow().phone.is_some()
    {
        let _ = crate::web::with_phone(w, |p, host| p.command(PhoneCmd::SetMap(map), host));
    }
    post(
        w,
        Event::Config {
            name: KEYMAP_FILE.to_owned(),
            text: Some(text),
        },
    );
    post(w, Event::Keys(Box::new(read.bindings)));
}

/// Checks a key map's text without writing or using it (`Command::CheckKeymap`): what it would make, read as the web
/// reads it, against the running phone's keys when one runs (as a write would be), with its errors and notes.
pub(in crate::web) fn check_keymap(w: &Shared, text: &str, req: Option<u32>) {
    let b = {
        let wb = w.borrow();
        let targets = wb.phone.as_ref().map(|p| p.face().targets());
        wb.keys.check(text, targets.as_ref(), KEYMAP_PLACE)
    };
    answer_to(w, req, Event::KeymapChecked(Box::new(b)));
}

/// A configuration file written (`keymap.ini`: read and used as the web reads it).
pub(super) async fn write_config(w: &Shared, name: String, text: String) {
    let Some(store) = store_of(w) else { return };
    let path = layout::config_file(&name);
    // the map of an earlier version stays beside the first one written over it
    if name == KEYMAP_FILE
        && let Ok(Some(before)) = store.read(&path).await
        && keymap::is_earlier(&String::from_utf8_lossy(&before))
        && let Err(e) = store.write(&layout::config_file(KEYMAP_BEFORE_FILE), &before).await
    {
        notice(w, Notice::error(format!("{path} NOT written: {e}")));
        return;
    }
    if let Err(e) = store.write(&path, text.as_bytes()).await {
        notice(w, Notice::error(format!("{path} NOT written: {e}")));
        return;
    }
    if name == KEYMAP_FILE {
        let targets = w.borrow().phone.as_ref().map(|p| p.face().targets());
        use_keymap(w, text, targets.as_ref());
    } else {
        post(w, Event::Config { name, text: Some(text) });
    }
}

pub(super) async fn save_recent(w: &Shared) {
    let (store, text) = {
        let wb = w.borrow();
        (wb.store.clone(), wb.recent.to_toml())
    };
    if let Some(s) = store {
        let _ = s.write(&layout::config_file(LAUNCHER_FILE), text.as_bytes()).await;
    }
}
