// SPDX-License-Identifier: MPL-2.0

//! The phone's modem as a serial port \[C:doc: CDC 1.1, 3.6.2\]: opened as a PC's driver opens it, and asked with AT
//! commands \[R: 3GPP TS 27.007\].

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use super::descriptor::{Function, MODEM};
use super::host::{Host, Phone, setup};
use super::pipe::Pair;
use crate::error::{Error, repr, timed_out};
use crate::io::{Line, secs};

/// `SET_LINE_CODING` to an interface.
const LINE_CODING: [u8; 2] = [0x21, 0x20];
/// `SET_CONTROL_LINE_STATE`.
const LINE_STATE: [u8; 2] = [0x21, 0x22];
/// A program has the port open (DTR), and may be sent to (RTS).
const OPEN: u16 = 3;
/// 115,200 bits a second, one stop bit, no parity, eight bits.
const CODING: [u8; 7] = [0x00, 0xC2, 0x01, 0x00, 0, 0, 8];
/// How long the phone may take over a command.
const ANSWER: f64 = 10.0;

/// The modem's port, open.
#[derive(Debug)]
pub struct Serial {
    line: Pair,
    phone: Phone,
    function: Function,
    /// What came and is not a whole line yet.
    part: Vec<u8>,
}

impl Serial {
    /// Opens the modem of `phone`.
    ///
    /// # Errors
    ///
    /// The phone has none, or refused; it went.
    pub async fn open(mut host: Host, phone: Phone) -> Result<Serial, Error> {
        let function = phone.configuration.functions(MODEM).next();
        let function = function.ok_or_else(|| Error::Protocol(String::from("the phone has no modem on its USB")))?;
        let port = u16::from(function.control);
        let s = setup(LINE_CODING, 0, port, CODING.len() as u16);
        host.request(&phone, s, &CODING, "set its serial port's speed").await?;
        let s = setup(LINE_STATE, OPEN, port, 0);
        host.request(&phone, s, &[], "open its serial port").await?;
        Ok(Serial {
            line: Pair::open(host, &phone, &function).await?,
            phone,
            function,
            part: Vec::new(),
        })
    }

    /// Sends the command `line` (`AT+CGMM`) and waits for its result: the lines before `OK`, without the command's echo.
    ///
    /// # Errors
    ///
    /// The phone answered `ERROR`, nothing, or went.
    pub async fn command(&mut self, line: &str) -> Result<Vec<String>, Error> {
        self.line.send(format!("{line}\r").as_bytes())?;
        let until = self.line.io().now() + secs(ANSWER);
        let mut said = Vec::new();
        loop {
            while let Some(i) = self.part.iter().position(|b| matches!(b, b'\r' | b'\n')) {
                let l: Vec<u8> = self.part.drain(..=i).collect();
                let l = String::from_utf8_lossy(&l).trim().to_string();
                match l.as_str() {
                    "" => {}
                    "OK" => return Ok(said),
                    e if e == "ERROR" || e.starts_with("+CME ERROR") => {
                        return Err(Error::Protocol(format!("{}: the phone answered {e}", repr(line))));
                    }
                    l if l == line => {}
                    l => said.push(l.to_string()),
                }
            }
            let b = self.line.receive(until).await?;
            if b.is_empty() {
                return Err(timed_out(&format!("the phone did not answer {}", repr(line))));
            }
            self.part.extend(b);
        }
    }

    /// Closes the port, and gives the PC's own back.
    ///
    /// # Errors
    ///
    /// The phone refused, or went.
    pub async fn close(self) -> Result<Host, Error> {
        let mut host = self.line.close(&self.phone, &self.function).await?;
        let s = setup(LINE_STATE, 0, self.function.control.into(), 0);
        host.request(&self.phone, s, &[], "close its serial port").await?;
        Ok(host)
    }
}
