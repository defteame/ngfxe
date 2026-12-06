// SPDX-License-Identifier: MPL-2.0

// A growable container is not a fixed buffer: #[whole] refuses it.
#[derive(ngfxe_emu_state::Visit)]
struct Growable {
    #[whole]
    q: Vec<u8>,
}

fn main() {}
