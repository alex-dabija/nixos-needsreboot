.PHONY: test check build help fmt lint lint-smelt clean

# Coverage variable (set COVERAGE=1 to enable)
COVERAGE ?= 0

CTR_ARGS := --project ".:~/work"

# Run a target inside the dev container if not already in one
define in_ctr
	@if [ -f /run/.containerenv ]; then \
		$(1); \
	else \
		devctr start $(CTR_ARGS); \
		devctr exec $(CTR_ARGS) -- make $(2); \
	fi
endef

help: ## Show this help message
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  %-10s %s\n", $$1, $$2}'

build: ## Build the project
	$(call in_ctr,cargo build,build)

test: ## Run the test suite (set COVERAGE=1 for coverage report)
ifeq ($(COVERAGE),1)
	$(call in_ctr,\
		echo "Running tests with coverage..." && \
		eval "$$(cargo llvm-cov show-env --export-prefix)" && \
		cargo llvm-cov clean --workspace && \
		cargo nextest run --workspace --verbose && \
		cargo llvm-cov report --html && \
		cargo llvm-cov report --lcov --output-path target/llvm-cov/lcov.info && \
		echo "Coverage reports generated:" && \
		echo "  HTML: target/llvm-cov/html/index.html" && \
		echo "  LCOV: target/llvm-cov/lcov.info" \
	,test COVERAGE=1)
else
	$(call in_ctr,RUST_BACKTRACE=1 cargo nextest run --workspace --verbose,test)
endif

check: ## Run clippy lints
	$(call in_ctr,cargo clippy --tests && cargo test --doc --workspace,check)

fmt: ## Format nix files
	nix fmt -- .

lint: lint-smelt ## Run all linters

lint-smelt: ## Run smelt linter
	$(call in_ctr,smelt run .,lint-smelt)

clean: ## Clean build artifacts
	$(call in_ctr,cargo clean,clean)
