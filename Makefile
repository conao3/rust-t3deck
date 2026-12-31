export CARGO_BUILD_JOBS ?= 4

WORKSPACE := .leanfran/rust/workspace

.PHONY: check
check: generate frontend
	nix fmt -- --ci
	cargo clippy --locked --all-targets -- -D warnings
	cargo clippy --locked --all-targets --no-default-features -- -D warnings
	lake -d $(WORKSPACE) build LeanRustEmbed --wfail
	leankeel --output text source check-source --config leankeel.toml --paths $(WORKSPACE)/LeanRustGen/Embed
	git diff --exit-code -- .leanfran leanfran.manifest.json
	test -z "$$(git ls-files --others --exclude-standard -- .leanfran leanfran.manifest.json)"
	cargo test --locked

.PHONY: generate
generate:
	leanfran --lang rust sync

.PHONY: frontend
frontend:
	vp install --frozen-lockfile
	vp run check
	vp test run
	vp build

.PHONY: audit
audit: generate
	lake -d audit build --wfail

.PHONY: format
format:
	nix fmt
	vp fmt
