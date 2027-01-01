# Kansha task runner. `just` lists recipes.

set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

default:
    @just --list

# Run the full test suite (TEST-010, TEST-120)
test: test-rust test-frontend

# Rust tests only (engine, scenarios, properties)
test-rust:
    cargo test --workspace

# Frontend tests only (Vitest)
test-frontend:
    npm test

# The scripts' own tests (Python)
[unix]
test-scripts:
    python3 scripts/test_qfx_compare.py

# Large-book timings: 100,000+ transactions, 12 accounts (NFR-040, NFR-050)
perf:
    cargo test --release -p kansha-core --test integration perf:: -- --ignored --nocapture

# Engine requirements no test cites (TEST-070)
trace:
    cargo test -p kansha-core --test trace -- --ignored --nocapture

# Engine test coverage (TEST-150): summary here, detail in target/llvm-cov/html/index.html
cov:
    cargo llvm-cov -p kansha-core --html
    cargo llvm-cov report -p kansha-core --summary-only

# Review changed report snapshots (TEST-090): accept or reject each diff
snap-review:
    cargo insta review

# Trace, then coverage; a trace failure does not stop coverage
report:
    -just trace
    just cov

# Every automated release check, with a PASS/FAIL/NOTE summary; BASE = last release (default: latest tag)
[unix]
release-check BASE="":
    scripts/release-check.sh {{BASE}}

[windows]
release-check BASE="":
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release-check.ps1 {{BASE}}

# The complete suite, for a release: check, bindings, perf, guide, ui-check; PASS/FAIL summary
[unix]
test-all:
    scripts/test-all.sh

# Software with a newer stable release: npm packages, our crates, Rust; changes nothing
[unix]
outdated:
    scripts/outdated.py

# Download release V's Kubuntu .deb from GitHub (drafts too) into DIR, e.g. `just deb 0.9.1`
[unix]
deb V DIR=(home_directory() / "Downloads"):
    gh release download "v{{V}}" --pattern Kansha_amd64.deb --output "{{DIR}}/Kansha_{{V}}_amd64.deb"
    test "$(dpkg-deb -f "{{DIR}}/Kansha_{{V}}_amd64.deb" Version)" = "{{V}}"
    @echo "{{DIR}}/Kansha_{{V}}_amd64.deb"

# Set the app version in all the places it is written, e.g. `just version 0.9.1`
[unix]
version V:
    scripts/set-version.sh {{V}}

[windows]
version V:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/set-version.ps1 {{V}}

# Formatting, lints, type-checking, and tests: what CI runs
check: fmt-check clippy typecheck test trace

# Format all Rust code
fmt:
    cargo fmt --all

# Fail if Rust code is not formatted
fmt-check:
    cargo fmt --all -- --check

# Lint; warnings are errors
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# svelte-check: type errors in .svelte and .ts files
typecheck:
    npm run check

# typst is found in ~/.cargo/bin too (cargo install typst-cli)
# Build the User's Guide, the JSON the app bundles and the PDF (UI-048; pandoc, typst)
[unix]
guide:
    PATH="$HOME/.cargo/bin:$PATH" guide/build-guide.sh

# Run the desktop app in dev mode (hot reload; regenerates TS bindings)
dev:
    npm run tauri dev

# Production build (frontend + installers); on Linux, builds the guide first
[unix]
build: guide
    npm run tauri build

[windows]
build:
    npm run tauri build

# Release exe only, no installers (target/release/)
[unix]
build-exe: guide
    npm run tauri build -- --no-bundle

[windows]
build-exe:
    npm run tauri build -- --no-bundle

# Regenerate src/lib/types/bindings.ts from the Rust command signatures
bindings:
    cargo test -p kansha write_bindings -- --ignored

# Run scenarios from one file or directory, e.g. `just scenario tests/scenarios/harness`
scenario $KANSHA_SCENARIOS:
    cargo test -p kansha-core --test scenarios -- scenarios --exact --nocapture

# Show how failing scenarios are reported (this recipe is expected to fail)
scenario-demo-fail:
    just scenario crates/kansha-core/tests/fixtures/failing

# Touches every workspace .rs file and rebuilds (build, test, clippy), so
# the workspace crates recompile once; any incremental dir those builds
# don't write is dead. First, `cargo sweep --installed` drops artifacts
# from toolchains no longer installed (needs cargo-sweep).
#
# Delete stale incremental dirs from target/debug (full workspace rebuild)
[unix]
sweep:
    #!/usr/bin/env bash
    set -euo pipefail
    marker=$(mktemp target/sweep-marker.XXXXXX)
    trap 'rm -f "$marker"' EXIT
    if command -v cargo-sweep >/dev/null; then
        cargo sweep --installed
    else
        echo "sweep: cargo-sweep missing; install with: cargo install cargo-sweep"
    fi
    sleep 1
    find crates src-tauri -name target -prune -o -name '*.rs' -exec touch -c {} +
    cargo build --workspace
    cargo test --workspace --no-run
    cargo test -p kansha --no-run
    cargo clippy --workspace --all-targets -- -D warnings
    before=$(du -sh target | cut -f1)
    n=0
    for d in target/debug/incremental/*/; do
        if [ -z "$(find "$d" -newer "$marker" -print -quit)" ]; then
            rm -rf -- "$d"
            n=$((n + 1))
        fi
    done
    echo "sweep: removed $n incremental dirs; target $before -> $(du -sh target | cut -f1)"

# Rewrite a Quicken QIF export with made-up names, amounts and dates (#106), for the first-install check; keep OUT outside the repository
qif-anonymize IN OUT:
    python3 -I scripts/qif-anonymize.py "{{IN}}" "{{OUT}}"

# Anonymize bank and card downloads (OFX, QFX) for trying the import (#108); overlapping ones in one run
[positional-arguments]
ofx-anonymize OUTDIR +FILES:
    python3 -I scripts/ofx-anonymize.py "$@"

# Compare a broker's QFX with its CSV of the same dates, printing only their shape (#109): just qfx-compare FILE.qfx FILE.csv
[positional-arguments]
qfx-compare +FILES:
    python3 -I scripts/qfx-compare.py "$@"

# Capture the User's Guide screenshots into guide/images through the dev-only bridge (#63); optionally some: just ui-guide-shots register calendar
ui-guide-shots *ids:
    cargo build -p kansha
    PLAYWRIGHT_DIR=$HOME/.local/share/astryx-playwright node tests/ui/guide-shots.mjs {{ids}}

# Capture the astryx.tools walkthrough screenshots (Nordic theme) into OUT (default target/walkthrough)
ui-walkthrough-shots OUT="target/walkthrough" *ids:
    cargo build -p kansha
    PLAYWRIGHT_DIR=$HOME/.local/share/astryx-playwright node tests/ui/walkthrough-shots.mjs {{OUT}} {{ids}}

# Run every UI script (guide and walkthrough screens) into target/ui-check; guide/images is untouched
[unix]
ui-check:
    #!/usr/bin/env bash
    set -uo pipefail
    export PLAYWRIGHT_DIR=$HOME/.local/share/astryx-playwright
    cargo build -p kansha || exit 1
    SHOT_DIR=target/ui-check/guide node tests/ui/guide-shots.mjs & guide=$!
    KANSHA_UI_RUN=2 node tests/ui/walkthrough-shots.mjs target/ui-check/walkthrough & walk=$!
    failed=0
    wait $guide || failed=1
    wait $walk || failed=1
    exit $failed
