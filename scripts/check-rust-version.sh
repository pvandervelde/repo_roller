#!/usr/bin/env bash
# Fails if the places that name the Rust version differ from rust-toolchain.toml,
# or if a workflow chooses a version of its own.
#
#   bash scripts/check-rust-version.sh
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

DOCKERFILE=crates/repo_roller_api/Dockerfile
DEVCONTAINER=.devcontainer/devcontainer.json
failed=0

report() {
  echo "$1" >&2
  failed=1
}

# expect <place> <version found>
expect() {
  [[ "$2" == "$pinned" ]] || report "$1 names Rust '${2:-no version}', but rust-toolchain.toml pins $pinned"
}

pinned=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
if ! [[ "$pinned" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "rust-toolchain.toml must pin an exact version, not '$pinned'" >&2
  exit 1
fi

# Every stage built from a rust image. A line without the expected tag and digest
# stays whole, so it is reported.
expect "$DOCKERFILE" "$(sed -nE '/^FROM +(--[^ ]+ +)*rust[: @]/{
  s/^FROM +(--[^ ]+ +)*rust:([^-@ ]*)-bookworm@sha256:.*/\2/
  p
}' "$DOCKERFILE" | sort -u)"

expect "$DEVCONTAINER" "$(sed -n '/features\/rust:/,/}/s/.*"version": *"\([^"]*\)".*/\1/p' "$DEVCONTAINER")"

# Documentation. docs/spec/assumptions.md records facts about other versions.
mention='[Rr]ustc?([ :_-]|version|toolchain){0,3}v?1\.[0-9]{2,}(\.[0-9]+)?'
while IFS=: read -r file line text; do
  expect "$file:$line" "$(grep -oE '1\.[0-9]{2,}(\.[0-9]+)?' <<<"$text")"
done < <(find ./*.md crates docs -name '*.md' ! -name CHANGELOG.md ! -name assumptions.md \
  -exec grep -HnoE "$mention" {} +)

# Workflows take the version from rust-toolchain.toml. Only docs.yml, which
# needs nightly, may use an action that installs a toolchain of its own choice.
own_version='rustup +(update|default|override|install|run)'
own_version+='|(toolchain:|rust-version:|RUSTUP_TOOLCHAIN[:=]|--toolchain[ =]|toolchain +(install|add)( +[^ |;&]+)*|(cargo|rustc) +\+)'
own_version+=" *[\"']?(stable|beta|1\.[0-9])"
shopt -s nullglob
for workflow in .github/workflows/*.{yml,yaml} .github/actions/*/action.{yml,yaml}; do
  pattern=$own_version
  [[ "$workflow" == */workflows/docs.yml ]] || pattern+='|dtolnay/rust-toolchain@'
  # Comment lines don't count.
  if found=$(grep -nE "$pattern" "$workflow" | grep -vE '^[0-9]+: *#'); then
    report "$workflow chooses its own Rust version:"$'\n'"$found"
  fi
done

if ((failed)); then
  exit 1
fi
echo "Every place agrees on Rust $pinned"
