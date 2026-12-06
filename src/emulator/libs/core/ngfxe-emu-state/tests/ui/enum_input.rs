// SPDX-License-Identifier: MPL-2.0

// derive(Visit) is for structs; an enum is stored through #[wire(...)].
#[derive(ngfxe_emu_state::Visit)]
enum Mode {
    A,
    B,
}

fn main() {}
