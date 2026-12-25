//! Thin Tauri shell for SENTINEL. It hosts the hook server and exposes the backend commands to the
//! webview. An environment start has a simulated session; `start_session` runs Claude Code.

mod contracts;
mod events;
mod launcher;
mod sessions;
mod startup;
mod state;

pub use events::Sink;
pub use launcher::run_session;
#[cfg(unix)]
pub use sentinel_ipc::server::Slot;
pub use sessions::{Host, SESSION_LIMIT};
/// What the hook server answers with. No server exists on this platform.
#[cfg(not(unix))]
pub type Slot = std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<sentinel_ipc::Authorizer>>>>;
pub use startup::*;
pub use state::{AUDIT_FILE, AppState, AuditStore, EVIDENCE_DIR, HISTORY_LIMIT, envelope};

use std::sync::Arc;

use sentinel_types::{
    Agent, AiAccountStatus, AppStatus, ApprovalRequest, CloudModelStatus, DrillReport,
    ErrorEnvelope, EventEnvelope, EvidenceReport, GetAuditHistoryResponse, LocalModelStatus,
    OutsideContentLock, PermissionGraph, ProtectedSession, RevokePermissionsResponse, RuleUsage,
    SecurityContract, TightenContractResponse, ValidateContractResponse, WorkspaceStatus,
};
use serde_json::Value;
use tauri::{Manager, RunEvent};

/// Native picker only suggests a path. set_workspace still validates it and
/// requires a separate action. No webview input is interpolated in the script.
#[tauri::command]
async fn choose_folder() -> Result<Option<String>, ErrorEnvelope> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(|| {
            let output = std::process::Command::new("/usr/bin/osascript")
                .env_clear()
                .args([
                    "-e",
                    r#"try
return POSIX path of (choose folder with prompt "Choose a project for Claude")
on error number -128
return ""
end try"#,
                ])
                .output()
                .map_err(|_| state::internal())?;
            if !output.status.success() {
                return Err(state::internal());
            }
            let path = String::from_utf8(output.stdout).map_err(|_| state::internal())?;
            let path = path.strip_suffix('\n').unwrap_or(&path);
            Ok((!path.is_empty()).then(|| path.strip_suffix('/').unwrap_or(path).to_owned()))
        })
        .await
        .map_err(|_| state::internal())?
    }
    #[cfg(not(target_os = "macos"))]
    Err(envelope(
        sentinel_types::ErrorCode::UnsupportedPlatform,
        "Paste a folder path on this platform.",
    ))
}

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
async fn get_audit_history(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<GetAuditHistoryResponse, ErrorEnvelope> {
    off_main(&state, move |s| s.get_audit_history(request)).await
}

#[tauri::command]
async fn export_evidence_report(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<EvidenceReport, ErrorEnvelope> {
    off_main(&state, move |s| s.export_evidence_report(request)).await
}

#[tauri::command]
fn list_contracts(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<Vec<SecurityContract>, ErrorEnvelope> {
    state.list_contracts(request)
}

#[tauri::command]
async fn revoke_permissions(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<RevokePermissionsResponse, ErrorEnvelope> {
    off_main(&state, move |s| s.revoke_permissions(request)).await
}

#[tauri::command]
async fn run_safety_drill(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<DrillReport, ErrorEnvelope> {
    off_main(&state, AppState::run_safety_drill).await
}

#[tauri::command]
async fn tighten_contract(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<TightenContractResponse, ErrorEnvelope> {
    off_main(&state, move |s| s.tighten_contract(request)).await
}

#[tauri::command]
fn get_outside_content_lock(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<OutsideContentLock, ErrorEnvelope> {
    state.get_outside_content_lock()
}

#[tauri::command]
async fn clear_outside_content_lock(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<OutsideContentLock, ErrorEnvelope> {
    off_main(&state, move |s| s.clear_outside_content_lock(request)).await
}

#[tauri::command]
async fn get_rule_usage(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<RuleUsage, ErrorEnvelope> {
    off_main(&state, move |s| s.get_rule_usage(request)).await
}

#[tauri::command]
fn get_workspace(state: tauri::State<'_, Arc<AppState>>) -> Result<WorkspaceStatus, ErrorEnvelope> {
    state.get_workspace()
}

#[tauri::command]
async fn set_workspace(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<WorkspaceStatus, ErrorEnvelope> {
    off_main(&state, move |s| s.set_workspace(request)).await
}

#[tauri::command]
async fn list_sessions(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<ProtectedSession>, ErrorEnvelope> {
    off_main(&state, AppState::list_sessions).await
}

#[tauri::command]
async fn start_session(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<ProtectedSession, ErrorEnvelope> {
    off_main(&state, move |s| s.start_session(request)).await
}

#[tauri::command]
async fn stop_session(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<ProtectedSession, ErrorEnvelope> {
    off_main(&state, move |s| s.stop_session(request)).await
}

#[tauri::command]
fn subscribe_events(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
    channel: tauri::ipc::Channel<EventEnvelope>,
) -> Result<u32, ErrorEnvelope> {
    state.subscribe_events(
        request,
        Box::new(move |e| channel.send(e.clone()).map_err(|_| ())),
    )
}

#[tauri::command]
fn unsubscribe_events(state: tauri::State<'_, Arc<AppState>>, id: u32) {
    state.unsubscribe_events(id);
}

/// Runs `f` on a blocking thread: sync commands run on the main thread, and these wait on the network
/// or the disk.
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
async fn create_contract(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<SecurityContract, ErrorEnvelope> {
    off_main(&state, move |s| s.create_contract(request)).await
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

#[tauri::command]
async fn configure_cloud_model(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<CloudModelStatus, ErrorEnvelope> {
    off_main(&state, move |s| s.configure_cloud_model(request)).await
}

#[tauri::command]
async fn get_cloud_model_status(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<CloudModelStatus>, ErrorEnvelope> {
    off_main(&state, AppState::get_cloud_model_status).await
}

#[tauri::command]
async fn clear_cloud_key(
    state: tauri::State<'_, Arc<AppState>>,
    request: Value,
) -> Result<CloudModelStatus, ErrorEnvelope> {
    off_main(&state, move |s| s.clear_cloud_key(request)).await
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
            choose_folder,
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
            list_ai_accounts,
            configure_cloud_model,
            get_cloud_model_status,
            clear_cloud_key,
            run_safety_drill,
            tighten_contract,
            get_outside_content_lock,
            clear_outside_content_lock,
            get_rule_usage,
            get_workspace,
            set_workspace,
            list_sessions,
            start_session,
            stop_session,
            subscribe_events,
            unsubscribe_events
        ])
        .build(tauri::generate_context!())
        .expect("failed to build the SENTINEL desktop app");
    let (state, mut server) = match data_dir(&app) {
        Some(dir) => start_from_env(&dir),
        None => {
            let reason = "The app data folder was not found. Set SENTINEL_DATA_DIR to a folder, then restart SENTINEL.";
            eprintln!("sentinel-desktop: hook server not started: {reason}");
            (
                AppState::new(None).with_startup_error(reason.to_owned()),
                None,
            )
        }
    };
    let state = Arc::new(state);
    app.manage(Arc::clone(&state));
    app.run(move |_, event| {
        // Dropping the handle removes the socket and token file. A killed process leaves them behind;
        // the next start replaces them.
        if matches!(event, RunEvent::Exit) {
            state.shutdown();
            server.take(); // the handle drops here; on non-Unix it is a unit struct, so no drop() (clippy::drop_non_drop)
        }
    });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// Tauri rejects a registered command that has no permission, and only at run time.
    #[test]
    fn every_registered_command_is_permitted() {
        let between = |text: &'static str, start: &str, end: &str| {
            let rest = text.split_once(start).unwrap().1;
            rest.split_once(end).unwrap().0
        };
        let names = |list: &str| -> BTreeSet<String> {
            list.split(',')
                .map(|name| name.trim().trim_matches('"').replace('-', "_"))
                .filter(|name| !name.is_empty())
                .collect()
        };
        let handlers = names(between(include_str!("lib.rs"), "generate_handler![", "]"));
        let manifest = names(between(include_str!("../build.rs"), "commands = &[", "]"));
        let allowed = names(between(
            include_str!("../capabilities/default.json"),
            "\"permissions\": [",
            "]",
        ));
        assert!(handlers.contains("choose_folder"));
        assert_eq!(handlers, manifest);
        let expected: BTreeSet<_> = handlers.iter().map(|n| format!("allow_{n}")).collect();
        assert_eq!(allowed, expected);
    }
}
