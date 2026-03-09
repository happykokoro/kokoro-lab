use anyhow::{Context, Result};
use rand::Rng;
use serde::Deserialize;
use std::collections::BTreeMap;

use super::config::DataConfig;

#[derive(Debug, Clone, Deserialize)]
pub struct PriceSnapshot {
    pub timestamp: i64,
    pub token_mint: String,
    pub token_symbol: String,
    pub dex: String,
    pub price: f64,
}

pub type TimestepData = Vec<(i64, Vec<PriceSnapshot>)>;

const DEXES: [&str; 3] = ["Jupiter", "Raydium", "Orca"];
const TOKEN_SYMBOLS: [&str; 10] = [
    "SOL", "BONK", "WIF", "JTO", "PYTH", "JUP", "RAY", "ORCA", "MNGO", "MSOL",
];
const TOKEN_MINTS: [&str; 10] = [
    "So11111111111111111111111111111111111111112",
    "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263",
    "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm",
    "jtojtomepa8beP8AuQc6eXt5FriJwfFMwQx2v2f9mCL",
    "HZ1JovNiVvGrGNiiYvEozEVgZ58xaU3RKwX8eACQBCt3",
    "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN",
    "4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R",
    "orcaEKTdK7LKz57vaAYr9QeNsVEPfiu6QeMU1kektZE",
    "MangoCzJ36AjZyKwVj3VnYU4GTonjfVEnJmvvWaxLac",
    "mSoLzYCxHdYgdzU16g5QSh3i5K3z3KZK7ytfqcJm7So",
];

pub fn load_dataset(config: &DataConfig) -> Result<TimestepData> {
    match config.mode.as_str() {
        "csv" => load_csv(&config.csv_path),
        _ => Ok(generate_synthetic(config)),
    }
}

fn load_csv(path: &str) -> Result<TimestepData> {
    let mut reader =
        csv::Reader::from_path(path).with_context(|| format!("Failed to open CSV file: {path}"))?;

    let mut grouped: BTreeMap<i64, Vec<PriceSnapshot>> = BTreeMap::new();

    for result in reader.deserialize() {
        let snapshot: PriceSnapshot = result.context("Failed to parse CSV row")?;
        grouped
            .entry(snapshot.timestamp)
            .or_default()
            .push(snapshot);
    }

    Ok(grouped.into_iter().collect())
}

fn generate_synthetic(config: &DataConfig) -> TimestepData {
    let mut rng = rand::thread_rng();
    let num_tokens = config.synthetic_tokens.min(TOKEN_SYMBOLS.len());
    let base_time = chrono::Utc::now().timestamp()
        - (config.synthetic_steps as i64 * config.synthetic_interval_secs);

    let base_prices: Vec<f64> = (0..num_tokens)
        .map(|i| match i {
            0 => 1.0,
            _ => rng.gen_range(0.00001..0.01),
        })
        .collect();

    let mut current_prices: Vec<Vec<f64>> = (0..num_tokens)
        .map(|t| DEXES.iter().map(|_| base_prices[t]).collect())
        .collect();

    let mut grouped: BTreeMap<i64, Vec<PriceSnapshot>> = BTreeMap::new();
    let spread_injection_rate = 0.08;

    for step in 0..config.synthetic_steps {
        let timestamp = base_time + step as i64 * config.synthetic_interval_secs;
        let mut snapshots = Vec::new();

        for token_idx in 0..num_tokens {
            let common_drift =
                rng.gen_range(-config.synthetic_volatility..config.synthetic_volatility);

            let inject_spread = rng.gen_bool(spread_injection_rate);

            for (dex_idx, dex) in DEXES.iter().enumerate() {
                let dex_noise = rng.gen_range(-0.003..0.003);

                let mut price = current_prices[token_idx][dex_idx];
                price *= 1.0 + common_drift + dex_noise;

                if inject_spread && dex_idx == 0 {
                    let spread_factor = config.synthetic_base_spread_bps as f64 / 10_000.0;
                    price *= 1.0 - spread_factor;
                } else if inject_spread && dex_idx == 1 {
                    let spread_factor = config.synthetic_base_spread_bps as f64 / 10_000.0;
                    price *= 1.0 + spread_factor;
                }

                price = price.max(0.0000001);
                current_prices[token_idx][dex_idx] = price;

                snapshots.push(PriceSnapshot {
                    timestamp,
                    token_mint: TOKEN_MINTS[token_idx].to_string(),
                    token_symbol: TOKEN_SYMBOLS[token_idx].to_string(),
                    dex: dex.to_string(),
                    price,
                });
            }
        }

        grouped.insert(timestamp, snapshots);
    }

    grouped.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::super::config::DataConfig;
    use super::*;

    fn test_data_config() -> DataConfig {
        DataConfig {
            mode: "synthetic".into(),
            csv_path: String::new(),
            synthetic_tokens: 3,
            synthetic_steps: 100,
            synthetic_interval_secs: 5,
            synthetic_base_spread_bps: 15,
            synthetic_volatility: 0.02,
        }
    }

    #[test]
    fn synthetic_generates_correct_shape() {
        let config = test_data_config();
        let data = generate_synthetic(&config);
        assert_eq!(data.len(), 100);
        for (_, snapshots) in &data {
            assert_eq!(snapshots.len(), 9);
        }
    }

    #[test]
    fn synthetic_timestamps_are_ordered() {
        let config = test_data_config();
        let data = generate_synthetic(&config);
        for i in 1..data.len() {
            assert!(data[i].0 > data[i - 1].0);
        }
    }

    #[test]
    fn synthetic_prices_are_positive() {
        let config = test_data_config();
        let data = generate_synthetic(&config);
        for (_, snapshots) in &data {
            for s in snapshots {
                assert!(s.price > 0.0, "Price must be positive: {}", s.price);
            }
        }
    }

    #[test]
    fn synthetic_has_all_dexes() {
        let config = test_data_config();
        let data = generate_synthetic(&config);
        let (_, first_step) = &data[0];
        let dexes: Vec<&str> = first_step.iter().map(|s| s.dex.as_str()).collect();
        assert!(dexes.contains(&"Jupiter"));
        assert!(dexes.contains(&"Raydium"));
        assert!(dexes.contains(&"Orca"));
    }
}
