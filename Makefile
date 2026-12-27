.PHONY: test check

test:
	cargo test --all-features --locked

check:
	cargo fmt --all -- --check
	cargo clippy --all-targets --all-features --locked -- -D warnings
	$(MAKE) test
	cargo build --release --locked
