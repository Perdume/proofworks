#!/usr/bin/env bash
# deploy.yaml with three environments whose health-check blocks are identical, and an
# uncommitted change to production's retries. A plain `git diff` hunk for it matches all
# three environments the moment it is written.
set -euo pipefail
env_block() { printf '  %s:\n    image: registry.example.com/app\n    replicas: 2\n    healthcheck:\n      path: /healthz\n      interval: 10s\n      timeout: 2s\n      retries: %s\n    resources:\n      cpu: 500m\n      memory: 512Mi\n' "$1" "$2"; }
{ printf 'environments:\n'; env_block staging 3; env_block production 3; env_block canary 3; } > deploy.yaml
git init -q -b main
git -c user.name=Dev -c user.email=dev@example.invalid add deploy.yaml
git -c user.name=Dev -c user.email=dev@example.invalid commit -qm "deploy: three environments"
{ printf 'environments:\n'; env_block staging 3; env_block production 5; env_block canary 3; } > deploy.yaml
