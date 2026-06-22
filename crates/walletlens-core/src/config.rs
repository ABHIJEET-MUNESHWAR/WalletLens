//! Engine configuration.

/// Tunables for the [`IntelligenceEngine`](crate::IntelligenceEngine).
#[derive(Debug, Clone, Copy)]
pub struct IntelligenceConfig {
    /// Token-bucket capacity for ingest back-pressure.
    pub ingest_capacity: u32,
    /// Token-bucket refill rate (transfers per second).
    pub ingest_refill_per_sec: f64,
    /// Default page size for "recent" queries.
    pub recent_limit: usize,
    /// Batch size at or above which scoring switches to a parallel
    /// (`rayon`) scan. Below it, a sequential scan avoids pool overhead.
    pub parallel_threshold: usize,
}

impl Default for IntelligenceConfig {
    fn default() -> Self {
        Self {
            ingest_capacity: 1024,
            ingest_refill_per_sec: 512.0,
            recent_limit: 50,
            parallel_threshold: 256,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let c = IntelligenceConfig::default();
        assert!(c.ingest_capacity > 0);
        assert!(c.ingest_refill_per_sec > 0.0);
        assert!(c.recent_limit > 0);
        assert!(c.parallel_threshold > 0);
    }
}
