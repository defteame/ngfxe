// SPDX-License-Identifier: MPL-2.0

// #[state] needs the field's type to have a visit.
struct Opaque;

#[derive(ngfxe_emu_state::Visit)]
struct Holder {
    #[state]
    o: Opaque,
}

fn main() {}
