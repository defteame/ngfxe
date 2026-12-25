// SPDX-License-Identifier: MPL-2.0

//! **What a service message holds**: the address of a page, and the text a phone shows for it. The operator's push
//! server sends it (`ngfxe-vnet`'s `ota::service`); the command line and the apps check it with the same rules before
//! they give it to the network, the apps' page by its twin of them.

/// The most octets of the address and the text together: four short messages with what goes around them. A phone keeps
/// a longer one as badly as a long text ([`crate::sms::PARTS_MAX`]).
pub const SERVICE_MAX: usize = 480;

/// Why a service message is not sent ([`service`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum NoService {
    /// The address is not a page's: it starts with neither `http://` nor `https://`, names no host, or holds a
    /// character an address can't (a space, a control character, one outside ASCII).
    Address,
    /// The address and the text take more than [`SERVICE_MAX`] octets.
    Long,
}

/// Whether the network can send a service message with the page `url` and `text`.
///
/// # Errors
///
/// [`NoService`]: why not.
pub fn service(url: &str, text: &str) -> Result<(), NoService> {
    let host = ["http://", "https://"].iter().find_map(|s| url.strip_prefix(s));
    if !host.is_some_and(|h| h.starts_with(|c: char| c.is_ascii_alphanumeric()))
        || !url.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(NoService::Address);
    }
    if url.len().saturating_add(text.len()) > SERVICE_MAX {
        return Err(NoService::Long);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    #[test]
    fn a_page_s_address_and_a_text_within_four_messages() {
        assert_eq!(service("http://wap.operator/", "News of the day"), Ok(()));
        assert_eq!(service("https://example.com/a?b=c#d", ""), Ok(()));
        assert_eq!(service("http://10.64.0.1/", "Новини"), Ok(()), "the text in any script");
        for bad in [
            "",
            "wap.operator",
            "http://",
            "https:///x",
            "ftp://example.com/",
            "http://a b/",
            "http://пошта/",
            "http://a/\n",
        ] {
            assert_eq!(service(bad, "x"), Err(NoService::Address), "{bad:?}");
        }
        let url = "http://a/";
        let text = |n: usize| "x".repeat(n) as String;
        assert_eq!(service(url, &text(SERVICE_MAX - url.len())), Ok(()));
        assert_eq!(service(url, &text(SERVICE_MAX - url.len() + 1)), Err(NoService::Long));
    }
}
