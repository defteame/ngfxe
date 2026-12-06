// SPDX-License-Identifier: MPL-2.0

//! WebView2's startup switches (the window's `additional_browser_args`), the same as the desktop app's (`webview`,
//! which explains each, held equal by a test). They turn off the web view's own background traffic, so the program
//! makes no network request it does not make itself.

/// The switches, for `WebviewWindowBuilder::additional_browser_args`.
pub(crate) const BROWSER_ARGS: &str = concat!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,NetworkTimeServiceQuerying",
    " --autoplay-policy=no-user-gesture-required",
    " --disable-background-networking",
    " --disable-component-update",
);

#[cfg(test)]
mod tests {
    use super::BROWSER_ARGS;

    #[test]
    fn the_background_calls_are_off_and_wrys_own_switches_said_again() {
        let switches: Vec<&str> = BROWSER_ARGS.split(' ').collect();
        for s in [
            "--disable-background-networking",
            "--disable-component-update",
            "--autoplay-policy=no-user-gesture-required",
        ] {
            assert!(switches.contains(&s), "{s} in {BROWSER_ARGS}");
        }
        let features: Vec<&str> = switches
            .iter()
            .filter_map(|s| s.strip_prefix("--disable-features="))
            .collect();
        assert_eq!(features.len(), 1, "one --disable-features: {BROWSER_ARGS}");
        for f in [
            "msWebOOUI",
            "msPdfOOUI",
            "msSmartScreenProtection",
            "NetworkTimeServiceQuerying",
        ] {
            assert!(features[0].split(',').any(|x| x == f), "{f} off in {BROWSER_ARGS}");
        }
        assert_eq!(switches.len(), 4, "the four switches and nothing else: {BROWSER_ARGS}");
    }
}
