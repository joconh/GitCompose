/// Cumulative CPU counters at one instant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuSample {
    /// Time used by the container.
    pub total: u64,
    /// Time elapsed on the whole host.
    pub system: u64,
}

/// CPU use between two samples as a percentage of one core, two decimals.
pub fn cpu_percent(previous: CpuSample, current: CpuSample, online_cpus: u32) -> f64 {
    let used = current.total.saturating_sub(previous.total) as f64;
    let elapsed = current.system.saturating_sub(previous.system) as f64;
    if used == 0.0 || elapsed == 0.0 {
        return 0.0;
    }
    let percent = used / elapsed * f64::from(online_cpus.max(1)) * 100.0;
    (percent * 100.0).round() / 100.0
}
