//! Streaming feature extraction for signal processing.
//! All features operate in O(1) per update (constant time, no full recomputation).
//! Designed for real-time signal pipelines where recomputing over full windows is too slow.

use std::collections::VecDeque;

/// Rolling statistics computed in O(1) per update.
/// Tracks sum and sum-of-squares for numerically stable incremental variance.
#[derive(Debug)]
pub struct RollingStats {
    window: usize,
    values: VecDeque<f64>,
    sum: f64,
    sum_sq: f64,
}

impl RollingStats {
    pub fn new(window: usize) -> Self {
        assert!(window > 0, "window must be > 0");
        Self {
            window,
            values: VecDeque::with_capacity(window),
            sum: 0.0,
            sum_sq: 0.0,
        }
    }

    pub fn update(&mut self, value: f64) {
        if self.values.len() == self.window {
            let old = self.values.pop_front().unwrap();
            self.sum -= old;
            self.sum_sq -= old * old;
        }
        self.values.push_back(value);
        self.sum += value;
        self.sum_sq += value * value;
    }

    pub fn mean(&self) -> f64 {
        if self.values.is_empty() {
            return 0.0;
        }
        self.sum / self.values.len() as f64
    }

    pub fn variance(&self) -> f64 {
        let n = self.values.len();
        if n < 2 {
            return 0.0;
        }
        let mean = self.mean();
        ((self.sum_sq / n as f64) - mean * mean).max(0.0)
    }

    pub fn std_dev(&self) -> f64 {
        self.variance().max(0.0).sqrt()
    }

    /// (value - mean) / std_dev
    pub fn z_score(&self, value: f64) -> f64 {
        let sd = self.std_dev();
        if sd < 1e-15 {
            return 0.0;
        }
        (value - self.mean()) / sd
    }

    /// Whether the window is fully populated.
    pub fn is_ready(&self) -> bool {
        self.values.len() == self.window
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Rolling min/max tracker using monotonic deques (O(1) amortized).
#[derive(Debug)]
pub struct RollingMinMax {
    window: usize,
    values: VecDeque<f64>,
    /// Monotonic increasing deque: front is current minimum.
    min_deque: VecDeque<(usize, f64)>,
    /// Monotonic decreasing deque: front is current maximum.
    max_deque: VecDeque<(usize, f64)>,
    index: usize,
}

impl RollingMinMax {
    pub fn new(window: usize) -> Self {
        assert!(window > 0, "window must be > 0");
        Self {
            window,
            values: VecDeque::with_capacity(window),
            min_deque: VecDeque::new(),
            max_deque: VecDeque::new(),
            index: 0,
        }
    }

    pub fn update(&mut self, value: f64) {
        // Expire elements outside window
        let expire_before = if self.index >= self.window {
            self.index - self.window + 1
        } else {
            0
        };

        while let Some(&(idx, _)) = self.min_deque.front() {
            if idx < expire_before {
                self.min_deque.pop_front();
            } else {
                break;
            }
        }
        while let Some(&(idx, _)) = self.max_deque.front() {
            if idx < expire_before {
                self.max_deque.pop_front();
            } else {
                break;
            }
        }

        // Maintain monotonic increasing for min
        while let Some(&(_, v)) = self.min_deque.back() {
            if v >= value {
                self.min_deque.pop_back();
            } else {
                break;
            }
        }
        self.min_deque.push_back((self.index, value));

        // Maintain monotonic decreasing for max
        while let Some(&(_, v)) = self.max_deque.back() {
            if v <= value {
                self.max_deque.pop_back();
            } else {
                break;
            }
        }
        self.max_deque.push_back((self.index, value));

        if self.values.len() == self.window {
            self.values.pop_front();
        }
        self.values.push_back(value);
        self.index += 1;
    }

    pub fn min(&self) -> Option<f64> {
        self.min_deque.front().map(|&(_, v)| v)
    }

    pub fn max(&self) -> Option<f64> {
        self.max_deque.front().map(|&(_, v)| v)
    }

    /// max - min
    pub fn range(&self) -> Option<f64> {
        match (self.max(), self.min()) {
            (Some(mx), Some(mn)) => Some(mx - mn),
            _ => None,
        }
    }

    /// Relative position of the latest value within [min, max].
    /// 0.0 = at min, 1.0 = at max.
    pub fn percentile(&self) -> Option<f64> {
        let current = *self.values.back()?;
        let mn = self.min()?;
        let mx = self.max()?;
        let range = mx - mn;
        if range < 1e-15 {
            return Some(0.5);
        }
        Some((current - mn) / range)
    }
}

/// Rate of change (momentum) with configurable lookback.
#[derive(Debug)]
pub struct RateOfChange {
    lookback: usize,
    values: VecDeque<f64>,
}

impl RateOfChange {
    pub fn new(lookback: usize) -> Self {
        assert!(lookback > 0, "lookback must be > 0");
        Self {
            lookback,
            values: VecDeque::with_capacity(lookback + 1),
        }
    }

    pub fn update(&mut self, value: f64) {
        if self.values.len() == self.lookback + 1 {
            self.values.pop_front();
        }
        self.values.push_back(value);
    }

    /// (current - past) / past
    pub fn roc(&self) -> Option<f64> {
        if self.values.len() < self.lookback + 1 {
            return None;
        }
        let past = self.values[0];
        let current = *self.values.back().unwrap();
        if past.abs() < 1e-15 {
            return None;
        }
        Some((current - past) / past)
    }

    /// Log return: ln(current / past)
    pub fn log_return(&self) -> Option<f64> {
        if self.values.len() < self.lookback + 1 {
            return None;
        }
        let past = self.values[0];
        let current = *self.values.back().unwrap();
        if past <= 0.0 || current <= 0.0 {
            return None;
        }
        Some((current / past).ln())
    }
}

/// Entropy of value distribution within window (information content).
#[derive(Debug)]
pub struct RollingEntropy {
    window: usize,
    bins: usize,
    values: VecDeque<f64>,
}

impl RollingEntropy {
    pub fn new(window: usize, bins: usize) -> Self {
        assert!(window > 0, "window must be > 0");
        assert!(bins > 0, "bins must be > 0");
        Self {
            window,
            bins,
            values: VecDeque::with_capacity(window),
        }
    }

    pub fn update(&mut self, value: f64) {
        if self.values.len() == self.window {
            self.values.pop_front();
        }
        self.values.push_back(value);
    }

    /// Shannon entropy of the value distribution in the window.
    pub fn entropy(&self) -> f64 {
        if self.values.len() < 2 {
            return 0.0;
        }

        let mut min_val = f64::INFINITY;
        let mut max_val = f64::NEG_INFINITY;
        for &v in &self.values {
            if v < min_val {
                min_val = v;
            }
            if v > max_val {
                max_val = v;
            }
        }

        let range = max_val - min_val;
        if range < 1e-15 {
            // All values identical -> zero entropy
            return 0.0;
        }

        let mut counts = vec![0usize; self.bins];
        for &v in &self.values {
            let bin = ((v - min_val) / range * (self.bins as f64 - 1.0)).round() as usize;
            let bin = bin.min(self.bins - 1);
            counts[bin] += 1;
        }

        let n = self.values.len() as f64;
        let mut entropy = 0.0;
        for &c in &counts {
            if c > 0 {
                let p = c as f64 / n;
                entropy -= p * p.ln();
            }
        }
        entropy
    }

    /// Normalized entropy: 0.0 = completely predictable, 1.0 = uniform/random.
    pub fn normalized_entropy(&self) -> f64 {
        let max_entropy = (self.bins.min(self.values.len()) as f64).ln();
        if max_entropy < 1e-15 {
            return 0.0;
        }
        (self.entropy() / max_entropy).clamp(0.0, 1.0)
    }
}

/// Feature vector output.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FeatureVector {
    pub mean: f64,
    pub std_dev: f64,
    pub z_score: f64,
    pub min: f64,
    pub max: f64,
    pub range: f64,
    pub percentile: f64,
    pub roc: f64,
    pub log_return: f64,
    pub entropy: f64,
    pub normalized_entropy: f64,
}

/// Composite feature vector extractor -- combines all features into a single update call.
#[derive(Debug)]
pub struct FeatureExtractor {
    stats: RollingStats,
    minmax: RollingMinMax,
    roc: RateOfChange,
    entropy: RollingEntropy,
}

impl FeatureExtractor {
    pub fn new(window: usize, roc_lookback: usize, entropy_bins: usize) -> Self {
        Self {
            stats: RollingStats::new(window),
            minmax: RollingMinMax::new(window),
            roc: RateOfChange::new(roc_lookback),
            entropy: RollingEntropy::new(window, entropy_bins),
        }
    }

    pub fn default_config() -> Self {
        Self::new(20, 5, 10)
    }

    /// Update all sub-extractors with a new value.
    /// Returns `None` until all components are ready.
    pub fn update(&mut self, value: f64) -> Option<FeatureVector> {
        self.stats.update(value);
        self.minmax.update(value);
        self.roc.update(value);
        self.entropy.update(value);

        if !self.is_ready() {
            return None;
        }

        Some(FeatureVector {
            mean: self.stats.mean(),
            std_dev: self.stats.std_dev(),
            z_score: self.stats.z_score(value),
            min: self.minmax.min().unwrap_or(0.0),
            max: self.minmax.max().unwrap_or(0.0),
            range: self.minmax.range().unwrap_or(0.0),
            percentile: self.minmax.percentile().unwrap_or(0.5),
            roc: self.roc.roc().unwrap_or(0.0),
            log_return: self.roc.log_return().unwrap_or(0.0),
            entropy: self.entropy.entropy(),
            normalized_entropy: self.entropy.normalized_entropy(),
        })
    }

    pub fn is_ready(&self) -> bool {
        self.stats.is_ready() && self.roc.roc().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- RollingStats tests ---

    #[test]
    fn rolling_stats_mean_variance() {
        let mut stats = RollingStats::new(5);
        for v in [1.0, 2.0, 3.0, 4.0, 5.0] {
            stats.update(v);
        }
        assert!((stats.mean() - 3.0).abs() < 1e-10);
        // Var = ((1-3)^2 + (2-3)^2 + (3-3)^2 + (4-3)^2 + (5-3)^2) / 5 = 10/5 = 2.0
        assert!((stats.variance() - 2.0).abs() < 1e-10);
        assert!((stats.std_dev() - 2.0_f64.sqrt()).abs() < 1e-10);
    }

    #[test]
    fn rolling_stats_window_sliding() {
        let mut stats = RollingStats::new(3);
        for v in [1.0, 2.0, 3.0] {
            stats.update(v);
        }
        assert!((stats.mean() - 2.0).abs() < 1e-10);

        // Push 10.0, window becomes [2.0, 3.0, 10.0]
        stats.update(10.0);
        assert!((stats.mean() - 5.0).abs() < 1e-10);
        assert!(stats.is_ready());
        assert_eq!(stats.len(), 3);
    }

    #[test]
    fn rolling_stats_z_score() {
        let mut stats = RollingStats::new(4);
        for v in [10.0, 20.0, 30.0, 40.0] {
            stats.update(v);
        }
        // mean = 25, std = sqrt(125) ~ 11.18
        let z = stats.z_score(25.0);
        assert!(z.abs() < 1e-10, "z-score of mean should be 0, got {z}");

        let z_high = stats.z_score(36.18);
        assert!(
            z_high > 0.9,
            "z above mean should be positive, got {z_high}"
        );
    }

    #[test]
    fn rolling_stats_not_ready() {
        let mut stats = RollingStats::new(5);
        stats.update(1.0);
        assert!(!stats.is_ready());
        assert_eq!(stats.len(), 1);
    }

    #[test]
    fn rolling_stats_constant_series() {
        let mut stats = RollingStats::new(10);
        for _ in 0..10 {
            stats.update(42.0);
        }
        assert!((stats.mean() - 42.0).abs() < 1e-10);
        assert!(stats.variance().abs() < 1e-10);
        assert_eq!(stats.z_score(42.0), 0.0);
    }

    // --- RollingMinMax tests ---

    #[test]
    fn minmax_basic() {
        let mut mm = RollingMinMax::new(5);
        for v in [3.0, 1.0, 4.0, 1.0, 5.0] {
            mm.update(v);
        }
        assert_eq!(mm.min(), Some(1.0));
        assert_eq!(mm.max(), Some(5.0));
        assert_eq!(mm.range(), Some(4.0));
    }

    #[test]
    fn minmax_sliding_window() {
        let mut mm = RollingMinMax::new(3);
        mm.update(5.0);
        mm.update(3.0);
        mm.update(1.0);
        assert_eq!(mm.min(), Some(1.0));
        assert_eq!(mm.max(), Some(5.0));

        // Push 4.0, window becomes [3.0, 1.0, 4.0]
        mm.update(4.0);
        assert_eq!(mm.min(), Some(1.0));
        assert_eq!(mm.max(), Some(4.0));

        // Push 2.0, window becomes [1.0, 4.0, 2.0]
        mm.update(2.0);
        assert_eq!(mm.min(), Some(1.0));
        assert_eq!(mm.max(), Some(4.0));

        // Push 6.0, window becomes [4.0, 2.0, 6.0]
        mm.update(6.0);
        assert_eq!(mm.min(), Some(2.0));
        assert_eq!(mm.max(), Some(6.0));
    }

    #[test]
    fn minmax_percentile() {
        let mut mm = RollingMinMax::new(5);
        for v in [0.0, 25.0, 50.0, 75.0, 100.0] {
            mm.update(v);
        }
        // Latest value is 100.0, min=0, max=100 -> percentile = 1.0
        assert!((mm.percentile().unwrap() - 1.0).abs() < 1e-10);
    }

    #[test]
    fn minmax_constant_percentile() {
        let mut mm = RollingMinMax::new(3);
        for _ in 0..3 {
            mm.update(5.0);
        }
        // All same -> percentile should be 0.5
        assert!((mm.percentile().unwrap() - 0.5).abs() < 1e-10);
    }

    // --- RateOfChange tests ---

    #[test]
    fn roc_simple() {
        let mut roc = RateOfChange::new(3);
        roc.update(100.0);
        assert!(roc.roc().is_none());
        roc.update(110.0);
        roc.update(120.0);
        assert!(roc.roc().is_none());
        roc.update(130.0);
        // past=100, current=130, roc = 30/100 = 0.3
        assert!((roc.roc().unwrap() - 0.3).abs() < 1e-10);
    }

    #[test]
    fn roc_log_return() {
        let mut roc = RateOfChange::new(1);
        roc.update(100.0);
        roc.update(110.0);
        // ln(110/100)
        let expected = (110.0_f64 / 100.0).ln();
        assert!((roc.log_return().unwrap() - expected).abs() < 1e-10);
    }

    #[test]
    fn roc_sliding() {
        let mut roc = RateOfChange::new(2);
        roc.update(100.0);
        roc.update(200.0);
        roc.update(150.0);
        // past=100, current=150, roc=0.5
        assert!((roc.roc().unwrap() - 0.5).abs() < 1e-10);

        roc.update(300.0);
        // past=200, current=300, roc=0.5
        assert!((roc.roc().unwrap() - 0.5).abs() < 1e-10);
    }

    #[test]
    fn roc_zero_past() {
        let mut roc = RateOfChange::new(1);
        roc.update(0.0);
        roc.update(10.0);
        assert!(roc.roc().is_none());
    }

    #[test]
    fn roc_negative_log_return() {
        let mut roc = RateOfChange::new(1);
        roc.update(-5.0);
        roc.update(10.0);
        assert!(roc.log_return().is_none());
    }

    // --- RollingEntropy tests ---

    #[test]
    fn entropy_constant_series() {
        let mut ent = RollingEntropy::new(10, 5);
        for _ in 0..10 {
            ent.update(42.0);
        }
        assert!(
            ent.entropy().abs() < 1e-10,
            "constant series should have 0 entropy, got {}",
            ent.entropy()
        );
        assert!(
            ent.normalized_entropy().abs() < 1e-10,
            "constant normalized entropy should be 0, got {}",
            ent.normalized_entropy()
        );
    }

    #[test]
    fn entropy_uniform_distribution() {
        // Feed values that distribute evenly across bins
        let mut ent = RollingEntropy::new(100, 10);
        for i in 0..100 {
            ent.update(i as f64);
        }
        let ne = ent.normalized_entropy();
        assert!(
            ne > 0.9,
            "uniform distribution should have high normalized entropy, got {ne}"
        );
    }

    #[test]
    fn entropy_two_clusters() {
        // Values clustered at two extremes -> moderate entropy
        let mut ent = RollingEntropy::new(20, 10);
        for _ in 0..10 {
            ent.update(0.0);
        }
        for _ in 0..10 {
            ent.update(100.0);
        }
        let ne = ent.normalized_entropy();
        // Two bins occupied out of 10 -> low entropy
        assert!(
            ne < 0.5,
            "two-cluster should have low-to-moderate entropy, got {ne}"
        );
        assert!(ne > 0.0, "should not be zero with two distinct values");
    }

    // --- FeatureExtractor tests ---

    #[test]
    fn extractor_not_ready_initially() {
        let mut ext = FeatureExtractor::default_config();
        for i in 0..5 {
            assert!(ext.update(i as f64).is_none());
        }
    }

    #[test]
    fn extractor_produces_vector() {
        let mut ext = FeatureExtractor::new(5, 2, 5);
        // Need 5 values for window, 3 for roc (lookback=2 needs lookback+1 values)
        let mut result = None;
        for i in 0..10 {
            result = ext.update(100.0 + i as f64);
        }
        assert!(
            result.is_some(),
            "should produce feature vector after warmup"
        );
        let fv = result.unwrap();

        // Sanity checks on the vector
        assert!(fv.mean > 0.0);
        assert!(fv.std_dev > 0.0);
        assert!(fv.max >= fv.min);
        assert!(fv.range >= 0.0);
        assert!((0.0..=1.0).contains(&fv.percentile));
        assert!((0.0..=1.0).contains(&fv.normalized_entropy));
    }

    #[test]
    fn extractor_known_data() {
        // Feed [1, 2, 3, 4, 5] with window=5, roc_lookback=2
        let mut ext = FeatureExtractor::new(5, 2, 5);
        let mut last = None;
        for v in [1.0, 2.0, 3.0, 4.0, 5.0] {
            last = ext.update(v);
        }
        let fv = last.unwrap();
        assert!((fv.mean - 3.0).abs() < 1e-10, "mean should be 3.0");
        assert_eq!(fv.min, 1.0);
        assert_eq!(fv.max, 5.0);
        assert!((fv.range - 4.0).abs() < 1e-10);
        // percentile: (5 - 1) / (5 - 1) = 1.0
        assert!((fv.percentile - 1.0).abs() < 1e-10);
        // roc: (5 - 3) / 3 = 0.666...
        assert!(
            (fv.roc - 2.0 / 3.0).abs() < 1e-10,
            "roc should be 2/3, got {}",
            fv.roc
        );
    }

    #[test]
    fn extractor_is_ready() {
        let mut ext = FeatureExtractor::new(3, 1, 5);
        ext.update(1.0);
        assert!(!ext.is_ready());
        ext.update(2.0);
        assert!(!ext.is_ready());
        ext.update(3.0);
        assert!(ext.is_ready());
    }
}
