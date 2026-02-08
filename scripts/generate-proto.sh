#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"

echo "==> Building kokoro-proto (Rust codegen via tonic-build)..."
cargo build -p kokoro-proto

echo "==> Rust proto codegen complete."

# TypeScript codegen via ts-proto
echo "==> Generating TypeScript types from protos..."

PROTO_OUT="$PROJECT_ROOT/frontend/app/lib/proto"
mkdir -p "$PROTO_OUT"

if ! command -v protoc &>/dev/null; then
    echo "WARNING: protoc not found, skipping TypeScript codegen"
    echo "Install with: brew install protobuf"
else
    protoc \
        --plugin="$PROJECT_ROOT/frontend/node_modules/.bin/protoc-gen-ts_proto" \
        --ts_proto_out="$PROTO_OUT" \
        --ts_proto_opt=esModuleInterop=true \
        --ts_proto_opt=outputEncodeMethods=false \
        --ts_proto_opt=outputJsonMethods=false \
        --ts_proto_opt=outputClientImpl=false \
        --ts_proto_opt=snakeToCamel=true \
        --ts_proto_opt=exportCommonSymbols=false \
        --proto_path="$PROJECT_ROOT/proto" \
        "$PROJECT_ROOT"/proto/kokoro/common/v1/types.proto \
        "$PROJECT_ROOT"/proto/kokoro/common/v1/events.proto \
        "$PROJECT_ROOT"/proto/kokoro/artifact/v1/artifact.proto \
        "$PROJECT_ROOT"/proto/kokoro/lab/v1/lab_service.proto \
        "$PROJECT_ROOT"/proto/kokoro/engine/v1/engine_service.proto \
        "$PROJECT_ROOT"/proto/kokoro/platform/v1/auth.proto \
        "$PROJECT_ROOT"/proto/kokoro/platform/v1/billing.proto \
        "$PROJECT_ROOT"/proto/kokoro/platform/v1/bot_manager.proto

    echo "==> TypeScript proto types generated at $PROTO_OUT"
fi

echo "Done."
