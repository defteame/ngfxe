// SPDX-License-Identifier: MPL-2.0

// A build fact says why it is one.
#[derive(ngfxe_emu_state::Visit)]
struct NoReason {
    #[fact]
    rate: u32,
}

fn main() {}
