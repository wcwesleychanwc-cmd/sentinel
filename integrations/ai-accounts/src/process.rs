//! Finding and running the provider tools.

#[cfg(unix)]
pub use unix::find_program;
#[cfg(unix)]
pub(crate) use unix::{draft, state};
#[cfg(not(unix))]
pub(crate) use unsupported::{draft, state};

// shortcut: Unix only. Windows needs job objects to kill the whole process tree.
#[cfg(not(unix))]
mod unsupported {
    use std::time::Duration;

    use sentinel_types::{
        AiAccountState, ErrorCode, ErrorEnvelope, GenerateProposedContractRequest,
    };

    use crate::{Account, error};

    pub(crate) fn state(_: &Account, _: Option<&str>) -> AiAccountState {
        AiAccountState::Error
    }

    pub(crate) fn draft(
        _: &Account,
        _: &GenerateProposedContractRequest,
        _: &str,
        _: Duration,
    ) -> Result<String, ErrorEnvelope> {
        Err(error(
            ErrorCode::UnsupportedPlatform,
            "AI accounts are not supported on this platform yet",
        ))
    }
}

#[cfg(unix)]
mod unix {
    use std::ffi::{OsStr, OsString};
    use std::fs::{self, DirBuilder, File};
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{self, TryRecvError};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use sentinel_ollama::{SYSTEM_PROMPT, proposal_schema, strict_schema, user_message};
    use sentinel_types::{
        AiAccountProvider, AiAccountState, ErrorCode, ErrorEnvelope,
        GenerateProposedContractRequest,
    };
    use serde::Deserialize;
    use serde_json::{Value, json};

    use crate::{Account, error};

    const MAX_OUTPUT: usize = 256 * 1024;

    /// The only variables a tool inherits. `PATH` is rebuilt. No API key is ever passed, so the
    /// signed-in account is used and no key is billed.
    // shortcut: no custom CA variables, add them if someone behind an inspecting proxy needs them.
    const ENV: [&str; 15] = [
        "HOME",
        "USER",
        "LOGNAME",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "no_proxy",
        // Where each tool keeps its own settings and sign-in, when the user moved it.
        "CLAUDE_CONFIG_DIR",
        "CODEX_HOME",
    ];

    /// Codex features that give the model a tool or pull in the user's setup.
    const CODEX_DISABLED: [&str; 18] = [
        "shell_tool",
        "unified_exec",
        "code_mode_host",
        "apps",
        "plugins",
        "hooks",
        "multi_agent",
        "multi_agent_v2",
        "browser_use",
        "browser_use_external",
        "in_app_browser",
        "computer_use",
        "image_generation",
        "view_image",
        "goals",
        "sleep_tool",
        "tool_suggest",
        "workspace_dependencies",
    ];

    const CODEX_CONFIG: [&str; 11] = [
        "web_search=\"disabled\"",
        "approval_policy=\"never\"",
        "agents.enabled=false",
        "tools.update_plan.enabled=false",
        "tools.experimental_request_user_input.enabled=false",
        "project_doc_max_bytes=0",
        "skills.include_instructions=false",
        "include_apps_instructions=false",
        "include_permissions_instructions=false",
        "include_collaboration_mode_instructions=false",
        "include_environment_context=false",
    ];

    /// Antigravity has no flag that turns tools off, so every permission action is denied. These
    /// replace the user's keys for this run only.
    fn antigravity_settings() -> Value {
        json!({
            "toolPermission": "strict",
            "permissions": {
                "allow": [],
                "ask": [],
                "deny": [
                    "read_file(*)", "write_file(*)", "read_url(*)", "execute_url(*)",
                    "download_url(*)", "command(*)", "unsandboxed(*)", "mcp(*)",
                ],
            },
            "allowNonWorkspaceAccess": false,
            "enableTerminalSandbox": true,
            "agentMode": "plan",
        })
    }

    /// macOS limits around `agy`, because its own headless mode may read files outside the working
    /// folder: no file contents from the home folder, other users, other disks or the workspace,
    /// except where the tool itself is installed and signs in. The last matching rule wins.
    // shortcut: macOS only and untested against the real `agy`. On Linux only its settings apply.
    #[cfg(target_os = "macos")]
    const CONFINE: &str = r#"(version 1)
(allow default)
(deny file-read-data (subpath (param "HOME")) (subpath "/Users") (subpath "/Volumes") (subpath (param "WORKSPACE")))
(allow file-read-data (subpath (param "GEMINI")) (subpath (param "LOCAL")) (subpath (param "KEYCHAINS")) (literal (param "PROGRAM")))"#;

    /// `binary` started inside `CONFINE`. Without `HOME` nothing can be confined, so nothing runs.
    #[cfg(target_os = "macos")]
    fn confined(binary: &Path, home: Option<&Path>, workspace: Option<&str>) -> Option<Command> {
        let resolve = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
        let home = resolve(home?);
        // A path that holds nothing, for the status check made before a folder is chosen.
        let workspace = workspace.map_or_else(|| "/var/empty".into(), |w| resolve(Path::new(w)));
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command.args(["-p", CONFINE]);
        for (name, path) in [
            ("HOME", home.clone()),
            ("WORKSPACE", workspace),
            ("GEMINI", home.join(".gemini")),
            ("LOCAL", home.join(".local")),
            ("KEYCHAINS", home.join("Library/Keychains")),
            ("PROGRAM", resolve(binary)),
        ] {
            let mut define = OsString::from(format!("{name}="));
            define.push(path);
            command.arg("-D").arg(define);
        }
        command.arg(binary);
        Some(command)
    }

    #[cfg(not(target_os = "macos"))]
    fn confined(binary: &Path, _: Option<&Path>, _: Option<&str>) -> Option<Command> {
        Some(Command::new(binary))
    }

    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }

    #[derive(Debug, PartialEq)]
    enum Failure {
        Start,
        Timeout,
        TooLarge,
    }

    pub(crate) fn state(account: &Account, workspace: Option<&str>) -> AiAccountState {
        let Some(binary) = binary(account, workspace) else {
            return AiAccountState::NotInstalled;
        };
        let Ok(dir) = TempDir::new() else {
            return AiAccountState::Error;
        };
        let Some(mut command) = command(account.provider, &binary, &dir.0, workspace) else {
            return AiAccountState::Error;
        };
        if account.provider == AiAccountProvider::Antigravity {
            command.args(["login", "--status"]);
            // Only the exit code is read. The output may name the account.
            return match run(command, Vec::new(), account.status_timeout, false) {
                Ok((exit, _)) if exit.code() == Some(0) => AiAccountState::Ready,
                Ok((exit, _)) if exit.code() == Some(1) => AiAccountState::SignedOut,
                _ => AiAccountState::Error,
            };
        }
        let claude = account.provider == AiAccountProvider::ClaudeCode;
        if claude {
            command.args(["--setting-sources", "", "auth", "status"]);
        } else {
            command.args(["login", "status"]);
        }
        // Codex prints its answer on stderr, Claude on stdout.
        let Ok((exit, out)) = run(command, Vec::new(), account.status_timeout, !claude) else {
            return AiAccountState::Error;
        };
        if claude {
            // Only `loggedIn` is read. The rest of the answer names the account.
            #[derive(Deserialize)]
            struct Auth {
                #[serde(rename = "loggedIn")]
                logged_in: bool,
            }
            match serde_json::from_slice::<Auth>(&out) {
                Ok(Auth { logged_in: false }) => AiAccountState::SignedOut,
                Ok(_) if exit.success() => AiAccountState::Ready,
                _ => AiAccountState::Error,
            }
        } else {
            let text = String::from_utf8_lossy(&out);
            if exit.success() && text.contains("Logged in using ChatGPT") {
                AiAccountState::Ready
            } else if exit.success() || text.contains("Not logged in") {
                // Success without ChatGPT means an API key sign-in, which would bill the key.
                AiAccountState::SignedOut
            } else {
                AiAccountState::Error
            }
        }
    }

    /// Runs one draft in an empty temporary directory and returns the model's proposal text.
    pub(crate) fn draft(
        account: &Account,
        req: &GenerateProposedContractRequest,
        workspace_root: &str,
        timeout: Duration,
    ) -> Result<String, ErrorEnvelope> {
        let binary = binary(account, Some(workspace_root)).ok_or_else(failed)?;
        let dir = TempDir::new().map_err(|_| failed())?;
        let mut command =
            command(account.provider, &binary, &dir.0, Some(workspace_root)).ok_or_else(failed)?;
        let prompt = user_message(workspace_root, &req.intent).into_bytes();
        match account.provider {
            AiAccountProvider::ClaudeCode => {
                command.args([
                    "-p",
                    "--safe-mode",
                    "--setting-sources",
                    "",
                    "--tools",
                    "",
                    "--strict-mcp-config",
                    "--disable-slash-commands",
                    "--no-session-persistence",
                    "--system-prompt",
                    SYSTEM_PROMPT,
                    "--json-schema",
                    &proposal_schema().to_string(),
                    "--output-format",
                    "json",
                ]);
                let (exit, out) = run(command, prompt, timeout, false).map_err(run_error)?;
                if !exit.success() {
                    return Err(failed());
                }
                claude_answer(&out).ok_or_else(failed)
            }
            AiAccountProvider::Codex => {
                let schema = dir.0.join("schema.json");
                let system = dir.0.join("system.txt");
                let answer = dir.0.join("answer.json");
                fs::write(&schema, strict_schema().to_string()).map_err(|_| failed())?;
                fs::write(&system, SYSTEM_PROMPT).map_err(|_| failed())?;
                command.args([
                    "exec",
                    "--ephemeral",
                    "--ignore-user-config",
                    "--ignore-rules",
                    "--skip-git-repo-check",
                    "-s",
                    "read-only",
                ]);
                for feature in CODEX_DISABLED {
                    command.args(["--disable", feature]);
                }
                for config in CODEX_CONFIG {
                    command.args(["-c", config]);
                }
                // A JSON string is also a TOML string.
                let system = Value::from(system.to_string_lossy().into_owned());
                command.args(["-c", &format!("model_instructions_file={system}")]);
                command.arg("--output-schema").arg(&schema);
                command.arg("-o").arg(&answer).arg("-");
                let (exit, _) = run(command, prompt, timeout, false).map_err(run_error)?;
                if !exit.success() {
                    return Err(failed());
                }
                let mut text = Vec::new();
                File::open(&answer)
                    .and_then(|file| file.take(MAX_OUTPUT as u64 + 1).read_to_end(&mut text))
                    .map_err(|_| failed())?;
                if text.len() > MAX_OUTPUT {
                    return Err(run_error(Failure::TooLarge));
                }
                String::from_utf8(text).map_err(|_| failed())
            }
            AiAccountProvider::Antigravity => {
                // Stream input keeps the prompt off the command line, where other users could read
                // it in the process list. There is no system prompt flag, so both go in the message.
                let message = format!(
                    "{SYSTEM_PROMPT}\n\n{}",
                    user_message(workspace_root, &req.intent)
                );
                let mut input =
                    json!({"event": "user", "message": {"content": message}}).to_string();
                input.push('\n');
                command.args([
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--json-schema",
                    &proposal_schema().to_string(),
                    "--settings",
                    &antigravity_settings().to_string(),
                    "--sandbox",
                    "--mode",
                    "plan",
                    "--disable-slash-commands",
                ]);
                let (exit, out) =
                    run(command, input.into_bytes(), timeout, false).map_err(run_error)?;
                if !exit.success() {
                    return Err(failed());
                }
                antigravity_answer(&out).ok_or_else(failed)
            }
        }
    }

    /// The result object, or the last element of an array of messages.
    fn claude_answer(out: &[u8]) -> Option<String> {
        let mut value: Value = serde_json::from_slice(out).ok()?;
        if let Value::Array(items) = &mut value {
            value = items.pop()?;
        }
        if value.get("is_error")?.as_bool()? {
            return None;
        }
        let answer = value.get("structured_output")?;
        answer.is_object().then(|| answer.to_string())
    }

    /// The last `result` event of a stream, only when it says `SUCCESS`.
    fn antigravity_answer(out: &[u8]) -> Option<String> {
        let event = out
            .split(|byte| *byte == b'\n')
            .rev()
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|event| event["event"] == "result")?;
        let result = &event["result"];
        if result["status"] != "SUCCESS" {
            return None;
        }
        let answer = result.get("structured_output")?;
        answer.is_object().then(|| answer.to_string())
    }

    fn binary(account: &Account, workspace: Option<&str>) -> Option<PathBuf> {
        if let Some(path) = &account.binary {
            return executable(path).then(|| path.clone());
        }
        let name = match account.provider {
            AiAccountProvider::ClaudeCode => "claude",
            AiAccountProvider::Codex => "codex",
            AiAccountProvider::Antigravity => "agy",
        };
        find(name, &search_dirs(workspace), workspace.map(Path::new))
    }

    /// An installed program by name, never one inside the workspace (the agent can write there).
    pub fn find_program(name: &str, workspace: &Path) -> Option<PathBuf> {
        let dirs = search_dirs(workspace.to_str());
        find(name, &dirs, Some(workspace))
    }

    fn search_dirs(workspace: Option<&str>) -> Vec<PathBuf> {
        dirs_from(
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("HOME").as_deref(),
            std::env::current_dir().ok().as_deref(),
            workspace.map(Path::new),
        )
    }

    /// `PATH`, then the usual install folders (apps opened from Finder have a short `PATH`).
    /// Only absolute folders that resolve, never the current one or one inside the workspace.
    /// Folders are returned resolved, so a symlink cannot lead into the workspace.
    fn dirs_from(
        path: Option<&OsStr>,
        home: Option<&OsStr>,
        cwd: Option<&Path>,
        workspace: Option<&Path>,
    ) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = path
            .map(|p| std::env::split_paths(p).collect())
            .unwrap_or_default();
        dirs.extend(home.map(|h| Path::new(h).join(".local/bin")));
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        let resolve = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
        let (cwd, root) = (cwd.map(resolve), workspace.map(resolve));
        dirs.into_iter()
            .filter(|dir| dir.is_absolute())
            .filter_map(|dir| dir.canonicalize().ok())
            .filter(|dir| {
                Some(dir) != cwd.as_ref()
                    && !root.as_ref().is_some_and(|root| dir.starts_with(root))
                    // One ':' would make `join_paths` fail for the whole PATH.
                    && !dir.as_os_str().as_encoded_bytes().contains(&b':')
            })
            .collect()
    }

    /// The first executable called `name`. A link that leads into the workspace is refused, since
    /// the agent can write there.
    fn find(name: &str, dirs: &[PathBuf], workspace: Option<&Path>) -> Option<PathBuf> {
        let root = workspace.map(|w| w.canonicalize().unwrap_or_else(|_| w.to_owned()));
        dirs.iter().map(|dir| dir.join(name)).find(|path| {
            executable(path)
                && path
                    .canonicalize()
                    .is_ok_and(|real| !root.as_ref().is_some_and(|root| real.starts_with(root)))
        })
    }

    fn executable(path: &Path) -> bool {
        path.is_absolute()
            && fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    fn child_env(
        vars: impl Iterator<Item = (OsString, OsString)>,
    ) -> impl Iterator<Item = (OsString, OsString)> {
        vars.filter(|(name, _)| ENV.iter().any(|allowed| name == allowed))
    }

    fn command(
        provider: AiAccountProvider,
        binary: &Path,
        cwd: &Path,
        workspace: Option<&str>,
    ) -> Option<Command> {
        let mut dirs = search_dirs(workspace);
        // An npm install is a script that needs `node`, usually next to it.
        dirs.extend(binary.parent().map(Path::to_owned));
        dirs.extend(["/usr/bin", "/bin"].map(PathBuf::from));
        let mut command = if provider == AiAccountProvider::Antigravity {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            confined(binary, home.as_deref(), workspace)?
        } else {
            Command::new(binary)
        };
        command
            .env_clear()
            .envs(child_env(std::env::vars_os()))
            .env("PATH", std::env::join_paths(dirs).unwrap_or_default())
            .current_dir(cwd)
            .process_group(0);
        Some(command)
    }

    /// Runs a tool with `input` on stdin and returns its exit status and one output stream. Its
    /// process group (not a helper that left it) is killed on timeout, on too much output and after
    /// the tool exits.
    fn run(
        mut command: Command,
        input: Vec<u8>,
        timeout: Duration,
        stderr: bool,
    ) -> Result<(ExitStatus, Vec<u8>), Failure> {
        let deadline = Instant::now() + timeout;
        command.stdin(Stdio::piped());
        command.stdout(if stderr {
            Stdio::null()
        } else {
            Stdio::piped()
        });
        command.stderr(if stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut group = Group {
            child: command.spawn().map_err(|_| Failure::Start)?,
            reaped: false,
        };
        let child = &mut group.child;
        let output: Box<dyn Read + Send> = if stderr {
            Box::new(child.stderr.take().ok_or(Failure::Start)?)
        } else {
            Box::new(child.stdout.take().ok_or(Failure::Start)?)
        };
        let mut stdin = child.stdin.take().ok_or(Failure::Start)?;
        // Threads, so a full pipe in either direction cannot block the timeout.
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
        let (send, receive) = mpsc::channel();
        // Sent in pieces, so what was read is usable even if the pipe never closes.
        thread::spawn(move || {
            let mut output = output.take(MAX_OUTPUT as u64 + 1);
            let mut piece = [0; 8192];
            loop {
                match output.read(&mut piece) {
                    Ok(0) => break,
                    Ok(n) => {
                        if send.send(Ok(piece[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => {
                        let _ = send.send(Err(e));
                        break;
                    }
                }
            }
        });

        let mut bytes = Vec::new();
        let mut exit = None;
        let mut grace = deadline;
        loop {
            let closed = loop {
                match receive.try_recv() {
                    Ok(piece) => bytes.extend(piece.map_err(|_| Failure::Start)?),
                    Err(TryRecvError::Empty) => break false,
                    Err(TryRecvError::Disconnected) => break true,
                }
            };
            if bytes.len() > MAX_OUTPUT {
                return Err(Failure::TooLarge);
            }
            if exit.is_none() {
                exit = group.try_wait().map_err(|_| Failure::Start)?;
                if exit.is_some() {
                    grace = Instant::now() + Duration::from_secs(1);
                }
            }
            match exit {
                // After the grace period a detached helper still holds the pipe: use what was read.
                Some(status) if closed || Instant::now() >= grace => return Ok((status, bytes)),
                None if Instant::now() >= deadline => return Err(Failure::Timeout),
                _ => thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    /// A child that leads its own process group. Dropping it kills the group and reaps the child.
    struct Group {
        child: Child,
        reaped: bool,
    }

    impl Group {
        /// Reaping frees the pid unless group members still hold it as their group id, so the
        /// group is signalled at once here and never again.
        fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
            let status = self.child.try_wait()?;
            if status.is_some() {
                self.kill();
                self.reaped = true;
            }
            Ok(status)
        }

        fn kill(&self) {
            if let Ok(pid) = i32::try_from(self.child.id())
                && pid > 1
            {
                // SAFETY: `kill` takes two integers. A negative pid names the group we created.
                unsafe { kill(-pid, 9) };
            }
        }
    }

    impl Drop for Group {
        fn drop(&mut self) {
            if !self.reaped {
                self.kill();
                let _ = self.child.wait();
            }
        }
    }

    /// A new private directory, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> std::io::Result<Self> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let path = std::env::temp_dir().join(format!(
                "sentinel-ai-{}-{nanos}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            DirBuilder::new().mode(0o700).create(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run_error(failure: Failure) -> ErrorEnvelope {
        match failure {
            Failure::TooLarge => error(ErrorCode::ContractInvalid, "the AI answer is too large"),
            Failure::Timeout => error(ErrorCode::Internal, "the AI tool took too long"),
            Failure::Start => failed(),
        }
    }

    fn failed() -> ErrorEnvelope {
        error(ErrorCode::Internal, "the AI tool failed")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn child_env_drops_keys_and_sentinel_values() {
            let vars = [
                "HOME",
                "HTTPS_PROXY",
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_BASE_URL",
                "OPENAI_API_KEY",
                "CODEX_API_KEY",
                "SENTINEL_HOOK_SECRET",
                "PATH",
            ]
            .map(|name| (OsString::from(name), OsString::from("synthetic")));
            let kept: Vec<_> = child_env(vars.into_iter()).map(|(name, _)| name).collect();
            assert_eq!(kept, ["HOME", "HTTPS_PROXY"]);
        }

        #[cfg(target_os = "macos")]
        #[test]
        fn confined_tools_cannot_read_the_home_folder_or_the_workspace() {
            let temp = TempDir::new().unwrap();
            let base = temp.0.canonicalize().unwrap();
            let (home, workspace) = (base.join("home"), base.join("ws"));
            for dir in [&home.join(".gemini"), &workspace] {
                fs::create_dir_all(dir).unwrap();
            }
            for file in [
                home.join("secret"),
                workspace.join("code"),
                home.join(".gemini/own"),
            ] {
                fs::write(file, "synthetic").unwrap();
            }
            let cat = |path: PathBuf| {
                confined(Path::new("/bin/cat"), Some(&home), workspace.to_str())
                    .unwrap()
                    .arg(path)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            };
            assert!(cat(home.join(".gemini/own")));
            assert!(!cat(home.join("secret")));
            assert!(!cat(workspace.join("code")));
        }

        #[test]
        fn search_skips_relative_current_and_workspace_folders() {
            let temp = TempDir::new().unwrap();
            let base = temp.0.canonicalize().unwrap();
            for dir in ["real/ws/bin", "cwd", "ok"] {
                fs::create_dir_all(base.join(dir)).unwrap();
            }
            std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
            std::os::unix::fs::symlink(base.join("real/ws/bin"), base.join("into")).unwrap();
            let path = std::env::join_paths(
                [
                    "bin",
                    ".",
                    "",
                    "real/ws/bin",
                    "link/ws/bin",
                    "into",
                    "cwd",
                    "gone",
                    "ok",
                ]
                .map(|entry| match entry {
                    "bin" | "." | "" => PathBuf::from(entry),
                    _ => base.join(entry),
                }),
            )
            .unwrap();
            let mut expected = vec![base.join("ok")];
            expected.extend(
                ["/opt/homebrew/bin", "/usr/local/bin"]
                    .iter()
                    .filter_map(|dir| Path::new(dir).canonicalize().ok()),
            );
            // The root may be spelled either way.
            for root in ["real/ws", "link/ws"] {
                let dirs = dirs_from(
                    Some(&path),
                    None,
                    Some(&base.join("cwd")),
                    Some(&base.join(root)),
                );
                assert_eq!(dirs, expected, "{root}");
            }
        }

        #[test]
        fn search_refuses_a_link_into_the_workspace() {
            let temp = TempDir::new().unwrap();
            let (workspace, outside) = (temp.0.join("ws"), temp.0.join("bin"));
            fs::create_dir(&workspace).unwrap();
            fs::create_dir(&outside).unwrap();
            let planted = workspace.join("tool");
            fs::write(&planted, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&planted, fs::Permissions::from_mode(0o755)).unwrap();
            std::os::unix::fs::symlink(&planted, outside.join("tool")).unwrap();
            let dirs = [outside.clone()];
            assert_eq!(find("tool", &dirs, Some(&workspace)), None);
            assert_eq!(find("tool", &dirs, None), Some(outside.join("tool")));
        }
    }
}
