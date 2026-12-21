//! Thin Tauri shell for SENTINEL. It hosts the hook server and exposes the backend commands to the
//! webview. Simulated session; nothing here enforces or protects anything.

mod contracts;
mod startup;
mod state;

pub use startup::*;
pub use state::{AUDIT_FILE, AppState, AuditStore, EVIDENCE_DIR, HISTORY_LIMIT, envelope};

use std::sync::Arc;

use sentinel_types::{
    Agent, AiAccountStatus, AppStatus, ApprovalRequest, ErrorEnvelope, EvidenceReport,
    GetAuditHistoryResponse, LocalModelStatus, PermissionGraph, RevokePermissionsResponse,
    SecurityContract, ValidateContractResponse,
};
use serde_json::Value;
use tauri::{Manager, RunEvent};

#[tauri::command]
fn get_app_status(state: tauri::State<'_, Arc<AppState>>) -> AppStatus {
    state.get_app_status()
}

#[tauri::command]
fn list_approvals(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<Vec<ApprovalRequest>, ErrorEnvelope> {
    state.list_approvals(request)
}

#[tauri::command]
fn resolve_approval(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<ApprovalRequest, ErrorEnvelope> {
    state.resolve_approval(request)
}

#[tauri::command]
fn get_audit_history(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<GetAuditHistoryResponse, ErrorEnvelope> {
    state.get_audit_history(request)
}

#[tauri::command]
fn export_evidence_report(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<EvidenceReport, ErrorEnvelope> {
    state.export_evidence_report(request)
}

#[tauri::command]
fn list_contracts(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<Vec<SecurityContract>, ErrorEnvelope> {
    state.list_contracts(request)
}

#[tauri::command]
fn revoke_permissions(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<RevokePermissionsResponse, ErrorEnvelope> {
    state.revoke_permissions(request)
}

/// Runs `f` on a blocking thread: sync commands run on the main thread, and these wait on the network.
async fn off_main<T: Send + 'static>(
    state: &Arc<AppState>,
    f: impl FnOnce(&AppState) -> Result<T, ErrorEnvelope> + Send + 'static,
) -> Result<T, ErrorEnvelope> {
    let state = Arc::clone(state);
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .unwrap_or_else(|_| Err(state::internal()))
}

#[tauri::command]
fn list_agents(state: tauri::State<'_, Arc<AppState>>) -> Result<Vec<Agent>, ErrorEnvelope> {
    state.list_agents()
}

#[tauri::command]
fn validate_contract(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<ValidateContractResponse, ErrorEnvelope> {
    state.validate_contract(request)
}

#[tauri::command]
fn create_contract(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<SecurityContract, ErrorEnvelope> {
    state.create_contract(request)
}

#[tauri::command]
fn calculate_permission_diff(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<PermissionGraph, ErrorEnvelope> {
    state.calculate_permission_diff(request)
}

#[tauri::command]
async fn generate_proposed_contract(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<SecurityContract, ErrorEnvelope> {
    off_main(&state, move |s| s.generate_proposed_contract(request)).await
}

#[tauri::command]
async fn configure_local_model(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<LocalModelStatus, ErrorEnvelope> {
    off_main(&state, move |s| s.configure_local_model(request)).await
}

#[tauri::command]
async fn get_local_model_status(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<LocalModelStatus, ErrorEnvelope> {
    off_main(&state, AppState::get_local_model_status).await
}

#[tauri::command]
async fn list_ai_accounts(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<AiAccountStatus>, ErrorEnvelope> {
    off_main(&state, AppState::list_ai_accounts).await
}

/// `SENTINEL_DATA_DIR` if set (tests, demos), else the OS app data directory. Never inside the repository.
fn data_dir(app: &tauri::App) -> Option<std::path::PathBuf> {
    std::env::var_os("SENTINEL_DATA_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| app.path().app_data_dir().ok())
}

pub fn run() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_app_status,
            list_approvals,
            resolve_approval,
            get_audit_history,
            export_evidence_report,
            list_contracts,
            revoke_permissions,
            list_agents,
            validate_contract,
            create_contract,
            calculate_permission_diff,
            generate_proposed_contract,
            configure_local_model,
            get_local_model_status,
            list_ai_accounts
        ])
        .build(tauri::generate_context!())
        .expect("failed to build the SENTINEL desktop app");
    let (state, mut server) = match data_dir(&app) {
        Some(dir) => start_from_env(&dir),
        None => {
            eprintln!("sentinel-desktop: hook server not started: no app data directory");
            (AppState::new(None), None)
        }
    };
    app.manage(Arc::new(state));
    app.run(move |_, event| {
        // Dropping the handle removes the socket and token file. A killed process leaves them behind.
        if matches!(event, RunEvent::Exit) {
            server.take(); // the handle drops here; on non-Unix it is a unit struct, so no drop() (clippy::drop_non_drop)
        }
    });
}
