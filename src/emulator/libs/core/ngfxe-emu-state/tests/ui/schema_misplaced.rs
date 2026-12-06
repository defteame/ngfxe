// SPDX-License-Identifier: MPL-2.0
use ngfxe_emu_state::Visit;

// the struct names its fields' prefix; a field names itself
#[derive(Visit)]
#[schema(name = "p->")]
struct Whole {
    #[state]
    x: u32,
}

#[derive(Visit)]
struct Field {
    #[schema(prefix = "p->")]
    #[state]
    x: u32,
}

fn main() {}
