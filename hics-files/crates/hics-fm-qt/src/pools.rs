//! Process-wide admission budgets. Never grow a queue from an unbounded environment value.
use std::sync::OnceLock;
static POOLS: OnceLock<Pools> = OnceLock::new();

/// Reuse the standalone runtime's CPU query for all pool defaults.
pub fn initialize_pools(cpu: std::num::NonZeroUsize) {
    POOLS.get_or_init(|| limits(cpu.get(), |name| std::env::var(name).ok()));
}

fn pools() -> &'static Pools {
    POOLS.get_or_init(|| {
        limits(std::thread::available_parallelism().map_or(1, usize::from), |name| {
            std::env::var(name).ok()
        })
    })
}

struct Pools {
    blocking: usize,
    thumbs: usize,
    index: u32,
}

fn limits(cpu: usize, read: impl Fn(&str) -> Option<String>) -> Pools {
    let get = |key, low, high, default| {
        read(key)
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| (low..=high).contains(n))
            .unwrap_or(default)
    };
    Pools {
        blocking: get("HICS_FM_POOL_BLOCKING", 2, 8, cpu.clamp(2, 8)),
        thumbs: get("HICS_FM_POOL_THUMBS", 1, 4, (cpu / 2).clamp(1, 4)),
        index: u32::try_from(get("HICS_FM_POOL_INDEX", 1, 4, 1)).unwrap_or(1),
    }
}

/// Blocking worker limit for the application-owned runtime.
pub fn blocking_limit() -> usize {
    pools().blocking
}
pub(crate) fn thumbs() -> usize {
    pools().thumbs
}
pub(crate) fn index() -> u32 {
    pools().index
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_pool_overrides() {
        for (cpu, b, t) in [(1, 2, 1), (6, 6, 3), (64, 8, 4)] {
            for bad in ["", "0", "999", "-1", "bad"] {
                let p = limits(cpu, |_| Some(bad.into()));
                assert_eq!((p.blocking, p.thumbs, p.index), (b, t, 1));
            }
        }
        let p = limits(1, |key| {
            Some(
                match key {
                    "HICS_FM_POOL_BLOCKING" => "7",
                    "HICS_FM_POOL_THUMBS" => "3",
                    "HICS_FM_POOL_INDEX" => "2",
                    _ => "",
                }
                .into(),
            )
        });
        assert_eq!((p.blocking, p.thumbs, p.index), (7, 3, 2));
    }
}
