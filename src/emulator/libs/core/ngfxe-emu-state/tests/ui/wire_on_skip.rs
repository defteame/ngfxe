// SPDX-License-Identifier: MPL-2.0

// A skipped field is not saved, so it has no encoding.
#[derive(ngfxe_emu_state::Visit)]
struct WireSkip {
    #[skip(wiring)]
    #[wire(u32)]
    x: u8,
}

fn main() {}
