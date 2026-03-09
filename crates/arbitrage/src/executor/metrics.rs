use std::sync::atomic::{AtomicU64, Ordering};

pub struct Metrics {
    pub executions_total: AtomicU64,
    pub executions_success: AtomicU64,
    pub executions_failed: AtomicU64,
    pub bundles_submitted: AtomicU64,
    pub bundles_landed: AtomicU64,
    pub opportunities_received: AtomicU64,
    pub total_profit_lamports: AtomicU64,
    pub total_execution_time_ms: AtomicU64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            executions_total: AtomicU64::new(0),
            executions_success: AtomicU64::new(0),
            executions_failed: AtomicU64::new(0),
            bundles_submitted: AtomicU64::new(0),
            bundles_landed: AtomicU64::new(0),
            opportunities_received: AtomicU64::new(0),
            total_profit_lamports: AtomicU64::new(0),
            total_execution_time_ms: AtomicU64::new(0),
        }
    }

    pub fn record_execution(&self, success: bool, profit_sol: f64, execution_time_ms: u64) {
        self.executions_total.fetch_add(1, Ordering::Relaxed);
        self.total_execution_time_ms
            .fetch_add(execution_time_ms, Ordering::Relaxed);

        if success {
            self.executions_success.fetch_add(1, Ordering::Relaxed);
            let profit_lamports = (profit_sol * 1_000_000_000.0) as u64;
            self.total_profit_lamports
                .fetch_add(profit_lamports, Ordering::Relaxed);
        } else {
            self.executions_failed.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn record_bundle_landed(&self) {
        self.bundles_submitted.fetch_add(1, Ordering::Relaxed);
        self.bundles_landed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_opportunity_received(&self) {
        self.opportunities_received.fetch_add(1, Ordering::Relaxed);
    }

    pub fn to_prometheus(&self) -> String {
        let total = self.executions_total.load(Ordering::Relaxed);
        let success = self.executions_success.load(Ordering::Relaxed);
        let failed = self.executions_failed.load(Ordering::Relaxed);
        let bundles_sub = self.bundles_submitted.load(Ordering::Relaxed);
        let bundles_land = self.bundles_landed.load(Ordering::Relaxed);
        let opps = self.opportunities_received.load(Ordering::Relaxed);
        let profit_lamports = self.total_profit_lamports.load(Ordering::Relaxed);
        let exec_time = self.total_execution_time_ms.load(Ordering::Relaxed);
        let avg_exec_time = if total > 0 { exec_time / total } else { 0 };
        let profit_sol = profit_lamports as f64 / 1_000_000_000.0;

        format!(
            "# HELP executor_executions_total Total execution attempts\n\
             # TYPE executor_executions_total counter\n\
             executor_executions_total {}\n\
             # HELP executor_executions_success Successful executions\n\
             # TYPE executor_executions_success counter\n\
             executor_executions_success {}\n\
             # HELP executor_executions_failed Failed executions\n\
             # TYPE executor_executions_failed counter\n\
             executor_executions_failed {}\n\
             # HELP executor_bundles_submitted Total Jito bundles submitted\n\
             # TYPE executor_bundles_submitted counter\n\
             executor_bundles_submitted {}\n\
             # HELP executor_bundles_landed Jito bundles that landed\n\
             # TYPE executor_bundles_landed counter\n\
             executor_bundles_landed {}\n\
             # HELP executor_opportunities_received Opportunities consumed from stream\n\
             # TYPE executor_opportunities_received counter\n\
             executor_opportunities_received {}\n\
             # HELP executor_total_profit_sol Cumulative profit in SOL\n\
             # TYPE executor_total_profit_sol gauge\n\
             executor_total_profit_sol {:.9}\n\
             # HELP executor_avg_execution_time_ms Average execution latency\n\
             # TYPE executor_avg_execution_time_ms gauge\n\
             executor_avg_execution_time_ms {}\n",
            total, success, failed, bundles_sub, bundles_land, opps, profit_sol, avg_exec_time,
        )
    }
}
