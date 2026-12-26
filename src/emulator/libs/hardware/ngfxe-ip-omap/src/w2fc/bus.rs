// SPDX-License-Identifier: MPL-2.0

//! The controller as the bus meets it.

use ngfxe_usb::bus::{Device, Given, Handshake, NUMBER, PACKET_MAX, SETUP_LEN, TO_HOST};

use super::control::{Control, Request, outcome};
use super::{W2fc, config, interrupt, state, status, system};

impl W2fc {
    /// Whether a transaction with `address` is with this device: one that was reset, with its configuration locked.
    const fn reached(&self, address: u8) -> bool {
        self.state & state::DEFAULT != 0 && self.system & system::LOCK != 0 && address == self.address
    }

    /// Whether endpoint `number` of that direction exists for the host: but the control one, only in a configured
    /// device.
    fn exists(&self, number: u8, to_host: bool) -> bool {
        let e = if to_host { &self.inn } else { &self.out };
        number == 0 || (self.state & state::CONFIGURED != 0 && e[usize::from(number)].config & config::VALID != 0)
    }

    /// A SETUP packet of a request the core answers itself.
    fn own(&mut self, r: Request, packet: &[u8; SETUP_LEN]) -> Control {
        let mut c = Control {
            own: true,
            ..Control::begun(packet)
        };
        match r {
            Request::DeviceStatus => {
                let own_power = u8::from(self.system & system::SELF_POWERED != 0);
                let wakeup = u8::from(self.state & state::WAKEUP != 0);
                c.answer = [wakeup << 1 | own_power, 0];
            }
            Request::EndpointStatus(address) => {
                let (n, to_host) = (address & NUMBER, address & TO_HOST != 0);
                c.refused = !self.exists(n, to_host);
                let e = if to_host { &self.inn } else { &self.out };
                c.answer = [u8::from(e[usize::from(n)].halted), 0];
            }
            Request::Address(n) => {
                c.refused = self.state & state::CONFIGURED != 0;
                c.answer = [n, 0];
                c.outcome = outcome::ADDRESS;
            }
            Request::Wakeup(true) => c.outcome = outcome::WAKEUP,
            Request::Wakeup(false) => c.outcome = outcome::NO_WAKEUP,
            Request::Software | Request::Refused => c.refused = true,
        }
        c
    }

    /// The status of a request the core answered has gone: what it brings.
    const fn finish(&mut self) {
        let c = self.control;
        self.control = Control::NONE;
        match c.outcome {
            outcome::ADDRESS => {
                self.address = c.answer[0];
                self.become_state(if self.address == 0 {
                    self.state & !state::ADDRESSED
                } else {
                    self.state | state::ADDRESSED
                });
            }
            outcome::WAKEUP => self.become_state(self.state | state::WAKEUP),
            outcome::NO_WAKEUP => self.become_state(self.state & !state::WAKEUP),
            _ => {}
        }
    }

    /// The control endpoint's transaction is refused; the software hears of its own.
    const fn refuse(&mut self, to_host: bool) {
        if self.control.own {
            return;
        }
        let (e, bit) = if to_host {
            (&mut self.inn[0], interrupt::EP0_TX)
        } else {
            (&mut self.out[0], interrupt::EP0_RX)
        };
        if self.events & bit == 0 {
            e.clear();
            e.went = status::STALL;
            self.events |= bit;
        }
    }

    /// Whether the control endpoint's next transaction in that direction is refused.
    const fn refuses(&self, to_host: bool) -> bool {
        let c = &self.control;
        let e = if to_host { &self.inn[0] } else { &self.out[0] };
        // more data than the request named
        let over = to_host && c.under_way && c.to_host && !c.own && c.moved >= c.length;
        c.refused || e.halted || over
    }

    /// An OUT transaction to the control endpoint.
    fn control_out(&mut self, data1: bool, bytes: &[u8]) -> Handshake {
        let c = self.control;
        // a status that is not DATA1, or more data than the request named: the core's own take none
        let wrong = if c.to_host {
            !data1
        } else {
            c.own || usize::from(c.moved) + bytes.len() > usize::from(c.length)
        };
        if self.refuses(false) || (c.under_way && wrong) {
            self.refuse(false);
            return Handshake::Stall;
        }
        if c.own {
            // the status of an answer
            self.finish();
            return Handshake::Ack;
        }
        let e = &mut self.out[0];
        if !e.enabled || self.events & interrupt::EP0_RX != 0 {
            return Handshake::Nak;
        }
        if bytes.len() > e.size() {
            return Handshake::Silent;
        }
        if data1 != e.data1 && !c.to_host {
            return Handshake::Ack;
        }
        e.fill(bytes);
        self.events |= interrupt::EP0_RX;
        self.n_in += 1;
        if c.to_host {
            self.control = Control::NONE;
        } else {
            self.control.moved += bytes.len() as u16;
        }
        Handshake::Ack
    }

    /// An IN transaction with the control endpoint.
    fn control_in(&mut self, out: &mut [u8; PACKET_MAX]) -> Given {
        if self.refuses(true) {
            self.refuse(true);
            return Given::Stall;
        }
        let c = self.control;
        if c.own {
            let len = if c.to_host {
                usize::from(c.length - c.moved).min(c.answer.len())
            } else {
                0
            };
            out[..len].copy_from_slice(&c.answer[..len]);
            if c.to_host {
                self.control.moved = c.length;
            } else {
                self.finish();
            }
            return Given::Packet { len, data1: true };
        }
        let e = &mut self.inn[0];
        let early = c.under_way && !c.to_host && c.moved < c.length;
        if !e.enabled || early || self.events & interrupt::EP0_TX != 0 {
            return Given::Nak;
        }
        // the status is DATA1 whatever went before
        let data1 = e.data1 || !c.to_host;
        let len = e.send(out);
        self.events |= interrupt::EP0_TX;
        self.n_out += 1;
        if c.to_host {
            self.control.moved += len as u16;
        } else {
            self.control = Control::NONE;
        }
        Given::Packet { len, data1 }
    }
}

impl Device for W2fc {
    fn connected(&self) -> bool {
        self.line && self.state & state::ATTACHED != 0 && self.system & system::PULL_UP != 0
    }

    /// The device is in its default state; the endpoints' configurations, the lock and the state's interrupt stay
    /// \[C:doc: 12.9.2\].
    fn reset(&mut self) {
        let mut was = W2fc::new();
        was.cable = self.cable;
        was.line = self.line;
        was.system = self.system & system::STAY | system::PULL_UP;
        was.enable = self.enable & interrupt::STATE;
        was.events = self.events & interrupt::STATE;
        was.shown = self.shown;
        was.state = self.state;
        for (new, old) in was.out.iter_mut().zip(&self.out) {
            new.config = old.config;
        }
        for (new, old) in was.inn.iter_mut().zip(&self.inn) {
            new.config = old.config;
        }
        was.n_in = self.n_in;
        was.n_out = self.n_out;
        was.n_unmodelled = self.n_unmodelled;
        *self = was;
        self.become_state(state::ATTACHED | state::DEFAULT | state::RESET);
    }

    fn reset_over(&mut self) {
        self.become_state(self.state & !state::RESET);
    }

    fn suspend(&mut self, idle: bool) {
        self.become_state(if idle {
            self.state | state::SUSPENDED
        } else {
            self.state & !state::SUSPENDED
        });
    }

    fn ready(&self, address: u8, endpoint: u8) -> bool {
        let (n, to_host) = (endpoint & NUMBER, endpoint & TO_HOST != 0);
        if !self.reached(address) || !self.exists(n, to_host) {
            return true;
        }
        let (e, waits) = if to_host {
            (&self.inn[usize::from(n)], self.went.has(n))
        } else {
            (&self.out[usize::from(n)], self.came.has(n))
        };
        if n != 0 {
            return e.halted || (e.enabled && !waits);
        }
        let c = &self.control;
        let waits = self.events & if to_host { interrupt::EP0_TX } else { interrupt::EP0_RX } != 0;
        let early = to_host && c.under_way && !c.to_host && c.moved < c.length;
        c.own || self.refuses(to_host) || (e.enabled && !waits && !early)
    }

    /// Taken whatever is under way: the control endpoint's FIFOs are empty then, and a refusal is over.
    fn setup(&mut self, address: u8, packet: &[u8; SETUP_LEN]) -> Handshake {
        if !self.reached(address) {
            return Handshake::Silent;
        }
        let halted = self.out[0].halted || self.inn[0].halted;
        for e in [&mut self.out[0], &mut self.inn[0]] {
            e.clear();
            e.data1 = true;
        }
        self.n_in += 1;
        match Request::read(packet) {
            Request::Software if !halted || packet[0] & !TO_HOST == 2 => {
                self.control = Control::begun(packet);
                self.setup = *packet;
                self.setup_at = 0;
                self.events |= interrupt::SETUP;
            }
            r => self.control = self.own(r, packet),
        }
        Handshake::Ack
    }

    fn take(&mut self, address: u8, number: u8, data1: bool, bytes: &[u8]) -> Handshake {
        if !self.reached(address) || !self.exists(number, false) {
            return Handshake::Silent;
        }
        if number == 0 {
            return self.control_out(data1, bytes);
        }
        let waits = self.came.has(number);
        let e = &mut self.out[usize::from(number)];
        if e.halted {
            if !waits {
                e.clear();
                e.went = status::STALL;
                self.came.add(number);
            }
            return Handshake::Stall;
        }
        if !e.enabled || waits {
            return Handshake::Nak;
        }
        if bytes.len() > e.size() {
            return Handshake::Silent;
        }
        if data1 != e.data1 {
            // a packet that came before, by its toggle: acknowledged and dropped
            return Handshake::Ack;
        }
        e.fill(bytes);
        self.n_in += 1;
        match self.channel_from(number) {
            None => self.came.add(number),
            Some(ch) if bytes.is_empty() => self.packet_read(ch),
            Some(_) => {}
        }
        Handshake::Ack
    }

    fn give(&mut self, address: u8, number: u8, out: &mut [u8; PACKET_MAX]) -> Given {
        if !self.reached(address) || !self.exists(number, true) {
            return Given::Silent;
        }
        if number == 0 {
            return self.control_in(out);
        }
        let waits = self.went.has(number);
        let e = &mut self.inn[usize::from(number)];
        if e.halted {
            if !waits {
                e.clear();
                e.went = status::STALL;
                self.went.add(number);
            }
            return Given::Stall;
        }
        if !e.enabled || waits {
            return Given::Nak;
        }
        let data1 = e.data1;
        let len = e.send(out);
        self.n_out += 1;
        match self.channel_to(number) {
            None => self.went.add(number),
            Some(ch) => self.packet_sent(ch, len),
        }
        Given::Packet { len, data1 }
    }
}
