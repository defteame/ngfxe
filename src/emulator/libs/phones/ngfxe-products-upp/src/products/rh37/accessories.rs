// SPDX-License-Identifier: MPL-2.0

//! The accessory only the 3220 takes, at its cover's contacts ([`super::connectors`]): the Fun Shell and its lights.
//! What more phones take is in [`crate::shared::accessories`].

use ngfxe_desc::light::LightKind;
use ngfxe_desc::{Accessory, AccessoryKind, DrawnLight, Ev};

/// The 3220's clip-on functional cover, the Xpress-on Fun Shell (type CC-140D). Its model is the cover's presence on
/// the contacts' bus (`ngfxe_part_input::cover`: supply, interrupt, address), not its software, LEDs or motion sensor.
/// The LEDs are drawn lights ([`FUN_SHELL_LEDS`]).
pub static FUN_SHELL: Accessory = Accessory {
    id: "fun-shell",
    title: "Fun Shell",
    kind: AccessoryKind::Model,
    drawn_lights: &FUN_SHELL_LEDS,
    ev: Ev::c(
        "survey:dossiers (the Xpress-on Fun Shell, type CC-140D, at the five functional-cover contacts); \
         survey:content: its presence modelled, its software not",
    ),
};

/// The Fun Shell's LED colour: orange, about 590 nm \[S\], as the nearest sRGB orange (no sRGB colour is that light).
const FUN_SHELL_RGB: [u8; 3] = [255, 140, 0];

/// One LED of the Fun Shell's strip (`fun-shell.led-N`, N counted from the top of the cover's back, phone upright).
const fn led(id: &'static str) -> DrawnLight {
    DrawnLight {
        id,
        kind: LightKind::Cover,
        group: "fun-shell",
        rgb: Some(FUN_SHELL_RGB),
        part: "fun-shell",
        ev: Ev::d(
            "survey:dossiers (twelve orange LEDs, 590 nm, a retailer's listing: their number and colour); the strip \
             down the cover's back, top to bottom, the skin rh-37 fun-shell-red's back view (its picture)",
        ),
    }
}

/// The Fun Shell's twelve LEDs, top to bottom. The machine never drives them (the cover's own processor does, and its
/// software is not modelled); the app draws them for its illustration of wave messaging, on a view that shows the
/// cover.
pub static FUN_SHELL_LEDS: [DrawnLight; 12] = [
    led("fun-shell.led-1"),
    led("fun-shell.led-2"),
    led("fun-shell.led-3"),
    led("fun-shell.led-4"),
    led("fun-shell.led-5"),
    led("fun-shell.led-6"),
    led("fun-shell.led-7"),
    led("fun-shell.led-8"),
    led("fun-shell.led-9"),
    led("fun-shell.led-10"),
    led("fun-shell.led-11"),
    led("fun-shell.led-12"),
];

#[cfg(test)]
mod tests {
    extern crate alloc;

    use super::FUN_SHELL;

    /// The Fun Shell's twelve LEDs are its drawn lights, top to bottom, in its part and group.
    #[test]
    fn the_fun_shell_s_twelve_leds_are_its_drawn_lights() {
        let leds = FUN_SHELL.drawn_lights;
        assert_eq!(leds.len(), 12);
        for (k, l) in leds.iter().enumerate() {
            assert_eq!(l.id, alloc::format!("fun-shell.led-{}", k + 1));
            assert_eq!((l.group, l.part), ("fun-shell", "fun-shell"));
            assert_eq!(l.kind, ngfxe_desc::light::LightKind::Cover);
            assert_eq!(l.rgb, Some([255, 140, 0]));
        }
    }
}
