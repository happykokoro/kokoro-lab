# Trading Thesis: Causal Capital Flow

## Core Thesis

Cryptocurrency price movements are driven by a **causal chain**: social triggers create herd behavior, which generates capital flow, which moves prices. The trigger is unpredictable — but once it fires, the physics of capital propagation are modelable and tradeable.

This system does **not** predict when trends start. It detects that a trend **has** started and rides the capital flow using physically meaningful state-space models.

## The Causal Chain

```
Social Trigger → Herd Behavior → Capital Flow → Price Movement → Position Entry → Position Exit
(unpredictable)  (detectable)    (modelable)    (tradeable)      (ride the flow)  (flow exhaustion)
```

We don't predict the trigger. We instrument every stage _after_ the trigger to detect, measure, and trade the resulting capital flow.

## Factor-to-Physical Mapping

Each factor measures a specific physical quantity in the capital flow chain:

| Factor                              | Physical Referent                                       |
| ----------------------------------- | ------------------------------------------------------- |
| Swap Momentum (Kalman velocity)     | Rate of capital inflow ($/sec)                          |
| Cluster Activity                    | Herd behavior intensity (coordinated wallet count)      |
| Order Flow Imbalance                | Directional pressure (buy vs sell ratio)                |
| Price Trend (EMA)                   | Trend confirmation (deviation from equilibrium)         |
| Enhanced Filters (UKF acceleration) | Rate of herd intensification                            |
| Hierarchical Filters                | Microstructure consensus (flow + whale + cluster)       |
| Regime Detection                    | Phase of capital flow (trending / exhausting / chaotic) |
| Hawkes Process                      | Cascade intensity (self-exciting swap sequences)        |
| AMM State                           | LP behavior signal (repositioning = expect move)        |

Every state variable maps to a real quantity. No black boxes.

## State-Space Prediction

Filters don't just estimate current state — they predict future state with quantified uncertainty:

1. **Current state**: price, velocity (flow rate), acceleration (herd intensification)
2. **Prediction**: propagate state forward using physics (flow + decay + exhaustion)
3. **Uncertainty**: covariance matrix widens bounds over time — the filter tells you exactly how far ahead it can see reliably
4. **Validation**: compare prediction vs reality, feed accuracy back to filter tuning

When microstructure data (swaps, order flow) is available, prediction uses indicator-based signals (flow momentum, whale override, cluster direction). The velocity-extrapolation model serves as fallback when microstructure data is unavailable.

## Multi-Regime Branching (IMM)

Markets don't follow one model. The system runs parallel filters for different capital flow regimes:

- **Trending**: velocity persists with slow decay (capital still flowing)
- **Ranging**: mean-reversion to equilibrium (flow exhausted)
- **Volatile**: random walk with wide uncertainty (chaotic)

Each branch maintains physical meaning. If trending says +10% and ranging says -3%, the system presents both with their probabilities — not a meaningless blended average.

## AMM Adversarial Relationship

AMMs are natural counterparties. Our edge comes from information asymmetry:

1. **Information advantage**: detect capital flow before AMM pool prices adjust
2. **Timing advantage**: trade during the staleness window (seconds)
3. **Physics advantage**: predict flow duration and magnitude from microstructure

Profit source: Loss-Versus-Rebalancing (LVR) — the difference between the AMM's stale price and the true market price, multiplied by volume.

## Edge Evolution

As AMMs evolve, edge shifts:

| Era       | AMM Capability               | Our Edge                                                                                    |
| --------- | ---------------------------- | ------------------------------------------------------------------------------------------- |
| Today     | Constant-product, no oracles | Price staleness + flow detection                                                            |
| Near-term | Oracle feeds, dynamic fees   | Flow detection persists (oracles lag)                                                       |
| Long-term | Auctions, JIT liquidity      | Causal intelligence: WHY capital moves (off-chain, structurally inaccessible to pool logic) |

**The moat**: AMMs can read on-chain state but cannot read social sentiment, detect herd formation, or predict capital flow intent. Our causal model provides information that is structurally inaccessible to pool-level logic.

## AMM Reverse-Engineering

AMM on-chain state is public. We reverse-engineer their mechanics:

| Observable                  | Analysis               | Strategy Use       |
| --------------------------- | ---------------------- | ------------------ |
| Tick liquidity distribution | Precise slippage model | Optimal trade size |
| Current fee tier            | Dynamic cost model     | Entry timing       |
| Recent volume/fees          | LP behavior signal     | Pool selection     |
| LP position changes         | Resistance/support map | Exit points        |

**Concentrated liquidity as terrain**: Dense zones (low slippage, slow movement) are cheap entry points. Thin zones (high slippage, fast movement) are where trends accelerate profitably.

## Why This Works

1. **Causal, not correlational** — models the mechanism, not statistical patterns that break
2. **Physically meaningful** — every state variable maps to a real quantity
3. **Adversarial robustness** — edge persists as AMMs evolve
4. **Quantified uncertainty** — covariance-based bounds, conformally calibrated
5. **Multi-regime awareness** — alternative physical hypotheses, not blended averages
6. **Self-improving** — prediction validation loop auto-tunes parameters
