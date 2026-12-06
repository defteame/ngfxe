// SPDX-License-Identifier: MPL-2.0

//! The PC module's exports (wasm32), called by `@ngfxe/core`'s content layer
//! (`src/emulator/libs/app/ngfxe-core/src/content/layer.ts`), which hands [`VirtualPc::exchange`] to the machine module
//! as the hook its driver calls once a slice.

use std::time::Duration;

use js_sys::{Array, Object, Reflect, Uint8Array};
use ngfxe_app_model::content::cable::{PcIdent, Seen};
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{ContentFile, QueueCmd};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast as _, JsValue};

/// The binary's `main`: nothing to start (the worker makes a [`VirtualPc`]), but calling it links this library's
/// exports into the binary.
pub fn main() {}

/// The strings of a JavaScript array (anything else skipped).
fn strings(a: &Array) -> Vec<String> {
    a.iter().filter_map(|v| v.as_string()).collect()
}

/// One phone's virtual PC: the install flow and the engines.
#[wasm_bindgen]
pub struct VirtualPc {
    m: PcModule,
}

#[wasm_bindgen]
impl VirtualPc {
    /// The virtual PC of the running phone: its image's identity (`product`, `version`, as the machine module's
    /// `pc_ident` spells them) and the links its board has (`links`: bit 0 FBUS, bit 1 IrDA).
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(product: &str, version: &str, links: u8) -> VirtualPc {
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&JsValue::from_str(&format!("ngfxe PC module: {info}")));
        }));
        VirtualPc {
            m: PcModule::new(&PcIdent {
                product: product.to_owned(),
                version: version.to_owned(),
                links: [links & 1 != 0, links & 2 != 0],
            }),
        }
    }

    /// Queues files dropped or picked (`names[i]`'s bytes are `files[i]`, a `Uint8Array`; a JAD with its JAR), checked
    /// and planned. The phone's next slices install them.
    pub fn add(&mut self, names: &Array, files: &Array) {
        let files = names
            .iter()
            .zip(files.iter())
            .filter_map(|(n, f)| {
                let name = n.as_string()?;
                let bytes = f.dyn_into::<Uint8Array>().ok()?.to_vec();
                Some(ContentFile::new(&name, bytes))
            })
            .collect();
        let _ = self.m.add(files);
    }

    /// A change to the queue (the protocol's `content` command's `cmd`, a `QueueCmd` as JSON): a route chosen, an item
    /// sent again or removed, the finished ones cleared.
    ///
    /// # Errors
    /// The command does not read.
    pub fn command(&mut self, json: &str) -> Result<(), JsValue> {
        let c: QueueCmd = serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.m.command(c);
        Ok(())
    }

    /// One slice's exchange (`ngfxe_app_model::content::module::PcModule::exchange`): the machine's guest time
    /// (nanoseconds) and step; the links whose cable the PC holds (`held`: bit 0 FBUS, bit 1 IrDA); the phone's bytes
    /// and the notes on waiting work (string arrays) on each link; the links a restore re-plugged (`replugged`, the
    /// same bits). Returns `{ fbus, ir, want, lines, busy }`: the PC's bytes for each link, the links it wants (bits),
    /// lines for the phone's log, and whether it has work left (then the machine module calls it again next slice).
    ///
    /// # Errors
    /// Only if the result object cannot be written.
    #[allow(
        clippy::too_many_arguments,
        reason = "the machine module's hook passes each piece as it is, with no object to build and read"
    )]
    pub fn exchange(
        &mut self,
        guest_ns: u64,
        steps: u64,
        held: u8,
        fbus: &[u8],
        ir: &[u8],
        fbus_notes: &Array,
        ir_notes: &Array,
        replugged: u8,
    ) -> Result<Object, JsValue> {
        let seen = |k: u8, bytes: &[u8], notes: &Array| Seen {
            held: held & k != 0,
            bytes: bytes.to_vec(),
            notes: strings(notes),
            replugged: replugged & k != 0,
        };
        let x = self.m.exchange(
            Duration::from_nanos(guest_ns),
            steps,
            &[seen(1, fbus, fbus_notes), seen(2, ir, ir_notes)],
        );
        let o = Object::new();
        Reflect::set(&o, &"fbus".into(), &Uint8Array::from(x.out[0].as_slice()))?;
        Reflect::set(&o, &"ir".into(), &Uint8Array::from(x.out[1].as_slice()))?;
        Reflect::set(
            &o,
            &"want".into(),
            &JsValue::from(u8::from(x.want[0]) | (u8::from(x.want[1]) << 1)),
        )?;
        let lines: Array = x.lines.iter().map(|l| JsValue::from_str(l)).collect();
        Reflect::set(&o, &"lines".into(), &lines)?;
        Reflect::set(&o, &"busy".into(), &JsValue::from_bool(self.m.busy()))?;
        Ok(o)
    }

    /// The queue for the page (the protocol's `ContentView` as JSON), when it changed since the last call.
    #[must_use]
    pub fn view(&mut self) -> Option<String> {
        self.m.view_changed().and_then(|v| serde_json::to_string(&v).ok())
    }
}
