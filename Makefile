.PHONY: build test fmt lint check self-check verify

build:
	@cargo build --workspace

test:
	@cargo test --workspace

fmt:
	@cargo fmt --all

lint:
	@cargo fmt --all -- --check
	@cargo clippy --workspace --all-targets -- -D warnings

self-check:
	@cargo run --quiet -p cantus-cli -- check --strict

check: lint test self-check

verify:
	@cargo run --quiet -p cantus-cli -- verify
