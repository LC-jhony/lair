// Package home finds Lair's data directory from inside Caddy: the app sets
// LAIR_HOME when it starts it, and the platform default is the fallback.
package home

import (
	"os"
	"path/filepath"
)

// Dir is where Lair keeps its files.
func Dir() string {
	if dir := os.Getenv("LAIR_HOME"); filepath.IsAbs(dir) {
		return dir
	}

	home, err := os.UserHomeDir()
	if err != nil {
		return "lair"
	}

	base := filepath.Join(home, ".local", "share")
	if xdg := os.Getenv("XDG_DATA_HOME"); filepath.IsAbs(xdg) {
		base = xdg
	}

	return filepath.Join(base, "lair")
}
