//! `sentinel-desktop --run-session <folder>`: runs the agent in the user's terminal for the app. The control
//! socket is the lifeline both ways: when the app closes it the agent is ended, and when this process ends
//! for any reason the app sees it close.
//!
//! Lines to the app: `ready`, then `child <pid>`, then `exit` or `failed`. From the app: `go`.

use std::ffi::OsString;

/// What the app hands the launcher. It holds the session token, so the launcher deletes the file at once.
#[cfg(unix)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Launch {
    pub argv: Vec<String>,
    pub cwd: String,
    /// Set in the agent's environment on top of the scrubbed one.
    pub env: Vec<(String, String)>,
    pub socket: String,
    /// The agent's temporary folder, resolved. Its limits are recognised by it.
    pub temp: String,
}

#[cfg(unix)]
pub(crate) const LAUNCH_FILE: &str = "launch.json";

#[cfg(not(unix))]
pub fn run_session(_folder: Option<OsString>) -> i32 {
    eprintln!("SENTINEL: sessions are not supported on this operating system yet.");
    1
}

/// Returns the process exit code. Never prints a variable, an argument or the token.
#[cfg(unix)]
pub fn run_session(folder: Option<OsString>) -> i32 {
    match folder.ok_or("no session folder was given").and_then(run) {
        Ok(reason) => {
            // The terminal may be gone already, so a failed write is not a panic.
            say(&format!("SENTINEL session ended: {reason}."));
            0
        }
        Err(reason) => {
            say(&format!("SENTINEL: nothing was started: {reason}."));
            1
        }
    }
}

#[cfg(unix)]
fn say(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{line}");
}

#[cfg(unix)]
fn run(folder: OsString) -> Result<String, &'static str> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    const SIGINT: i32 = 2;
    const SIGQUIT: i32 = 3;
    const SIGTERM: i32 = 15;
    const SIG_IGN: usize = 1;
    /// Between asking the agent to end and forcing it.
    const GRACE: Duration = Duration::from_secs(3);
    unsafe extern "C" {
        safe fn kill(pid: i32, signal: i32) -> i32;
        safe fn signal(signal: i32, handler: usize) -> usize;
    }

    const OVER: &str = "this session has ended";
    let file = std::path::Path::new(&folder).join(LAUNCH_FILE);
    let text = std::fs::read(&file).map_err(|_| OVER)?;
    std::fs::remove_file(&file).map_err(|_| "the launch file could not be removed")?;
    let launch: Launch =
        serde_json::from_slice(&text).map_err(|_| "the launch file is not valid")?;
    let injected: Vec<(&str, &str)> = launch
        .env
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    let env = sentinel_sandbox::scrub_env(std::env::vars_os(), &[], &injected)
        .map_err(|_| "the environment could not be prepared")?;
    let (program, args) = launch.argv.split_first().ok_or("there is no program")?;

    let mut app = UnixStream::connect(&launch.socket).map_err(|_| OVER)?;
    let mut from_app = BufReader::new(app.try_clone().map_err(|_| OVER)?);
    let mut line = String::new();
    app.write_all(b"ready\n").map_err(|_| OVER)?;
    from_app.read_line(&mut line).map_err(|_| OVER)?;
    if line != "go\n" {
        return Err(OVER);
    }

    say("SENTINEL session: Claude can only use what your contract allows.");
    let mut command = Command::new(program);
    command.args(args).current_dir(&launch.cwd);
    env.apply(&mut command);
    let Ok(mut child) = command.spawn() else {
        let _ = app.write_all(b"failed\n");
        return Err("Claude could not be started");
    };
    // Ctrl-C belongs to the agent. Set after the spawn, so the agent does not inherit it.
    signal(SIGINT, SIG_IGN);
    signal(SIGQUIT, SIG_IGN);
    let _ = app.write_all(format!("child {}\n", child.id()).as_bytes());

    let closed = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&closed);
    std::thread::spawn(move || {
        let mut rest = String::new();
        while matches!(from_app.read_line(&mut rest), Ok(n) if n > 0) {
            rest.clear();
        }
        flag.store(true, Ordering::SeqCst);
    });

    let mut force_at: Option<Instant> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                break child.wait().ok();
            }
        }
        if closed.load(Ordering::SeqCst) {
            match force_at {
                None => {
                    if let Ok(pid) = i32::try_from(child.id()) {
                        kill(pid, SIGTERM);
                    }
                    force_at = Some(Instant::now() + GRACE);
                }
                Some(at) if Instant::now() >= at => {
                    let _ = child.kill();
                }
                Some(_) => {}
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Also when the app is gone and nobody else can.
    let ended = sentinel_sandbox::end_processes(std::path::Path::new(&launch.temp));
    let _ = app.write_all(b"exit\n");
    if !ended {
        say("SENTINEL: some programs Claude started could not be ended.");
    }
    Ok(if force_at.is_some() {
        "SENTINEL stopped it".to_owned()
    } else {
        match status.and_then(|s| s.code()) {
            Some(code) => format!("Claude exited with code {code}"),
            None => "Claude was ended by a signal".to_owned(),
        }
    })
}
