use tauri_build::{AppManifest, Attributes};

fn main() {
    // The embedded frontend must exist for `cargo check`. `apps/desktop/dist` is gitignored, so create an
    // empty one when the frontend has not been built; the window is then blank, never mock data.
    let _ = std::fs::create_dir_all("../dist");
    // Only the app's own commands get permissions; see capabilities/default.json.
    let commands = &[
        "get_app_status",
        "list_approvals",
        "resolve_approval",
        "get_audit_history",
        "export_evidence_report",
        "list_contracts",
        "revoke_permissions",
    ];
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(commands)))
        .expect("tauri build failed");
}
