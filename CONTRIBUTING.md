# Contributing

Use a focused feature branch and reviewable pull request. Run cargo fmt --all -- --check, cargo clippy --workspace --all-targets --locked --offline -- -D warnings, and cargo test --workspace --locked --offline. Use synthetic fixtures only; do not include private data or production credentials. Document security boundaries, dependency provenance and licensing. No force pushes or direct main updates.
