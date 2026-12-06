// SPDX-License-Identifier: MPL-2.0

//! The engine's wire: what the studio core (`crate::backend::worker`) and the engine's worker (`web::engine`) post each
//! other, JSON inside `postMessage` in `ngfxe-fw-proto`'s forms. Each direction has one encoder and one decoder, so each
//! module links only its own end (the core encodes a [`Call`] and decodes a [`Reply`], the engine the reverse):
//!
//! - core → engine `{t:"call", request, file?}`: the request's envelope, which carries its id, and the `File` an `open`
//!   names beside it;
//! - engine → core `{t:"ready", capabilities}`, `{t:"event", id, event}`, `{t:"result", id, terminal, data:
//!   [ArrayBuffer…]}` (the buffers transferred), and `{t:"failed", message}` when the engine cannot start.

use js_sys::{Array, ArrayBuffer, Object, Uint8Array};
use ngfxe_fw_proto::{Capabilities, Event, ReqId, RequestEnvelope, Terminal};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::File;

use super::{console_error, set};

/// The core's message to the engine: a request, and the `File` its `open` names.
pub(crate) struct Call {
    /// The request with its id.
    pub(crate) request: RequestEnvelope,
    /// The file an `open` of a browser file names.
    pub(crate) file: Option<File>,
}

/// The engine's messages to the core.
pub(crate) enum Reply {
    /// The engine is ready: what it offers.
    Ready(Capabilities),
    /// An event of a request.
    Event(ReqId, Event),
    /// A request's terminal and the bytes it carries.
    Result(ReqId, Terminal, Vec<Vec<u8>>),
    /// The engine could not start.
    Failed(String),
}

/// A property of a JS object, as a string.
fn get_str(o: &JsValue, k: &str) -> Option<String> {
    js_sys::Reflect::get(o, &JsValue::from_str(k)).ok()?.as_string()
}

/// A property of a JS object, as a number.
fn get_f64(o: &JsValue, k: &str) -> Option<f64> {
    js_sys::Reflect::get(o, &JsValue::from_str(k)).ok()?.as_f64()
}

/// `v`'s JSON, as a JS string.
fn json(v: &impl serde::Serialize) -> JsValue {
    JsValue::from_str(&serde_json::to_string(v).unwrap_or_default())
}

impl Call {
    /// The message as posted (the core's end).
    pub(crate) fn encode(&self) -> Object {
        let msg = Object::new();
        set(&msg, "t", &JsValue::from_str("call"));
        set(&msg, "request", &json(&self.request));
        if let Some(f) = &self.file {
            set(&msg, "file", f.as_ref());
        }
        msg
    }

    /// A posted call read back (the engine's end); `None` for anything else (a request that does not parse is said on
    /// the console).
    #[cfg(feature = "engine")]
    pub(crate) fn decode(data: &JsValue) -> Option<Call> {
        if get_str(data, "t")? != "call" {
            return None;
        }
        let request = match serde_json::from_str(&get_str(data, "request").unwrap_or_default()) {
            Ok(r) => r,
            Err(e) => {
                console_error(&format!("ngfxe-fw-studio worker: a request that does not parse: {e}"));
                return None;
            }
        };
        let file = js_sys::Reflect::get(data, &JsValue::from_str("file"))
            .and_then(wasm_bindgen::JsCast::dyn_into::<File>)
            .ok();
        Some(Call { request, file })
    }
}

impl Reply {
    /// The message as posted, and what its post transfers (a result's buffers): the engine's end.
    #[cfg(feature = "engine")]
    pub(crate) fn encode(&self) -> (Object, Array) {
        let msg = Object::new();
        let transfer = Array::new();
        let id = |id: &ReqId| JsValue::from_f64(id.0 as f64);
        match self {
            Reply::Ready(c) => {
                set(&msg, "t", &JsValue::from_str("ready"));
                set(&msg, "capabilities", &json(c));
            }
            Reply::Event(r, e) => {
                set(&msg, "t", &JsValue::from_str("event"));
                set(&msg, "id", &id(r));
                set(&msg, "event", &json(e));
            }
            Reply::Result(r, terminal, data) => {
                set(&msg, "t", &JsValue::from_str("result"));
                set(&msg, "id", &id(r));
                set(&msg, "terminal", &json(terminal));
                for d in data {
                    transfer.push(&Uint8Array::from(d.as_slice()).buffer());
                }
                set(&msg, "data", &transfer);
            }
            Reply::Failed(message) => {
                set(&msg, "t", &JsValue::from_str("failed"));
                set(&msg, "message", &JsValue::from_str(message));
            }
        }
        (msg, transfer)
    }

    /// A posted reply read back (the core's end); `None` for anything else (a terminal that does not parse is said on
    /// the console).
    pub(crate) fn decode(data: &JsValue) -> Option<Reply> {
        match get_str(data, "t")?.as_str() {
            "ready" => serde_json::from_str(&get_str(data, "capabilities")?)
                .ok()
                .map(Reply::Ready),
            "event" => {
                let id = ReqId(get_f64(data, "id")? as u64);
                serde_json::from_str(&get_str(data, "event")?)
                    .ok()
                    .map(|e| Reply::Event(id, e))
            }
            "result" => {
                let id = ReqId(get_f64(data, "id")? as u64);
                let terminal = match serde_json::from_str(&get_str(data, "terminal")?) {
                    Ok(t) => t,
                    Err(e) => {
                        console_error(&format!("ngfxe-fw-studio: a terminal that does not parse: {e}"));
                        return None;
                    }
                };
                let bufs: Array = js_sys::Reflect::get(data, &JsValue::from_str("data"))
                    .ok()?
                    .dyn_into()
                    .unwrap_or_default();
                let data = bufs
                    .iter()
                    .filter_map(|b| b.dyn_into::<ArrayBuffer>().ok())
                    .map(|b| Uint8Array::new(&b).to_vec())
                    .collect();
                Some(Reply::Result(id, terminal, data))
            }
            "failed" => Some(Reply::Failed(get_str(data, "message").unwrap_or_default())),
            _ => None,
        }
    }
}
