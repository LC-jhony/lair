#!/bin/sh
# Builds Lair's own Caddy (with the modules in caddy/) into caddy/caddy.
#
# It is a drop-in for the FrankenPHP front Lair runs: the app detects the
# modules (list-modules) and uses on-demand certificates and wake when they
# are there, and plain Caddy behavior when not.
#
# Requires Go and network access for the first build.
set -eu

cd "$(dirname "$0")/../caddy"

# The Caddy version matches the one FrankenPHP embeds today.
CADDY_VERSION="${CADDY_VERSION:-v2.11.9}"

exec go run github.com/caddyserver/xcaddy/cmd/xcaddy@latest build "$CADDY_VERSION" --with lair/caddy=./
