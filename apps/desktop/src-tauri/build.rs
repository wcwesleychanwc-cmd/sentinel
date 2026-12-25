use tauri_build::{AppManifest, Attributes};

fn main() {
    // The embedded frontend must exist for `cargo check`. `apps/desktop/dist` is gitignored, so create an
    // empty one when the frontend has not been built; the window is then blank, never mock data.
    let _ = std::fs::create_dir_all("../dist");
    // Only the app's own commands get permissions; see capabilities/default.json.
    let commands = &[
        "choose_folder",
        "get_app_status",
        "list_approvals",
        "resolve_approval",
        "get_audit_history",
        "export_evidence_report",
        "list_contracts",
        "revoke_permissions",
        "list_agents",
        "validate_contract",
        "create_contract",
        "calculate_permission_diff",
        "generate_proposed_contract",
        "configure_local_model",
        "get_local_model_status",
        "list_ai_accounts",
        "configure_cloud_model",
        "get_cloud_model_status",
        "clear_cloud_key",
        "run_safety_drill",
        "tighten_contract",
        "get_outside_content_lock",
        "clear_outside_content_lock",
        "get_rule_usage",
        "get_workspace",
        "set_workspace",
        "list_sessions",
        "start_session",
        "stop_session",
        "subscribe_events",
        "unsubscribe_events",
    ];
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(commands)))
        .expect("tauri build failed");
}
