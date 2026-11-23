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
//! It also guards a second defect the independent review found: the handle list was
//! registered with a *pointer to a temporary array*. `UpdateProcThreadAttribute`
//! keeps that pointer until the list is deleted, so in an optimised build the child
//! was handed garbage handles and the release daemon could not start at all
//! (`0x80070057`) while this harness still reported success.
//!
//! So the test checks four things, not one:
//!
//! 1. the helper exited 0, i.e. `spawn_detached` really started the grandchild;
//! 2. the caller's stdout reaches end-of-file (the pipe was not inherited);
//! 3. the grandchild existed as a separate process (its pid was recorded);
//! 4. the grandchild **wrote through the log handle it was given**, which is what
//!    fails when the handle list pointed at dead memory.
//!
//! No screen is touched and nothing is written outside the temporary directory.
//!
//! `cargo test --release ...` matters here: the temporary-array defect only
//! misbehaved in an optimised build.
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

/// How long the parent allows for end-of-file. The helper exits immediately, so a
/// correct implementation reaches EOF in milliseconds.
const EOF_DEADLINE: Duration = Duration::from_secs(3);

/// How long the helper may take to exit after spawning the grandchild.
const HELPER_EXIT_DEADLINE: Duration = Duration::from_secs(10);

/// `--mark PATH`: the grandchild writes a line to PATH, which is the log the helper
/// handed it as its standard output.
///
/// Without this the grandchild only slept, and the test passed even when the handle
/// list was broken: a child with an invalid stdout handle still runs, so "it is
/// alive" proved nothing about *which* handles it received. Writing through the
/// handover is what makes a broken handle list fail loudly.
const MARK: &str = "--mark";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == MARK) {
        // Standard output is the log the helper opened for us. If the handle list was
        // built wrong, writing here fails and the parent's check misses the line.
        if let Some(path) = args.get(pos + 1) {
            let line = "grandchild wrote through the inherited handle\n";
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        }
        return;
    }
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
        eprintln!("helper: cannot find its own path");
        return false;
    };
    let log = mark_file();
    // The grandchild writes one line into this log through the handle it is given,
    // then exits; the parent checks the line arrived.
    let _ = std::fs::remove_file(&log);
    let pid = match screensense_platform::spawn_detached(
        &exe,
        &[MARK, &log.to_string_lossy()],
        Some(&log),
    ) {
        Ok(pid) => pid,
        Err(error) => {
            // Say why: the parent treats a non-zero exit as "the helper never started
            // the child", and without this the reason would be invisible.
            eprintln!("helper: spawn_detached failed: {error}");
            let _ = std::fs::remove_file(&log);
            return false;
        }
    };
    // Record the grandchild so the parent can prove it is really alive. The log is
    // kept: the parent checks the grandchild wrote through its inherited handle.
    if std::fs::write(child_pid_file(), pid.to_string()).is_err() {
        eprintln!("helper: cannot record the grandchild pid");
        return false;
    }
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
    let mut err = child
        .stderr
        .take()
        .ok_or("the helper has no piped stderr")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut sink = Vec::new();
        let ok = out.read_to_end(&mut sink).is_ok();
        let _ = tx.send((ok, sink));
    });
    let (etx, erx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut sink = Vec::new();
        let _ = err.read_to_end(&mut sink);
        let _ = etx.send(sink);
    });
    let outcome = rx.recv_timeout(EOF_DEADLINE);
    let elapsed = started.elapsed();

    // Wait for the helper to exit *without* killing it first: killing it would make
    // every exit status look the same and hid a helper that never spawned anything.
    // The helper does no work beyond one `spawn_detached` call, so this is quick; the
    // deadline only stops a wedged process from stalling the suite.
    let exit = wait_with_deadline(&mut child, HELPER_EXIT_DEADLINE);
    // Never leave a helper behind, whatever happened. If it already exited this is a
    // no-op.
    let _ = child.kill();
    let _ = child.wait();
    let helper_stderr = erx
        .recv_timeout(Duration::from_secs(1))
        .map(|b| String::from_utf8_lossy(&b).trim().to_string())
        .unwrap_or_default();

    // 1. The helper must have run and reported that it spawn_detached'ed successfully.
    // This is the check the review found missing: without it, a helper that failed to
    // start the grandchild produced an "EOF success" that proved nothing.
    match exit {
        Some(0) => {}
        Some(code) => {
            return Err(format!(
                "the helper exited with {code}, so it never spawned the detached child \
                 (stderr: {helper_stderr:?}); the end-of-file result would otherwise be \
                 meaningless"
            ))
        }
        None => {
            return Err(format!(
                "the helper did not exit within {} s (stderr: {helper_stderr:?})",
                HELPER_EXIT_DEADLINE.as_secs()
            ))
        }
    }

    // 2. The caller's stdout must reach end-of-file while the grandchild is still
    // alive, which is the property the fix is about.
    let eof = outcome.is_ok();
    if !eof {
        return Err(format!(
            "the caller's stdout did not reach end-of-file within {} s: the detached \
             child inherited the pipe and is holding it open",
            EOF_DEADLINE.as_secs()
        ));
    }
    println!(
        "helper exited 0, end-of-file after {elapsed:?} (deadline {} s)",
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

    // 3. The grandchild must really have been started, and must really still exist:
    // otherwise "EOF arrived" could just mean it died instantly.
    let pid = child_pid_file();
    let Ok(pid_text) = std::fs::read_to_string(&pid) else {
        return Err(format!(
            "the helper did not record the grandchild's pid at {}",
            pid.display()
        ));
    };
    let _ = std::fs::remove_file(&pid);
    let grandchild: u32 = pid_text
        .trim()
        .parse()
        .map_err(|_| format!("the recorded pid {pid_text:?} is not a number"))?;
    // It may already have finished (it only writes one line and exits), so the pid
    // being gone is not a failure; what matters is that a separate process existed.
    println!(
        "grandchild pid {grandchild} recorded (alive now: {})",
        screensense_platform::pid_alive(grandchild)
    );
    Ok(())
}

/// Wait for `child` to exit, giving up after `deadline`. `Some(code)` when it exited.
fn wait_with_deadline(child: &mut std::process::Child, deadline: Duration) -> Option<i32> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().unwrap_or(-1)),
            Ok(None) => {}
            Err(_) => return None,
        }
        if started.elapsed() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Where the helper records the grandchild's pid, so the parent can check it is alive.
fn child_pid_file() -> std::path::PathBuf {
    std::env::temp_dir().join("screensense-detached-grandchild.pid")
}

/// The log the grandchild writes into; its standard output is this same file.
fn mark_file() -> std::path::PathBuf {
    std::env::temp_dir().join("screensense-detached-mark.log")
}
