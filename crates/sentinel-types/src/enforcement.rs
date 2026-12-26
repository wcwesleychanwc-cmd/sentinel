use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{EnforcementStatus, Platform, Provenance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CapabilityName {
    ActionAuthorization,
    FileAccessControl,
    NetworkEgressControl,
    ProcessIsolation,
    EnvSecretScrubbing,
    ApprovalGate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct Capability {
    pub name: CapabilityName,
    pub status: EnforcementStatus,
    pub verified: bool,
    /// Required when `verified` is true.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub evidence_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct EnforcementCapabilities {
    pub platform: Platform,
    pub capabilities: Vec<Capability>,
    pub provenance: Provenance,
}

// `Deserialize` goes through these unvalidated mirrors so the rules below hold for every value
// read from the wire (INTERFACES.md, EnforcementCapabilities). It is written by hand because
// `#[serde(try_from)]` makes ts-rs emit a warning.

macro_rules! validated_deserialize {
    ($ty:ident, $raw:ident) => {
        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                $raw::deserialize(d)?
                    .try_into()
                    .map_err(serde::de::Error::custom)
            }
        }
    };
}
validated_deserialize!(Capability, CapabilityRaw);
validated_deserialize!(EnforcementCapabilities, EnforcementCapabilitiesRaw);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CapabilityRaw {
    name: CapabilityName,
    status: EnforcementStatus,
    verified: bool,
    #[serde(default)]
    evidence_ref: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

/// `verified: true` requires a non-empty `evidenceRef`.
impl TryFrom<CapabilityRaw> for Capability {
    type Error = String;

    fn try_from(r: CapabilityRaw) -> Result<Self, String> {
        let has_evidence = r
            .evidence_ref
            .as_deref()
            .is_some_and(|e| !e.trim().is_empty());
        if r.verified && !has_evidence {
            return Err(format!(
                "capability {:?} is verified without evidenceRef",
                r.name
            ));
        }
        Ok(Self {
            name: r.name,
            status: r.status,
            verified: r.verified,
            evidence_ref: r.evidence_ref,
            notes: r.notes,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnforcementCapabilitiesRaw {
    platform: Platform,
    capabilities: Vec<Capability>,
    provenance: Provenance,
}

/// Mock or simulated data never reports `enforced` or `verified: true` (SEC-09).
impl TryFrom<EnforcementCapabilitiesRaw> for EnforcementCapabilities {
    type Error = String;

    fn try_from(r: EnforcementCapabilitiesRaw) -> Result<Self, String> {
        if r.provenance != Provenance::Real
            && let Some(c) = r
                .capabilities
                .iter()
                .find(|c| c.verified || c.status == EnforcementStatus::Enforced)
        {
            return Err(format!(
                "{:?} data cannot report capability {:?} as enforced or verified",
                r.provenance, c.name
            ));
        }
        Ok(Self {
            platform: r.platform,
            capabilities: r.capabilities,
            provenance: r.provenance,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn caps(prov: &str, cap: serde_json::Value) -> Result<EnforcementCapabilities, String> {
        serde_json::from_value(
            json!({"platform": "macos", "provenance": prov, "capabilities": [cap]}),
        )
        .map_err(|e| e.to_string())
    }

    fn cap(status: &str, verified: bool, evidence: Option<&str>) -> serde_json::Value {
        let mut v = json!({"name": "approval_gate", "status": status, "verified": verified});
        if let Some(e) = evidence {
            v["evidenceRef"] = json!(e);
        }
        v
    }

    #[test]
    fn verified_requires_evidence_ref() {
        assert!(caps("real", cap("advisory", true, None)).is_err());
        assert!(caps("real", cap("advisory", true, Some(""))).is_err());
        assert!(caps("real", cap("advisory", true, Some("  "))).is_err());
        assert!(caps("real", cap("enforced", true, Some("tests/x"))).is_ok());
    }

    #[test]
    fn unverified_needs_no_evidence_ref() {
        assert!(caps("real", cap("advisory", false, None)).is_ok());
        assert!(caps("real", cap("enforced", false, None)).is_ok());
    }

    #[test]
    fn mock_and_simulated_cannot_be_verified_or_enforced() {
        for prov in ["mock", "simulated"] {
            for c in [
                cap("enforced", true, None),
                cap("enforced", true, Some("mock://e")),
                cap("advisory", true, Some("mock://e")),
                cap("enforced", false, None),
            ] {
                assert!(caps(prov, c.clone()).is_err(), "{prov} {c}");
            }
            assert!(caps(prov, cap("advisory", false, None)).is_ok());
            assert!(caps(prov, cap("unsupported", false, None)).is_ok());
        }
    }

    #[test]
    fn capability_alone_is_validated_and_unknown_fields_still_rejected() {
        let bad = json!({"name": "approval_gate", "status": "advisory", "verified": true});
        assert!(serde_json::from_value::<Capability>(bad).is_err());
        let extra =
            json!({"name": "approval_gate", "status": "advisory", "verified": false, "x": 1});
        assert!(serde_json::from_value::<Capability>(extra).is_err());
    }

    #[test]
    fn valid_value_round_trips() {
        let v = caps("real", cap("enforced", true, Some("tests/x"))).unwrap();
        let back: EnforcementCapabilities =
            serde_json::from_value(serde_json::to_value(&v).unwrap()).unwrap();
        assert_eq!(v, back);
    }
}
