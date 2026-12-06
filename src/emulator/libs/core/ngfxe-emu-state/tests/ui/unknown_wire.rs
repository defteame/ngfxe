// SPDX-License-Identifier: MPL-2.0

// An encoding the wire does not have is refused.
#[derive(ngfxe_emu_state::Visit)]
struct U24 {
    #[state]
    #[wire(u24)]
    x: u32,
}

fn main() {}
