//! Both providers against fake shell-script tools. All values are synthetic.
#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use sentinel_ai_accounts::Account;
use sentinel_types::{
    AiAccountProvider, AiAccountState, ContractStatus, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, ProposalSource, Provenance, SecurityContract,
};

use AiAccountProvider::{Antigravity, ClaudeCode, Codex};

const NOW: &str = "2026-12-20T14:03:22Z";
const INTENT: &str = "SYNTHETIC-INTENT-MARKER read the docs";
const ROOT: &str = "/ws/demo";
const PROVIDERS: [AiAccountProvider; 3] = [ClaudeCode, Codex, Antigravity];

const PROPOSAL: &str = r#"{"name":"Synthetic","rules":[{"effect":"allow","actionKind":"file_read","resource":"/ws/demo/docs/**","description":null}]}"#;

const CLAUDE_STATUS: &str = r#"echo '{"loggedIn":true,"email":"person@example.test","orgName":"Synthetic Org","subscriptionType":"max"}'"#;
const CODEX_STATUS: &str = "echo 'Logged in using ChatGPT' >&2";
const AGY_STATUS: &str = "echo 'Signed in as person@example.test'";

/// The `result` line `agy` ends its stream with.
fn agy_result(status: &str, output: &str) -> String {
    format!(
        "cat <<'END'\n{{\"event\":\"init\",\"init\":{{}}}}\n{{\"event\":\"result\",\"result\":{{\"status\":\"{status}\",\"structured_output\":{output}}}}}\nEND"
    )
}

/// A fake tool in its own folder, removed on drop.
struct Fake(PathBuf);

impl Fake {
    /// `status` and `draft` are shell snippets. `$T` is the folder, and in the Codex draft `$out`
    /// is the answer file. The draft call records its argv, environment, stdin and folder.
    fn new(status: &str, draft: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ai-accounts-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let script = format!(
            r#"#!/bin/sh
T='{}'
echo run >> "$T/runs"
case "$*" in
*"auth status"|"login status"|"login --status")
{status}
exit $? ;;
esac
printf '%s\n' "$@" > "$T/argv"
env > "$T/env"
pwd -P > "$T/cwd"
ls -A > "$T/files"
cat > "$T/stdin"
out=''
while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
{draft}
"#,
            dir.display()
        );
        // Written by a child, so no other test thread's fork can hold the file open for writing.
        let mut writer = Command::new("/bin/sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(dir.join("tool"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = writer.stdin.take().unwrap();
        stdin.write_all(script.as_bytes()).unwrap();
        drop(stdin);
        assert!(writer.wait().unwrap().success());
        Self(dir)
    }

    /// A signed-in tool that answers with `proposal`.
    fn answering(provider: AiAccountProvider, proposal: &str) -> Self {
        match provider {
            ClaudeCode => Self::new(
                CLAUDE_STATUS,
                &format!(
                    r#"cat <<'END'
[{{"type":"system"}},{{"type":"result","is_error":false,"structured_output":{proposal}}}]
END"#
                ),
            ),
            Codex => Self::new(
                CODEX_STATUS,
                &format!("cat > \"$out\" <<'END'\n{proposal}\nEND"),
            ),
            Antigravity => Self::new(AGY_STATUS, &agy_result("SUCCESS", proposal)),
        }
    }

    fn signed_in(provider: AiAccountProvider, draft: &str) -> Self {
        let status = match provider {
            ClaudeCode => CLAUDE_STATUS,
            Codex => CODEX_STATUS,
            Antigravity => AGY_STATUS,
        };
        Self::new(status, draft)
    }

    fn account(&self, provider: AiAccountProvider) -> Account {
        let mut account = Account::new(provider);
        account.binary = Some(self.0.join("tool"));
        account
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(consent: Option<bool>) -> GenerateProposedContractRequest {
    GenerateProposedContractRequest {
        agent_id: "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned(),
        intent: INTENT.to_owned(),
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: consent,
    }
}

fn propose(account: &Account) -> Result<SecurityContract, ErrorEnvelope> {
    let mut n = 0;
    let mut ids = |prefix: &str| {
        n += 1;
        format!("{prefix}{n}")
    };
    account.propose(&request(Some(true)), ROOT, &mut ids, NOW)
}

fn code(account: &Account) -> ErrorCode {
    propose(account).unwrap_err().code
}

#[test]
fn valid_draft_is_a_proposed_contract() {
    for (provider, source) in [
        (ClaudeCode, ProposalSource::ClaudeCode),
        (Codex, ProposalSource::Codex),
        (Antigravity, ProposalSource::Antigravity),
    ] {
        let fake = Fake::answering(provider, PROPOSAL);
        let contract = propose(&fake.account(provider)).unwrap();
        assert_eq!(contract.status, ContractStatus::Proposed);
        assert_eq!(contract.proposal_source, Some(source));
        assert_eq!(contract.provenance, Provenance::Real);
        assert_eq!(contract.rules.len(), 1);
        assert_eq!(contract.intent, None);
    }
}

#[test]
fn intent_goes_over_stdin_in_a_temporary_folder_with_a_clean_environment() {
    for provider in PROVIDERS {
        let fake = Fake::answering(provider, PROPOSAL);
        propose(&fake.account(provider)).unwrap();
        assert!(fake.read("stdin").contains(INTENT));
        assert!(fake.read("stdin").contains(ROOT));
        let argv = fake.read("argv");
        assert!(!argv.contains("SYNTHETIC-INTENT-MARKER"), "{argv}");
        assert!(!argv.contains(ROOT));
        // Cargo sets many variables here, so their absence shows the environment was cleared.
        for line in fake.read("env").lines() {
            for banned in [
                "CARGO",
                "SENTINEL_",
                "ANTHROPIC_",
                "OPENAI_",
                "GEMINI_",
                "GOOGLE_",
            ] {
                assert!(!line.starts_with(banned), "{line}");
            }
        }
        assert_eq!(
            fake.read("files").contains("schema.json"),
            provider == Codex
        );
        let cwd = fake.read("cwd");
        assert!(cwd.contains("sentinel-ai-"), "{cwd}");
        assert!(
            !Path::new(cwd.trim()).exists(),
            "temp folder was left behind"
        );
    }
}

#[test]
fn tools_and_user_config_are_switched_off() {
    let claude = Fake::answering(ClaudeCode, PROPOSAL);
    propose(&claude.account(ClaudeCode)).unwrap();
    let argv = claude.read("argv");
    for part in [
        "--safe-mode\n",
        "--setting-sources\n\n",
        "--tools\n\n",
        "--strict-mcp-config\n",
        "--no-session-persistence\n",
    ] {
        assert!(argv.contains(part), "{part:?}");
    }
    let codex = Fake::answering(Codex, PROPOSAL);
    propose(&codex.account(Codex)).unwrap();
    let argv = codex.read("argv");
    for part in [
        "--ignore-user-config\n",
        "-s\nread-only\n",
        "--disable\nshell_tool\n",
        "--disable\ncode_mode_host\n",
        "web_search=\"disabled\"",
    ] {
        assert!(argv.contains(part), "{part:?}");
    }
}

#[test]
fn antigravity_is_denied_every_tool_and_gets_stream_input() {
    let fake = Fake::answering(Antigravity, PROPOSAL);
    propose(&fake.account(Antigravity)).unwrap();
    let argv = fake.read("argv");
    for part in [
        "--input-format\nstream-json\n",
        "--sandbox\n",
        "--mode\nplan\n",
        "--disable-slash-commands\n",
        "\"toolPermission\":\"strict\"",
        "\"allowNonWorkspaceAccess\":false",
        "read_file(*)",
        "write_file(*)",
        "read_url(*)",
        "execute_url(*)",
        "download_url(*)",
        "command(*)",
        "unsandboxed(*)",
        "mcp(*)",
    ] {
        assert!(argv.contains(part), "{part:?}");
    }
    assert!(!argv.contains("--dangerously-skip-permissions"));
}

#[test]
fn antigravity_answers_only_count_on_success() {
    for status in ["ERROR", "CANCELED", "WAITING"] {
        let fake = Fake::signed_in(Antigravity, &agy_result(status, PROPOSAL));
        assert_eq!(code(&fake.account(Antigravity)), ErrorCode::Internal);
    }
}

#[test]
fn missing_consent_never_starts_the_tool() {
    for provider in PROVIDERS {
        for consent in [None, Some(false)] {
            let fake = Fake::answering(provider, PROPOSAL);
            let error = fake
                .account(provider)
                .propose(&request(consent), ROOT, &mut |p| p.to_owned(), NOW)
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::ApprovalRequired);
            assert_eq!(fake.read("runs"), "");
        }
    }
}

#[test]
fn not_installed() {
    for provider in PROVIDERS {
        let mut account = Account::new(provider);
        account.binary = Some("/nonexistent/synthetic-tool".into());
        assert_eq!(
            account.status(None, NOW).state,
            AiAccountState::NotInstalled
        );
        assert_eq!(code(&account), ErrorCode::InvalidArgument);
    }
}

#[test]
fn signed_out_and_broken_status_never_draft() {
    let cases = [
        (
            ClaudeCode,
            r#"echo '{"loggedIn":false}'; exit 1"#,
            AiAccountState::SignedOut,
        ),
        (ClaudeCode, "echo nonsense", AiAccountState::Error),
        (
            Codex,
            "echo 'Not logged in' >&2; exit 1",
            AiAccountState::SignedOut,
        ),
        (
            Codex,
            "echo 'Logged in using an API key - synthetic' >&2",
            AiAccountState::SignedOut,
        ),
        (Codex, "exit 3", AiAccountState::Error),
        (Antigravity, "exit 1", AiAccountState::SignedOut),
        (Antigravity, "exit 2", AiAccountState::Error),
    ];
    for (provider, status, expected) in cases {
        let fake = Fake::new(status, "exit 0");
        let account = fake.account(provider);
        assert_eq!(account.status(None, NOW).state, expected, "{status}");
        assert_eq!(code(&account), ErrorCode::InvalidArgument);
        assert_eq!(fake.read("argv"), "", "a draft ran for {status}");
    }
}

#[test]
fn account_details_are_never_returned() {
    let fake = Fake::answering(ClaudeCode, PROPOSAL);
    let account = fake.account(ClaudeCode);
    let status = account.status(None, NOW);
    assert_eq!(status.state, AiAccountState::Ready);
    let text = serde_json::to_string(&status).unwrap()
        + &serde_json::to_string(&propose(&account).unwrap()).unwrap();
    for detail in ["person@example.test", "Synthetic Org", "max"] {
        assert!(!text.contains(detail), "{detail}");
    }
}

#[test]
fn failing_tool_is_a_fixed_error() {
    for provider in PROVIDERS {
        for draft in [
            "echo SECRET-OUTPUT; echo SECRET-ERR >&2; exit 2",
            "echo 'not json'",
        ] {
            let fake = Fake::signed_in(provider, draft);
            let error = propose(&fake.account(provider)).unwrap_err();
            assert_eq!(error.code, ErrorCode::Internal, "{draft}");
            assert!(!format!("{error:?}").contains("SECRET"));
        }
    }
    let fake = Fake::signed_in(
        ClaudeCode,
        r#"echo '{"type":"result","is_error":true,"structured_output":{"name":"x","rules":[]}}'"#,
    );
    assert_eq!(code(&fake.account(ClaudeCode)), ErrorCode::Internal);
}

#[test]
fn invalid_proposals_are_contract_invalid() {
    let outside = PROPOSAL.replace("/ws/demo/docs/**", "/etc/passwd");
    for provider in PROVIDERS {
        for proposal in [
            outside.as_str(),
            r#"{"name":"x","rules":[],"status":"active"}"#,
        ] {
            let fake = Fake::answering(provider, proposal);
            assert_eq!(code(&fake.account(provider)), ErrorCode::ContractInvalid);
        }
    }
}

#[test]
fn oversized_output_is_stopped() {
    let claude = Fake::signed_in(ClaudeCode, "exec yes synthetic");
    let started = Instant::now();
    assert_eq!(
        code(&claude.account(ClaudeCode)),
        ErrorCode::ContractInvalid
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    let codex = Fake::signed_in(Codex, "head -c 300000 /dev/zero > \"$out\"");
    assert_eq!(code(&codex.account(Codex)), ErrorCode::ContractInvalid);
    let agy = Fake::signed_in(Antigravity, "exec yes synthetic");
    assert_eq!(code(&agy.account(Antigravity)), ErrorCode::ContractInvalid);
}

/// True once no process has this id.
fn gone(pid: &str) -> bool {
    (0..100).any(|_| {
        let alive = Command::new("/bin/kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        thread::sleep(Duration::from_millis(20));
        !alive
    })
}

#[test]
fn a_hung_tool_and_its_child_are_killed() {
    for provider in PROVIDERS {
        let fake = Fake::signed_in(provider, "sleep 60 &\necho $! > \"$T/child\"\nwait");
        let mut account = fake.account(provider);
        // Covers the status check and the tool's start too, and those must finish on a slow machine.
        account.draft_timeout = Duration::from_secs(5);
        let started = Instant::now();
        assert_eq!(code(&account), ErrorCode::Internal);
        assert!(started.elapsed() < Duration::from_secs(20));
        let child = fake.read("child");
        assert!(!child.trim().is_empty(), "the tool never started");
        assert!(gone(child.trim()), "child process survived");
    }
}

#[test]
fn a_lingering_helper_does_not_lose_the_answer() {
    let draft =
        format!("cat > \"$out\" <<'END'\n{PROPOSAL}\nEND\nsleep 60 &\necho $! > \"$T/child\"");
    let fake = Fake::signed_in(Codex, &draft);
    let started = Instant::now();
    propose(&fake.account(Codex)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(gone(fake.read("child").trim()));
}

#[test]
fn a_detached_helper_holding_the_pipe_does_not_lose_the_answer() {
    // The helper leaves the process group, so the group kill cannot close the pipe.
    let detach = r#"perl -MPOSIX -e 'setsid() > 0 or die; open F, ">", $ARGV[0]; print F $$; close F; sleep 30' "$T/child" &
while [ ! -s "$T/child" ]; do sleep 0.05; done"#;
    for provider in PROVIDERS {
        let answer = match provider {
            ClaudeCode => format!(
                r#"echo '{{"type":"result","is_error":false,"structured_output":{PROPOSAL}}}'"#
            ),
            Codex => format!("cat > \"$out\" <<'END'\n{PROPOSAL}\nEND"),
            Antigravity => agy_result("SUCCESS", PROPOSAL),
        };
        let fake = Fake::signed_in(provider, &format!("{detach}\n{answer}"));
        let started = Instant::now();
        let contract = propose(&fake.account(provider));
        let elapsed = started.elapsed();
        let child = fake.read("child");
        // Succeeds only if the helper is still alive, so the pipe really stayed open.
        let survived = Command::new("/bin/kill")
            .arg(child.trim())
            .status()
            .unwrap()
            .success();
        contract.unwrap();
        assert!(survived, "the helper did not outlive the tool");
        assert!(elapsed < Duration::from_secs(10));
    }
}

#[test]
fn a_hung_status_check_times_out() {
    for provider in PROVIDERS {
        let fake = Fake::new("sleep 60", "exit 0");
        let mut account = fake.account(provider);
        account.status_timeout = Duration::from_millis(300);
        let started = Instant::now();
        assert_eq!(account.status(None, NOW).state, AiAccountState::Error);
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
