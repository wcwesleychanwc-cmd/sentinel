//! SEC-08 (threats T13, T22): revocation applies to the next request, with `reasonCode: revoked`.
//!
//! Intentionally empty. `revoke_permissions` (P5-D1-02) and its SEC-08 tests live in the
//! revoke-in-app PR (#63 and its follow-up); this suite adds them there. Until they merge, SEC-08
//! is not covered by this crate. `sec01_deny_by_default.rs` only checks that a contract already
//! marked `revoked` denies.
