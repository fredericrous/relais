//! The doubling wait and its jitter, shared by every retry that backs off.

use crate::rng::SplitMix64;

/// The `nth` wait of a doubling series, counted from 1: `base`, twice it,
/// and so on, never above `ceiling`. A `nth` of 0 reads as 1.
pub fn doubling(base: u64, ceiling: u64, nth: u32) -> u64 {
    let factor = 1u64.checked_shl(nth.saturating_sub(1)).unwrap_or(u64::MAX);
    base.saturating_mul(factor).min(ceiling)
}

/// Equal jitter: half of `wait` fixed and the rest drawn, so the answer lies
/// in `[wait / 2, wait]`.
pub fn equal_jitter(wait: u64, rng: &mut SplitMix64) -> u64 {
    let half = wait / 2;
    half + rng.below((wait - half).saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_doubles_from_its_base_to_its_ceiling() {
        let waits: Vec<u64> = (1..=6).map(|nth| doubling(60, 600, nth)).collect();
        assert_eq!(waits, [60, 120, 240, 480, 600, 600]);
        assert_eq!(doubling(60, 600, 0), 60);
        assert_eq!(doubling(60, 600, u32::MAX), 600);
    }

    #[test]
    fn a_seeded_jitter_stays_between_half_the_wait_and_the_wait() {
        let mut rng = SplitMix64::new(7);
        for nth in 1..=8 {
            let wait = doubling(60, 600, nth);
            let draws: Vec<u64> = (0..200).map(|_| equal_jitter(wait, &mut rng)).collect();
            assert!(
                draws.iter().all(|d| (wait / 2..=wait).contains(d)),
                "{wait}"
            );
            assert!(draws.iter().any(|d| *d != draws[0]), "{wait}");
        }
    }
}
