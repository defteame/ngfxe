// SPDX-License-Identifier: MPL-2.0

//! What lies beside a die in this browser's storage (the SIM card's contents, the 6230's NAND), read for a phone's
//! start: each from beside the die it starts from (a kept phone's `upp.sim` and `upp.nand`, a die cache's `final.nand`,
//! a replay's `start.sim`), by the session's rule (`ngfxe_emu_session::open::media`), and written beside the replay
//! folder's copy of the die where the session opens from that copy, so its log names files that stay. The running phone
//! keeps them with its kept die (the driver's `crate::kept`).

use ngfxe_app_model::command::Notice;
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::inputs::InputError;
use ngfxe_emu_session::open::media::{SIM, beside, card, media_beside};

use crate::kept::CARD_UNREAD;
use ngfxe_app_shell::web::store::Store;

/// What lies beside the die of the session `so` opens, into `inputs` (which holds its image): each read from beside
/// `from`, the die the phone starts from, and written beside the image the session opens where that is a copy of `from`.
/// One not in storage is given as missing: the session starts with a new SIM card, and lays a medium erased and says so.
/// `held`: files of the folder that are newer in its journal (`super::scan::settle`), each by its path in storage.
pub(super) async fn read_beside(
    store: &Store,
    so: &SessionOptions,
    from: &str,
    held: &[(String, Vec<u8>)],
    inputs: &mut SessionInputs,
) {
    if !matches!(so.media.image, Some(ImageSource::Flash(_))) {
        return;
    }
    for (slot, at) in media_beside(so, inputs) {
        let own = slot.0.rsplit_once('.').map_or(slot.0.as_str(), |(_, s)| s);
        let src = beside(from, own);
        let newer = held.iter().find(|(p, _)| *p == src).map(|(_, b)| b.clone());
        let kept = match newer {
            Some(b) => Ok(Some(b)),
            None => read_again(store, &src).await,
        };
        let read = match kept {
            Ok(Some(b)) => {
                if src != at {
                    let _ = store.write(&at, &b).await;
                }
                Ok(b)
            }
            Ok(None) => Err(InputError::missing(BlobKind::Image, &src)),
            // there, and not to be read: the session does not start over it
            Err(_) => Err(InputError::cannot_open(BlobKind::Image, &src)),
        };
        inputs.media.push((slot, read));
    }
}

/// How often a file that is there and does not read is tried again, 200 ms apart.
const TRIES: u32 = 6;

/// `path` read, tried again for a moment where it is there and does not read; `None` only where the storage says there is
/// no such file.
async fn read_again(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    let mut tries = 1;
    loop {
        let r = match store.missing(path).await {
            Ok(true) => return Ok(None),
            Ok(false) => store.read(path).await,
            Err(e) => Err(e),
        };
        match r {
            Ok(Some(b)) => return Ok(Some(b)),
            Ok(None) if tries >= TRIES => return Err(format!("{path}: there, and not to be read")),
            Err(e) if tries >= TRIES => return Err(e),
            _ => {}
        }
        tries += 1;
        super::sleep_ms(200).await;
    }
}

/// The card's file beside the kept die `die` made sure of before a start, as the desktop's core does: nothing to say, or
/// that it held no card and was moved aside.
///
/// # Errors
/// What the start is refused with: it is there and does not read, or does not move.
pub(super) async fn card_ready(store: &Store, die: &str) -> Result<Option<Notice>, String> {
    let at = beside(die, SIM);
    let refused = |e: String| {
        web_sys::console::info_1(&format!("the SIM card's file not read: {e}").into());
        CARD_UNREAD.to_owned()
    };
    match read_again(store, &at).await.map_err(refused)? {
        None => return Ok(None),
        Some(b) if card(&b).is_ok() => return Ok(None),
        Some(_) => {}
    }
    let mut n = 1;
    while !store.missing(&crate::kept::card_aside(&at, n)).await.map_err(refused)? {
        n += 1;
    }
    let free = crate::kept::card_aside(&at, n);
    store.rename(&at, &free).await.map_err(refused)?;
    let name = ngfxe_app_model::store::layout::name_of(&free);
    Ok(Some(crate::kept::card_is_new(name)))
}

/// Forgets what is kept beside a phone's die (`die`, its folder's `upp.nor`: `upp.sim`, the 6230's `upp.nand`, by
/// `ngfxe_app_model::folder::beside_die`) with the die at its Reset, as the desktop's folder does, so the phone starts
/// again from its image's.
pub(super) async fn forget_beside(store: &Store, die: &str) {
    let Some((dir, _)) = die.rsplit_once('/') else { return };
    for (name, folder) in store.list(dir).await.unwrap_or_default() {
        if !folder && ngfxe_app_model::folder::beside_die(&name) {
            let _ = store.remove(&format!("{dir}/{name}")).await;
        }
    }
}
