#!/usr/bin/env bash
# ═══════════════════════════════════════════════════════════════
#  SQLite → PostgreSQL Position Migration
#
#  Reads positions from the old SQLite database and inserts them
#  into the new PostgreSQL positions table.
#
#  Prerequisites:
#    - sqlite3 CLI installed
#    - psql CLI installed
#    - PostgreSQL schema already applied (via sqlx migrate)
#
#  Usage:
#    ./scripts/migrate_sqlite_to_pg.sh <sqlite_path> <database_url>
#
#  Example:
#    ./scripts/migrate_sqlite_to_pg.sh data/positions.db \
#      postgresql://trading:password@localhost:5432/trading_system
# ═══════════════════════════════════════════════════════════════

set -euo pipefail

if [ $# -lt 2 ]; then
    echo "Usage: $0 <sqlite_db_path> <postgresql_url>"
    echo "Example: $0 data/positions.db postgresql://trading:password@localhost:5432/trading_system"
    exit 1
fi

SQLITE_DB="$1"
PG_URL="$2"

if [ ! -f "$SQLITE_DB" ]; then
    echo "ERROR: SQLite database not found: $SQLITE_DB"
    exit 1
fi

# Check tools
command -v sqlite3 >/dev/null 2>&1 || { echo "ERROR: sqlite3 not found. Install it first."; exit 1; }
command -v psql >/dev/null 2>&1 || { echo "ERROR: psql not found. Install postgresql-client first."; exit 1; }

echo "=== SQLite → PostgreSQL Position Migration ==="
echo "  Source: $SQLITE_DB"
echo "  Target: ${PG_URL%%@*}@..." # Mask password

# Count positions in SQLite
TOTAL=$(sqlite3 "$SQLITE_DB" "SELECT COUNT(*) FROM positions;")
echo "  Positions to migrate: $TOTAL"

if [ "$TOTAL" -eq 0 ]; then
    echo "No positions to migrate. Done."
    exit 0
fi

# Export from SQLite as tab-separated values
TMPFILE=$(mktemp /tmp/positions_export.XXXXXX.tsv)
trap "rm -f $TMPFILE" EXIT

sqlite3 -header -separator $'\t' "$SQLITE_DB" \
    "SELECT id, token_mint, token_symbol, entry_price, current_price,
            amount_sol, token_amount, entry_timestamp, source_signal_id,
            source_wallet, status, pnl_sol, pnl_pct, stop_loss_pct,
            take_profit_pct, close_reason, closed_at
     FROM positions;" > "$TMPFILE"

# Import into PostgreSQL using COPY
# Skip header line, use ON CONFLICT to avoid duplicates
LINES=$(wc -l < "$TMPFILE")
DATA_LINES=$((LINES - 1))
echo "  Exporting $DATA_LINES rows from SQLite..."

# Create a temp table, load data, then upsert into positions
psql "$PG_URL" <<SQL
BEGIN;

CREATE TEMP TABLE _import_positions (
    id TEXT,
    token_mint TEXT,
    token_symbol TEXT,
    entry_price DOUBLE PRECISION,
    current_price DOUBLE PRECISION,
    amount_sol DOUBLE PRECISION,
    token_amount DOUBLE PRECISION,
    entry_timestamp BIGINT,
    source_signal_id TEXT,
    source_wallet TEXT,
    status TEXT,
    pnl_sol DOUBLE PRECISION,
    pnl_pct DOUBLE PRECISION,
    stop_loss_pct DOUBLE PRECISION,
    take_profit_pct DOUBLE PRECISION,
    close_reason TEXT,
    closed_at BIGINT
);

\copy _import_positions FROM '$TMPFILE' WITH (FORMAT csv, DELIMITER E'\t', HEADER true, NULL '')

INSERT INTO positions (
    id, token_mint, token_symbol, entry_price, current_price,
    amount_sol, token_amount, entry_timestamp, source_signal_id,
    source_wallet, status, pnl_sol, pnl_pct, stop_loss_pct,
    take_profit_pct, close_reason, closed_at
)
SELECT
    id, token_mint, token_symbol, entry_price, current_price,
    amount_sol, token_amount, entry_timestamp, source_signal_id,
    source_wallet, status, pnl_sol, pnl_pct, stop_loss_pct,
    take_profit_pct, close_reason, closed_at
FROM _import_positions
ON CONFLICT (id) DO NOTHING;

COMMIT;
SQL

# Verify
PG_COUNT=$(psql -t -A "$PG_URL" -c "SELECT COUNT(*) FROM positions;")
echo "  PostgreSQL positions after migration: $PG_COUNT"
echo "=== Migration complete ==="
