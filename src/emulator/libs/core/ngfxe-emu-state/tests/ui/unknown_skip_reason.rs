// SPDX-License-Identifier: MPL-2.0

// A skip names one of its four reasons.
#[derive(ngfxe_emu_state::Visit)]
struct Later {
    #[skip(later)]
    x: u32,
}

fn main() {}
