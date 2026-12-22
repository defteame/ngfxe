// SPDX-License-Identifier: MPL-2.0

//! The pre-built images natively: the shell's (`ngfxe_app_shell::native::premade`: the registry `NGFXE_IMAGE_SERVER`
//! names, else the launcher's registries in `registries.toml`, their lists loaded and merged and each image downloaded
//! into the first die cache on their own threads) answering the protocol's `catalog`, `fetch_image` and `cancel_image`
//! as the web's worker does: the offer in the web's rows, each download's progress and end as `image` events, the
//! library listed again once a die is installed. The host keeps the registries itself (`Capability::ImageServer`): an
//! empty `catalog` server lists its own, another is added to them (unless the environment names one), and a `change`
//! changes the list.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ngfxe_app_model::recent::path_same;
use ngfxe_app_proto::premade::{ImageTransfer, RegistryChange};
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::native::premade::{GivesWay, Premade, Settings, Transfer};

use super::Core;
use super::kept_images::KeptImages;

/// How often a download's progress is told the page, at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);

/// The pre-built images and what the page was told of them.
pub(in crate::native) struct Images {
    /// The shell's pre-built images.
    pub(in crate::native) premade: Premade,
    /// Keeps an image for the phones whose snapshots need it before it goes.
    pub(super) kept: Arc<KeptImages>,
    /// An offer was asked for and is loading: it is sent once loaded.
    asked: bool,
    /// Each download as last told, and when.
    told: BTreeMap<String, (Transfer, Instant)>,
}

impl Images {
    /// Over the shell's pre-built images, whose downloads ask `kept` before an image gives way.
    pub(in crate::native) fn new(mut premade: Premade, kept: Arc<KeptImages>) -> Images {
        premade.set_guard(Arc::clone(&kept) as Arc<dyn GivesWay>);
        Images {
            premade,
            kept,
            asked: false,
            told: BTreeMap::new(),
        }
    }
}

impl Core {
    /// The library's key of a die the caches hold, when the launcher lists it.
    pub(super) fn key_of_die(&self, die: &Path) -> Option<String> {
        let d = die.display().to_string();
        self.found
            .images
            .iter()
            .map(|i| i.path.display().to_string())
            .find(|p| path_same(p, &d, self.windows))
    }

    /// The offer as the protocol carries it: a row whose die the cache holds names the library's row, by the launcher's
    /// key once its scan listed the die, else by the die's path (the launcher's key for a cache's die), so an offer
    /// asked right after a download, before the scan lists it, does not offer *Download* again.
    fn image_offer_now(&self) -> Event {
        Event::ImageOffer(Box::new(self.images.premade.protocol_offer(&|p| {
            Some(self.key_of_die(p).unwrap_or_else(|| p.display().to_string()))
        })))
    }

    /// `Command::ImageOffer`: the host's registries, or one more added; ngfxe's on or off, the banner's close and a
    /// change of the list kept where given; the offer sent once loaded (at once when all are off: nothing is asked).
    pub(super) fn image_offer(
        &mut self,
        server: &str,
        enabled: Option<bool>,
        banner: Option<bool>,
        change: Option<&RegistryChange>,
    ) {
        let (now, fixed) = self.images.premade.server();
        let new_server = (!server.is_empty() && server.trim() != now && !fixed).then_some(server);
        if new_server.is_some() || enabled.is_some() || banner.is_some() || change.is_some() {
            self.images.premade.settle(Settings {
                enabled,
                server: new_server,
                banner,
                change,
            });
        } else {
            self.images.premade.reload();
        }
        self.images.asked = true;
        self.premade_changed();
    }

    /// `Command::FetchImage`: the download started (or why not, at once).
    pub(super) fn fetch_image(&mut self, id: &str, replace: bool) {
        if self.images.premade.image(id).is_none() {
            self.post(&Event::Image {
                id: id.to_owned(),
                transfer: ImageTransfer::Failed {
                    why: format!("{id} is not in the registry last listed"),
                },
            });
            return;
        }
        if self.images.premade.cache().is_none() {
            self.post(&Event::Image {
                id: id.to_owned(),
                transfer: ImageTransfer::Failed {
                    why: format!("there is no folder on {} to keep flash images in", self.host.device),
                },
            });
            return;
        }
        self.images.told.remove(id);
        self.images.premade.download(id, replace);
        self.premade_changed();
    }

    /// The pre-built images' state changed (their notifier): the offer asked for sent once loaded, each download's
    /// progress (at most every [`PROGRESS_EVERY`]) and end; an installed die listed.
    pub(super) fn premade_changed(&mut self) {
        if self.images.asked && !self.images.premade.loading() {
            self.images.asked = false;
            let c = self.image_offer_now();
            self.post(&c);
        }
        let mut installed = false;
        for (id, t) in self.images.premade.transfers() {
            let last = self.images.told.get(&id);
            if last.is_some_and(|(l, _)| *l == t) {
                continue;
            }
            if t.running() && last.is_some_and(|(l, at)| l.running() && at.elapsed() < PROGRESS_EVERY) {
                continue;
            }
            let transfer = match &t {
                Transfer::Running { done, total, resumed } => ImageTransfer::Running {
                    done: *done,
                    total: *total,
                    resumed: *resumed,
                },
                Transfer::Done => {
                    installed = true;
                    // where it came from, beside it (*Firmware images* says it is pre-built)
                    if let Some(dir) = self
                        .images
                        .premade
                        .die_of(&id)
                        .and_then(|d| d.parent().map(Path::to_path_buf))
                    {
                        let server = self
                            .images
                            .premade
                            .origin_of(&id)
                            .unwrap_or_else(|| self.images.premade.server().0);
                        let _ = ngfxe_app_shell::native::folders::write_atomic(
                            &dir.join(ngfxe_app_model::store::layout::ORIGIN_FILE),
                            format!("ready-made {server}\n").as_bytes(),
                        );
                    }
                    // the row its die is: the launcher lists a cache's die by its path
                    let key = self
                        .images
                        .premade
                        .die_of(&id)
                        .map(|d| self.key_of_die(&d).unwrap_or_else(|| d.display().to_string()))
                        .unwrap_or_default();
                    ImageTransfer::Done { key }
                }
                Transfer::Failed { why } => ImageTransfer::Failed { why: why.clone() },
                Transfer::Cancelled => ImageTransfer::Cancelled,
            };
            self.images.told.insert(id.clone(), (t, Instant::now()));
            self.post(&Event::Image { id, transfer });
        }
        if installed && self.images.premade.take_installed() {
            self.start_scan();
            self.library();
        }
    }
}
