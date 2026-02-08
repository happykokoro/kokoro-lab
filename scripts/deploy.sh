#!/bin/bash
set -euo pipefail

echo "=== Starting deployment ==="

# Load environment variables
if [ -f .env ]; then
    set -a
    source .env
    set +a
else
    echo "ERROR: .env file not found. Copy .env.example and fill in values."
    exit 1
fi

# Validate required vars
for var in SOLANA_RPC_URL; do
    if [ -z "${!var:-}" ]; then
        echo "ERROR: Required variable $var is not set"
        exit 1
    fi
done

# Build Docker images
echo "Building Docker images..."
docker compose -f docker/docker-compose.yml build

# Stop existing containers
echo "Stopping existing containers..."
docker compose -f docker/docker-compose.yml down

# Start new containers
echo "Starting new containers..."
docker compose -f docker/docker-compose.yml up -d

# Wait for services to be healthy
echo "Waiting for services to start..."
sleep 10

# Health check
echo "Running health checks..."
if curl -sf http://localhost:4100/api/health > /dev/null; then
    echo "  Lab: OK"
else
    echo "  Lab: FAILED"
    docker compose -f docker/docker-compose.yml logs lab
    exit 1
fi

if curl -sf http://localhost:4001/health > /dev/null; then
    echo "  Wallet Monitor: OK"
else
    echo "  Wallet Monitor: FAILED (may still be starting)"
fi

if curl -sf http://localhost:3001 > /dev/null; then
    echo "  Frontend: OK"
else
    echo "  Frontend: FAILED (may still be starting)"
fi

echo ""
echo "=== Deployment complete ==="
echo "  Dashboard:  http://localhost:3001"
echo "  Lab API:    http://localhost:4100"
echo "  Grafana:    http://localhost:3000"
echo "  Prometheus: http://localhost:9090"
