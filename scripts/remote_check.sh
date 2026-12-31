#!/bin/bash
# scripts/remote_check.sh
# Mac の target/ を汚さず、コミットも汚さずに、Linux (aislopbox) 上で即時ビルド・テスト検証するスクリプト

set -e

HOST="${AMEUI_LINUX_HOST:-aislopbox@192.168.0.21}"
PROJECT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REMOTE_WORK="${AMEUI_REMOTE_DIR:-~/work/ameui}"

MODE="${1:-check}" # "check" または "test"
case "$MODE" in
  check|test) ;;
  *) echo "usage: $0 [check|test]" >&2; exit 2 ;;
esac

case "$REMOTE_WORK" in
  '~/'*) REMOTE_WORK_Q="\"\$HOME/${REMOTE_WORK#\~/}\"" ;;
  *) REMOTE_WORK_Q="$(printf '%q' "$REMOTE_WORK")" ;;
esac

echo "==> Syncing workspace to Linux..."
rsync -az --delete \
  --exclude='.git' \
  --exclude='target' \
  "$PROJECT_DIR/" "$HOST:$REMOTE_WORK/"

if [ "$MODE" = "test" ]; then
  echo "==> Running 'cargo test --lib' on Linux..."
  ssh "$HOST" "cd $REMOTE_WORK_Q && cargo test --locked --lib"
else
  echo "==> Running 'cargo check' on Linux..."
  ssh "$HOST" "cd $REMOTE_WORK_Q && cargo check --locked"
fi

echo "==> Done! (Mac storage used: 0 bytes)"

