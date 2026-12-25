// SPDX-License-Identifier: MPL-2.0

//! Accessories plugged in and out while the phone runs, from the command line: `--plug STEP:CONNECTOR=ACCESSORY` and
//! `--unplug STEP:CONNECTOR=ACCESSORY` at STEP (a slice ends there exactly, so a test is deterministic), as
//! `Command::Plug`, logged when applied. A pin accessory (the charger, a basic headset, a USB cable, the SIM card) moves
//! as `--keys` moves it; an identified one (a car kit, a loopset) goes on the Pop-Port's accessory line of a phone made
//! with that port fitted (`--fit pop-port=…`; `empty` for nothing on it) whose build's table holds it; elsewhere the
//! session drops it and says so. A session whose phone has its Pop-Port fitted writes replay format 16.

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};

use super::due::Due;

/// One value of `flag`: its step and its command, or why not.
fn one(flag: &str, v: &str, action: PlugAction) -> Result<(u64, Command), String> {
    let want = || format!("{flag} {v}: want STEP:CONNECTOR=ACCESSORY (250M:pop-port=car-kit)");
    let (step, what) = v.split_once(':').ok_or_else(want)?;
    let (connector, accessory) = what.split_once('=').ok_or_else(want)?;
    if connector.is_empty() || accessory.is_empty() {
        return Err(want());
    }
    let at = ngfxe_args::values::step_count(step)
        .ok_or_else(|| format!("{flag} {v}: {step} is no step count (421080000, 250M, 1.5G)"))?;
    let what = PlugAt::new(connector, accessory);
    if what.recorded().is_none() {
        return Err(format!(
            "{flag} {v}: the {accessory} at the {connector} is no plug a run takes (the charger, a basic headset, a \
             USB cable, the SIM card; an identified accessory at the Pop-Port)"
        ));
    }
    Ok((at, Command::Plug { what, action }))
}

/// The flags read, the plugs still to give, or why not; `None` when none is given.
pub(crate) fn parse(plug: &[String], unplug: &[String]) -> Result<Option<Box<Due>>, String> {
    if plug.is_empty() && unplug.is_empty() {
        return Ok(None);
    }
    let mut due = Vec::new();
    for v in plug {
        due.push(one("--plug", v, PlugAction::In)?);
    }
    for v in unplug {
        due.push(one("--unplug", v, PlugAction::Out)?);
    }
    // by step; at one step, the order given
    Ok(Some(Box::new(Due::new(due))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plug_and_an_unplug_are_read_in_step_order() {
        let p = parse(
            &[String::from("2G:pop-port=car-kit")],
            &[String::from("1G:pop-port=car-kit")],
        )
        .unwrap()
        .unwrap();
        let actions: Vec<(u64, PlugAction)> = p
            .pending()
            .iter()
            .map(|(at, c)| match c {
                Command::Plug { action, .. } => (*at, *action),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            actions,
            [(1_000_000_000, PlugAction::Out), (2_000_000_000, PlugAction::In)]
        );
        assert_eq!(p.next(0), Some(1_000_000_000));
        assert!(parse(&[String::from("1G:pop-port")], &[]).is_err());
        assert!(parse(&[String::from("x:pop-port=car-kit")], &[]).is_err());
        assert!(
            parse(&[String::from("1G:cover=fun-shell")], &[])
                .unwrap_err()
                .contains("no plug a run takes")
        );
        assert!(parse(&[], &[]).unwrap().is_none());
    }
}
