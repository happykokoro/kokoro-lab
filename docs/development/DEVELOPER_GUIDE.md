# Developer Guide

## Adding a New Factor

### Step 1: Create the Crate

```bash
cargo init --lib crates/factor-my-new
```

Add to `crates/factor-my-new/Cargo.toml`:

```toml
[dependencies]
factor-core = { path = "../factor-core" }
serde = { workspace = true }
serde_json = { workspace = true }
chrono = { workspace = true }
tracing = { workspace = true }
```

### Step 2: Implement AlphaFactor

```rust
use factor_core::{AlphaFactor, AlphaSignal, FactorInput, FactorInputType, Direction};

pub struct MyNewFactor {
    warmup_count: usize,
    warmup_threshold: usize,
}

impl MyNewFactor {
    pub fn new(warmup_threshold: usize) -> Self {
        Self { warmup_count: 0, warmup_threshold }
    }
}

impl AlphaFactor for MyNewFactor {
    fn name(&self) -> &str { "my-new" }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        // Filter input type
        if input.input_type != FactorInputType::PriceUpdate { return None; }
        self.warmup_count += 1;
        if !self.warmup_complete() { return None; }

        // Your signal logic here
        Some(AlphaSignal::new("my-new", &input.token_mint, Direction::Buy, 0.7, 120))
    }

    fn warmup_complete(&self) -> bool { self.warmup_count >= self.warmup_threshold }
    fn reset(&mut self) { self.warmup_count = 0; }
}
```

### Step 3: Register in Workspace

Add to workspace root `Cargo.toml`:

```toml
[workspace]
members = [
    # ...
    "crates/factor-my-new",
]
```

### Step 4: Register in Lab

In `apps/lab/Cargo.toml`, add as optional dep:

```toml
factor-my-new = { path = "../../crates/factor-my-new", optional = true }
```

Add to the `[features]` section:

```toml
factor-my-new = ["dep:factor-my-new"]
all-factors = [..., "factor-my-new"]
```

In `apps/lab/src/factory.rs`, add a `#[cfg(feature = "factor-my-new")]` entry to `FactorRegistry::new()`.

### Step 5: Add Strategy Entry

In your strategy TOML:

```toml
[[factors]]
name = "my-new"
enabled = true
scope = []
role = "observer"    # Start as observer to paper-test
weight = 0.5
ttl_seconds = 120
```

### Step 6: Test

```bash
cargo test -p factor-my-new
cargo test --workspace
cargo run -p lab -- --list-factors  # Verify it shows up
```

## Crate Dependency Rules

CIL crates (everything in `crates/`) are pure business logic with no I/O:

- **No** `tokio`, `reqwest`, `redis`, or filesystem access
- **No** network calls, database connections, or environment variables
- **Depend only on**: `factor-core`, `serde`, `chrono`, `tracing`, and math libs
- Factor crates depend on `factor-core` only (not on each other)
- `pipeline` depends on `factor-core` (runs factors sequentially)
- `composer` depends on `factor-core` (role-based composition)
- `risk` depends on `factor-core`, `positions`, `portfolio`
- Apps (`apps/lab`, `apps/engine`) are the only crates that do I/O

```
factor-core (trait definitions)
  ↑
factor-* crates (implement AlphaFactor)
  ↑
pipeline (runs factors) ← composer (composes signals)
  ↑                              ↑
risk (constraints) ← positions, portfolio
  ↑
apps/lab, apps/engine (I/O, HTTP, Redis)
```

## Testing Conventions

### Unit Tests

Each crate has `#[cfg(test)] mod tests` in `src/lib.rs` or submodules.

```bash
cargo test -p factor-my-new           # Single crate
cargo test --workspace                 # All (~1020 tests)
cargo test -p lab                      # Lab-specific tests
```

### Integration Tests

Workspace-level tests live in `tests/`:

- `tests/integration_pipeline.rs` — End-to-end pipeline test
- `tests/factor_registry.rs` — Consolidated factor name verification

### Replay Testing

```bash
# Generate synthetic scenario
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > /tmp/crash.jsonl

# Replay with output tiers
cargo run -p lab -- --replay /tmp/crash.jsonl --output-tier minimal
cargo run -p lab -- --replay /tmp/crash.jsonl --output-tier full
cargo run -p lab -- --replay /tmp/crash.jsonl --output-json
```

### Feature Flag Testing

```bash
cargo check -p lab                                              # Default (all factors)
cargo check -p lab --no-default-features --features minimal     # Only enhanced-filters
cargo check -p lab --no-default-features --features core-factors # Enhanced + order-flow + price-trend
```

## Common Dev Tasks

### Hot-Reload Strategy

```bash
# Edit the strategy file, then:
curl -X POST http://localhost:4000/api/strategy/reload
```

### Check Factor Performance

```bash
curl http://localhost:4000/api/factors | jq '.factors[] | {name, scorecard}'
curl http://localhost:4000/api/predictions/results | jq '.results[]'
```

### Debug Signal Pipeline

```bash
# Enable trace logging for a specific factor
RUST_LOG=factor_enhanced=trace cargo run -p lab -- --replay data.jsonl

# View decision traces
curl http://localhost:4000/api/traces | jq '.traces[0]'
```

### Run Benchmarks

```bash
cargo bench --bench pipeline_bench
```
