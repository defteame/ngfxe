// SPDX-License-Identifier: MPL-2.0

//! WebView2's startup switches (the window's `additional_browser_args`), the same as the firmware studio's
//! (`shell::webview`, held equal by a test). They turn off the web view's own background traffic, so the program makes
//! no network request it does not make itself; the page reaches only its own origin and the IPC (its content security
//! policy). Measured with WebView2 157, 75 s at Home: with wry's switches alone the web view called Microsoft's
//! configuration service, the component updater and the network error reports; with these, none. Windows' own WPAD
//! lookup remains.
//!
//! - `--disable-background-networking`: the browser's background requests (the configuration and experiments service,
//!   and the network error reports it turns on).
//! - `--disable-component-update`: component updates (revocation, certificate-transparency and tracking-prevention
//!   lists stay at the runtime's own; the page loads nothing over HTTPS that would use them).
//! - `NetworkTimeServiceQuerying` among the features off: the network time service (never seen queried; off as in the
//!   test browsers).
//!
//! Tauri's `additional_browser_args` replaces wry's default rather than adding to it, so wry's own switches are repeated
//! here: the features it turns off (`msWebOOUI`, `msPdfOOUI`: the mini menu over a selection or a PDF;
//! `msSmartScreenProtection`: SmartScreen's check of each page) in one `--disable-features` (the browser keeps only the
//! last), and the autoplay policy, so the page's sound starts without a gesture.
//!
//! The WebView2 runtime updates itself (Microsoft Edge Update); these switches do not affect it.

/// The switches, for `WebviewWindowBuilder::additional_browser_args`.
pub(crate) const BROWSER_ARGS: &str = concat!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,NetworkTimeServiceQuerying",
    " --autoplay-policy=no-user-gesture-required",
    " --disable-background-networking",
    " --disable-component-update",
);

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::BROWSER_ARGS;

    /// The value a source gives `BROWSER_ARGS`: its `concat!`'s string literals joined.
    fn value_in(source: &str) -> String {
        let start = source
            .find("const BROWSER_ARGS: &str = concat!(")
            .expect("BROWSER_ARGS in the source");
        let rest = &source[start..];
        let end = rest.find(");").expect("the end of its concat!");
        rest[..end].split('"').skip(1).step_by(2).collect()
    }

    #[test]
    fn the_background_calls_are_off_and_wrys_own_switches_said_again() {
        let switches: Vec<&str> = BROWSER_ARGS.split(' ').collect();
        assert!(
            switches.iter().all(|s| s.starts_with("--")),
            "one space between switches: {BROWSER_ARGS}"
        );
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
        assert_eq!(
            features.len(),
            1,
            "one --disable-features: the browser keeps only the last of several"
        );
        let off: Vec<&str> = features[0].split(',').collect();
        // wry's three, and the network time service
        for f in [
            "msWebOOUI",
            "msPdfOOUI",
            "msSmartScreenProtection",
            "NetworkTimeServiceQuerying",
        ] {
            assert!(off.contains(&f), "{f} off in {BROWSER_ARGS}");
        }
        assert_eq!(switches.len(), 4, "the four switches and nothing else: {BROWSER_ARGS}");
    }

    #[test]
    fn the_firmware_studios_web_view_starts_with_the_same_switches() {
        // the reader, checked on this module's own value first
        assert_eq!(value_in(include_str!("webview.rs")), BROWSER_ARGS);
        let studio = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../firmware-tools/apps/ngfxe-fw-studio/src/shell/webview.rs");
        let text = std::fs::read_to_string(&studio).unwrap_or_else(|e| panic!("{}: {e}", studio.display()));
        assert_eq!(
            value_in(&text),
            BROWSER_ARGS,
            "the studio's switches ({})",
            studio.display()
        );
    }
}
