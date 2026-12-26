use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{Platform, Provenance};
use crate::enforcement::EnforcementCapabilities;
use crate::local_model::LocalModelStatus;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct AppStatus {
    pub schema_version: String,
    pub backend_version: String,
    pub platform: Platform,
    pub enforcement: EnforcementCapabilities,
    pub local_model: LocalModelStatus,
    pub provenance: Provenance,
}
