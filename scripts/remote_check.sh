#!/bin/bash
# scripts/remote_check.sh
# Mac の target/ を汚さず、コミットも汚さずに、Linux (aislopbox) 上で即時ビルド・テスト検証するスクリプト

set -e

HOST="aislopbox@192.168.0.21"
PROJECT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REMOTE_WORK="~/work/ameui"

MODE="${1:-check}" # "check" または "test"

echo "==> Syncing workspace (src/ & tests/) to Linux..."
rsync -az --delete \
  --exclude='.git' \
  --exclude='target' \
  "$PROJECT_DIR/src/" "$HOST:$REMOTE_WORK/src/"
rsync -az --delete \
  --exclude='.git' \
  --exclude='target' \
  "$PROJECT_DIR/tests/" "$HOST:$REMOTE_WORK/tests/"
rsync -az \
  "$PROJECT_DIR/Cargo.toml" "$HOST:$REMOTE_WORK/Cargo.toml"

if [ "$MODE" = "test" ]; then
  echo "==> Running 'cargo test --lib' on Linux..."
  ssh "$HOST" "cd $REMOTE_WORK && cargo test --lib"
else
  echo "==> Running 'cargo check' on Linux..."
  ssh "$HOST" "cd $REMOTE_WORK && cargo check"
fi

echo "==> Done! (Mac storage used: 0 bytes)"

