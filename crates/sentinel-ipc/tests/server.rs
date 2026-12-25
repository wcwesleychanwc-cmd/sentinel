//! Startup of the hook server: leftover files and contract validation. Synthetic data only.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use sentinel_ipc::server::{bind, load_active_contract};
use serde_json::{Value, json};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sst-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn paths(&self) -> (PathBuf, PathBuf) {
        (self.0.join("s"), self.0.join("t"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn refused(socket: &Path, token: &Path) -> String {
    match bind(socket, token) {
        Ok(_) => panic!("bind must refuse"),
        Err(e) => e,
    }
}

#[test]
fn leftovers_of_a_dead_instance_are_replaced() {
    let dir = Dir::new("stale");
    let (socket, token) = dir.paths();
    // What a killed process leaves: a socket nobody listens on, and the token file.
    drop(UnixListener::bind(&socket).unwrap());
    fs::write(&token, "a".repeat(64)).unwrap();
    let bound = bind(&socket, &token).unwrap();
    assert_eq!(fs::read_to_string(&token).unwrap(), bound.token);
    drop(bound);
    assert!(!socket.exists() && !token.exists());
    // A token file alone.
    fs::write(&token, "b".repeat(64)).unwrap();
    assert!(bind(&socket, &token).is_ok());
}

#[test]
fn a_running_instance_keeps_its_files() {
    let dir = Dir::new("live");
    let (socket, token) = dir.paths();
    let first = bind(&socket, &token).unwrap();
    assert!(refused(&socket, &token).contains("already running"));
    assert_eq!(fs::read_to_string(&token).unwrap(), first.token);
    drop(first);
    // A listener that holds no lock, such as an older build, is found by connecting.
    let listener = UnixListener::bind(&socket).unwrap();
    fs::write(&token, "live").unwrap();
    assert!(refused(&socket, &token).contains("already running"));
    assert_eq!(fs::read_to_string(&token).unwrap(), "live");
    assert!(socket.exists());
    drop(listener);
}

#[test]
fn anything_else_at_either_path_is_refused_and_left_alone() {
    let dir = Dir::new("other");
    let (socket, token) = dir.paths();
    let victim = dir.0.join("victim");
    fs::write(&victim, "keep").unwrap();

    fs::write(&socket, "keep").unwrap();
    assert!(refused(&socket, &token).contains("did not create"));
    assert_eq!(fs::read_to_string(&socket).unwrap(), "keep");
    assert!(!token.exists());
    fs::remove_file(&socket).unwrap();

    // A symlink, even to a stale socket.
    let elsewhere = dir.0.join("old");
    drop(UnixListener::bind(&elsewhere).unwrap());
    symlink(&elsewhere, &socket).unwrap();
    assert!(refused(&socket, &token).contains("did not create"));
    assert!(elsewhere.exists() && fs::symlink_metadata(&socket).is_ok());
    fs::remove_file(&socket).unwrap();

    symlink(&victim, &token).unwrap();
    assert!(refused(&socket, &token).contains("did not create"));
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
    assert!(fs::symlink_metadata(&token).is_ok());
    fs::remove_file(&token).unwrap();

    // Too long to be a token. The stale socket beside it stays too: nothing is removed on refusal.
    drop(UnixListener::bind(&socket).unwrap());
    fs::write(&token, "n".repeat(65)).unwrap();
    assert!(refused(&socket, &token).contains("did not create"));
    assert!(socket.exists() && token.exists());
}

fn contract() -> Value {
    let text = include_str!("../../../integrations/claude-code/live/contract.example.json");
    serde_json::from_str(&text.replace("/WORKSPACE", "/ws/synthetic")).unwrap()
}

fn load(dir: &Dir, contract: &str) -> Result<(), String> {
    let path = dir.0.join("contract.json");
    fs::write(&path, contract).unwrap();
    load_active_contract(&path).map(drop)
}

#[test]
fn only_a_valid_active_contract_loads_and_the_error_names_the_fields() {
    let dir = Dir::new("contract");
    // Positive control: the example contract we ship.
    load(&dir, &contract().to_string()).unwrap();

    let mut bad = contract();
    bad["agentId"] = json!("agent-one");
    bad["rules"][1]["resource"] = json!("relative/SYNTHETIC-MARKER");
    let err = load(&dir, &bad.to_string()).unwrap_err();
    assert!(err.contains("agentId: must be"), "{err}");
    assert!(
        err.contains("rules[1].resource: must be an absolute path"),
        "{err}"
    );
    assert!(!err.contains("SYNTHETIC-MARKER") && !err.contains("agent-one"));

    let mut many = contract();
    many["rules"] = json!(vec![bad["rules"][1].clone(); 12]);
    let err = load(&dir, &many.to_string()).unwrap_err();
    assert!(err.contains("and 2 more"), "{err}");

    // A file that is not a contract is not quoted back.
    let err = load(&dir, r#"{ "id": 1, "apiKey": "SYNTHETIC-MARKER" }"#).unwrap_err();
    assert!(
        err.contains("line 1") && !err.contains("SYNTHETIC"),
        "{err}"
    );
    let err = load(&dir, r#""SYNTHETIC-MARKER""#).unwrap_err();
    assert!(!err.contains("SYNTHETIC"), "{err}");
}

/// Two instances starting at once: the one without the lock removes nothing, even before there is a
/// listener to find by connecting.
#[test]
fn an_instance_that_is_still_starting_is_not_disturbed() {
    let dir = Dir::new("race");
    let (socket, token) = dir.paths();
    let other = fs::File::create(dir.0.join("s.lock")).unwrap();
    other.try_lock().unwrap();
    fs::write(&token, "c".repeat(64)).unwrap();
    assert!(refused(&socket, &token).contains("already running"));
    assert!(token.exists());
    drop(other);
    assert!(bind(&socket, &token).is_ok());
}
