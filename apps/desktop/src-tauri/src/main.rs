// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The same program is the launcher inside the terminal: no window is created for it.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == "--run-session") {
        std::process::exit(sentinel_desktop::run_session(args.next()));
    }
    sentinel_desktop::run();
}
