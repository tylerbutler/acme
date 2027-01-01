#!/usr/bin/env just --justfile

alias b := build
alias t := test
alias l := lint
alias f := format
alias c := check

export RUST_BACKTRACE := "1"

default:
    @just --list

build:
    cargo build --locked

test:
    cargo test --locked --all-features
    python3 -m unittest discover -s tests -p 'test_*.py'

lint:
    cargo clippy --locked --all-targets --all-features -- -D warnings

format:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

generate-configs:
    python3 scripts/generate-commitlint-config.py
    python3 scripts/sync-action-pins.py

check-configs:
    python3 scripts/check-configs-sync.py

check-release-snapshot:
    python3 scripts/check-release-snapshot.py

check-installed-factory:
    python3 scripts/check-installed-factory.py

check-migrations:
    python3 scripts/check-migrations.py

# Publishes a dev prerelease of origin/main and opens its adoption PR. Owner request only.
trial:
    python3 scripts/trial-acme.py

# Updates module action pins with ratchet. Use --check to preview or --upgrade-releases for new release tags.
update-action-pins *args:
    python3 scripts/update-action-pins.py {{args}}

generate-schema:
    cargo run --locked --bin generate-schema

check-schema:
    cargo run --quiet --locked --bin generate-schema -- --check

# Reads task eligibility and optional spec evidence only; does not approve or assign work.
check-build-approval repository issue default_branch:
    python3 scripts/check-build-approval.py --repository {{quote(repository)}} --issue {{quote(issue)}} --default-branch {{quote(default_branch)}}

check: check-release-snapshot check-installed-factory check-migrations fmt-check lint check-configs check-schema test

ci: check

# Requires github/gh-aw pinned to v1.4.8.
workflows:
    #!/usr/bin/env bash
    set -euo pipefail
    test "$(gh aw version)" = "gh aw version v1.4.8"
    root="$PWD"
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    # Exclude ambient repository metadata from the compiler inputs.
    mkdir -p "$work/.github/workflows" "$work/.github/aw"
    cp .github/workflows/*.md "$work/.github/workflows/"
    cp .github/aw/actions-lock.json "$work/.github/aw/"
    cd "$work"
    git init --quiet --template= --initial-branch=acme
    # By default, gh-aw runs actionlint in Docker. Use the actionlint on PATH, as acme compile does.
    GH_AW_TRUST_LOCAL_SCANNERS=true gh aw compile --no-check-update --strict --action-mode action --action-tag v1.4.8 --actionlint
    cp .github/workflows/*.lock.yml "$root/.github/workflows/"

# Requires the reviewed pinned action runtime; does not run inference or remote writes.
prove-event-gates:
    ACME_EVENT_GATE_PROOF=1 python3 -m unittest discover -s tests -p test_workflow_events.py -v

# Requires installed gh-aw v1.4.8 and actionlint; does not run workflow jobs.
prove-compilation:
    cargo test --locked --test compiled_compiler -- --ignored

# Requires mise. Installs the Trellis version that the release-intent module pins.
prove-trellis-sync:
    cargo test --locked --test trellis_sync_rules -- --ignored

# Requires the Copilot CLI version that the compiled workflow installs. Uses a local fake model and no token.
prove-agent-limits copilot:
    ACME_COPILOT_CLI={{quote(absolute_path(copilot))}} python3 -m unittest discover -s tests -p test_issue_management_agent_limits.py -v

# Applies the hand-built GitHub settings; never enables an agent.
bootstrap-github:
    python3 scripts/bootstrap-github.py
