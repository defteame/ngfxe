// SPDX-License-Identifier: MPL-2.0

//! The network's host script: a session command lands at the pump's next point, the step its replay record is keyed
//! by. The pump itself is `ngfxe-vnet`'s.

use ngfxe_emu_proto::options::{NET_HOST_MAX, NetHost, NetHostEvent};
use ngfxe_emu_script::net::{self, NetworkHost, PUMP, next_pump};

/// A network whose script holds [`NET_HOST_MAX`] events.
#[derive(Default)]
struct Net {
    added: Vec<NetHostEvent>,
}

impl NetworkHost for Net {
    fn add(&mut self, e: &NetHostEvent) -> bool {
        if self.added.len() >= NET_HOST_MAX {
            return false;
        }
        self.added.push(e.clone());
        true
    }
}

fn sms(at: u64, from: &str, text: &str) -> NetHostEvent {
    NetHostEvent {
        at,
        what: NetHost::Sms {
            from: String::from(from),
            text: String::from(text),
        },
    }
}

#[test]
fn a_command_lands_at_the_next_pump() {
    assert_eq!(PUMP, 4096);
    assert_eq!(next_pump(0), 0);
    assert_eq!(next_pump(1), 4096);
    assert_eq!(next_pump(4096), 4096);
    assert_eq!(next_pump(4097), 8192);
    assert_eq!(next_pump(u64::MAX), 0xFFFF_FFFF_FFFF_F000, "the last pump point");
    let mut n = Net::default();
    let hi = NetHost::Sms {
        from: String::from("+3581234"),
        text: String::from("hi: there"),
    };
    // given at the stop point whose count is 4095: the pump at 4096 (the next step's item 17g) fires it
    assert_eq!(net::command(&mut n, &hi, 4095), Some(4096));
    assert_eq!(n.added[0], sms(4096, "+3581234", "hi: there"));
    // given at 4096 (the pump there has run): the next one
    assert_eq!(net::command(&mut n, &NetHost::Hangup, 4096), Some(8192));
    // the network's script full: refused, nothing to log
    for _ in 2..NET_HOST_MAX {
        net::command(&mut n, &NetHost::Hangup, 10).unwrap();
    }
    assert_eq!(net::command(&mut n, &NetHost::Hangup, 10), None);
}
