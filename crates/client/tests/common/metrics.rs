//! Thread count and working set of the test process, for the soak test.
//!
//! Windows has no std API for either, so a small `windows-sys` call is used
//! (a dev-dependency only); elsewhere `/proc` is read.

/// Thread count and working set of this process.
#[derive(Clone, Copy, Debug)]
pub struct ProcessMetrics {
    pub threads: u32,
    pub working_set_kib: u64,
}

/// Reads this process's metrics; `None` if the platform call fails.
#[cfg(windows)]
pub fn process_metrics() -> Option<ProcessMetrics> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let pid = std::process::id();

    // SAFETY: plain FFI on structs owned by this function, with the size
    // fields set as the API requires; the snapshot handle is closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot.is_null() || snapshot as isize == -1 {
            return None;
        }

        // The snapshot lists every thread of the system; keep ours.
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut threads = 0;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == pid {
                threads += 1;
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);

        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) == 0 {
            return None;
        }

        Some(ProcessMetrics {
            threads,
            working_set_kib: counters.WorkingSetSize as u64 / 1024,
        })
    }
}

/// Reads this process's metrics from `/proc`.
#[cfg(not(windows))]
pub fn process_metrics() -> Option<ProcessMetrics> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = |name: &str| -> Option<u64> {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };

    Some(ProcessMetrics {
        threads: u32::try_from(field("Threads:")?).ok()?,
        working_set_kib: field("VmRSS:")?,
    })
}
