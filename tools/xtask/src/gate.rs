// SPDX-License-Identifier: MPL-2.0

//! The gate (the usage's section of that name): `validate` and its tiers, the machine's one heavy-gate `slot`,
//! `pre-commit`'s checks (validate's) and `fmt`; with them `check-scopes`, which holds every scoped check's tables and
//! validate's coverage tables to the tree (validate runs it, and it reads validate's tables), nextest's filters as it
//! reads them (`filters`), and what the gate runs before a step (`preflight`) and over the web files (`prettier`).

pub(crate) mod filters;
pub(crate) mod fmt;
pub(crate) mod prettier;
pub(crate) mod scopes;
pub(crate) mod slot;
pub(crate) mod validate;
