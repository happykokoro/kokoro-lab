use crate::api::error::AppError;
use crate::replay;
use backtest_engine::{BacktestSignal, PriceBar, TradeDirection};

pub(crate) fn resolve_jsonl_path(
    file_path: &Option<String>,
    scenario: &Option<String>,
    token_mint: &str,
    steps: u64,
) -> Result<String, AppError> {
    match (file_path, scenario) {
        (Some(path), _) => {
            let canonical = std::fs::canonicalize(path)
                .map_err(|e| AppError::bad_request(format!("invalid file_path: {}", e)))?;
            let allowed = std::path::Path::new("/tmp/lab-replay");
            if !canonical.starts_with(allowed) {
                return Err(AppError::Forbidden(
                    "file_path must be within /tmp/lab-replay/".to_string(),
                ));
            }
            Ok(canonical.to_string_lossy().to_string())
        }
        (None, Some(scenario)) => {
            let mut tmp = tempfile::NamedTempFile::with_suffix(".jsonl")
                .map_err(|e| AppError::internal(format!("failed to create temp file: {}", e)))?;
            replay::generate_scenario_to(scenario, token_mint, steps, 60, &mut tmp, None)
                .map_err(|e| AppError::bad_request(format!("scenario generation failed: {}", e)))?;
            let path = tmp
                .into_temp_path()
                .keep()
                .map_err(|e| AppError::internal(format!("failed to persist temp file: {}", e)))?
                .to_string_lossy()
                .to_string();
            Ok(path)
        }
        (None, None) => Err(AppError::bad_request(
            "provide either 'file_path' or 'scenario'",
        )),
    }
}

pub(super) fn cleanup_file(path: &str, generated: bool) {
    if generated {
        std::fs::remove_file(path).ok();
    }
}

pub(super) fn generate_price_bars(scenario: &str, steps: usize) -> Result<Vec<PriceBar>, AppError> {
    let base_price = 100.0;
    let base_ts = 1_700_000_000i64;
    let tick_secs = 60i64;

    let bars: Vec<PriceBar> = match scenario {
        "crash" => {
            let peak_step = steps.max(4) / 4;
            (0..steps)
                .map(|i| {
                    let ts = base_ts + i as i64 * tick_secs;
                    let price = if i <= peak_step {
                        base_price * (1.0 + 0.1 * (i as f64 / peak_step as f64))
                    } else {
                        let decay = (i - peak_step) as f64 / (steps - peak_step) as f64;
                        base_price * 1.1 * (1.0 - 0.6 * decay)
                    };
                    make_price_bar(ts, price)
                })
                .collect()
        }
        "ramp" => (0..steps)
            .map(|i| {
                let ts = base_ts + i as i64 * tick_secs;
                let progress = i as f64 / steps as f64;
                let price = base_price * (1.0 + 1.5 * progress);
                make_price_bar(ts, price)
            })
            .collect(),
        "sideways" => (0..steps)
            .map(|i| {
                let ts = base_ts + i as i64 * tick_secs;
                let price = base_price * (1.0 + 0.05 * (i as f64 * 0.1).sin());
                make_price_bar(ts, price)
            })
            .collect(),
        other => {
            return Err(AppError::bad_request(format!(
                "unknown scenario '{}' for engine backtest",
                other
            )));
        }
    };
    Ok(bars)
}

fn make_price_bar(ts: i64, price: f64) -> PriceBar {
    let noise_seed = ts as f64 * 0.0137;
    let spread = price * 0.003;
    let open = price + noise_seed.sin() * spread * 0.5;
    let high = price.max(open) + noise_seed.cos().abs() * spread;
    let low = price.min(open) - (noise_seed * 1.7).cos().abs() * spread;
    let volume = 1000.0 + 500.0 * (ts as f64 * 0.001).sin();
    PriceBar {
        timestamp: ts,
        open,
        high,
        low,
        close: price,
        volume,
    }
}

/// Build a momentum crossover signal generator from parameters.
pub(super) fn build_momentum_generator(
    params: &[(String, f64)],
) -> backtest_engine::SignalGenerator {
    let mut short_period = 5usize;
    let mut long_period = 20usize;
    let mut threshold = 0.6f64;

    for (name, val) in params {
        match name.as_str() {
            "short_period" => short_period = (*val as usize).max(2),
            "long_period" => long_period = (*val as usize).max(3),
            "threshold" => threshold = (*val).clamp(0.1, 1.0),
            _ => {}
        }
    }

    Box::new(move |bars: &[PriceBar], i: usize| {
        if i < long_period || bars.len() < long_period {
            return vec![];
        }
        let short_avg: f64 = bars[i + 1 - short_period..=i]
            .iter()
            .map(|b| b.close)
            .sum::<f64>()
            / short_period as f64;
        let long_avg: f64 = bars[i + 1 - long_period..=i]
            .iter()
            .map(|b| b.close)
            .sum::<f64>()
            / long_period as f64;

        let diff = (short_avg - long_avg) / long_avg;
        if diff > 0.005 {
            vec![BacktestSignal {
                bar_index: i,
                direction: TradeDirection::Buy,
                confidence: threshold,
                factor_name: Some("momentum_crossover".to_string()),
            }]
        } else if diff < -0.005 {
            vec![BacktestSignal {
                bar_index: i,
                direction: TradeDirection::Sell,
                confidence: threshold,
                factor_name: Some("momentum_crossover".to_string()),
            }]
        } else {
            vec![]
        }
    })
}
