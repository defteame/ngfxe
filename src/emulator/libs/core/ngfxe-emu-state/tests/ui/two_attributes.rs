// SPDX-License-Identifier: MPL-2.0

// A field is classified exactly once.
#[derive(ngfxe_emu_state::Visit)]
struct Twice {
    #[state]
    #[skip(wiring)]
    both: u32,
}

fn main() {}
