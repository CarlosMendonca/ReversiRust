use core::sync::atomic::{AtomicU32, Ordering};

static ENTROPY_COUNTER: AtomicU32 = AtomicU32::new(1);

/// Lightweight SplitMix64 PRNG with zero external dependencies (`no_std`-compatible).
#[derive(Debug, Clone)]
pub(crate) struct Rng {
    state: u64,
}

impl Rng {
    #[cfg(feature = "std")]
    pub(crate) fn from_entropy() -> Self {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        use std::time::{SystemTime, UNIX_EPOCH};

        let mut hasher = RandomState::new().build_hasher();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let counter = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed) as u64;
        hasher.write_u64(nanos ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        Self::with_seed(hasher.finish())
    }

    #[cfg(not(feature = "std"))]
    pub(crate) fn from_entropy() -> Self {
        let counter = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed) as u64;
        Self::with_seed(counter.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }

    pub(crate) fn with_seed(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a uniformly distributed value in `0..upper_bound` using rejection sampling.
    pub(crate) fn next_usize(&mut self, upper_bound: usize) -> usize {
        assert!(upper_bound > 0, "upper_bound must be > 0");
        if upper_bound == 1 {
            return 0;
        }
        let bound = upper_bound as u64;
        let threshold = (u64::MAX - bound + 1) % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return (value % bound) as usize;
            }
        }
    }
}
