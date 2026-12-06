// SPDX-License-Identifier: MPL-2.0

//! A file's carriage on the page's protocol: a `data:` URL (RFC 2397) with its octets in Base64 (RFC 4648 §4,
//! `ngfxe-bytes`' reader and printer), as a page's `FileReader` makes it. A multimedia message's picture travels so
//! ([`crate::mms`]), as do an over-the-air suite's two files ([`crate::ota`]); errors name the file as the caller does.

use ngfxe_bytes::base64::{base64, unbase64};

/// `bytes` as a `data:` URL of the media type `content_type` names (its parameters after `;` dropped).
#[must_use]
pub fn encode(content_type: &str, bytes: &[u8]) -> String {
    let media = content_type.split(';').next().unwrap_or("").trim();
    format!("data:{media};base64,{}", base64(bytes))
}

/// A Base64 `data:` URL's media type (parameters dropped) and octets; `what` names the file in errors. Its size is
/// bounded before decoding to within a group of four letters: up to three octets past `max` pass here, so a caller that
/// holds the bound to the octet checks after ([`larger`]).
///
/// # Errors
///
/// It is not a Base64 `data:` URL, or it is over `max` octets.
pub fn decode(url: &str, what: &str, max: usize) -> Result<(String, Vec<u8>), String> {
    let rest = url
        .strip_prefix("data:")
        .ok_or_else(|| format!("the {what} is not a data: URL"))?;
    let (head, data) = rest
        .split_once(',')
        .ok_or_else(|| format!("the {what}'s data: URL has no data"))?;
    let media = head
        .strip_suffix(";base64")
        .ok_or_else(|| format!("the {what}'s data: URL is not base64"))?;
    if data.len() / 4 * 3 > max + 3 {
        return Err(larger(what, max));
    }
    let bytes = unbase64(data).ok_or_else(|| format!("the {what}'s data: URL is not base64"))?;
    Ok((String::from(media.split(';').next().unwrap_or(media)), bytes))
}

/// The refusal of a file past `max` octets, `what` naming it.
#[must_use]
pub fn larger(what: &str, max: usize) -> String {
    format!("the {what} is larger than {} KB", max / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_travels_as_a_data_url() {
        let bytes = [0xFF, 0xD8, 0xFF, 0xD9, 0x00];
        let u = encode("image/jpeg; q=1", &bytes);
        assert_eq!(u, "data:image/jpeg;base64,/9j/2QA=");
        assert_eq!(
            decode(&u, "picture", 1024),
            Ok((String::from("image/jpeg"), bytes.to_vec()))
        );
        assert_eq!(
            decode("data:image/png;name=a.png;base64,AA==", "picture", 1024),
            Ok((String::from("image/png"), vec![0]))
        );
    }

    #[test]
    fn the_refusals_name_the_file() {
        assert_eq!(
            decode("http://x/", "picture", 1024).unwrap_err(),
            "the picture is not a data: URL"
        );
        assert_eq!(
            decode("data:image/png", "picture", 1024).unwrap_err(),
            "the picture's data: URL has no data"
        );
        assert_eq!(
            decode("data:image/png,raw", "archive", 1024).unwrap_err(),
            "the archive's data: URL is not base64"
        );
        assert_eq!(
            decode("data:a/b;base64,**", "archive", 1024).unwrap_err(),
            "the archive's data: URL is not base64"
        );
        let big = encode("text/plain", &[b'a'; 4096]);
        assert_eq!(
            decode(&big, "descriptor", 2048).unwrap_err(),
            "the descriptor is larger than 2 KB"
        );
        // the bound before the decode is to within a group of four letters: 18 octets pass a bound of 16, which a
        // caller that holds it to the octet checks after
        let near = encode("text/plain", &[b'a'; 18]);
        assert_eq!(decode(&near, "descriptor", 16).map(|(_, b)| b.len()), Ok(18));
    }
}
