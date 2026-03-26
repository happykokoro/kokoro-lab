# Cluster Activity

## Purpose

Detects coordinated trading by wallet clusters identified through Louvain community detection. When multiple wallets in a cluster execute the same trade direction simultaneously, it indicates herd behavior.

## Algorithm

Receives ClusterSignal events containing:

- `coordination_score`: 0.0-1.0 measure of timing synchrony
- `total_volume_sol`: combined SOL volume of cluster trades
- `participating_wallets`: number of active wallets in cluster

Filtering:

```
IF coordination_score < 0.7 → reject
IF total_volume_sol < volume_threshold → reject
```

Confidence:

```
wallet_factor = min(participating_wallets / 5, 1.0)
confidence = (coordination_score × 0.7 + wallet_factor × 0.3).clamp(0.0, 1.0)
```

## Parameters

| Parameter              | Type  | Default         | Description                            |
| ---------------------- | ----- | --------------- | -------------------------------------- |
| `volume_threshold_sol` | f64   | constructor arg | Minimum SOL volume to trigger signal   |
| `min_coordination`     | f64   | 0.7             | Minimum coordination score             |
| `warmup_ticks`         | usize | constructor arg | Cluster events before reliable signals |

## Signal Behavior

- **Buy**: Cluster action is Buy with sufficient coordination and volume
- **Sell**: Cluster action is Sell with sufficient coordination and volume
- **No signal**: Low coordination (<0.7) or insufficient volume
- **Confidence**: Blend of coordination score (70%) and wallet count factor (30%)

## Configuration

```toml
[[factors]]
name = "cluster-activity"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 120
```

## Typical Role

**Primary** — One of the two primary signal sources. Cluster activity represents herd behavior detection, which is an early stage in the causal capital flow chain.

## Example

```json
{
  "factor_name": "cluster-activity",
  "direction": "Buy",
  "confidence": 0.79,
  "metadata": {
    "cluster_id": "cluster-7a2f",
    "coordination_score": 0.88,
    "total_volume_sol": 15.3,
    "participating_wallets": 4
  }
}
```
