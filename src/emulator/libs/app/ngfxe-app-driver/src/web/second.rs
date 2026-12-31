// SPDX-License-Identifier: MPL-2.0

//! The page's second worker for a phone whose node runs one of its processors ahead (`ngfxe_node_tiku::line`,
//! `ngfxe_subsys_lead3::line`): the hook
//! `@ngfxe/core`'s worker script leaves (`ngfxeSecondCore`, `src/second.ts`) lent to the node, and the service that
//! worker runs in this module instantiated again ([`second_serve`]); and how many are lent ([`lent`]).

use js_sys::{Function, Reflect};
use ngfxe_app_model::threads::{Lent, Why};
use ngfxe_emu_session::line::{FarLine, Lines, Look, NearLine, Until};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast as _, JsValue};

#[wasm_bindgen]
extern "C" {
    /// The machine's end of the line (`NearEnd`).
    pub type Near;
    #[wasm_bindgen(method)]
    fn order(this: &Near, order: &[u8]);
    #[wasm_bindgen(method)]
    fn last(this: &Near, order: &[u8]) -> bool;
    #[wasm_bindgen(method)]
    fn passed(this: &Near, taken: u32, step: u32);
    #[wasm_bindgen(method)]
    fn take(this: &Near, out: &mut [u32], wait: bool) -> u32;
    #[wasm_bindgen(method)]
    fn body(this: &Near) -> Vec<u8>;
    #[wasm_bindgen(method)]
    fn saved(this: &Near) -> Option<Vec<u8>>;
    #[wasm_bindgen(method)]
    fn free(this: &Near) -> bool;
    #[wasm_bindgen(method)]
    fn close(this: &Near);
    #[wasm_bindgen(method)]
    fn clock(this: &Near) -> f64;

    /// The second worker's end (`FarEnd`). It is told addresses in this module's memory: a slice would be a view made
    /// anew for each call, and WebKit clears none away while the worker serves.
    pub type Far;
    #[wasm_bindgen(method)]
    fn look(this: &Far, to: *mut u32);
    #[wasm_bindgen(method, js_name = order)]
    fn next_order(this: &Far) -> Vec<u8>;
    #[wasm_bindgen(method)]
    fn put(this: &Far, from: *const u32, len: usize) -> u32;
    #[wasm_bindgen(method, js_name = body)]
    fn put_body(this: &Far, body: &[u8]);
    #[wasm_bindgen(method)]
    fn saves(this: &Far) -> bool;
    #[wasm_bindgen(method)]
    fn save(this: &Far, from: *const u8, len: usize);
    #[wasm_bindgen(method)]
    fn rest(this: &Far, until: u32, step: u32);
    #[wasm_bindgen(method, js_name = clock)]
    fn far_clock(this: &Far) -> f64;
}

struct NearPage(Near);

impl Drop for NearPage {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl NearLine for NearPage {
    fn order(&mut self, order: &[u8]) {
        self.0.order(order);
    }
    fn last(&mut self, order: &[u8]) -> bool {
        self.0.last(order)
    }
    fn passed(&mut self, taken: u32, step: u32) {
        self.0.passed(taken, step);
    }
    fn take(&mut self, out: &mut [u32], wait: bool) -> usize {
        self.0.take(out, wait) as usize
    }
    fn body(&mut self, out: &mut Vec<u8>) {
        *out = self.0.body();
    }
    fn saved(&mut self, out: &mut Vec<u8>) -> bool {
        self.0.saved().map(|b| *out = b).is_some()
    }
    fn free(&mut self) -> bool {
        self.0.free()
    }
    fn clock(&mut self) -> u64 {
        (self.0.clock() * 1e6) as u64
    }
}

struct FarPage(Far);

impl FarLine for FarPage {
    fn look(&mut self) -> Look {
        let mut w = [0; 4];
        self.0.look(w.as_mut_ptr());
        Look {
            taken: w[0],
            step: w[1],
            waits: w[2] != 0,
            order: w[3] != 0,
        }
    }
    fn order(&mut self, out: &mut Vec<u8>) {
        *out = self.0.next_order();
    }
    fn put(&mut self, words: &[u32]) -> usize {
        self.0.put(words.as_ptr(), words.len()) as usize
    }
    fn body(&mut self, body: &[u8]) {
        self.0.put_body(body);
    }
    fn saves(&mut self) -> bool {
        self.0.saves()
    }
    fn save(&mut self, state: &[u8]) {
        self.0.save(state.as_ptr(), state.len());
    }
    fn rest(&mut self, until: Until) {
        // `src/second.ts`'s numbers
        match until {
            Until::Order => self.0.rest(1, 0),
            Until::Step(s) => self.0.rest(2, s),
            Until::Room => self.0.rest(3, 0),
        }
    }
    fn clock(&mut self) -> u64 {
        (self.0.far_clock() * 1e6) as u64
    }
}

/// The line the hook gives for `part`, once its worker runs; `None` before, and without a hook. The hook is handed this
/// module as the engine compiled it, for its worker to run.
fn near(part: u32) -> Option<Box<dyn NearLine>> {
    let hook = Reflect::get(&js_sys::global(), &"ngfxeSecondCore".into()).ok()?;
    let f: Function = Reflect::get(&hook, &"near".into()).ok()?.dyn_into().ok()?;
    let v = f
        .call2(&hook, &wasm_bindgen::module(), &part.into())
        .ok()
        .filter(JsValue::is_object)?;
    Some(Box::new(NearPage(v.unchecked_into())))
}

/// The page's way to lend its second workers to a phone.
pub(super) fn lines() -> Lines {
    Lines::by_part(near)
}

/// The page's second workers lent to the running phone's parts now, and why no more, as the core's worker says
/// (`ngfxeThreads`, `src/second.ts`). None in a page that leaves it out.
pub(super) fn lent() -> Lent {
    let get = |of: &JsValue, name: &str| Reflect::get(of, &name.into()).ok();
    let said = get(&js_sys::global(), "ngfxeThreads")
        .and_then(|f| f.dyn_into::<Function>().ok())
        .and_then(|f| f.call0(&JsValue::NULL).ok());
    let Some(said) = said else {
        return Lent::NONE;
    };
    Lent {
        beside: get(&said, "beside").and_then(|v| v.as_f64()).unwrap_or(0.0) as u8,
        why: Why::of_word(&get(&said, "why").and_then(|v| v.as_string()).unwrap_or_default()),
    }
}

/// One service of the second worker (`src/second.ts`): a phone's processor run ahead until the phone ends it. False
/// where it could not be made.
#[wasm_bindgen]
#[must_use]
pub fn second_serve(far: Far) -> bool {
    ngfxe_emu_session::second::serve(&mut FarPage(far))
}
