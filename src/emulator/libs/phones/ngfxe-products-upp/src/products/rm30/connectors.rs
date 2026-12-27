// SPDX-License-Identifier: MPL-2.0

//! The 6020's connectors ([`CONNECTORS_RM30`]): the UEMEK boards' three ([`crate::shared::connectors`]), without a
//! cover's contacts.

use ngfxe_desc::Connector;

use crate::shared::connectors::{CHARGER_JACK, POP_PORT_UEMEK, SIM};

/// The 6020's: the jack, [`POP_PORT_UEMEK`] and the SIM holder.
pub static CONNECTORS_RM30: [Connector; 3] = [CHARGER_JACK, POP_PORT_UEMEK, SIM];
