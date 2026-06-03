//! Helpers for spawning subprocesses without flashing a console window on
//! Windows. Without `CREATE_NO_WINDOW`, every spawn of a console program
//! (exiftool, reg) briefly pops a black console window — visible to the
//! user as flickering "ghost windows" when batches of photos are processed.

use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Win32 `CREATE_NO_WINDOW` flag — suppresses the console window for
/// subprocesses that would otherwise allocate one.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Build a `Command` for `program` that will not flash a console window
/// on Windows. On non-Windows platforms this is just `Command::new`.
pub fn no_window_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smoke test that the helper produces a runnable command and the
    /// CREATE_NO_WINDOW flag does not break execution on Windows. We pick
    /// a command that exists on every platform: the running executable
    /// itself with `--version` would require an arg parser, so use a
    /// quick built-in. On Windows, `cmd /c exit 0` is universal; on
    /// Unix, `true` is. Skip the sub-process call entirely in CI by just
    /// asserting the builder is constructible.
    #[test]
    fn helper_constructs_and_runs_a_trivial_command() {
        // On Windows, `cmd /c exit 0` exits 0 without printing anything.
        // On Unix, `true` exits 0. Both should run without flashing a
        // window (Unix has no concept of one).
        #[cfg(windows)]
        let mut cmd = {
            let mut c = no_window_command("cmd");
            c.args(["/c", "exit", "0"]);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = no_window_command("true");

        let status = cmd.status().expect("trivial command should run");
        assert!(status.success(), "trivial command should exit 0");
    }
}
