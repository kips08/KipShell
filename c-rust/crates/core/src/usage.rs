//! CPU load from two `GetSystemTimes` samples, and a short history for the graph.

use std::collections::VecDeque;

pub const HISTORY: usize = 60;

/// System times in 100-ns ticks; `kernel` includes idle, as Windows reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

/// Busy share 0..1 between two samples; None when no time passed (or the counters went back).
pub fn cpu_percent(prev: CpuTimes, now: CpuTimes) -> Option<f32> {
    let total = now.kernel.checked_sub(prev.kernel)? + now.user.checked_sub(prev.user)?;
    let idle = now.idle.checked_sub(prev.idle)?;
    if total == 0 {
        return None;
    }
    Some((total.saturating_sub(idle) as f32 / total as f32).clamp(0.0, 1.0))
}

/// The last `HISTORY` samples, oldest first.
#[derive(Clone, Debug, Default)]
pub struct History(VecDeque<f32>);

impl History {
    pub fn push(&mut self, v: f32) {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0.push_back(v);
    }

    pub fn values(&self) -> Vec<f32> {
        self.0.iter().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_share_is_total_minus_idle_over_total() {
        let a = CpuTimes { idle: 1000, kernel: 2000, user: 1000 };
        let b = CpuTimes { idle: 1300, kernel: 2300, user: 1100 };
        // total 400, idle 300 -> 25 % busy
        assert!((cpu_percent(a, b).unwrap() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn no_elapsed_time_or_wrapped_counters_give_none() {
        let a = CpuTimes { idle: 5, kernel: 10, user: 10 };
        assert_eq!(cpu_percent(a, a), None);
        assert_eq!(cpu_percent(a, CpuTimes { idle: 6, kernel: 9, user: 12 }), None);
    }

    #[test]
    fn history_keeps_only_the_last_sixty() {
        let mut h = History::default();
        for i in 0..70 {
            h.push(i as f32);
        }
        let v = h.values();
        assert_eq!(v.len(), HISTORY);
        assert_eq!(v[0], 10.0);
        assert_eq!(v[59], 69.0);
    }
}
