# Lair's Caddy modules

Go modules that extend the Caddy Lair runs as its web front, so the
configuration can do what stock Caddy can't (Flock has the same modules in its
own Go binary):

| Module | Caddyfile | What it does |
| --- | --- | --- |
| `tls.get_certificate.lair` | `tls { get_certificate lair }` | Issues a certificate on demand from Lair's local CA for any name under the local TLD (every subdomain level, aliases, unknown names), only for loopback clients. Without it Caddy loads static certificate files, one per name. |
| `http.handlers.lair_wake` | `lair_wake <site>` | Tells Lair a site is wanted over `run/wake.sock`, so it starts the site's dev server on the first request, and shows a starting page until it answers. |

The modules read `LAIR_HOME` (the data directory) and `LAIR_TLD`, which the
app sets when it starts Caddy.

## Build

```sh
scripts/build-caddy.sh        # writes caddy/caddy
```

## Test

```sh
cd caddy && go test ./...
```

The app detects the modules at startup (`frankenphp list-modules`) and falls
back to plain Caddy behavior when the binary doesn't have them.
