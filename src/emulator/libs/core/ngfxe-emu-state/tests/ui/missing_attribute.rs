// SPDX-License-Identifier: MPL-2.0

// A field without a state attribute does not compile: the forgotten-field negative control.
#[derive(ngfxe_emu_state::Visit)]
struct Forgetful {
    #[state]
    counted: u32,
    forgotten: u32,
}

fn main() {}
