use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::Utc;
use solana_client::rpc_client::RpcClient;
use solana_sdk::{
    signer::{keypair::Keypair, Signer},
    transaction::VersionedTransaction,
};
use tracing::{info, warn};

use shared::types::{ExecutionResult, Opportunity, OpportunitySource, SOL_MINT};

use super::config::ArbitrageExecutorConfig;
use super::jito::{BundleStatus, JitoClient};
use super::jupiter::JupiterClient;
use super::metrics::Metrics;
use super::profitability::ProfitabilityFilter;

pub struct ArbitrageExecutor {
    jupiter: JupiterClient,
    jito: JitoClient,
    rpc: RpcClient,
    keypair: Arc<Keypair>,
    bot_id: String,
    user_id: String,
    slippage_bps: u32,
    metrics: Arc<Metrics>,
    profitability: ProfitabilityFilter,
    requote_max_deviation_pct: f64,
}

impl ArbitrageExecutor {
    pub fn new(
        config: &ArbitrageExecutorConfig,
        keypair: Arc<Keypair>,
        metrics: Arc<Metrics>,
    ) -> Self {
        Self {
            jupiter: JupiterClient::new(&config.jupiter),
            jito: JitoClient::new(&config.jito),
            rpc: RpcClient::new(config.solana.rpc_url.clone()),
            keypair,
            bot_id: config.bot.bot_id.clone(),
            user_id: config.bot.user_id.clone(),
            slippage_bps: config.jupiter.slippage_bps,
            metrics,
            profitability: ProfitabilityFilter::new(&config.profitability),
            requote_max_deviation_pct: config.execution.requote_max_deviation_pct,
        }
    }

    pub fn competition_multiplier(&self) -> f64 {
        self.profitability.competition_multiplier()
    }

    pub fn bundle_success_rate(&self) -> f64 {
        self.profitability.success_rate()
    }

    pub async fn execute(&self, opportunity: &Opportunity) -> ExecutionResult {
        let start = std::time::Instant::now();

        let result = self.execute_inner(opportunity).await;

        let elapsed = start.elapsed().as_millis() as u64;

        match result {
            Ok((tx_sig, profit)) => {
                self.metrics.record_execution(true, profit, elapsed);
                info!(
                    "Execution SUCCESS: opp={} tx={} profit={:.6} SOL in {}ms",
                    opportunity.id, tx_sig, profit, elapsed
                );
                ExecutionResult {
                    opportunity_id: opportunity.id.clone(),
                    bot_id: self.bot_id.clone(),
                    user_id: self.user_id.clone(),
                    success: true,
                    tx_signature: Some(tx_sig),
                    actual_profit_sol: profit,
                    slippage_bps: 0,
                    execution_time_ms: elapsed,
                    error: None,
                    timestamp: Utc::now().timestamp(),
                }
            }
            Err(e) => {
                self.metrics.record_execution(false, 0.0, elapsed);
                warn!(
                    "Execution FAILED: opp={} error={:#} in {}ms",
                    opportunity.id, e, elapsed
                );
                ExecutionResult {
                    opportunity_id: opportunity.id.clone(),
                    bot_id: self.bot_id.clone(),
                    user_id: self.user_id.clone(),
                    success: false,
                    tx_signature: None,
                    actual_profit_sol: 0.0,
                    slippage_bps: 0,
                    execution_time_ms: elapsed,
                    error: Some(format!("{:#}", e)),
                    timestamp: Utc::now().timestamp(),
                }
            }
        }
    }

    async fn execute_inner(&self, opportunity: &Opportunity) -> Result<(String, f64)> {
        // Extract arbitrage params
        let (buy_dex, sell_dex, _spread_bps, optimal_size) = match &opportunity.source {
            OpportunitySource::Arbitrage {
                buy_dex,
                sell_dex,
                spread_bps,
                optimal_trade_size_sol,
            } => (
                buy_dex.clone(),
                sell_dex.clone(),
                *spread_bps,
                *optimal_trade_size_sol,
            ),
            _ => anyhow::bail!("Not an arbitrage opportunity"),
        };

        let token_mint = &opportunity.token_mint;
        let trade_size_sol = optimal_size
            .unwrap_or(opportunity.estimated_profit_sol * 10.0)
            .max(0.0);
        if trade_size_sol < 0.001 {
            anyhow::bail!("Trade size too small: {:.6} SOL", trade_size_sol);
        }
        let trade_amount_lamports = (trade_size_sol * 1e9).min(u64::MAX as f64) as u64;

        // 1. Get buy quote: SOL -> Token on buy_dex
        let buy_quote = self
            .jupiter
            .get_quote_with_retry(
                SOL_MINT,
                token_mint,
                trade_amount_lamports,
                self.slippage_bps,
                Some(&buy_dex),
            )
            .await
            .context("Buy leg quote failed")?;

        let token_amount_out: u64 = buy_quote
            .out_amount
            .parse()
            .context("Failed to parse buy out_amount")?;

        if token_amount_out == 0 {
            anyhow::bail!("Buy quote returned zero output amount");
        }

        // 2. Get sell quote: Token -> SOL on sell_dex
        let sell_quote = self
            .jupiter
            .get_quote_with_retry(
                token_mint,
                SOL_MINT,
                token_amount_out,
                self.slippage_bps,
                Some(&sell_dex),
            )
            .await
            .context("Sell leg quote failed")?;

        // 3. Validate profitability from live quotes
        let profit_check = self
            .profitability
            .validate_with_urgency(&buy_quote, &sell_quote, opportunity.urgency)
            .context("Profitability validation failed")?;

        if !profit_check.is_profitable {
            anyhow::bail!(
                "Not profitable: net={:.6} SOL ({}bps), gross={:.6} SOL, costs={:.6} SOL",
                profit_check.net_profit_sol,
                profit_check.net_profit_bps,
                profit_check.gross_profit_sol,
                profit_check.total_costs_sol(),
            );
        }

        // Bug fix #32: Only apply Jito tip when trade is profitable.
        // The profitability check already passed above, so tip_lamports reflects
        // a profitable trade. If we ever reach here, profit_check.is_profitable == true.
        let tip_lamports = profit_check.jito_tip_lamports;

        info!(
            "Quotes validated: buy {:.4} SOL -> {} tokens on {}, sell -> {:.4} SOL on {} | net={:.6} SOL ({}bps) tip={} lamports",
            buy_quote.in_amount.parse::<f64>().unwrap_or(0.0) / 1e9,
            token_amount_out,
            buy_dex,
            sell_quote.out_amount.parse::<f64>().unwrap_or(0.0) / 1e9,
            sell_dex,
            profit_check.net_profit_sol,
            profit_check.net_profit_bps,
            tip_lamports,
        );

        // 3b. Re-quote in parallel to guard against TOCTOU price drift
        let (rebuy_result, resell_result) = tokio::join!(
            self.jupiter.get_quote(
                SOL_MINT,
                token_mint,
                trade_amount_lamports,
                self.slippage_bps,
                Some(&buy_dex),
            ),
            self.jupiter.get_quote(
                token_mint,
                SOL_MINT,
                token_amount_out,
                self.slippage_bps,
                Some(&sell_dex),
            ),
        );

        let rebuy_quote = rebuy_result.context("Re-quote buy leg failed")?;
        let resell_quote = resell_result.context("Re-quote sell leg failed")?;

        let rebuy_out: u64 = rebuy_quote
            .out_amount
            .parse()
            .context("Failed to parse re-quote buy out_amount")?;

        let buy_deviation_pct = if token_amount_out > 0 {
            ((rebuy_out as f64 - token_amount_out as f64) / token_amount_out as f64).abs() * 100.0
        } else {
            f64::MAX
        };

        let resell_out: u64 = resell_quote
            .out_amount
            .parse()
            .context("Failed to parse re-quote sell out_amount")?;

        let original_sell_out: u64 = sell_quote
            .out_amount
            .parse()
            .context("Failed to parse original sell out_amount")?;

        let sell_deviation_pct = if original_sell_out > 0 {
            ((resell_out as f64 - original_sell_out as f64) / original_sell_out as f64).abs()
                * 100.0
        } else {
            f64::MAX
        };

        let max_dev = self.requote_max_deviation_pct;
        if buy_deviation_pct > max_dev || sell_deviation_pct > max_dev {
            anyhow::bail!(
                "Re-quote deviation too large: buy={:.2}% sell={:.2}% (max={:.1}%)",
                buy_deviation_pct,
                sell_deviation_pct,
                max_dev,
            );
        }

        info!(
            "Re-quote OK: buy_dev={:.2}% sell_dev={:.2}% (max={:.1}%)",
            buy_deviation_pct, sell_deviation_pct, max_dev,
        );

        // Use the fresh re-quotes for swap transactions
        let buy_quote = rebuy_quote;
        let sell_quote = resell_quote;

        // 4. Get swap transactions from Jupiter
        let user_pubkey = self.keypair.pubkey();

        let buy_tx_bytes = self
            .jupiter
            .get_swap_transaction(&buy_quote, &user_pubkey)
            .await
            .context("Buy swap transaction failed")?;

        let sell_tx_bytes = self
            .jupiter
            .get_swap_transaction(&sell_quote, &user_pubkey)
            .await
            .context("Sell swap transaction failed")?;

        // 5. Build and submit Jito bundle with retry
        let keypair = self.keypair.clone();
        let jito = &self.jito;
        let rpc = &self.rpc;

        let result = jito
            .submit_with_retry(&|| {
                let blockhash = rpc
                    .get_latest_blockhash()
                    .context("Failed to get blockhash")?;

                // Bug fix #6: Match signer pubkey to find the correct signature position
                // instead of blindly using signatures[0].
                let signer_pubkey = keypair.pubkey();

                // Sign buy transaction with fresh blockhash
                let mut buy_versioned: VersionedTransaction =
                    bincode::deserialize(&buy_tx_bytes).context("Failed to deserialize buy tx")?;
                buy_versioned.message.set_recent_blockhash(blockhash);
                let buy_msg_bytes = buy_versioned.message.serialize();
                let buy_sig = keypair.sign_message(&buy_msg_bytes);
                let buy_sig_idx = find_signer_index(&buy_versioned, &signer_pubkey)
                    .context("Signer pubkey not found in buy transaction account keys")?;
                buy_versioned.signatures[buy_sig_idx] = buy_sig;

                // Sign sell transaction with fresh blockhash
                let mut sell_versioned: VersionedTransaction = bincode::deserialize(&sell_tx_bytes)
                    .context("Failed to deserialize sell tx")?;
                sell_versioned.message.set_recent_blockhash(blockhash);
                let sell_msg_bytes = sell_versioned.message.serialize();
                let sell_sig = keypair.sign_message(&sell_msg_bytes);
                let sell_sig_idx = find_signer_index(&sell_versioned, &signer_pubkey)
                    .context("Signer pubkey not found in sell transaction account keys")?;
                sell_versioned.signatures[sell_sig_idx] = sell_sig;

                // Build tip transaction with dynamic tip
                let tip_tx =
                    jito.build_tip_transaction(keypair.as_ref(), blockhash, Some(tip_lamports));

                // Serialize all transactions
                let buy_bytes =
                    bincode::serialize(&buy_versioned).context("Failed to serialize buy tx")?;
                let sell_bytes =
                    bincode::serialize(&sell_versioned).context("Failed to serialize sell tx")?;
                let tip_bytes =
                    bincode::serialize(&tip_tx).context("Failed to serialize tip tx")?;

                Ok(vec![buy_bytes, sell_bytes, tip_bytes])
            })
            .await?;

        match result.status {
            BundleStatus::Landed => {
                self.metrics.record_bundle_landed();
                self.profitability.learn_from_execution(tip_lamports, true);
                let tx_sig = result.bundle_id.clone();
                Ok((tx_sig, profit_check.net_profit_sol))
            }
            status => {
                self.profitability.learn_from_execution(tip_lamports, false);
                anyhow::bail!("Bundle did not land: {:?}", status);
            }
        }
    }
}

/// Bug fix #6: Find the signature index corresponding to the given signer pubkey.
/// VersionedTransaction signatures are ordered to match the static account keys
/// that require signatures. This function finds the correct position for our signer.
fn find_signer_index(
    tx: &VersionedTransaction,
    signer_pubkey: &solana_sdk::pubkey::Pubkey,
) -> Option<usize> {
    let account_keys = tx.message.static_account_keys();
    let num_signers = tx.signatures.len();
    for (i, key) in account_keys.iter().enumerate() {
        if i >= num_signers {
            break;
        }
        if key == signer_pubkey {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_requote_deviation_calculation() {
        // Simulate deviation check logic
        let original_out: u64 = 1_000_000;
        let requote_out: u64 = 1_040_000; // 4% deviation
        let deviation_pct =
            ((requote_out as f64 - original_out as f64) / original_out as f64).abs() * 100.0;
        assert!((deviation_pct - 4.0).abs() < 0.001);
        assert!(deviation_pct < 5.0); // within 5% threshold

        let requote_out_bad: u64 = 1_060_000; // 6% deviation
        let deviation_pct_bad =
            ((requote_out_bad as f64 - original_out as f64) / original_out as f64).abs() * 100.0;
        assert!(deviation_pct_bad > 5.0); // exceeds threshold
    }

}
