//! Current-run embedding measurements; never persisted in the published index.
use crate::indexing::{config::EmbeddingConfig, embed::RetryStats};
use std::time::Duration;

/// Measurements for changed skills and reused records in one rebuild.
#[derive(Debug, Default)]
pub struct RebuildStats {
    /// Distinct skill inputs sent for embedding, excluding retries.
    pub attempted: usize,
    /// Unchanged records whose stored vectors were reused.
    pub reused: usize,
    /// Skills without valid vectors after the final attempt.
    pub failed: usize,
    /// Observed vector length, including reused records.
    pub vector_length: Option<usize>,
    elapsed: Duration,
    minimum_ms: Option<f64>,
    maximum_ms: Option<f64>,
}

impl RebuildStats {
    /// Assign a batch's wall time evenly to its inputs, retaining a weighted mean.
    pub fn record_batch(&mut self, elapsed: Duration, inputs: usize) {
        if inputs == 0 {
            return;
        }
        let per_skill = elapsed.as_secs_f64() * 1000.0 / inputs as f64;
        self.attempted += inputs;
        self.elapsed += elapsed;
        self.minimum_ms = Some(self.minimum_ms.map_or(per_skill, |old| old.min(per_skill)));
        self.maximum_ms = Some(self.maximum_ms.map_or(per_skill, |old| old.max(per_skill)));
    }

    /// Render one diagnostic summary without credentials or endpoint URLs.
    pub fn render(&self, settings: &EmbeddingConfig, retries: RetryStats) -> String {
        let dimension = self
            .vector_length
            .map_or_else(|| "n/a".into(), |value| value.to_string());
        let mut output = format!(
            "Summary:\n  Mode: {} / {}\n  Vector length: {dimension}\n  Attempted skills: {}\n  Reused skills: {}\n  Indexing time per skill (batch-amortized, ms): {}\n",
            settings.provider,
            settings.model_name(),
            self.attempted,
            self.reused,
            self.timing()
        );
        if settings.provider == "api" {
            output.push_str(&format!(
                "  API failed skills: {}\n  API retried skills: {}\n  API retry requests: {}\n",
                self.failed, retries.retried_skills, retries.retry_requests
            ));
        }
        output
    }

    fn timing(&self) -> String {
        match (self.minimum_ms, self.maximum_ms) {
            (Some(minimum), Some(maximum)) => format!(
                "min={minimum:.3}, max={maximum:.3}, average={:.3}",
                self.elapsed.as_secs_f64() * 1000.0 / self.attempted as f64
            ),
            _ => "n/a (no skills embedded)".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_timing_weighted_average() {
        // Batch size must not turn the arithmetic mean into an average of batch averages.
        let mut stats = RebuildStats::default();
        stats.record_batch(Duration::from_secs(100), 0);
        assert_eq!(stats.timing(), "n/a (no skills embedded)");
        stats.record_batch(Duration::from_millis(4), 2);
        stats.record_batch(Duration::from_millis(1), 1);
        assert_eq!(stats.attempted, 3);
        assert_eq!(stats.timing(), "min=1.000, max=2.000, average=1.667");
    }
}
