.PHONY: test check e2e

test:
	cargo test --all-features --locked
	node --test tests/policy.test.cjs

e2e:
	cargo test --all-features --locked --test smoke --test startup --test process \
		--test socket --test listener --test script --test mcp_client

check:
	cargo fmt --all -- --check
	cargo clippy --all-targets --all-features --locked -- -D warnings
	$(MAKE) test
	cargo build --release --locked
