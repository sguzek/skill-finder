//! Numbers about one index build, shown to the user at the end of the build.
//!
//! The build code fills in `RebuildStats` while it works, and this module turns it into text.
//! The numbers describe only the current run. They must never be stored in the published
//! index. The specification treats them as diagnostic output only.
use crate::i18n::{msg, t};
use std::time::Duration;

/// Measurements for changed skills and reused records in one rebuild.
#[derive(Debug, Default)]
pub struct RebuildStats {
    pub(crate) seconds: std::collections::HashMap<String, f64>,
    /// Distinct skill inputs sent for embedding.
    pub attempted: usize,
    /// Unchanged records whose stored vectors were reused.
    pub reused: usize,
    /// Observed vector length, including reused records.
    pub vector_length: Option<usize>,
    elapsed: Duration,
    minimum_ms: Option<f64>,
    maximum_ms: Option<f64>,
}

impl RebuildStats {
    /// Add one embedding batch to the totals.
    ///
    /// The model embeds many skills per call, so only the batch time is known. The time is
    /// shared evenly between the skills. The totals keep the sum of all times,
    /// so the final mean is correct when the batches have different sizes.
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

    /// Render the model name, vector size, counts and timings as text for the user.
    pub fn render(&self) -> String {
        let dimension = self.vector_length.map_or_else(
            || t!(msg::INDEXING_SUMMARY_NOT_AVAILABLE),
            |value| value.to_string(),
        );
        t!(
            msg::INDEXING_SUMMARY_BLOCK,
            model = crate::encoder::MODEL,
            dimension = dimension,
            attempted = self.attempted,
            reused = self.reused,
            timing = self.timing()
        )
    }

    /// Text for the per-skill timing. It says so when no skill was embedded (all were reused).
    fn timing(&self) -> String {
        match (self.minimum_ms, self.maximum_ms) {
            (Some(minimum), Some(maximum)) => t!(
                msg::INDEXING_SUMMARY_TIMING,
                minimum = format!("{minimum:.3}"),
                maximum = format!("{maximum:.3}"),
                average = format!(
                    "{:.3}",
                    self.elapsed.as_secs_f64() * 1000.0 / self.attempted as f64
                )
            ),
            _ => t!(msg::INDEXING_SUMMARY_NO_SKILLS_EMBEDDED),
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
