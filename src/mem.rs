//! Process memory: reading the figure Task Manager shows, and handing unused
//! pages back to the OS.
//!
//! Trimming the working set does not free anything the app still owns. It
//! moves pages that have not been touched recently (start-up code, graphics
//! driver set-up, decoded images that are already on the GPU) out of RAM. If
//! one of them is needed again Windows brings it back, usually from memory it
//! has not reused yet, so the cost is small. It is what keeps the Task
//! Manager figure close to what the app actually uses.

/// Memory use of this process, in bytes.
pub struct Usage {
    /// Private working set: the "Memory" column in Task Manager's Processes
    /// tab. On Linux this is resident anonymous memory, the nearest match.
    pub private: u64,
    /// Everything resident, including shared libraries.
    pub total: u64,
}

#[cfg(windows)]
mod sys {
    use super::Usage;
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
        // PROCESS_MEMORY_COUNTERS_EX2 (Windows 10 21H2 and later).
        private_working_set_size: usize,
        shared_commit_usage: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn SetProcessWorkingSetSize(process: *mut c_void, min: usize, max: usize) -> i32;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, cb: u32) -> i32;
    }

    pub fn trim() {
        // (-1, -1) asks Windows to remove as many pages as it can from the
        // working set. They stay owned by the process and come back on use.
        unsafe {
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    pub fn usage() -> Option<Usage> {
        let mut c = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0;
        if !ok {
            return None;
        }
        // Older Windows fills only the first part; fall back to the private
        // commit, which is close to Task Manager's figure.
        let private = if c.private_working_set_size > 0 { c.private_working_set_size } else { c.private_usage };
        Some(Usage { private: private as u64, total: c.working_set_size as u64 })
    }
}

#[cfg(not(windows))]
mod sys {
    use super::Usage;

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }

    pub fn trim() {
        // Return freed heap pages to the OS.
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        unsafe {
            malloc_trim(0);
        }
    }

    pub fn usage() -> Option<Usage> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb = |key: &str| -> Option<u64> {
            let line = status.lines().find(|l| l.starts_with(key))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|v| v * 1024)
        };
        Some(Usage { private: kb("RssAnon:")?, total: kb("VmRSS:")? })
    }
}

pub use sys::{trim, usage};
