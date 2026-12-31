.PHONY: check frontend

check: frontend
	nix fmt -- --ci
	cargo clippy --all-targets -- -D warnings
	cargo clippy --all-targets --no-default-features -- -D warnings
	cargo test

frontend:
	vp install --frozen-lockfile
	vp check
	vp test run
	vp build
