//! A detached child must not keep the caller's output pipes open.
//!
//! The bug this guards against: `screensense daemon start` launched the daemon
//! with a plain `Command`, which on Windows passes `bInheritHandles = TRUE`
//! whenever a standard stream is redirected. The daemon then held *every*
//! inheritable handle of its caller — including a pipe a shell, a script or an
//! agent had opened to read the command's output. The caller never saw
//! end-of-file, so `daemon start | cat` and PowerShell's
//! `Start-Process -RedirectStandardOutput -Wait` waited until they were killed.
//!
//! The fix creates the child with an explicit
//! `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so it inherits exactly its three
//! standard handles.
//!
//! This test works through the real code path: the binary re-executes itself, the
//! helper mode calls `spawn_detached` and exits at once, and the parent asserts
//! that its own stdout reaches end-of-file long before the detached grandchild
//! finishes. No screen is touched and nothing is written outside the temporary
//! directory.
//!
//! `harness = false`: the helper mode needs to run before, and instead of, a test
//! harness (see `Cargo.toml`).

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// `--detach-helper`: spawn one long-lived detached child and exit immediately.
const DETACH_HELPER: &str = "--detach-helper";
/// `--sleep N`: the detached grandchild. Exists only to hold handles open.
const SLEEP: &str = "--sleep";

/// How long the detached grandchild lives: long enough that inheriting it would be
/// obvious, short enough that a failing run still ends.
const GRANDCHILD_SECONDS: &str = "8";

/// How long the parent allows for end-of-file. The helper exits immediately, so a
/// correct implementation reaches EOF in milliseconds.
const EOF_DEADLINE: Duration = Duration::from_secs(3);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == SLEEP) {
        let seconds: u64 = args.get(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(8);
        std::thread::sleep(Duration::from_secs(seconds));
        return;
    }
    if args.iter().any(|a| a == DETACH_HELPER) {
        std::process::exit(i32::from(!run_helper()));
    }
    if args.iter().any(|a| a == "--list") {
        println!("detached_stdio");
        return;
    }
    match run_test() {
        Ok(()) => println!("\ndetached_stdio: ok"),
        Err(why) => {
            eprintln!("\ndetached_stdio: FAILED\n  {why}");
            std::process::exit(1);
        }
    }
}

/// The helper: start a detached grandchild that outlives this process, then return
/// at once. If the fix is missing, our own stdout pipe stays open through the
/// grandchild and the parent's read never ends.
fn run_helper() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let log = std::env::temp_dir().join(format!("screensense-inherit-{}.log", std::process::id()));
    // `spawn_detached` writes into the log; the grandchild itself prints nothing.
    if screensense_platform::spawn_detached(&exe, &[SLEEP, GRANDCHILD_SECONDS], Some(&log)).is_err()
    {
        return false;
    }
    let _ = std::fs::remove_file(&log);
    true
}

fn run_test() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("no test binary path: {e}"))?;
    let started = Instant::now();
    let mut child = Command::new(&exe)
        .arg(DETACH_HELPER)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot spawn the helper: {e}"))?;

    // Reading to EOF blocks, so read on another thread and put a deadline on it: a
    // hang has to fail the test rather than stall the whole suite.
    let mut out = child
        .stdout
        .take()
        .ok_or("the helper has no piped stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut sink = Vec::new();
        let ok = out.read_to_end(&mut sink).is_ok();
        let _ = tx.send((ok, sink));
    });
    let outcome = rx.recv_timeout(EOF_DEADLINE);
    let elapsed = started.elapsed();
    // Never leave a helper behind, whatever happened.
    let _ = child.kill();
    let _ = child.wait();

    let eof = outcome.is_ok();
    if !eof {
        return Err(format!(
            "the caller's stdout did not reach end-of-file within {} s: the detached \
             child inherited the pipe and is holding it open",
            EOF_DEADLINE.as_secs()
        ));
    }
    println!(
        "end-of-file after {elapsed:?} (deadline {} s)",
        EOF_DEADLINE.as_secs()
    );
    let (read_ok, bytes) = outcome.map_err(|e| e.to_string())?;
    if !read_ok {
        return Err("reading the helper's stdout failed".into());
    }
    if !bytes.is_empty() {
        return Err(format!(
            "the helper wrote {} bytes to stdout; it must print nothing",
            bytes.len()
        ));
    }
    Ok(())
}
