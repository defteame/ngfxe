// SPDX-License-Identifier: MPL-2.0

// #[whole] is for fixed buffers only.
#[derive(ngfxe_emu_state::Visit)]
struct NotABuffer {
    #[whole]
    x: u32,
}

fn main() {}
