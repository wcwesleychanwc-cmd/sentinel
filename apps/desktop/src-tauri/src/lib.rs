//! Thin Tauri shell for SENTINEL. It hosts the hook server and exposes the approval commands to the
//! webview. Simulated session; nothing here enforces or protects anything.

mod startup;
mod state;

pub use startup::*;
pub use state::{AppState, HISTORY_LIMIT, envelope};

use sentinel_types::{AppStatus, ApprovalRequest, ErrorEnvelope};
use serde_json::Value;
use tauri::RunEvent;

#[tauri::command]
fn get_app_status(state: tauri::State<'_, AppState>) -> AppStatus {
    state.get_app_status()
}

#[tauri::command]
fn list_approvals(
    state: tauri::State<'_, AppState>,
    request: Value,
) -> Result<Vec<ApprovalRequest>, ErrorEnvelope> {
    state.list_approvals(request)
}

#[tauri::command]
fn resolve_approval(
    state: tauri::State<'_, AppState>,
    request: Value,
) -> Result<ApprovalRequest, ErrorEnvelope> {
    state.resolve_approval(request)
}

pub fn run() {
    let (state, server) = start_from_env();
    let mut server = server;
    let app = tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_app_status,
            list_approvals,
            resolve_approval
        ])
        .build(tauri::generate_context!())
        .expect("failed to build the SENTINEL desktop app");
    app.run(move |_, event| {
        // Dropping the handle removes the socket and token file. A killed process leaves them behind.
        if matches!(event, RunEvent::Exit) {
            server.take(); // the handle drops here; on non-Unix it is a unit struct, so no drop() (clippy::drop_non_drop)
        }
    });
}
