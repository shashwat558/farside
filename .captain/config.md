# Captain config
base_branch: main
install_cmd: pnpm install
test_cmd: cargo test --workspace && pnpm test
lint_cmd: cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && pnpm lint
typecheck_cmd: none   # covered by pnpm lint (tsc --noEmit) and cargo clippy
deploy_staging_cmd: none   # desktop app: no hosted staging
staging_url: none          # proovit step is replaced by manual phase-N.md test steps
max_parallel: 3
max_review_rounds: 3
