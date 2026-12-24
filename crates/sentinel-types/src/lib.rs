//! Wire types for the SENTINEL frontend/backend contract (INTERFACES.md).
//!
//! shortcut: IDs and timestamps are plain strings. Prefixed-ULID and RFC 3339 format validation belongs to the backend (P2), upgrade then.

mod action;
mod agent;
mod ai_account;
mod app;
mod approval;
mod cloud_model;
mod common;
mod contract;
mod enforcement;
mod event;
mod evidence;
mod graph;
mod local_model;
mod operations;
mod safety;
mod session;

pub use action::*;
pub use agent::*;
pub use ai_account::*;
pub use app::*;
pub use approval::*;
pub use cloud_model::*;
pub use common::*;
pub use contract::*;
pub use enforcement::*;
pub use event::*;
pub use evidence::*;
pub use graph::*;
pub use local_model::*;
pub use operations::*;
pub use safety::*;
pub use session::*;

/// Version of the INTERFACES.md contract these types implement.
pub const SCHEMA_VERSION: &str = "0.5.0";
