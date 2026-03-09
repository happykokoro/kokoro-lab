use super::metrics::BacktestMetrics;

pub fn print_report(metrics: &BacktestMetrics) {
    println!("\n{}", "=".repeat(70));
    println!("  ARBITRAGE BACKTEST REPORT");
    println!("{}\n", "=".repeat(70));

    println!("--- Summary ---");
    println!(
        "  Total price snapshots:     {:>10}",
        metrics.total_snapshots
    );
    println!(
        "  Opportunities detected:    {:>10}",
        metrics.total_opportunities
    );
    println!(
        "  Profitable opportunities:  {:>10}",
        metrics.profitable_opportunities
    );
    println!(
        "  Trades executed:           {:>10}",
        metrics.executed_trades
    );
    println!(
        "  Trades landed (success):   {:>10}",
        metrics.successful_trades
    );
    println!();

    println!("--- Profit & Loss ---");
    println!(
        "  Gross profit:              {:>10.6} SOL",
        metrics.total_gross_profit_sol
    );
    println!(
        "  Total costs:               {:>10.6} SOL",
        metrics.total_costs_sol
    );
    println!(
        "  Net profit:                {:>10.6} SOL",
        metrics.total_net_profit_sol
    );
    println!(
        "  Avg profit/trade:          {:>10.6} SOL",
        metrics.avg_profit_per_trade_sol
    );
    println!();

    println!("--- Risk Metrics ---");
    println!(
        "  Win rate:                  {:>10.1}%",
        metrics.win_rate * 100.0
    );
    println!(
        "  Max drawdown:              {:>10.6} SOL",
        metrics.max_drawdown_sol
    );
    println!(
        "  Sharpe ratio (annualized): {:>10.2}",
        metrics.sharpe_ratio
    );
    println!(
        "  Avg spread:                {:>10.1} bps",
        metrics.avg_spread_bps
    );
    println!();

    if !metrics.per_token.is_empty() {
        println!("--- Per-Token Breakdown ---");
        println!(
            "  {:<10} {:>6} {:>8} {:>8} {:>12} {:>8}",
            "Token", "Opps", "Exec", "Success", "Profit SOL", "Win%"
        );
        println!("  {}", "-".repeat(58));

        let mut tokens: Vec<_> = metrics.per_token.iter().collect();
        tokens.sort_by(|a, b| {
            b.1.total_profit_sol
                .partial_cmp(&a.1.total_profit_sol)
                .unwrap()
        });

        for (symbol, tm) in &tokens {
            println!(
                "  {:<10} {:>6} {:>8} {:>8} {:>12.6} {:>7.1}%",
                symbol,
                tm.opportunities,
                tm.executed_trades,
                tm.successful_trades,
                tm.total_profit_sol,
                tm.win_rate * 100.0
            );
        }
        println!();
    }

    if !metrics.per_dex_pair.is_empty() {
        println!("--- Per-DEX Pair Breakdown ---");
        println!(
            "  {:<25} {:>6} {:>12} {:>10}",
            "Pair", "Count", "Profit SOL", "Avg Spread"
        );
        println!("  {}", "-".repeat(57));

        let mut pairs: Vec<_> = metrics.per_dex_pair.iter().collect();
        pairs.sort_by(|a, b| {
            b.1.total_profit_sol
                .partial_cmp(&a.1.total_profit_sol)
                .unwrap()
        });

        for (pair, dm) in &pairs {
            println!(
                "  {:<25} {:>6} {:>12.6} {:>9.1} bps",
                pair, dm.count, dm.total_profit_sol, dm.avg_spread_bps
            );
        }
        println!();
    }

    println!("{}", "=".repeat(70));
}
