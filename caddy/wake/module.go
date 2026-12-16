// Package wake registers `lair_wake <site>`: a handler that tells Lair the
// site is wanted, so the app starts its dev server on the first request, and
// shows a starting page until the dev server answers.
//
// It is the piece stock Caddy lacks (Flock has the same handler in its own
// binary): without it a sleeping dev server is only started eagerly.
package wake

import (
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"path/filepath"
	"time"

	"github.com/caddyserver/caddy/v2"
	"github.com/caddyserver/caddy/v2/caddyconfig/caddyfile"
	"github.com/caddyserver/caddy/v2/caddyconfig/httpcaddyfile"
	"github.com/caddyserver/caddy/v2/modules/caddyhttp"

	"lair/caddy/home"
)

func init() {
	caddy.RegisterModule(Handler{})
	httpcaddyfile.RegisterHandlerDirective("lair_wake", parse)
	httpcaddyfile.RegisterDirectiveOrder("lair_wake", httpcaddyfile.Before, "reverse_proxy")
}

// Handler is Caddy's `lair_wake <site>`.
type Handler struct {
	// Site is the Lair site name, as the app knows it.
	Site string `json:"site,omitempty"`
}

// CaddyModule implements caddy.Module.
func (Handler) CaddyModule() caddy.ModuleInfo {
	return caddy.ModuleInfo{
		ID:  "http.handlers.lair_wake",
		New: func() caddy.Module { return new(Handler) },
	}
}

// parse is the Caddyfile helper.
func parse(h httpcaddyfile.Helper) (caddyhttp.MiddlewareHandler, error) {
	var module Handler
	err := module.UnmarshalCaddyfile(h.Dispenser)
	return &module, err
}

// UnmarshalCaddyfile reads `lair_wake <site>`.
func (h *Handler) UnmarshalCaddyfile(d *caddyfile.Dispenser) error {
	d.Next()
	if !d.NextArg() {
		return d.ArgErr()
	}
	h.Site = d.Val()
	if d.NextArg() {
		return d.ArgErr()
	}
	return nil
}

// reply is what Lair's wake socket answers: the dev server's port and
// whether it already answers.
type reply struct {
	Port  int    `json:"port"`
	State string `json:"state"`
}

// ServeHTTP wakes the site's dev server and lets the request through; while
// the server starts, a page that reloads stands in for the proxy's error.
func (h Handler) ServeHTTP(w http.ResponseWriter, r *http.Request, next caddyhttp.Handler) error {
	if wake(h.Site) == "starting" {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.Header().Set("Retry-After", "1")
		w.WriteHeader(http.StatusOK)
		fmt.Fprintf(w, startingPage, h.Site)
		return nil
	}

	return next.ServeHTTP(w, r)
}

// wake tells the app the site is wanted and reports the dev server's state:
// "running", "starting", or "" when the socket doesn't answer.
func wake(site string) string {
	conn, err := net.DialTimeout("unix", filepath.Join(home.Dir(), "run", "wake.sock"), time.Second)
	if err != nil {
		return ""
	}
	defer conn.Close()

	_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
	if err := json.NewEncoder(conn).Encode(struct {
		Site string `json:"site"`
	}{site}); err != nil {
		return ""
	}

	var answer reply
	if err := json.NewDecoder(conn).Decode(&answer); err != nil {
		return ""
	}
	return answer.State
}

// startingPage reloads until the dev server answers. The site name is shown
// as Lair knows it.
const startingPage = `<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="refresh" content="1"><title>%[1]s · starting</title>
<style>body{font:16px/1.5 system-ui;display:grid;place-items:center;height:100vh;margin:0;background:#111;color:#eee}
div{text-align:center}p{color:#aaa}</style></head>
<body><div><h1>Starting %[1]s…</h1><p>The dev server is coming up; this page reloads by itself.</p></div></body></html>`
