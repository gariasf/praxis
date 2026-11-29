#!/usr/bin/env bash
# Prints the key of CI's caches of `cooked/`, over the code and data that decide a Blob's bytes.
set -euo pipefail

cd "$(dirname "$0")/.."

git ls-files --stage --error-unmatch -- \
  src/cook src/scenes src/assets/cooked.rs src/assets/bc7.rs src/assets/material.rs \
  src/camera src/components.rs src/transform \
  assets vendor .cargo Cargo.toml Cargo.lock |
  git hash-object --stdin
