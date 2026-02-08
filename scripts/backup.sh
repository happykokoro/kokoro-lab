#!/bin/bash
set -euo pipefail

DATE=$(date +%Y%m%d_%H%M%S)
BACKUP_DIR="./backups/${DATE}"

mkdir -p "${BACKUP_DIR}"

echo "=== Backup started: ${DATE} ==="

# Backup config files
echo "Backing up config..."
if [ -d ./config ]; then
    cp -r ./config "${BACKUP_DIR}/"
fi
if [ -f ./services/signal-engine/config.toml ]; then
    cp ./services/signal-engine/config.toml "${BACKUP_DIR}/"
fi

# Backup engine data
echo "Backing up engine data..."
if [ -d ./data ]; then
    cp -r ./data "${BACKUP_DIR}/"
fi

# Compress
echo "Compressing..."
tar -czf "${BACKUP_DIR}.tar.gz" -C ./backups "${DATE}"
rm -rf "${BACKUP_DIR}"

echo "=== Backup complete: ${BACKUP_DIR}.tar.gz ==="
