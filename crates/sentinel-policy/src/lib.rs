//! Deterministic, deny-by-default policy evaluation for SENTINEL. Cedar is internal and never exposed to the UI.

/// Evaluator identity recorded in `PolicyDecision.evaluatorVersion`.
pub const EVALUATOR_VERSION: &str = concat!(
    "sentinel-policy/",
    env!("CARGO_PKG_VERSION"),
    "+cedar-4.16.0"
);
