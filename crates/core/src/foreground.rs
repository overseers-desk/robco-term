//! The name of the program in the foreground of a local session, which a
//! channel slot shows when the session has sent no title of its own.
//!
//! Unix asks the tty: the master's foreground process group
//! (`tcgetpgrp`), then that process's name, from `/proc/<pid>/comm` on
//! Linux and the executable's path (`proc_pidpath`) on macOS. rio-vt's
//! `teletypewriter` already does exactly this for Rio's own tab titles, so
//! the Unix arm calls it rather than keeping a second copy.
//!
//! Windows has no foreground group on a console. As WezTerm does, the arm
//! walks the spawned shell's process tree (a Toolhelp32 snapshot) and takes
//! the most recently started descendant, else the shell itself, by its
//! executable's file stem.

use rio_vt::teletypewriter::Pty;

/// What runs in the foreground of `pty`'s session, or `None` when it cannot
/// be told.
#[cfg(unix)]
pub(crate) fn program_name(pty: &Pty) -> Option<String> {
    let name = rio_vt::teletypewriter::foreground_process_name(*pty.child.id, *pty.child.pid as u32);
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// What runs in the foreground of `pty`'s session, or `None` when it cannot
/// be told.
#[cfg(windows)]
pub(crate) fn program_name(pty: &Pty) -> Option<String> {
    let shell = pty.child_watcher().pid()?.get();
    let processes = windows::snapshot();
    newest_descendant(shell, &processes, windows::started)
}

/// One process as a snapshot lists it.
#[cfg(any(windows, test))]
struct Process {
    pid: u32,
    parent: u32,
    exe: String,
}

/// The file stem of the most recently started process under `shell` in
/// `processes`, else of `shell` itself. `started` answers when a process
/// started, in any unit that orders; a process it cannot answer for is
/// passed over, along with whatever runs under it.
///
/// Parent ids are not handles: Windows reuses an exited parent's id, so a
/// process listing a parent that started after it is someone else's child
/// and is not followed.
#[cfg(any(windows, test))]
fn newest_descendant(
    shell: u32,
    processes: &[Process],
    started: impl Fn(u32) -> Option<u64>,
) -> Option<String> {
    let stem = |exe: &str| {
        std::path::Path::new(exe)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let shell_exe = processes.iter().find(|p| p.pid == shell)?.exe.as_str();
    let mut newest: Option<(u64, &str)> = None;
    let Some(shell_started) = started(shell) else {
        return stem(shell_exe);
    };
    let mut frontier = vec![(shell, shell_started)];
    let mut seen = vec![shell];
    while let Some((parent, parent_started)) = frontier.pop() {
        for child in processes.iter().filter(|p| p.parent == parent && p.pid != parent) {
            if seen.contains(&child.pid) {
                continue;
            }
            let Some(at) = started(child.pid) else { continue };
            if at < parent_started {
                continue;
            }
            seen.push(child.pid);
            frontier.push((child.pid, at));
            if newest.is_none_or(|(when, _)| at >= when) {
                newest = Some((at, child.exe.as_str()));
            }
        }
    }
    stem(newest.map_or(shell_exe, |(_, exe)| exe))
}

#[cfg(windows)]
mod windows {
    use super::Process;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// Every process on the machine, with its parent and executable name.
    pub(super) fn snapshot() -> Vec<Process> {
        let mut out = Vec::new();
        // SAFETY: plain Win32 calls on a snapshot handle this function owns
        // and closes; the entry is sized as Process32FirstW requires.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return out;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut entry) != 0;
            while ok {
                let name = &entry.szExeFile;
                let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                out.push(Process {
                    pid: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    exe: String::from_utf16_lossy(&name[..len]),
                });
                ok = Process32NextW(snap, &mut entry) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    /// When `pid` started, as a FILETIME's 100 ns ticks.
    pub(super) fn started(pid: u32) -> Option<u64> {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: the handle is checked, used once and closed here.
        let ok = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let ok = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user);
            CloseHandle(handle);
            ok != 0
        };
        ok.then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }
}

#[cfg(test)]
mod tests {
    use super::{newest_descendant, Process};

    fn p(pid: u32, parent: u32, exe: &str) -> Process {
        Process { pid, parent, exe: exe.to_string() }
    }

    /// Start times by pid, for the tests: the pid itself, except where a
    /// test says otherwise.
    fn by_pid(pid: u32) -> Option<u64> {
        Some(u64::from(pid))
    }

    #[test]
    fn a_shell_with_nothing_under_it_is_its_own_name() {
        let procs = [p(1, 0, "wininit.exe"), p(10, 1, "pwsh.exe")];
        assert_eq!(newest_descendant(10, &procs, by_pid).as_deref(), Some("pwsh"));
    }

    #[test]
    fn the_most_recently_started_descendant_wins_at_any_depth() {
        let procs = [
            p(10, 1, "cmd.exe"),
            p(20, 10, "git.exe"),
            p(30, 20, "less.exe"),
            p(25, 10, "ping.exe"),
            p(99, 1, "explorer.exe"),
        ];
        assert_eq!(newest_descendant(10, &procs, by_pid).as_deref(), Some("less"));
    }

    #[test]
    fn a_reused_parent_id_is_not_followed() {
        // 40 names the shell as its parent but started before it: the id
        // belonged to another process when 40 was born.
        let procs = [p(10, 1, "cmd.exe"), p(40, 10, "stale.exe")];
        let started = |pid| Some(if pid == 40 { 5 } else { u64::from(pid) });
        assert_eq!(newest_descendant(10, &procs, started).as_deref(), Some("cmd"));
    }

    #[test]
    fn a_process_that_cannot_be_asked_is_passed_over() {
        let procs = [p(10, 1, "cmd.exe"), p(50, 10, "elevated.exe")];
        let started = |pid| (pid != 50).then_some(u64::from(pid));
        assert_eq!(newest_descendant(10, &procs, started).as_deref(), Some("cmd"));
    }

    #[test]
    fn a_shell_missing_from_the_snapshot_is_no_answer() {
        assert_eq!(newest_descendant(10, &[p(1, 0, "x.exe")], by_pid), None);
    }
}
