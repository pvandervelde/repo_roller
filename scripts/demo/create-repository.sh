#!/usr/bin/env bash
# Demo: creates a repository (a fork) through the HTTP API, without GitHub.
#
#   bash scripts/demo/create-repository.sh
#
# It runs one test of repo_roller_api, which serves the real router on
# 127.0.0.1 and answers the GitHub calls with a fake server. No credentials and
# no manual steps are needed. Where user namespaces are available, the test runs
# with loopback as its only network. Needs Rust.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."

TEST="github_host_tests::demo_creates_a_fork_through_the_http_api"
CARGO_ARGS=(test --package repo_roller_api --all-features --locked --bin repo_roller_api)

echo "- Building the demo"
cargo "${CARGO_ARGS[@]}" --no-run

RUN=(cargo "${CARGO_ARGS[@]}" -- --exact "$TEST" --nocapture)
if unshare -rn ip link set lo up >/dev/null 2>&1; then
  echo "- Running it with loopback as the only network"
  RUN=(unshare -rn sh -c 'ip link set lo up && exec "$@"' sh
    cargo "${CARGO_ARGS[@]}" --offline -- --exact "$TEST" --nocapture)
else
  echo "- Running it (no user namespaces here, so the network is not cut off)"
fi

LOG="$(mktemp)"
trap 'rm -f "$LOG"' EXIT
"${RUN[@]}" 2>&1 | tee "$LOG"

# A filter that matches no test still exits 0.
if ! grep -q "^test result: ok\. 1 passed" "$LOG"; then
  echo "The demo test did not run: $TEST" >&2
  exit 1
fi
echo "- Demo passed"
