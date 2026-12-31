#!/usr/bin/env bash
# Smoke test: builds the CLI, the API and the web UI, starts them the way a
# deployment does, exercises them, and stops them. Exits non-zero on any failure.
#
#   bash scripts/smoke.sh
#
# Every credential is generated for the run, and only requests that the API
# answers without calling GitHub are made. Needs Rust, curl and openssl. The web
# UI also needs Node 24, pnpm and `pnpm --dir frontend install --frozen-lockfile`.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

START_TIMEOUT=30
STOP_TIMEOUT=10
REQUEST_TIMEOUT=10

WORK="$(mktemp -d)"
API_PID=""
WEB_PID=""

step() { echo "- $1"; }

fail() {
  echo "$1" >&2
  exit 1
}

# finish <exit code>: runs however the script ends, so that no server is left
# behind. A signal calls it directly, because `exit` would not start the cleanup
# again if the signal arrives while the script is already ending.
finish() {
  local code=$1 name pid
  trap '' INT TERM
  trap - EXIT
  for pid in $WEB_PID $API_PID; do kill -KILL "$pid" 2>/dev/null || true; done
  if [ "$code" -ne 0 ]; then
    printf '\nSmoke test FAILED\n' >&2
    for name in api web; do
      [ -f "$WORK/$name.log" ] || continue
      printf '\n--- %s log (end) ---\n' "$name" >&2
      tail -n 40 "$WORK/$name.log" >&2
    done
  fi
  rm -rf "${WORK:?}"
  exit "$code"
}
trap 'finish $?' EXIT
trap 'finish 1' INT TERM

# ---- processes ---------------------------------------------------------------

# The caller's environment without settings that would change the outcome.
CLEAN_ENV=(env -i)
for name in PATH HOME SystemRoot TEMP TMP TMPDIR USERPROFILE; do
  if [ -n "${!name:-}" ]; then CLEAN_ENV+=("$name=${!name}"); fi
done

# A port nothing listens on: connecting to it fails.
free_port() {
  local port
  for _ in {1..50}; do
    port=$((20000 + RANDOM % 12000))
    if ! (: < "/dev/tcp/127.0.0.1/$port") 2>/dev/null; then
      echo "$port"
      return
    fi
  done
  fail "found no free port"
}

# wait_until_up <name> <pid> <url>
wait_until_up() {
  local deadline=$((SECONDS + START_TIMEOUT))
  while [ "$SECONDS" -lt "$deadline" ]; do
    kill -0 "$2" 2>/dev/null || fail "the $1 stopped while starting"
    if request "$3" 2>/dev/null; then return; fi
    sleep 0.2
  done
  fail "the $1 did not answer on $3 within ${START_TIMEOUT}s"
}

# stop <name> <pid>: asks a service to stop, and sets EXIT_CODE to its exit code.
stop() {
  local deadline=$((SECONDS + STOP_TIMEOUT))
  kill -TERM "$2" 2>/dev/null || fail "the $1 stopped during the test"
  while kill -0 "$2" 2>/dev/null; do
    [ "$SECONDS" -lt "$deadline" ] || fail "the $1 did not stop within ${STOP_TIMEOUT}s"
    sleep 0.1
  done
  EXIT_CODE=0
  wait "$2" || EXIT_CODE=$?
}

# ---- requests ----------------------------------------------------------------

# request <url> [curl options]: sets STATUS, and writes $WORK/body and $WORK/headers.
request() {
  STATUS="$(curl -q -sS --noproxy '*' --max-time "$REQUEST_TIMEOUT" \
    -o "$WORK/body" -D "$WORK/headers" -w '%{http_code}' "$@")"
}

# The API rejects this name before it would need GitHub.
INVALID_NAME='{"name":"Not A Valid Name","organization":"smoke-test-org"}'

post_invalid_name() {
  request "$1" -H 'Content-Type: application/json' --data "$INVALID_NAME" "${@:2}"
}

expect_status() {
  [ "$STATUS" = "$1" ] || fail "expected status $1, got $STATUS: $(head -c 500 "$WORK/body")"
}

# expect <file> <extended regular expression>
expect() {
  grep -qE -- "$2" "$1" || fail "expected to find '$2' in: $(head -c 500 "$1")"
}

expect_name_rejected() {
  expect_status 200
  expect "$WORK/body" '"valid":false'
  expect "$WORK/body" '"messages":\["' # at least one reason
}

base64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

# backend_token <secret>: a token like the ones the API issues (HS256; see middleware.rs).
backend_token() {
  local now data
  now="$(date +%s)"
  data="$(printf '{"alg":"HS256","typ":"JWT"}' | base64url)"
  data="$data.$(printf '{"sub":"smoke-test","iat":%d,"exp":%d}' "$now" $((now + 300)) | base64url)"
  printf '%s.%s' "$data" "$(printf '%s' "$data" | openssl dgst -sha256 -hmac "$1" -binary | base64url)"
}

# session_cookie <secret> <token>: like the ones the web UI sets (see session.server.ts).
session_cookie() {
  local data signature
  data="$(printf '{"userLogin":"smoke-test","userAvatarUrl":"","backendToken":"%s"}' "$2" | base64url)"
  signature="$(printf '%s' "$data" | openssl dgst -sha256 -hmac "$1" | sed 's/^.*= *//')"
  printf 'session=%s.%s' "$data" "$signature"
}

# ---- build -------------------------------------------------------------------

step "Building the CLI, the API and the web UI"
cargo build --locked -p repo_roller_api -p repo_roller_cli \
  --message-format=json-render-diagnostics > "$WORK/build.json"
# binary <name>: its path as cargo reports it, because the target folder can be anywhere.
binary() {
  local path
  path="$(sed -nE 's/.*"executable":"([^"]*[\\/]'"$1"'(\.exe)?)".*/\1/p' "$WORK/build.json" | sed 's/\\\\/\//g')"
  [ -n "$path" ] || fail "cargo did not report where $1 is"
  echo "$path"
}
CLI="$(binary repo_roller_cli)"
API="$(binary repo_roller_api)"
pnpm --dir frontend run build > /dev/null

# ---- CLI ---------------------------------------------------------------------

step "CLI: prints its version and the built-in variables"
"${CLEAN_ENV[@]}" "$CLI" version > "$WORK/version"
expect "$WORK/version" '^repo-roller version [0-9]+\.[0-9]+\.[0-9]+'
"${CLEAN_ENV[@]}" "$CLI" list-variables > "$WORK/variables"
expect "$WORK/variables" '(^|[^[:alnum:]_])repo_name([^[:alnum:]_]|$)'

# ---- start -------------------------------------------------------------------

JWT_SECRET="$(openssl rand -hex 32)"
SESSION_SECRET="$(openssl rand -hex 32)"
PRIVATE_KEY="$(openssl genrsa 2048 2>/dev/null)"
API_PORT="$(free_port)"
WEB_PORT="$(free_port)"
while [ "$WEB_PORT" = "$API_PORT" ]; do WEB_PORT="$(free_port)"; done
API_URL="http://127.0.0.1:$API_PORT"
WEB_URL="http://127.0.0.1:$WEB_PORT"

step "Starting the API"
"${CLEAN_ENV[@]}" \
  API_HOST=127.0.0.1 \
  API_PORT="$API_PORT" \
  GITHUB_APP_ID=1 \
  GITHUB_APP_PRIVATE_KEY="$PRIVATE_KEY" \
  JWT_SECRET="$JWT_SECRET" \
  FRONTEND_ORIGIN="$WEB_URL" \
  "$API" > "$WORK/api.log" 2>&1 &
API_PID=$!
wait_until_up "API" "$API_PID" "$API_URL/api/v1/health"

step "Starting the web UI"
"${CLEAN_ENV[@]}" \
  NODE_ENV=production \
  HOST=127.0.0.1 \
  PORT="$WEB_PORT" \
  ORIGIN="$WEB_URL" \
  BACKEND_API_URL="$API_URL" \
  SESSION_SECRET="$SESSION_SECRET" \
  GITHUB_CLIENT_ID=smoke-test \
  GITHUB_CLIENT_SECRET=smoke-test \
  GITHUB_ORG=smoke-test-org \
  node frontend/build > "$WORK/web.log" 2>&1 &
WEB_PID=$!
wait_until_up "web UI" "$WEB_PID" "$WEB_URL/sign-in"

# ---- API ---------------------------------------------------------------------

TOKEN="$(backend_token "$JWT_SECRET")"
VALIDATE=/api/v1/repositories/validate-name

step "API: is healthy"
request "$API_URL/api/v1/health"
expect_status 200
expect "$WORK/body" '"status":"healthy"'

step "API: refuses requests without a valid token"
post_invalid_name "$API_URL$VALIDATE"
expect_status 401
post_invalid_name "$API_URL$VALIDATE" -H "Authorization: Bearer $(backend_token "$(openssl rand -hex 32)")"
expect_status 401

step "API: validates a repository name"
post_invalid_name "$API_URL$VALIDATE" -H "Authorization: Bearer $TOKEN"
expect_name_rejected

step "API: reports the requests in its metrics"
request "$API_URL/metrics"
expect_status 200
expect "$WORK/body" '^http_requests_total\{[^}]*validate-name[^}]*\} [1-9]'

# ---- web UI ------------------------------------------------------------------

step "Web UI: shows the sign-in page"
request "$WEB_URL/sign-in"
expect_status 200
expect "$WORK/body" '<title>[^<]*Sign in'

step "Web UI: requires a session"
request "$WEB_URL/create"
expect_status 302
expect "$WORK/headers" '^[Ll]ocation: /sign-in[[:space:]]*$'
post_invalid_name "$WEB_URL$VALIDATE"
expect_status 401

step "Web UI: passes a signed-in request on to the API"
post_invalid_name "$WEB_URL$VALIDATE" -H "Cookie: $(session_cookie "$SESSION_SECRET" "$TOKEN")"
expect_name_rejected

# ---- stop --------------------------------------------------------------------

step "Stopping both"
stop "web UI" "$WEB_PID"
WEB_PID=""
stop "API" "$API_PID"
API_PID=""
# Windows has no SIGTERM: the process is ended without a chance to clean up.
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) ;;
  *) [ "$EXIT_CODE" -eq 0 ] || fail "the API did not shut down cleanly (exit code $EXIT_CODE)" ;;
esac

echo "Smoke test passed"
