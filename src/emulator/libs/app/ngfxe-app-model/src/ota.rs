// SPDX-License-Identifier: MPL-2.0

//! A Java app offered over the air as the apps report it: what *Java app over the air…* sends and answers, and its two
//! files' carriage on the page's protocol as `data:` URLs ([`crate::data_url`]). A page shows the core's text as given;
//! its dialog takes where the app appears ([`APPEARS_AT`], [`APPEARS`]) from the generated protocol. The offers the phone was left with are kept in its folder and offered again at each start
//! (`folder::OTA_DIR`).
//!
//! The emulated operator's server offers the suite (`ngfxe-ipnet`'s `apps`): the operator's home page lists it, and the
//! phone's own browser fetches it and its own installer takes it, as a phone took one from its operator in 2004
//! \[C:run, 3.17: the 5140\]. It needs the operator network with GPRS and the operator's internet; when they are off
//! the answer says where to turn them on (its Configuration).
//!
//! Limits \[C:run, 3.17\]: a cover's application installed this way (GPS 1.0.28) opens and reports its cover
//! disconnected, since the phone still refuses it the cover's features; and a signed suite is checked against the
//! phone's date, which the answer says in the phone's own words.

use crate::command::Notice;

/// A descriptor's octets at most: the operator's server's bound (`ngfxe-ipnet`'s `apps::JAD_MAX`, which this layer does
/// not reach; `tests/tests/operator_bounds.rs` holds the two equal).
pub const JAD_MAX: usize = 16 * 1024;

/// An archive's octets at most: the operator's server's bound (`ngfxe-ipnet`'s `apps::JAR_MAX`; held equal like
/// [`JAD_MAX`]).
pub const JAR_MAX: usize = 300 * 1024;

/// The answer when the phone's network has no internet for it (a suite offered over the air needs the operator network
/// with GPRS; the option takes effect at restart).
pub const NO_INTERNET: &str = "Nothing was offered: turn on Emulate operator network (Configuration › Network and \
                               internet), then restart the phone.";

/// Whether the suite goes to the operator's server, or the answer that it does not.
///
/// # Errors
///
/// [`NO_INTERNET`] where the phone's network has no internet for it.
pub fn offer(internet: bool) -> Result<(), Notice> {
    if internet {
        Ok(())
    } else {
        Err(Notice::error(NO_INTERNET))
    }
}

/// Where an offered app appears, said before it is offered, with the way the phone's menus name to the operator's home
/// page put for `{home}` ([`appears`]; the build's catalogue fact, the face's `browser_home`). The page's dialog says it
/// as `OTA_APPEARS_AT`.
pub const APPEARS_AT: &str = "The app appears on the operator's home page: on the phone, save the internet settings, \
                              then open {home}.";

/// [`APPEARS_AT`] for a phone whose way to the home page is not known (`OTA_APPEARS`).
pub const APPEARS: &str = "The app appears on the operator's home page: on the phone, save the internet settings, then \
                           open the browser's home page.";

/// Where an offered app appears on a phone whose menus reach the operator's home page by `home` (`Services › Home`), or
/// by a way not known: one sentence.
#[must_use]
pub fn appears(home: Option<&str>) -> String {
    home.map_or_else(|| APPEARS.to_owned(), |h| APPEARS_AT.replace("{home}", h))
}

/// What the network made of the suite (the session's answer): where it is offered, the way the phone's menus reach it
/// (`home`, as [`appears`]) and how the phone takes it, or why it was not offered.
#[must_use]
pub fn answered(offered: Result<&str, &str>, home: Option<&str>) -> Notice {
    match offered {
        // the phone downloads it and installs it itself
        Ok(url) => Notice::info(format!(
            "Offered at {url}: after Send internet settings, save them on the phone, open {} and follow the suite's \
             link. If the phone says \"Certificate invalid according to phone's date\", set its date within the \
             certificate's years.",
            home.unwrap_or("the browser's home page")
        )),
        Err(why) => Notice::error(format!("The suite was not offered: {why}")),
    }
}

/// A file's octets from its `data:` URL ([`crate::data_url::decode`]), held to `max` octets exactly; `what` names it in
/// errors.
///
/// # Errors
///
/// It is not a base64 `data:` URL, or it is over `max` octets.
pub fn from_data_url(url: &str, what: &str, max: usize) -> Result<Vec<u8>, String> {
    let (_, bytes) = crate::data_url::decode(url, what, max)?;
    if bytes.len() > max {
        return Err(crate::data_url::larger(what, max));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_say_what_is_true() {
        let n = offer(false).unwrap_err();
        assert!(n.error && n.text == NO_INTERNET);
        assert!(n.text.contains("Configuration") && n.text.contains("restart the phone") && !n.text.contains("--net"));
        assert!(offer(true).is_ok());
        let n = answered(Ok("http://apps.operator/GPS.jad"), Some("Services › Home"));
        assert!(!n.error && n.text.contains("http://apps.operator/GPS.jad"));
        assert!(n.text.contains("open Services › Home and follow"));
        let any = answered(Ok("http://apps.operator/GPS.jad"), None);
        assert!(any.text.contains("open the browser's home page and follow"));
        // the phone's own words for its date, the answer's last sentence
        assert!(n.text.contains("Certificate invalid according to phone's date"));
        assert!(n.text.ends_with("set its date within the certificate's years."));
        assert!(
            n.text.starts_with("Offered at http://apps.operator/GPS.jad: ")
                && n.text.contains("Send internet settings")
        );
        let n = answered(Err("GPS: its archive is not a JAR (a ZIP file)"), Some("Web › Home"));
        assert!(n.error && n.text.ends_with("its archive is not a JAR (a ZIP file)"));
    }

    /// Where the app appears is one plain sentence naming the menus' way, or the browser's home page where the way is
    /// not known.
    #[test]
    fn where_the_app_appears_is_one_sentence() {
        let at = appears(Some("Services › Home"));
        assert_eq!(
            at,
            "The app appears on the operator's home page: on the phone, save the internet settings, then open \
             Services › Home."
        );
        for s in [at, appears(None)] {
            assert_eq!(s.matches(". ").count(), 0, "{s}");
            assert!(s.ends_with('.') && !s.contains('{'), "{s}");
        }
        assert!(appears(None).ends_with("open the browser's home page."));
    }

    #[test]
    fn a_file_travels_as_a_data_url() {
        let bytes = b"PK\x03\x04";
        let u = crate::data_url::encode("application/java-archive", bytes);
        assert_eq!(from_data_url(&u, "archive", JAR_MAX).unwrap(), bytes);
        assert!(from_data_url("http://x/", "archive", JAR_MAX).is_err());
        assert!(from_data_url("data:text/plain,raw", "descriptor", JAD_MAX).is_err());
        let big = crate::data_url::encode("text/plain", &[b'a'; 40]);
        assert!(from_data_url(&big, "descriptor", 16).unwrap_err().contains("larger"));
        // past the bound by fewer octets than a group of four letters holds: refused here, to the octet
        let near = crate::data_url::encode("text/plain", &[b'a'; 17]);
        assert_eq!(
            from_data_url(&near, "descriptor", 16).unwrap_err(),
            "the descriptor is larger than 0 KB"
        );
    }
}
