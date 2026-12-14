#!/bin/sh
set -eu

# Pterodactyl mounts /home/container and runs as a non-root user. Running the
# copied binary from there keeps its config and runtime data writable.
cp /usr/local/bin/stream-url-service /home/container/stream-url-service
chmod 700 /home/container/stream-url-service
export PORT="${PORT:-${SERVER_PORT:-8080}}"
exec /home/container/stream-url-service

