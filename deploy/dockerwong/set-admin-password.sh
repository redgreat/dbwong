#!/bin/sh
set -eu
cd "$(dirname "$0")"
exec docker compose exec -T app dbwong set-admin-password
