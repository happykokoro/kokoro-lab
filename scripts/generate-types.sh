#!/bin/bash
# Generate TypeScript types from Rust response structs using typeshare.
#
# Usage:
#   ./scripts/generate-types.sh
#
# Prerequisites:
#   cargo install typeshare-cli
#
# The generated file is committed to the repo. CI should run this script
# and fail if the output differs from the committed version.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

OUTPUT_FILE="$PROJECT_ROOT/frontend/app/lib/generated-types.ts"

echo "Generating TypeScript types from Rust..."

RESPONSE_FILES=$(find "$PROJECT_ROOT/apps/lab/src/api/responses" -name "*.rs" -type f)

typeshare \
  --lang=typescript \
  --config-file="$PROJECT_ROOT/typeshare.toml" \
  $RESPONSE_FILES \
  "$PROJECT_ROOT/apps/lab/src/state.rs" \
  --output-file="$OUTPUT_FILE"

echo "Generated: $OUTPUT_FILE"
echo "Types written: $(grep -c 'export interface\|export type\|export enum' "$OUTPUT_FILE" || echo 0)"
