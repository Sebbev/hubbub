//! Process CPU time and memory, read from the OS.

use std::time::Duration;

pub fn cpu_time() -> Duration {
    #[cfg(unix)]
    unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        let time = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
        time(usage.ru_utime) + time(usage.ru_stime)
    }
    #[cfg(not(unix))]
    Duration::ZERO // TODO: GetProcessTimes, when this runs on Windows.
}

/// What Activity Monitor calls "Memory"; on Apple silicon it includes GPU memory.
pub fn footprint_mb() -> f64 {
    #[cfg(target_os = "macos")]
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            &mut info as *mut _ as *mut libc::rusage_info_t,
        );
        info.ri_phys_footprint as f64 / 1048576.0
    }
    #[cfg(not(target_os = "macos"))]
    f64::NAN // TODO: PSS on Linux, private bytes on Windows.
}
