package wake

import (
	"encoding/json"
	"net"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/caddyserver/caddy/v2/caddyconfig/caddyfile"
)

func TestUnmarshalCaddyfile(t *testing.T) {
	var h Handler
	if err := h.UnmarshalCaddyfile(caddyfile.NewTestDispenser("lair_wake acme")); err != nil {
		t.Fatal(err)
	}
	if h.Site != "acme" {
		t.Fatalf("site = %q", h.Site)
	}

	if err := (&Handler{}).UnmarshalCaddyfile(caddyfile.NewTestDispenser("lair_wake")); err == nil {
		t.Fatal("expected an error without a site")
	}
	if err := (&Handler{}).UnmarshalCaddyfile(caddyfile.NewTestDispenser("lair_wake acme extra")); err == nil {
		t.Fatal("expected an error with an extra argument")
	}
}

func TestWakeNotifiesTheApp(t *testing.T) {
	dir := t.TempDir()
	run := filepath.Join(dir, "run")
	if err := os.MkdirAll(run, 0o700); err != nil {
		t.Fatal(err)
	}

	listener, err := net.Listen("unix", filepath.Join(run, "wake.sock"))
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	t.Setenv("LAIR_HOME", dir)

	notified := make(chan string, 1)
	go func() {
		conn, err := listener.Accept()
		if err != nil {
			return
		}
		defer conn.Close()

		var message struct {
			Site string `json:"site"`
		}
		if json.NewDecoder(conn).Decode(&message) != nil {
			return
		}
		_ = json.NewEncoder(conn).Encode(reply{Port: 22123, State: "starting"})
		notified <- message.Site
	}()

	if state := wake("acme"); state != "starting" {
		t.Fatalf("state = %q", state)
	}

	select {
	case site := <-notified:
		if site != "acme" {
			t.Fatalf("site = %q", site)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("the app was not notified")
	}
}

func TestWakeWithoutTheSocketIsEmpty(t *testing.T) {
	t.Setenv("LAIR_HOME", t.TempDir())
	if state := wake("acme"); state != "" {
		t.Fatalf("state = %q", state)
	}
}
