//! The calling thread's own CPU time, for performance gates (Apex's AP-SHOTS-09).
//!
//! Wall time on a shared machine also counts every moment the OS gave the core to another process, which moves a
//! median by tens of percent from run to run and says nothing about the app. The cycles the thread itself spent
//! (`QueryThreadCycleTime`) are what a budget is about: on an idle machine the two agree.

use std::time::Instant;

use windows::Win32::System::Threading::GetCurrentThread;
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

/// Cycles per millisecond, found once by spinning, and the way to turn a cycle count into milliseconds.
#[derive(Debug, Clone, Copy)]
pub struct ThreadClock {
    cycles_per_ms: f64,
}

impl ThreadClock {
    /// Spins the calling thread seven times for 15 ms against the wall clock; the fastest ratio wins, because a spin
    /// the OS interrupted counts fewer cycles per wall millisecond, never more. `None` when the cycle counter isn't
    /// there (callers fall back to wall time).
    pub fn calibrate() -> Option<ThreadClock> {
        let mut best = 0.0_f64;
        for _ in 0..7 {
            let c0 = cycles()?;
            let t0 = Instant::now();
            while t0.elapsed().as_secs_f64() < 0.015 {
                std::hint::spin_loop();
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            best = best.max((cycles()?.saturating_sub(c0)) as f64 / ms);
        }
        (best > 0.0).then_some(ThreadClock { cycles_per_ms: best })
    }

    /// Milliseconds of CPU the calling thread has spent since `start` (a value from [`cycles`]).
    pub fn ms_since(&self, start: u64) -> f64 {
        cycles().map_or(0.0, |now| now.saturating_sub(start) as f64 / self.cycles_per_ms)
    }

    /// `after` minus `before`, both from [`cycles`], in milliseconds.
    pub fn ms_between(&self, before: u64, after: u64) -> f64 {
        after.saturating_sub(before) as f64 / self.cycles_per_ms
    }
}

/// The calling thread's cycle count so far.
pub fn cycles() -> Option<u64> {
    let mut count = 0u64;
    // SAFETY: GetCurrentThread returns a pseudo handle that needs no closing; `count` is a local the call fills.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &raw mut count) }.ok()?;
    Some(count)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn spinning_costs_cpu_and_sleeping_does_not() {
        let clock = ThreadClock::calibrate().expect("the cycle counter is there on Windows");
        let c0 = cycles().unwrap();
        let t0 = Instant::now();
        while t0.elapsed().as_millis() < 30 {
            std::hint::spin_loop();
        }
        let spun = clock.ms_since(c0);
        assert!((20.0..45.0).contains(&spun), "30 ms of spinning read as {spun} ms");
        let c1 = cycles().unwrap();
        let (_keep, wait) = std::sync::mpsc::channel::<()>();
        wait.recv_timeout(std::time::Duration::from_millis(40)).ok();
        assert!(clock.ms_since(c1) < 5.0, "40 ms of sleeping must read as almost no CPU");
    }
}
