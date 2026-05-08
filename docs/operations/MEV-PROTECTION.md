# MEV Protection — Jito Bundle Guide

The engine uses Jito's block engine to submit swap transactions as atomic bundles,
protecting against sandwich attacks and front-running on Solana.

## How It Works

1. Get a Jupiter V6 swap quote for the desired token pair.
2. Build a signed swap transaction via Jupiter's `/swap` endpoint.
3. Build a SOL tip transfer to a randomly chosen Jito tip account.
4. Submit both transactions as a single bundle to the Jito block engine.
5. Poll `getBundleStatuses` until the bundle lands, fails, or times out.
6. On failure or timeout: fall back to direct Solana RPC `sendTransaction`.

## Bundle Costs

| Component           | Cost (lamports) | Notes                                  |
| ------------------- | --------------- | -------------------------------------- |
| Priority fee        | 10,000          | Configured via `PRIORITY_FEE_LAMPORTS` |
| Jito tip            | 10,000          | Configured via `JITO_TIP_LAMPORTS`     |
| Solana base fee     | 5,000           | Fixed per signature                    |
| **Total (default)** | **~25,000**     | ~0.000025 SOL per trade                |

Tip accounts rotate randomly across 8 well-known Jito validator accounts to
distribute load. See `apps/engine/src/venue/jito.rs` for the full list.

## Configuration

Set via environment variables before starting the engine:

```bash
EXECUTION_VENUE=jito          # enables Jito mode
JITO_TIP_LAMPORTS=10000       # SOL tip to Jito validators
SLIPPAGE_BPS=100              # max allowed slippage (100 = 1%)
KEYPAIR_PATH=/path/to/kp.json # signing keypair (never commit!)
RPC_URL=https://api.devnet.solana.com
```

The block engine URL defaults to `https://mainnet.block-engine.jito.wtf`.
Override with `JITO_BLOCK_ENGINE_URL` if needed.

## Failure Modes

| Failure                   | Behavior                                   |
| ------------------------- | ------------------------------------------ |
| Jito endpoint unreachable | Retries up to `max_retries` (default: 3)   |
| Bundle status: Failed     | Retries with a new bundle                  |
| Poll timeout (>30s)       | Counted as failure, triggers retry         |
| All retries exhausted     | Falls back to direct RPC `sendTransaction` |
| Price impact too high     | Aborts immediately, no bundle submitted    |
| No keypair configured     | Aborts immediately (configuration error)   |

## Metrics

The engine exposes these Prometheus counters at `GET /metrics`:

| Metric                                | Description                        |
| ------------------------------------- | ---------------------------------- |
| `engine_jito_bundles_submitted_total` | Total bundles sent to block engine |
| `engine_jito_bundles_landed_total`    | Bundles confirmed on-chain         |
| `engine_jito_bundles_failed_total`    | Bundles that failed or timed out   |
| `engine_jito_bundle_latency_seconds`  | Histogram of end-to-end latency    |

Alert `JitoBundleHighFailureRate` fires when more than 50% of bundles fail
over a 5-minute window (see `monitoring/alert-rules.yml`).

## Tip Tuning

Higher tips increase the probability of landing in the next block but increase
cost per trade. Recommended starting points:

| Market conditions     | Tip (lamports) |
| --------------------- | -------------- |
| Low congestion        | 5,000–10,000   |
| Normal                | 10,000–50,000  |
| High congestion / NFT | 100,000+       |

Use `scripts/benchmark-jito.sh` to measure landing rates at different tip levels:

```bash
# Run 30 rounds with 50,000 lamport tip
./scripts/benchmark-jito.sh 30 50000
```

Adjust `JITO_TIP_LAMPORTS` based on observed landing rates. A landing rate
below 70% in normal conditions suggests the tip is too low.

## Devnet Testing

The Jito block engine does not operate on devnet. For devnet testing:

1. Set `EXECUTION_VENUE=jupiter` to use direct Jupiter without Jito.
2. Or set `EXECUTION_VENUE=paper` for paper trading (no on-chain execution).
3. The `jito_integration.rs` tests use mock HTTP servers — no real endpoint needed.

## Security Notes

- **Never commit keypair files.** Use `KEYPAIR_PATH` env var pointing to a
  file that is gitignored.
- **Tip accounts are public.** The list is hardcoded in `jito.rs` and rotated
  randomly — no operational secrecy required.
- **Price impact guard.** The engine rejects trades where Jupiter quotes a
  price impact above `max_price_impact_pct` (default: 5%). This prevents
  sending a bundle that would move the market against us.
