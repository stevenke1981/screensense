//! Small Win32 helpers shared by the Windows backend: process liveness,
//! detached spawn, COM initialisation, the sign-in (autostart) registry value.
//!
//! The `pub fn`s with fixed signatures are called from `process.rs` and
//! `autostart.rs`; the `pub(crate)` items are shared with `win.rs`,
//! `win_uia.rs` and `win_ocr.rs`.

use std::cell::Cell;
use std::fs::File;
use std::io;
use std::mem::size_of;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND,
    ERROR_MORE_DATA, HANDLE, RPC_E_CHANGED_MODE, WIN32_ERROR,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, OpenProcess, UpdateProcThreadAttribute,
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
    STARTUPINFOW_FLAGS,
};

/// `STILL_ACTIVE` as the `u32` that `GetExitCodeProcess` writes (the windows
/// crate types the constant as `NTSTATUS`, which is the wrong type here).
const STILL_ACTIVE_CODE: u32 = 259;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("ScreenSense");

// ---------------------------------------------------------------------------
// COM / WinRT apartment
// ---------------------------------------------------------------------------

thread_local! {
    static COM_READY: Cell<bool> = const { Cell::new(false) };
}

/// Make sure the calling thread has a COM apartment (MTA) so UI Automation
/// and WinRT calls work. Idempotent per thread, cheap after the first call.
/// `S_FALSE` (already initialised) and `RPC_E_CHANGED_MODE` (the thread
/// already has an STA) both leave COM usable, so both count as ready.
/// `CoUninitialize` is deliberately never called: the apartment lives as long
/// as the thread.
pub(crate) fn ensure_com() {
    COM_READY.with(|ready| {
        if ready.get() {
            return;
        }
        // SAFETY: no pointers are passed; the call only changes the calling
        // thread's apartment state and has no preconditions.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() || hr == RPC_E_CHANGED_MODE {
            ready.set(true);
        }
    });
}

// ---------------------------------------------------------------------------
// Process handles
// ---------------------------------------------------------------------------

/// A process handle that is closed on drop.
pub(crate) struct OwnedHandle(pub HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by a successful OpenProcess and is
        // closed exactly once, here.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`; works for most
/// processes, including elevated ones, but not for some protected ones.
pub(crate) fn open_process_limited(pid: u32) -> windows::core::Result<OwnedHandle> {
    // SAFETY: plain value arguments; the returned handle is owned by the guard.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)? };
    Ok(OwnedHandle(handle))
}

/// Whether a process with this pid is running (has not exited).
pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    match open_process_limited(pid) {
        Ok(handle) => {
            let mut code = 0u32;
            // SAFETY: `handle` is a live process handle with query access and
            // `code` is a valid out pointer for the duration of the call.
            match unsafe { GetExitCodeProcess(handle.0, &mut code) } {
                // A process that exited with code 259 looks alive; that is the
                // documented limitation of this technique.
                Ok(()) => code == STILL_ACTIVE_CODE,
                Err(_) => false,
            }
        }
        // The process exists but we may not look at it.
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// A kernel handle that is closed on drop.
struct OwnedKernelHandle(HANDLE);

impl Drop for OwnedKernelHandle {
    fn drop(&mut self) {
        // SAFETY: every constructor hands over a handle this process owns, and it
        // is closed exactly once, here.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// An attribute list for `CreateProcessW`, freed on drop.
struct AttributeList {
    /// Buffer sized by the first `InitializeProcThreadAttributeList` call; it must
    /// stay put, since the list header points into it.
    _buffer: Vec<u8>,
    /// The handle values named by `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`.
    ///
    /// `UpdateProcThreadAttribute` stores this *pointer* and keeps reading the
    /// array until `DeleteProcThreadAttributeList`, so the values must live in the
    /// list rather than in a temporary that dies at the end of the call. Passing a
    /// temporary is what made the release build fail with `0x80070057`
    /// (`ERROR_INVALID_PARAMETER`): the optimised build reused that stack slot
    /// before `CreateProcessW` ran, so the child was handed garbage handles. See
    /// the Win32 contract for `UpdateProcThreadAttribute`.
    _handles: Vec<HANDLE>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful initialisation and is
        // deleted exactly once.
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

/// Build an attribute list that names exactly the handles the child may inherit.
///
/// Rust's own `Command` always calls `CreateProcessW` with
/// `bInheritHandles = TRUE` when it redirects a standard stream, which lets a
/// detached child keep *every* inheritable handle of the caller alive — a pipe
/// that a shell or an agent opened to read our output, for instance. That is
/// why `screensense daemon start` could leave its caller waiting forever for an
/// EOF that never came. This list restricts inheritance to the three standard
/// handles.
fn handle_list(handles: &[HANDLE]) -> io::Result<AttributeList> {
    // Own the values: the attribute keeps this pointer until the list is deleted.
    let owned: Vec<HANDLE> = handles.to_vec();
    let mut size = 0usize;
    // SAFETY: a size query with no buffer; it fails with ERROR_INSUFFICIENT_BUFFER
    // and writes the required size, which is the documented contract.
    unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) }
        .or_else(|e| {
            if e.code().0 as u32 == 0x8007_007A {
                Ok(())
            } else {
                Err(e)
            }
        })
        .map_err(|e| io::Error::other(e.to_string()))?;
    if size == 0 {
        return Err(io::Error::other("empty attribute list size"));
    }
    let mut buffer = vec![0u8; size];
    let mut list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
    // SAFETY: `buffer` is `size` bytes, the size the call above asked for.
    unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }
        .map_err(|e| io::Error::other(e.to_string()))?;
    let list_guard = AttributeList {
        _buffer: buffer,
        _handles: owned,
        list,
    };
    list = list_guard.list;
    // SAFETY: the pointer is into `list_guard._handles`, which lives as long as the
    // attribute list it is registered on (both are dropped together).
    unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(list_guard._handles.as_ptr().cast()),
            std::mem::size_of_val(list_guard._handles.as_slice()),
            None,
            None,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(list_guard)
}

/// An inheritable duplicate of `file`'s handle, closed on drop.
///
/// The original `File` keeps its own permission and sharing flags; only the
/// duplicate is marked inheritable, and the attribute list decides whether the
/// child actually receives it.
fn inheritable_duplicate(file: &File) -> io::Result<OwnedKernelHandle> {
    let mut copy = HANDLE::default();
    // SAFETY: `file` owns a live handle, `copy` is a valid out pointer, and
    // `bInheritHandle = true` is the permission the child needs.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            HANDLE(file.as_raw_handle()),
            GetCurrentProcess(),
            &mut copy,
            0,
            true,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(OwnedKernelHandle(copy))
}

/// An inheritable handle to `path` opened for appending.
fn inheritable_log_handle(path: &Path) -> io::Result<(File, OwnedKernelHandle)> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let handle = inheritable_duplicate(&file)?;
    Ok((file, handle))
}

/// The null device, opened for appending; a valid standard handle for a child.
fn null_handle() -> io::Result<(File, OwnedKernelHandle)> {
    inheritable_log_handle(Path::new("NUL"))
}

/// Quote one argument for `CommandLineToArgvW`, which is how Rust and C runtimes
/// split a command line: backslashes are literal except before a quote, where
/// each one has to be doubled, and an embedded quote is escaped with a backslash.
fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\r', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                // A quote is preceded by twice the pending backslashes, plus one.
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    // Trailing backslashes are doubled so they do not escape the closing quote.
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// The command line for `exe args…`, quoted for `CommandLineToArgvW`.
fn command_line(exe: &Path, args: &[&str]) -> io::Result<Vec<u16>> {
    let mut text = quote_argument(&exe.to_string_lossy());
    for arg in args {
        text.push(' ');
        text.push_str(&quote_argument(arg));
    }
    if text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "command line contains a NUL character",
        ));
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    Ok(wide)
}

/// Start `exe args…` detached from this process: no console window, own
/// process group, stdin closed, stdout/stderr appended to `log` or discarded.
///
/// The child inherits only those three handles. Nothing else the caller holds
/// open — a pipe to a shell, an agent's output capture — stays alive through the
/// daemon, so `daemon start` returns and its caller sees end-of-file.
pub fn spawn_detached(exe: &Path, args: &[&str], log: Option<&Path>) -> io::Result<u32> {
    let (stdin_file, stdin) = null_handle()?;
    let (stdout_file, stdout, stderr_file, stderr) = match log {
        Some(path) => {
            let (file, handle) = inheritable_log_handle(path)?;
            // Each standard handle needs its own duplicate: the child closes them
            // independently, and the attribute list names two entries.
            let duplicate = duplicate_inheritable(&handle)?;
            (file, handle, None, duplicate)
        }
        None => {
            let (a, ah) = null_handle()?;
            let (b, bh) = null_handle()?;
            (a, ah, Some(b), bh)
        }
    };
    let list = handle_list(&[stdin.0, stdout.0, stderr.0])?;
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTUPINFOW_FLAGS(STARTF_USESTDHANDLES.0),
            hStdInput: stdin.0,
            hStdOutput: stdout.0,
            hStdError: stderr.0,
            ..Default::default()
        },
        lpAttributeList: list.list,
    };
    let mut line = command_line(exe, args)?;
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: `line` is NUL-terminated and writable for the call; `startup` and
    // `info` are valid for the call; the attribute list lives as long as they do.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | EXTENDED_STARTUPINFO_PRESENT,
            None,
            PCWSTR::null(),
            &startup.StartupInfo,
            &mut info,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))?;
    // SAFETY: both handles belong to the new process and are closed exactly once.
    unsafe {
        let _ = CloseHandle(info.hThread);
        let _ = CloseHandle(info.hProcess);
    }
    // Keep the list alive until after CreateProcessW has read it.
    drop((
        list,
        stdin_file,
        stdin,
        stdout_file,
        stdout,
        stderr_file,
        stderr,
    ));
    Ok(info.dwProcessId)
}

/// A second inheritable handle to the same kernel object.
fn duplicate_inheritable(handle: &OwnedKernelHandle) -> io::Result<OwnedKernelHandle> {
    let mut copy = HANDLE::default();
    // SAFETY: `handle` is a live handle of this process, `copy` is a valid out
    // pointer, and asking for an inheritable duplicate is what the child needs.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.0,
            GetCurrentProcess(),
            &mut copy,
            0,
            true,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(OwnedKernelHandle(copy))
}

// ---------------------------------------------------------------------------
// Autostart (HKCU\...\Run)
// ---------------------------------------------------------------------------

fn win32_error(code: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(code.0 as i32)
}

/// A registry key that is closed on drop.
struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: the key was opened by RegCreateKeyExW/RegOpenKeyExW and is
        // closed exactly once, here.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Open (creating if needed) the Run key for writing.
fn create_run_key() -> io::Result<RegKey> {
    let mut key = HKEY::default();
    // SAFETY: `RUN_KEY` is a NUL-terminated literal, `key` a valid out pointer.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status.is_err() {
        return Err(win32_error(status));
    }
    Ok(RegKey(key))
}

/// The command line stored in the Run key: `"<exe>" daemon start`.
///
/// A `\\?\` verbatim prefix (what `canonicalize` produces) is stripped: the
/// shell's Run-key launcher does not reliably understand it. Windows paths
/// cannot contain a double quote, so quoting the path is sufficient.
fn autostart_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let path: String = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.into_owned()
    };
    format!("\"{path}\" daemon start")
}

/// Register `"<exe>" daemon start` to start at sign-in.
pub fn autostart_enable(exe: &Path) -> io::Result<()> {
    let command = autostart_command(exe);
    if command.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path contains a NUL character",
        ));
    }
    // REG_SZ data: UTF-16LE including the terminating NUL.
    let mut data: Vec<u8> = Vec::with_capacity((command.len() + 1) * 2);
    for unit in command.encode_utf16().chain(std::iter::once(0)) {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    let key = create_run_key()?;
    // SAFETY: `key` is open with KEY_SET_VALUE; `data` outlives the call.
    let status = unsafe { RegSetValueExW(key.0, RUN_VALUE, None, REG_SZ, Some(&data)) };
    if status.is_err() {
        return Err(win32_error(status));
    }
    Ok(())
}

/// Remove the sign-in entry. A missing key or value is not an error.
pub fn autostart_disable() -> io::Result<()> {
    let mut key = HKEY::default();
    // SAFETY: `RUN_KEY` is a NUL-terminated literal, `key` a valid out pointer.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status.is_err() {
        return Err(win32_error(status));
    }
    let key = RegKey(key);
    // SAFETY: `key` is open with KEY_SET_VALUE.
    let status = unsafe { RegDeleteValueW(key.0, RUN_VALUE) };
    if status == ERROR_FILE_NOT_FOUND || status.is_ok() {
        return Ok(());
    }
    Err(win32_error(status))
}

/// The registered command line, if the sign-in entry exists.
pub fn autostart_status() -> Option<String> {
    // The value can change between the size query and the read; retry a few times.
    for _ in 0..4 {
        let mut bytes = 0u32;
        // SAFETY: size query only (no data pointer); `bytes` is a valid out pointer.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut bytes),
            )
        };
        if status.is_err() && status != ERROR_MORE_DATA {
            return None;
        }
        // +2 units of slack: RegGetValueW NUL-terminates but may report the
        // size without it for malformed data.
        let mut buf = vec![0u16; (bytes as usize) / 2 + 2];
        let mut capacity = u32::try_from(buf.len() * 2).ok()?;
        // SAFETY: `buf` is valid for `capacity` bytes and outlives the call.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut capacity),
            )
        };
        if status == ERROR_MORE_DATA {
            continue;
        }
        if status.is_err() {
            return None;
        }
        let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
        return Some(String::from_utf16_lossy(buf.get(..end)?));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_a_path_with_spaces() {
        let cmd = autostart_command(Path::new(r"C:\Program Files\ScreenSense\screensense.exe"));
        assert_eq!(
            cmd,
            r#""C:\Program Files\ScreenSense\screensense.exe" daemon start"#
        );
    }

    #[test]
    fn command_strips_the_verbatim_prefix() {
        assert_eq!(
            autostart_command(Path::new(r"\\?\C:\tools\screensense.exe")),
            r#""C:\tools\screensense.exe" daemon start"#
        );
        assert_eq!(
            autostart_command(Path::new(r"\\?\UNC\srv\share\screensense.exe")),
            r#""\\srv\share\screensense.exe" daemon start"#
        );
    }

    #[test]
    fn own_pid_is_alive_and_zero_is_not() {
        assert!(pid_alive(std::process::id()));
        assert!(!pid_alive(0));
    }
}
