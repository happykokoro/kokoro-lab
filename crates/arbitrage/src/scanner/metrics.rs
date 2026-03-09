use std::sync::atomic::{AtomicU64, Ordering};

pub struct Metrics {
    pub scans_total: AtomicU64,
    pub opportunities_detected: AtomicU64,
    pub opportunities_published: AtomicU64,
    pub scan_latency_ms_sum: AtomicU64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            scans_total: AtomicU64::new(0),
            opportunities_detected: AtomicU64::new(0),
            opportunities_published: AtomicU64::new(0),
            scan_latency_ms_sum: AtomicU64::new(0),
        }
    }

    pub fn record_scan(&self, latency_ms: u64, detections: u64) {
        self.scans_total.fetch_add(1, Ordering::Relaxed);
        self.opportunities_detected
            .fetch_add(detections, Ordering::Relaxed);
        self.scan_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
    }

    pub fn record_published(&self, count: u64) {
        self.opportunities_published
            .fetch_add(count, Ordering::Relaxed);
    }

    pub fn to_prometheus(&self) -> String {
        let scans = self.scans_total.load(Ordering::Relaxed);
        let detected = self.opportunities_detected.load(Ordering::Relaxed);
        let published = self.opportunities_published.load(Ordering::Relaxed);
        let latency_sum = self.scan_latency_ms_sum.load(Ordering::Relaxed);
        let avg_latency = if scans > 0 { latency_sum / scans } else { 0 };

        format!(
            "# HELP arbitrage_scans_total Total scan cycles\n\
             # TYPE arbitrage_scans_total counter\n\
             arbitrage_scans_total {}\n\
             # HELP arbitrage_opportunities_detected Total opportunities detected\n\
             # TYPE arbitrage_opportunities_detected counter\n\
             arbitrage_opportunities_detected {}\n\
             # HELP arbitrage_opportunities_published Total opportunities published\n\
             # TYPE arbitrage_opportunities_published counter\n\
             arbitrage_opportunities_published {}\n\
             # HELP arbitrage_avg_scan_latency_ms Average scan cycle latency\n\
             # TYPE arbitrage_avg_scan_latency_ms gauge\n\
             arbitrage_avg_scan_latency_ms {}\n",
            scans, detected, published, avg_latency
        )
    }
}
