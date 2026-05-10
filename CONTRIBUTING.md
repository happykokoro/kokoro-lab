# Contributing to Kokoro Lab

Thanks for considering a contribution. This is an actively-developed
research framework, and external contributions are welcome under the
project's PolyForm Noncommercial 1.0.0 license.

## Quick start

```bash
git clone https://github.com/happykokoro/kokoro-lab.git
cd kokoro-lab
cargo build --workspace
cargo test --workspace
```

The repo pins Rust 1.95 via `rust-toolchain.toml`. `rustup` will
install the right version on first run.

## Before opening a pull request

Run all three locally — CI runs the same checks and rejects on any
failure:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The reason for running locally is that CI minutes are paid (less so
for public-repo runs, but still finite). The local-first model keeps
the feedback loop fast and the cloud bill small.

## Style and conventions

- **Rust**: standard `cargo fmt` defaults; clippy with `-D warnings`.
- **Commits**: [Conventional Commits](https://www.conventionalcommits.org/) —
  `feat(scope):`, `fix(scope):`, `refactor:`, `docs:`, `test:`, `chore:`,
  `ci:`. Lowercase, scoped where it adds clarity.
- **PRs**: rebase rather than merge; small focused changes preferred
  over multi-concern megacommits.
- **Tests**: every new factor or quant primitive ships with unit
  tests; pipeline-touching changes ship with at least one
  replay-integration test (`tests/` at workspace root, or per-crate
  `tests/` directories).
- **No AI co-author trailers.** Commits attribute to humans only.

## Adding a new factor

1. Implement the `AlphaFactor` trait from `crates/factor-core`.
2. Add unit tests under your crate's `src/` or `tests/`.
3. Register the factor in `crates/factor-registry`.
4. Add a doc page under `docs/algorithms/<factor-name>.md` describing
   the technique, parameters, and expected behaviour.
5. Add at least one strategy in `strategies/templates/` that exercises
   the factor.

For factors that should be loadable at runtime without rebuilding the
workspace, see the WASM SDK in `crates/factor-sdk` and
`crates/factor-wasm`.

## Adding a new execution adapter

1. Create a new crate `crates/exec-<venue>/` mirroring the layout of
   `crates/exec-paper/`.
2. Implement the execution traits from `crates/execution`.
3. Paper-trading behaviour shall match live behaviour exactly except
   for the fill source — this is what makes backtests honest.
4. Document the venue in `docs/operations/DEPLOYMENT.md`.

## Reporting bugs

Use the issue tracker. Please include:

- What you ran and what happened (error messages, logs).
- Minimum reproduction steps or a failing test case.
- Your toolchain version (`rustc --version`) and OS.

## Reporting security issues

Do **not** open public issues for security vulnerabilities. See
[SECURITY.md](SECURITY.md) for the private disclosure process.

## License

By submitting a contribution, you agree that your work is licensed
under the same terms as the project: PolyForm Noncommercial 1.0.0.
See [LICENSE](LICENSE) for the full text.
