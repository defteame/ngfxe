// SPDX-License-Identifier: MPL-2.0

//! A batch as a zip given out piece by piece ([`ZipOut`]): each file stored, dated as the phone dated it.

use ngfxe_zip::{DosTime, StreamWriter};

use crate::reader::time_text;
use ngfxe_fw_media::PhoneTime;

/// The archive being written.
#[derive(Debug)]
pub struct ZipOut(Option<StreamWriter>);

impl Default for ZipOut {
    fn default() -> ZipOut {
        ZipOut::new()
    }
}

/// `t` as a zip dates a file; the earliest date it has where the phone gave none, or one that is none.
#[must_use]
pub fn dos_time(t: Option<&PhoneTime>) -> DosTime {
    let Some(t) = t.filter(|t| time_text(t).is_some()) else {
        return DosTime::EARLIEST;
    };
    DosTime {
        time: u16::from(t.hour) << 11 | u16::from(t.minute) << 5 | u16::from(t.second / 2),
        date: t.year.saturating_sub(1980) << 9 | u16::from(t.month) << 5 | u16::from(t.day),
    }
}

impl ZipOut {
    /// An empty archive.
    #[must_use]
    pub fn new() -> ZipOut {
        ZipOut(Some(StreamWriter::new(true)))
    }

    /// The header of the file `path` of `bytes`: the caller gives it out, then the bytes.
    ///
    /// # Errors
    /// The archive would pass what a zip holds, in words.
    pub fn file(&mut self, path: &str, bytes: &[u8], time: Option<&PhoneTime>) -> Result<Vec<u8>, String> {
        self.0
            .as_mut()
            .ok_or("the archive is finished")?
            .file(path, bytes, dos_time(time))
            .map_err(|e| e.to_string())
    }

    /// The archive's last bytes.
    ///
    /// # Errors
    /// As [`ZipOut::file`]'s.
    pub fn finish(&mut self) -> Result<Vec<u8>, String> {
        self.0
            .take()
            .ok_or("the archive is finished")?
            .finish()
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_date_is_the_phones_and_the_earliest_where_it_has_none() {
        let t = PhoneTime {
            year: 2004,
            month: 12,
            day: 7,
            hour: 18,
            minute: 3,
            second: 9,
        };
        let d = dos_time(Some(&t));
        assert_eq!((d.date, d.time), (24 << 9 | 12 << 5 | 7, 18 << 11 | 3 << 5 | 4));
        let never = PhoneTime { year: 0, ..t };
        for t in [None, Some(&never), Some(&PhoneTime { month: 13, ..t })] {
            assert_eq!(dos_time(t), DosTime::EARLIEST);
        }
    }
}
