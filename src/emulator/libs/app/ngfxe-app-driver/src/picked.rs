// SPDX-License-Identifier: MPL-2.0

//! What a person is told once a file is picked for the phone's camera or microphone: one plain sentence, the same on
//! both hosts, naming the file by its name alone (the web's import, the desktop's dialog).

use ngfxe_app_proto::protocol::ImportFor;

/// The note for the file `picked` (its name, or a path with `/` or `\`) for `purpose`. The camera takes a picture at
/// once; the microphone's sound file waits for the phone's next start, as its restart card says. `None` for any other
/// purpose.
#[must_use]
pub(crate) fn note(purpose: ImportFor, picked: &str) -> Option<String> {
    let name = picked.rsplit(['/', '\\']).next().unwrap_or(picked);
    match purpose {
        ImportFor::Camera => Some(format!("The camera sees {name}.")),
        ImportFor::Mic => Some(format!("The microphone will hear {name}.")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_file_is_named_in_a_plain_sentence_on_either_host() {
        // the desktop's dialog gives a path, the web's import the picked file's name: one sentence for both
        for picked in [
            "D:/t/pictures/quarters.png",
            r"C:\Users\me\quarters.png",
            "quarters.png",
        ] {
            assert_eq!(
                note(ImportFor::Camera, picked).as_deref(),
                Some("The camera sees quarters.png.")
            );
        }
        assert_eq!(
            note(ImportFor::Mic, "/home/me/voice.wav").as_deref(),
            Some("The microphone will hear voice.wav.")
        );
        assert_eq!(note(ImportFor::Snapshot, "a.snap"), None);
        assert_eq!(note(ImportFor::Images, "a.fls"), None);
    }
}
