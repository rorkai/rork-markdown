//! Measures the processor time of the current thread, which the timing tests compare.
//!
//! Wall-clock time also counts the time a thread waits for a processor. On a busy machine that
//! wait grows with the length of a call, so a linear call can look quadratic.

use std::time::Duration;

/// Returns the processor time that the current thread has used since it started.
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
pub fn thread_time() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(
        u64::try_from(time.tv_sec).unwrap_or_default(),
        u32::try_from(time.tv_nsec).unwrap_or_default(),
    )
}

/// Returns the wall-clock time since the first call, on a system without a clock for the
/// processor time of a thread.
///
/// The timing tests then count the time that a thread waits for a processor too, so they can
/// fail on a busy machine.
#[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
pub fn thread_time() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}
