#!/usr/bin/env bash
# The complete test suite, for a release: `just check`, bindings, the
# large-book timings, the guide build, and the UI runs. Runs everything
# even after a failure, then prints one PASS or FAIL line each. Logs are
# in target/test-all/. Exit status is 1 if anything failed.
set -uo pipefail
cd "$(dirname "$0")/.."

log=target/test-all
rm -rf "$log"
mkdir -p "$log"

# step NAME: runs `just NAME`, keeping its output and its result.
step() {
    if just "$1" >"$log/$1.txt" 2>&1; then
        echo "PASS  $1" | tee -a "$log/results.txt"
    else
        echo "FAIL  $1 (see $log/$1.txt)" | tee -a "$log/results.txt"
    fi
}

# Same signatures, same file: a change means it was not regenerated.
bindings() {
    local f=src/lib/types/bindings.ts before
    before=$(git hash-object "$f")
    if ! just bindings >"$log/bindings.txt" 2>&1; then
        echo "FAIL  bindings (see $log/bindings.txt)"
    elif [ "$before" != "$(git hash-object "$f")" ]; then
        echo "FAIL  bindings: $f was out of date; review the diff"
    else
        echo "PASS  bindings"
    fi | tee -a "$log/results.txt"
}

# Alone: beside a Rust build its slowest tests pass Vitest's 5 s limit.
step test-frontend
step typecheck &
step fmt-check
step clippy
step test-rust
step test-scripts
step trace
wait
bindings
step guide
# Alone, so the timings are fair.
step perf
step ui-check

printf '\n=== Complete test suite\n'
cat "$log/results.txt"
! grep -q '^FAIL' "$log/results.txt"
