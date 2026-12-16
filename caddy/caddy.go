// Package caddy collects Lair's Caddy modules: importing it registers them
// in the binary xcaddy builds.
package caddy

import (
	_ "lair/caddy/cert"
	_ "lair/caddy/wake"
)
