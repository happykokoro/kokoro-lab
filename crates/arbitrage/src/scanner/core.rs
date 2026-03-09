use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use chrono::Utc;
use dashmap::DashMap;
use tracing::{debug, info, warn};

use super::config::{ArbitrageScannerConfig, TokenEntry};
use super::dex_clients::{JupiterQuoteClient, MultiDexPricer};
use super::metrics::Metrics;
use super::profitability::ProfitabilityCalculator;
use super::rate_limiter::AdaptiveRateLimiter;

const SOL_MINT: &str = "So11111111111111111111111111111111111111112";

#[derive(Debug, Clone)]
pub struct ArbitrageCandidate {
    pub token_mint: String,
    pub token_symbol: String,
    pub buy_dex: String,
    pub sell_dex: String,
    pub buy_price: f64,
    pub sell_price: f64,
    pub spread_bps: u32,
    pub net_profit_bps: i32,
    pub optimal_trade_size_sol: f64,
    pub estimated_profit_sol: f64,
    pub confidence: f64,
    pub detected_at: i64,
}

pub struct ArbitrageScanner {
    pricer: Arc<MultiDexPricer>,
    _rate_limiter: Arc<AdaptiveRateLimiter>,
    profitability: Arc<ProfitabilityCalculator>,
    quote_client: Arc<JupiterQuoteClient>,
    metrics: Arc<Metrics>,
    dedup: DashMap<u64, i64>,
    dedup_cooldown_secs: i64,
    min_spread_threshold_bps: u32,
    recent_candidates: DashMap<String, ArbitrageCandidate>,
    latest_spreads: DashMap<String, Vec<SpreadEntry>>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SpreadEntry {
    pub token_mint: String,
    pub token_symbol: String,
    pub dex: String,
    pub price: f64,
    pub timestamp: i64,
}

impl ArbitrageScanner {
    pub fn new(
        pricer: Arc<MultiDexPricer>,
        rate_limiter: Arc<AdaptiveRateLimiter>,
        profitability: Arc<ProfitabilityCalculator>,
        quote_client: Arc<JupiterQuoteClient>,
        metrics: Arc<Metrics>,
        config: &ArbitrageScannerConfig,
    ) -> Self {
        Self {
            pricer,
            _rate_limiter: rate_limiter,
            profitability,
            quote_client,
            metrics,
            dedup: DashMap::new(),
            dedup_cooldown_secs: config.scanner.dedup_cooldown_secs,
            min_spread_threshold_bps: config.scanner.min_spread_threshold_bps,
            recent_candidates: DashMap::new(),
            latest_spreads: DashMap::new(),
        }
    }

    pub async fn scan_cycle(&self, tokens: &[TokenEntry]) -> Vec<ArbitrageCandidate> {
        let start = std::time::Instant::now();
        let mut candidates = Vec::new();

        for token in tokens {
            let quotes = self.pricer.fetch_all_prices(&token.mint).await;

            if quotes.len() < 2 {
                continue;
            }

            let spreads: Vec<SpreadEntry> = quotes
                .iter()
                .map(|q| SpreadEntry {
                    token_mint: token.mint.clone(),
                    token_symbol: token.symbol.clone(),
                    dex: q.dex.clone(),
                    price: q.price,
                    timestamp: q.timestamp,
                })
                .collect();
            self.latest_spreads.insert(token.mint.clone(), spreads);

            for i in 0..quotes.len() {
                for j in 0..quotes.len() {
                    if i == j {
                        continue;
                    }

                    let buy = &quotes[i];
                    let sell = &quotes[j];
                    if sell.price <= buy.price {
                        continue;
                    }

                    let spread_bps = ((sell.price - buy.price) / buy.price * 10_000.0) as u32;
                    if spread_bps < self.min_spread_threshold_bps {
                        continue;
                    }

                    let dedup_key = self.compute_dedup_hash(&token.mint, &buy.dex, &sell.dex);
                    let now = Utc::now().timestamp();
                    if let Some(last_seen) = self.dedup.get(&dedup_key) {
                        if now - *last_seen < self.dedup_cooldown_secs {
                            debug!(
                                "Dedup suppressed: {} {} -> {}",
                                token.symbol, buy.dex, sell.dex
                            );
                            continue;
                        }
                    }

                    // Stage 1: Fast estimate-based screening
                    if let Some(estimate) = self
                        .profitability
                        .evaluate(&buy.dex, &sell.dex, buy.price, sell.price, spread_bps)
                    {
                        if estimate.net_profit_bps > 0 {
                            // Stage 2: Validate with actual Jupiter quotes
                            let trade_lamports =
                                (estimate.optimal_trade_size_sol * 1_000_000_000.0) as u64;
                            let buy_filter = match buy.dex.as_str() {
                                "Jupiter" => None,
                                d => Some(d),
                            };
                            let sell_filter = match sell.dex.as_str() {
                                "Jupiter" => None,
                                d => Some(d),
                            };

                            let validated = self
                                .validate_with_quotes(
                                    &token.mint,
                                    trade_lamports,
                                    buy_filter,
                                    sell_filter,
                                    spread_bps,
                                )
                                .await;

                            let final_result = match validated {
                                Some(v) => v,
                                None => {
                                    debug!(
                                        "Quote validation rejected: {} {}->{} (estimate was {}bps)",
                                        token.symbol, buy.dex, sell.dex, estimate.net_profit_bps
                                    );
                                    continue;
                                }
                            };

                            let candidate = ArbitrageCandidate {
                                token_mint: token.mint.clone(),
                                token_symbol: token.symbol.clone(),
                                buy_dex: buy.dex.clone(),
                                sell_dex: sell.dex.clone(),
                                buy_price: buy.price,
                                sell_price: sell.price,
                                spread_bps,
                                net_profit_bps: final_result.net_profit_bps,
                                optimal_trade_size_sol: final_result.optimal_trade_size_sol,
                                estimated_profit_sol: final_result.estimated_profit_sol,
                                confidence: final_result.confidence,
                                detected_at: now,
                            };

                            self.dedup.insert(dedup_key, now);
                            self.recent_candidates.insert(
                                format!("{}-{}-{}", token.mint, buy.dex, sell.dex),
                                candidate.clone(),
                            );
                            candidates.push(candidate);

                            info!(
                                "Arbitrage detected (quote-validated): {} buy@{}({:.6}) sell@{}({:.6}) spread={}bps net={}bps",
                                token.symbol, buy.dex, buy.price, sell.dex, sell.price,
                                spread_bps, final_result.net_profit_bps
                            );
                        }
                    }
                }
            }
        }

        let elapsed = start.elapsed().as_millis() as u64;
        self.metrics.record_scan(elapsed, candidates.len() as u64);

        self.cleanup_dedup();
        self.cleanup_candidates();

        candidates
    }

    pub fn get_recent_candidates(&self) -> Vec<ArbitrageCandidate> {
        self.recent_candidates
            .iter()
            .map(|r| r.value().clone())
            .collect()
    }

    pub fn get_latest_spreads(&self) -> Vec<Vec<SpreadEntry>> {
        self.latest_spreads
            .iter()
            .map(|r| r.value().clone())
            .collect()
    }

    /// Validate a candidate with actual Jupiter quotes.
    /// Returns None if quotes fail or the opportunity is not truly profitable.
    async fn validate_with_quotes(
        &self,
        token_mint: &str,
        trade_lamports: u64,
        buy_dex_filter: Option<&str>,
        sell_dex_filter: Option<&str>,
        spread_bps: u32,
    ) -> Option<super::profitability::ProfitabilityResult> {
        let buy_quote = match self
            .quote_client
            .get_quote(SOL_MINT, token_mint, trade_lamports, buy_dex_filter)
            .await
        {
            Ok(q) => q,
            Err(e) => {
                warn!("Quote validation failed (buy leg): {}", e);
                return None;
            }
        };

        if buy_quote.out_amount == 0 {
            return None;
        }

        let sell_quote = match self
            .quote_client
            .get_quote(token_mint, SOL_MINT, buy_quote.out_amount, sell_dex_filter)
            .await
        {
            Ok(q) => q,
            Err(e) => {
                warn!("Quote validation failed (sell leg): {}", e);
                return None;
            }
        };

        self.profitability
            .evaluate_from_quotes(&buy_quote, &sell_quote, spread_bps)
    }

    fn compute_dedup_hash(&self, token_mint: &str, buy_dex: &str, sell_dex: &str) -> u64 {
        let mut hasher = DefaultHasher::new();
        token_mint.hash(&mut hasher);
        buy_dex.hash(&mut hasher);
        sell_dex.hash(&mut hasher);
        hasher.finish()
    }

    fn cleanup_dedup(&self) {
        let now = Utc::now().timestamp();
        let cutoff = self.dedup_cooldown_secs * 2;
        self.dedup.retain(|_, ts| now - *ts < cutoff);
    }

    fn cleanup_candidates(&self) {
        let now = Utc::now().timestamp();
        self.recent_candidates
            .retain(|_, c| now - c.detected_at < 300);
    }
}
