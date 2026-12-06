// SPDX-License-Identifier: MPL-2.0

//! The recognisable parts of a build, by kind, from its hardware drivers' names.
//!
//! A driver's source name says what it drives (`hw_lcd_…`, `hw_cam_…`, `hw_usb…`) and often which part
//! (`hw_lcd_color_lds172.c`, `hw_lm4851.c`, `hw_zocus.c`). This probe only sorts the names [`super::names`] found
//! into kinds by the word after `hw_`; it knows no part and no product, and a name it does not sort stays in the
//! record's driver list. What a kind's names mean for a board (which panel controller `lds172` is) is the reader's
//! knowledge, not this table's.

use std::collections::BTreeMap;

/// The kinds, each with the words a driver's name starts with after `hw_`.
pub const KINDS: &[(&str, &[&str])] = &[
    ("display", &["lcd", "disp"]),
    ("camera", &["cam"]),
    ("bluetooth", &["bt", "lprf", "ollie"]),
    ("fm-radio", &["fm", "tea"]),
    ("usb", &["usb"]),
    ("card", &["mmc", "sd_", "sdc"]),
    ("nand", &["nand"]),
    ("flash", &["flash"]),
    ("audio", &["audio", "lm48", "buzz", "ihf", "amp"]),
    ("gauge", &["zocus"]),
    ("pmic", &["uem"]),
    ("dsp-interface", &["mdi", "madi"]),
    ("irda", &["irda", "ir_", "ir4m", "ir."]),
    ("dma", &["dma", "sdma"]),
    ("accelerator", &["kasumi", "gprs"]),
    ("indicators", &["vibra", "light", "pwm"]),
    ("accessory", &["aci", "acc"]),
    ("clock", &["pll", "timer", "wdog", "rtc"]),
    ("sim", &["sim"]),
    ("keypad", &["kbd", "key"]),
];

/// The kind of the driver `name` (`hw_<word>….c`, lower case).
#[must_use]
pub fn kind(name: &str) -> Option<&'static str> {
    let rest = name.strip_prefix("hw_")?;
    KINDS
        .iter()
        .find(|(_, words)| words.iter().any(|w| rest.starts_with(w)))
        .map(|(k, _)| *k)
}

/// The drivers of `hw` sorted into kinds: each name without `hw_` and `.c`, in the list's order.
#[must_use]
pub fn classify(hw: &[String]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in hw {
        if let Some(k) = kind(name) {
            let part = name
                .strip_prefix("hw_")
                .unwrap_or(name)
                .strip_suffix(".c")
                .unwrap_or(name);
            out.entry(k.to_owned()).or_default().push(part.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{KINDS, classify, kind};

    #[test]
    fn drivers_sort_into_kinds_by_their_first_word() {
        let hw: Vec<String> = [
            "hw_cam_ccp.c",
            "hw_init.c",
            "hw_lcd_color_lds172.c",
            "hw_lcd_gen_dif.c",
            "hw_lm4851.c",
            "hw_madi.c",
            "hw_mdi.c",
            "hw_ollie.c",
            "hw_zocus.c",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let p = classify(&hw);
        assert_eq!(p["display"], ["lcd_color_lds172", "lcd_gen_dif"]);
        assert_eq!(p["camera"], ["cam_ccp"]);
        assert_eq!(p["audio"], ["lm4851"]);
        assert_eq!(p["dsp-interface"], ["madi", "mdi"]);
        assert_eq!(
            (&p["bluetooth"], &p["gauge"]),
            (&vec!["ollie".to_owned()], &vec!["zocus".to_owned()])
        );
        assert!(
            !p.values().flatten().any(|n| n == "init"),
            "a name of no kind stays out"
        );
        assert_eq!(kind("sed15g10.c"), None, "only a hardware driver's name is sorted");
        assert_eq!(
            (kind("hw_irq.c"), kind("hw_ir.c"), kind("hw_irda_hal.c")),
            (None, Some("irda"), Some("irda"))
        );
    }

    #[test]
    fn the_table_is_well_formed() {
        let mut seen = std::collections::BTreeSet::new();
        for (k, words) in KINDS {
            assert!(seen.insert(*k), "{k} twice");
            assert!(!words.is_empty() && words.iter().all(|w| !w.is_empty() && *w == w.to_ascii_lowercase()));
        }
    }
}
