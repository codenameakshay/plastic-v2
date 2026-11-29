use std::process::Command;

const MAX_WORKERS: usize = 10;
const ACTIVE_WORKERS: usize = 4;
const ACTIVE_IDLE_SECONDS: u64 = 60;
const MIB: u64 = 1024 * 1024;
// A 1080p Kitchen worker's Chromium processes peak at about 0.64 GiB of RSS
// (including shared pages). Leave room for Node, larger pages and the editor.
const WORKER_BYTES: u64 = 768 * MIB;
const MEMORY_RESERVE: u64 = 2048 * MIB;

#[derive(Debug)]
struct Host {
    cores: usize,
    idle_target: usize,
    preferred: usize,
    load: Option<f64>,
    hid_idle_seconds: Option<u64>,
    available_bytes: Option<u64>,
}

fn idle_target(logical_cores: usize) -> usize {
    (logical_cores / 2).clamp(1, 8)
}

impl Host {
    fn workers(&self) -> usize {
        let interactive = self.hid_idle_seconds.is_none_or(|idle| idle < ACTIVE_IDLE_SECONDS);
        let ceiling = if interactive { ACTIVE_WORKERS } else { MAX_WORKERS };
        let load_limit = self.load.filter(|load| load.is_finite() && *load >= 0.0).map_or(ACTIVE_WORKERS, |load| {
            let used = load.ceil() as usize;
            let headroom = self.cores.saturating_sub(used).div_ceil(2) + 2;
            let light_load_target = self.idle_target.saturating_sub(used.saturating_sub(self.cores / 4));
            headroom.max(light_load_target)
        });
        let memory_limit = self.available_bytes.map_or(ACTIVE_WORKERS, |bytes| {
            (bytes.saturating_sub(MEMORY_RESERVE) / WORKER_BYTES) as usize
        });
        self.preferred.max(self.idle_target).min(ceiling).min(load_limit).min(memory_limit).max(1)
    }

    fn read() -> Self {
        let fallback = std::thread::available_parallelism().map_or(1, usize::from);
        let mut host = Self {
            cores: fallback,
            idle_target: idle_target(fallback),
            preferred: fallback,
            load: None,
            hid_idle_seconds: None,
            available_bytes: None,
        };
        if !cfg!(target_os = "macos") {
            return host;
        }
        let sysctl = |key| output("/usr/sbin/sysctl", &["-n", key]);
        if let Some(cores) = sysctl("hw.physicalcpu").and_then(|s| s.trim().parse::<usize>().ok()).filter(|&n| n > 0) {
            host.cores = cores;
        }
        let core_count = |key| sysctl(key).and_then(|s| s.trim().parse::<usize>().ok());
        host.idle_target = idle_target(core_count("hw.logicalcpu").unwrap_or(fallback));
        host.preferred = match (core_count("hw.perflevel0.physicalcpu"), core_count("hw.perflevel1.physicalcpu")) {
            (Some(performance), Some(efficiency)) if performance + efficiency == host.cores => {
                (performance + efficiency.div_ceil(2)).saturating_sub(2)
            }
            _ => host.cores.saturating_sub(2),
        };
        host.load = sysctl("vm.loadavg").and_then(|s| s.trim().trim_start_matches('{').split_whitespace().next()?.parse().ok());
        host.hid_idle_seconds = output("/usr/sbin/ioreg", &["-r", "-c", "IOHIDSystem", "-d", "1"])
            .and_then(|s| s.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                if key.trim() != "\"HIDIdleTime\"" { return None; }
                value.trim().parse::<u64>().ok()
            }))
            .map(|ns| ns / 1_000_000_000);
        // macOS estimates the memory we can use without increasing pressure.
        // Pages marked "free" by vm_stat alone exclude reclaimable file cache.
        host.available_bytes = sysctl("hw.memsize").and_then(|s| s.trim().parse::<u64>().ok())
            .zip(output("/usr/bin/memory_pressure", &["-Q"]).and_then(|s| s.lines().find_map(|line| {
                let percent = line.trim().strip_prefix("System-wide memory free percentage: ")?.strip_suffix('%')?;
                percent.parse::<u64>().ok().filter(|&n| n <= 100)
            })))
            .map(|(bytes, percent)| bytes.saturating_mul(percent) / 100);
        host
    }
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let result = Command::new(program).args(args).env("LC_ALL", "C").output().ok()?;
    if !result.status.success() { return None; }
    String::from_utf8(result.stdout).ok()
}

fn explicit_workers(value: Option<&str>) -> Option<usize> {
    value.and_then(|s| s.trim().parse::<usize>().ok()).filter(|&n| n > 0).map(|n| n.min(MAX_WORKERS))
}

pub(super) fn select(requested: usize, automatic: bool) -> usize {
    explicit_workers(std::env::var("PLASTIC_CODE_WORKERS").ok().as_deref())
        .unwrap_or_else(|| if automatic { Host::read().workers() } else { requested.clamp(1, MAX_WORKERS) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p5_idle_uses_heterogeneous_headroom_and_active_or_busy_leaves_more() {
        let mut host = Host { cores: 18, idle_target: idle_target(18), preferred: 10, load: Some(1.2), hid_idle_seconds: Some(60),
            available_bytes: Some(16 * 1024 * MIB) };
        assert_eq!(host.workers(), 10);
        host.hid_idle_seconds = Some(59);
        assert_eq!(host.workers(), 4);
        host.hid_idle_seconds = Some(600);
        host.load = Some(15.2);
        assert_eq!(host.workers(), 3);
        host.load = Some(25.0);
        assert_eq!(host.workers(), 2);
    }

    #[test]
    fn p5_memory_pressure_limits_workers_and_missing_signals_fail_conservatively() {
        let mut host = Host { cores: 18, idle_target: idle_target(18), preferred: 10, load: None, hid_idle_seconds: None, available_bytes: None };
        assert_eq!(host.workers(), 4);
        host.available_bytes = Some(MEMORY_RESERVE + 2 * WORKER_BYTES);
        assert_eq!(host.workers(), 2);
        host.available_bytes = Some(0);
        assert_eq!(host.workers(), 1);
        host.preferred = 0;
        assert_eq!(host.workers(), 1);
    }

    #[test]
    fn p5_idle_at_least_half_the_logical_cores_up_to_eight() {
        let mut host = Host { cores: 8, idle_target: idle_target(16), preferred: 6, load: Some(2.0),
            hid_idle_seconds: Some(900), available_bytes: Some(16 * 1024 * MIB) };
        assert_eq!(host.workers(), 8);
        host.load = Some(8.0);
        assert_eq!(host.workers(), 2);
        host.load = Some(1.0);
        host.available_bytes = Some(MEMORY_RESERVE + 3 * WORKER_BYTES);
        assert_eq!(host.workers(), 3);
    }

    #[test]
    fn p5_override_is_positive_and_bounded() {
        assert_eq!(explicit_workers(Some("4")), Some(4));
        assert_eq!(explicit_workers(Some("99")), Some(10));
        for value in [None, Some(""), Some("0"), Some("-1"), Some("auto")] {
            assert_eq!(explicit_workers(value), None);
        }
    }
}
