// SPDX-License-Identifier: MPL-2.0

//! The die a snapshot restores onto, as both hosts find it: the hash a snapshot's head names, read as the session reads
//! it (`ngfxe_emu_session::snapshot::{HEAD, die_of}`), is the shell's hash of the die's bytes
//! (`ngfxe_app_shell::startdie::die_hash`), which a die cut by a byte no longer matches.

use ngfxe_app_shell::startdie::die_hash;
use ngfxe_emu_session::snapshot::{HEAD, d4sn, die_of};

#[test]
fn a_snapshot_names_its_die_and_a_die_is_known_by_its_bytes() {
    let die = vec![0x5Au8; 4096];
    let info = d4sn::SnapInfo {
        id: d4sn::SnapId {
            machine_config: 1,
            firmware: 2,
            options: 3,
            die: die_hash(&die),
        },
        tick: 0,
        steps: 0,
        payload_len: 0,
    };
    let file = d4sn::write(&info, &[]);
    assert_eq!(die_of(&file[..HEAD]), Some(die_hash(&die)));
    assert_ne!(die_hash(&die), die_hash(&die[1..]));
    assert_eq!(
        die_of(b"not a snapshot, but sixty-four bytes long enough to be read as one ....."),
        None
    );
}
