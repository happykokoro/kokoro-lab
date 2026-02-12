//! Cross-chain arbitrage opportunity detection.
//!
//! Compares prices across chains to find arbitrage opportunities.
//! Pure analysis — actual execution is handled by the service layer.

use crate::types::{BridgeInfo, ChainId, ChainPriceQuote, CrossChainOpportunity};

/// Detects cross-chain arbitrage opportunities from multi-chain price quotes.
pub struct CrossChainScanner {
    /// Minimum spread in basis points to report
    min_spread_bps: f64,
    /// Maximum bridge time to consider (filters out slow bridges)
    max_bridge_time_secs: u64,
    /// Known bridges for routing
    bridges: Vec<BridgeInfo>,
}

impl CrossChainScanner {
    pub fn new(min_spread_bps: f64, max_bridge_time_secs: u64) -> Self {
        Self {
            min_spread_bps,
            max_bridge_time_secs,
            bridges: Vec::new(),
        }
    }

    pub fn with_bridges(mut self, bridges: Vec<BridgeInfo>) -> Self {
        self.bridges = bridges;
        self
    }

    /// Scan price quotes across chains to find arbitrage opportunities.
    ///
    /// Groups quotes by token symbol, then compares all chain×dex pairs.
    pub fn scan(&self, quotes: &[ChainPriceQuote]) -> Vec<CrossChainOpportunity> {
        let mut by_token: std::collections::HashMap<String, Vec<&ChainPriceQuote>> =
            std::collections::HashMap::new();

        for q in quotes {
            // Use token_out as the identifier (the token being priced)
            by_token.entry(q.token_out.clone()).or_default().push(q);
        }

        let mut opportunities = Vec::new();

        for (token, token_quotes) in &by_token {
            // Compare all pairs across different chains
            for i in 0..token_quotes.len() {
                for j in (i + 1)..token_quotes.len() {
                    let a = token_quotes[i];
                    let b = token_quotes[j];

                    // Skip same-chain (handled by per-chain arb scanners)
                    if a.chain == b.chain {
                        continue;
                    }

                    if a.price <= 0.0 || b.price <= 0.0 {
                        continue;
                    }

                    // Determine buy/sell sides
                    let (buy, sell) = if a.price < b.price { (a, b) } else { (b, a) };

                    let spread_bps = (sell.price - buy.price) / buy.price * 10_000.0;

                    if spread_bps < self.min_spread_bps {
                        continue;
                    }

                    // Find best bridge for this chain pair
                    let bridge = self.find_bridge(&buy.chain, &sell.chain);

                    let bridge_time = bridge
                        .as_ref()
                        .map(|b| b.avg_transfer_time_secs)
                        .unwrap_or(0);

                    if bridge_time > self.max_bridge_time_secs && self.max_bridge_time_secs > 0 {
                        continue;
                    }

                    // Estimate profit after bridge fee
                    let bridge_fee_pct = bridge.as_ref().map(|b| b.fee_pct).unwrap_or(0.0);
                    let net_spread_bps = spread_bps - (bridge_fee_pct * 100.0);

                    if net_spread_bps < self.min_spread_bps {
                        continue;
                    }

                    // Use minimum liquidity as capital constraint
                    let max_capital = buy.liquidity_usd.min(sell.liquidity_usd) * 0.1; // max 10% of pool
                    let estimated_profit = max_capital * (net_spread_bps / 10_000.0);

                    opportunities.push(CrossChainOpportunity {
                        token_symbol: token.clone(),
                        buy_chain: buy.chain.clone(),
                        buy_dex: buy.dex.clone(),
                        buy_price: buy.price,
                        sell_chain: sell.chain.clone(),
                        sell_dex: sell.dex.clone(),
                        sell_price: sell.price,
                        spread_bps: net_spread_bps,
                        estimated_profit_usd: estimated_profit,
                        bridge: bridge.map(|b| b.name.clone()),
                        bridge_time_secs: bridge_time,
                        detected_at: chrono::Utc::now().timestamp(),
                    });
                }
            }
        }

        // Sort by estimated profit descending
        opportunities.sort_by(|a, b| {
            b.estimated_profit_usd
                .partial_cmp(&a.estimated_profit_usd)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        opportunities
    }

    fn find_bridge(&self, chain_a: &ChainId, chain_b: &ChainId) -> Option<&BridgeInfo> {
        self.bridges
            .iter()
            .find(|b| b.supported_chains.contains(chain_a) && b.supported_chains.contains(chain_b))
    }
}

impl Default for CrossChainScanner {
    fn default() -> Self {
        Self::new(50.0, 300)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_quote(
        chain: &str,
        dex: &str,
        token: &str,
        price: f64,
        liquidity: f64,
    ) -> ChainPriceQuote {
        ChainPriceQuote {
            chain: ChainId::from(chain),
            dex: dex.into(),
            token_in: "USDC".into(),
            token_out: token.into(),
            price,
            liquidity_usd: liquidity,
            fee_bps: 30,
            timestamp: 1000,
        }
    }

    fn wormhole_bridge() -> BridgeInfo {
        BridgeInfo {
            name: "Wormhole".into(),
            supported_chains: vec![
                ChainId::solana(),
                ChainId::ethereum(),
                ChainId::base(),
                ChainId::arbitrum(),
            ],
            avg_transfer_time_secs: 120,
            fee_pct: 0.1,
        }
    }

    #[test]
    fn detects_cross_chain_opportunity() {
        let scanner = CrossChainScanner::new(30.0, 300).with_bridges(vec![wormhole_bridge()]);

        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap V3", "SOL", 151.5, 500_000.0),
        ];

        let opps = scanner.scan(&quotes);
        assert_eq!(opps.len(), 1);
        assert_eq!(opps[0].buy_chain, ChainId::solana());
        assert_eq!(opps[0].sell_chain, ChainId::ethereum());
        assert!(opps[0].spread_bps > 0.0);
        assert!(opps[0].estimated_profit_usd > 0.0);
    }

    #[test]
    fn ignores_same_chain_quotes() {
        let scanner = CrossChainScanner::new(10.0, 300);
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("solana", "Raydium", "SOL", 155.0, 500_000.0),
        ];
        let opps = scanner.scan(&quotes);
        assert!(opps.is_empty()); // same chain = handled elsewhere
    }

    #[test]
    fn filters_below_threshold() {
        let scanner = CrossChainScanner::new(200.0, 300); // high threshold
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap", "SOL", 151.0, 500_000.0), // ~66 bps
        ];
        let opps = scanner.scan(&quotes);
        assert!(opps.is_empty());
    }

    #[test]
    fn filters_slow_bridges() {
        let scanner = CrossChainScanner::new(10.0, 60) // max 60 sec bridge
            .with_bridges(vec![BridgeInfo {
                name: "Slow".into(),
                supported_chains: vec![ChainId::solana(), ChainId::ethereum()],
                avg_transfer_time_secs: 600, // 10 min
                fee_pct: 0.01,
            }]);
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap", "SOL", 155.0, 500_000.0),
        ];
        let opps = scanner.scan(&quotes);
        assert!(opps.is_empty());
    }

    #[test]
    fn bridge_fee_reduces_spread() {
        let scanner = CrossChainScanner::new(50.0, 300).with_bridges(vec![BridgeInfo {
            name: "Expensive".into(),
            supported_chains: vec![ChainId::solana(), ChainId::ethereum()],
            avg_transfer_time_secs: 60,
            fee_pct: 0.5, // 0.5% = 50 bps
        }]);
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap", "SOL", 151.5, 500_000.0), // ~100 bps raw
        ];
        let opps = scanner.scan(&quotes);
        // Net spread = ~100 - 50 = ~50 bps, just at threshold
        assert_eq!(opps.len(), 1);
        assert!(opps[0].spread_bps < 100.0);
    }

    #[test]
    fn multiple_tokens_multiple_chains() {
        let scanner = CrossChainScanner::new(30.0, 300).with_bridges(vec![wormhole_bridge()]);
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap", "SOL", 152.0, 500_000.0),
            make_quote("solana", "Jupiter", "ETH", 3000.0, 2_000_000.0),
            make_quote("base", "Uniswap", "ETH", 3020.0, 1_000_000.0),
        ];
        let opps = scanner.scan(&quotes);
        assert_eq!(opps.len(), 2); // one for SOL, one for ETH
    }

    #[test]
    fn sorted_by_profit_descending() {
        let scanner = CrossChainScanner::new(10.0, 300).with_bridges(vec![wormhole_bridge()]);
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap", "SOL", 155.0, 500_000.0), // big spread
            make_quote("solana", "Jupiter", "ETH", 3000.0, 100_000.0),
            make_quote("base", "Uniswap", "ETH", 3001.0, 100_000.0), // tiny spread
        ];
        let opps = scanner.scan(&quotes);
        if opps.len() >= 2 {
            assert!(opps[0].estimated_profit_usd >= opps[1].estimated_profit_usd);
        }
    }

    #[test]
    fn empty_quotes() {
        let scanner = CrossChainScanner::default();
        assert!(scanner.scan(&[]).is_empty());
    }

    #[test]
    fn no_bridge_still_detects() {
        // Without bridges, bridge time = 0, fee = 0
        let scanner = CrossChainScanner::new(30.0, 0); // max_bridge_time=0 means no filter
        let quotes = vec![
            make_quote("solana", "Jupiter", "SOL", 150.0, 1_000_000.0),
            make_quote("ethereum", "Uniswap", "SOL", 152.0, 500_000.0),
        ];
        let opps = scanner.scan(&quotes);
        assert_eq!(opps.len(), 1);
    }
}
