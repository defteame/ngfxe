// SPDX-License-Identifier: MPL-2.0

//! What ships (the usage's section of that name), and what ships it: the web build itself (`web`, its modules and
//! pages) and the HTML app's (`web-app`), the desktop programs (`desktop`), the Android app (`android`), the npm workspace (`npm`) and the
//! notices (`notices`); the gateway's image (`gateway`, with the local stack it is tried in), the app's rendering and
//! staging (`app`), `deploy`, `release` (with how a hosted app answers for its modules, `answers`) and `affected`; the pre-built images (`images`, with their hosted library)
//! and the registry (`registry`); and the DSP translator's browser harness (`xlat-web`). Named apart from the `web`
//! command, whose files are `web.rs` and `web/` here: a path that names the web build names those alone.

pub(crate) mod affected;
pub(crate) mod android;
pub(crate) mod answers;
pub(crate) mod app;
pub(crate) mod counts;
pub(crate) mod deploy;
pub(crate) mod desktop;
pub(crate) mod gateway;
pub(crate) mod http_trial;
pub(crate) mod images;
pub(crate) mod images_hosted;
pub(crate) mod local_stack;
pub(crate) mod notices;
pub(crate) mod npm;
pub(crate) mod registry;
pub(crate) mod release;
pub(crate) mod web;
pub(crate) mod web_app;
pub(crate) mod xlat_web;
