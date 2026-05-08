## Summary

<!-- 1-3 sentences. What does this PR do? -->

## Why

<!-- Motivation. What problem does this solve, or what capability does it add? -->

## What changed

<!-- Bullet list of concrete changes. Mention crates, modules, or files affected. -->

-
-
-

## Testing

<!-- Paste the relevant output of the commands below, or note that they pass. -->

- `cargo fmt --all -- --check`:
- `cargo clippy --workspace --all-targets -- -D warnings`:
- `cargo test --workspace`:

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes
- [ ] Added or updated tests for behavior changes
- [ ] Updated docs in `docs/` if behavior is user-visible
- [ ] Conventional commit subject (feat:, fix:, refactor:, docs:, test:, chore:, ci:)
- [ ] No AI co-author trailers in commit messages
