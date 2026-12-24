# Lair

Lair is a local development environment for PHP and Node sites, shipped as a
desktop app (Tauri 2). It runs your sites in the background at
`https://<name>.test` (port 8443 unless changed in General) with trusted local HTTPS, manages the PHP and Node
runtimes, and bundles the tools a Laravel or WordPress project needs: Composer,
the Laravel installer, a mail catcher, a dump collector, Xdebug, logs, local
services and a database browser.

Lair runs in the background: it starts hidden in the tray, and the window only
opens when asked for from there (or with a second launch). Closing the window
hides Lair back to the tray, where the server keeps running.

## Features

- **Sites** - every project under `~/Lair` is registered as a site with its own
  `<name>.test` domain, per-site PHP and Node version, an auto-detected
  document root (Laravel, WordPress and plain PHP are recognised), optional
  Caddy directives and a Laravel Reverb server for the sites that use it.
- **Web server** - a Caddy front (from the FrankenPHP package) routes each site
  to its PHP-FPM pool, one master per PHP version, and a tiny DNS server answers
  every `*.test` name. Only this machine's clients are served, every subdomain
  level below a site resolves, and HTTP redirects to HTTPS when the site allows
  it. Node.js sites are reverse-proxied to their dev server, and proxies to
  their own upstreams.
- **HTTPS** - Lair runs its own certificate authority and issues a certificate
  per site; one administrator prompt trusts the CA in the system store.
- **Runtimes** - PHP, Node.js and FrankenPHP are downloaded from the update
  channel's manifest, with install, uninstall, set-default and a `php.ini`
  editor per version. The PHP ini is layered: Lair's own files add the shipped
  extensions, pcov to the command line and Xdebug only to the debug pool.
- **Terminal shims** - `php`, `composer`, `node`, `npm`, `npx`, `frankenphp`
  and `laravel` hand over to `lair exec`, which uses the version isolated for
  the site, else the one pinned in the project (`.flockrc`, `.nvmrc`,
  `.node-version`), else the default.
- **Services** - PostgreSQL, MySQL, MariaDB, MongoDB, Valkey, Meilisearch,
  Typesense and RustFS (plus Redis where the channel publishes a build) with
  their ports and data directories. The ones marked running come back when Lair
  starts and stop with it.
- **Developer tools** - mail catcher (SMTP), a `dump()`/`dd()` collector fed by
  the served sites, an Xdebug debugger (when the managed PHP has Xdebug), a logs
  viewer and a database IDE: CodeMirror editor with schema-aware completion,
  paginated and sortable results with CSV export, an entity-relationship
  diagram with draggable tables and a designer that adds columns without SQL.
- **Agent tools** - `lair mcp` is an MCP server on stdio: agents list the
  sites, ask the server's state and wake a site's dev server.
- **Background app** - tray icon with the site list (each one opens in the
  browser), quick panels, restart and quit; the app starts without a window,
  single instance, open at login on Linux. The server also runs without the
  window: `lair serve` under a systemd user unit (`lair daemon install`),
  answering at `run/laird.sock`.
- **First run** - a welcome dialog installs the runtimes, Composer, the shims
  and the certificate, registers the sites and starts the server.
- **English and Spanish** UI.

## Stack

| Layer    | Technology                                                    |
| -------- | ------------------------------------------------------------- |
| Shell    | [Tauri 2](https://tauri.app) (Rust backend, WebKitGTK/WebView2/WKWebView) |
| UI       | React 19, TypeScript, Vite 8                                   |
| Styling  | Tailwind CSS v4, shadcn/ui components on Base UI, Lucide icons |
| State    | React context stores + hooks that call Tauri commands          |
| Packages | Bun (npm also works)                                          |

## Platform support

| Platform | App UI & build | Local web server | Open at login |
| -------- | -------------- | ---------------- | ------------- |
| Linux    | Yes            | Yes (ports 80/443 via `setcap`, DNS via systemd-resolved) | Yes |
| macOS    | Yes (DMG)      | Not yet (needs root for ports 80/443) | Not yet |
| Windows  | Yes (NSIS/MSI) | Not yet (no `php-fpm` on Windows)   | Not yet |

## Requirements

- **Rust** stable (the crate uses edition 2024)
- **Bun** 1.4+ (the release workflow pins 1.4.4) or npm with Node 20+
- **Linux** system packages:
  `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev rpm`
  - Ubuntu/Debian also needs `libnss3-tools` for `certutil` (used to trust the local
    certificate authority in Chrome/Chromium NSS databases).
  - Fedora/RHEL uses `nss-tools` instead of `libnss3-tools`.
- **Windows**: the Microsoft Edge WebView2 runtime
- **macOS**: Xcode command line tools

## Getting started

```bash
bun install          # install frontend dependencies
bun run tauri dev    # start Vite + the Tauri app (tray first: open it from there)
```

The first launch shows the welcome screen; "Set Up Lair" downloads PHP, Node,
Composer and the shims, creates the certificate authority and starts the server
once a site exists.

## Scripts

| Script              | What it does                                  |
| ------------------- | --------------------------------------------- |
| `bun run dev`       | Vite dev server only (browser preview, no backend) |
| `bun run tauri dev` | The desktop app in development                |
| `bun run build`     | Type-check (`tsc -b`) and build the frontend   |
| `bun run typecheck` | Type-check both TypeScript projects           |
| `bun run lint`      | ESLint                                        |
| `bun run format`    | Prettier                                      |
| `bun run tauri build` | Production bundles for the current platform |

## Project structure

```
.
├── index.html                 # Vite entry
├── public/                    # Static assets served as-is
├── src/                       # React frontend
│   ├── main.tsx               # React root
│   ├── App.tsx                # Welcome vs. settings root
│   ├── app/
│   │   ├── settings/          # Settings shell, sidebar, nav and panels
│   │   └── welcome/           # First-run setup dialog
│   ├── components/            # App components (database IDE, logo, tray status menu, …) and ui/
│   ├── hooks/                 # Hooks bridging to Tauri commands
│   ├── assets/                # Bundled images
│   └── lib/
│       ├── i18n/              # English/Spanish dictionaries
│       ├── lair/              # API bridge, types and the shared store
│       ├── debug-events.ts    # Types for the debug panel's events
│       └── tauri.ts           # invoke() wrapper that records each call
├── src-tauri/                 # Rust backend
│   ├── src/
│   │   ├── lib.rs             # Builder, app state, window lifecycle and the CLI entry
│   │   ├── main.rs            # Binary entry point
│   │   ├── commands.rs        # Every #[tauri::command]
│   │   ├── server.rs          # PHP-FPM + Caddy + DNS: plan, Caddyfile and start
│   │   ├── devserver.rs       # Node.js dev servers (eager, or woken on request)
│   │   ├── daemon.rs          # `lair serve` and its systemd user unit
│   │   ├── exec.rs            # `lair exec`: the shims' version resolution
│   │   ├── mcp.rs             # MCP server on stdio (`lair mcp`)
│   │   ├── sites.rs           # Project discovery and site registry
│   │   ├── certs.rs           # Local CA and per-site certificates
│   │   ├── binaries/          # Runtime manifest, catalog, install, shims, Composer
│   │   ├── settings.rs        # settings.json
│   │   ├── services.rs        # Local service registry (databases, caches…)
│   │   ├── mail.rs            # SMTP catcher
│   │   ├── dumps.rs           # dump() collector
│   │   ├── debugger.rs        # Xdebug state
│   │   ├── logs.rs            # Log sources and viewer
│   │   ├── database.rs        # Database browser
│   │   ├── tray.rs            # Tray icon and its menu
│   │   ├── autostart.rs       # Login item (Linux/XDG autostart)
│   │   └── linux.rs           # WebKitGTK workarounds (NVIDIA on Wayland)
│   ├── capabilities/          # Tauri permission grants
│   └── tauri.conf.json        # Product name, window, CSP, bundling
├── caddy/                     # Lair's own Caddy modules (Go)
│   ├── cert/                  # tls.get_certificate.lair: on-demand certificates
│   ├── wake/                  # http.handlers.lair_wake: start a dev server on request
│   └── home/                  # Shared lookup of Lair's data directory
├── scripts/                   # build-caddy.sh and the click diagnostic
└── .github/workflows/release.yml
```

## Architecture

The frontend never touches the system directly: every action goes through a
Tauri command declared in `src-tauri/src/commands.rs` and typed in
`src/lib/lair/api.ts`. The Rust side owns the state (`AppState` in `lib.rs`):
runtime catalog, sites, services, mail, debugger, settings and the running
server.

### The local server

1. `sites::sync` scans `~/Lair`, detects each project's framework and document
   root, and registers it as a site (`<name>.test`, collision-suffixed).
2. `server::plan` builds what the server needs: a route per site and proxy
   (every subdomain level of its names, the Xdebug pool when the debugger is
   on), the FPM binaries and the Node.js dev servers.
3. `server::caddyfile` renders it: HTTPS with the site's certificate (or one
   issued on demand by Lair's Caddy module), a loopback-only guard,
   `php_fastcgi` to the PHP version's Unix socket (or `lair_wake` +
   `reverse_proxy` to a dev server), `file_server`, and an HTTP redirect block.
4. `server::start` launches the DNS responder (port 53, or the port
   systemd-resolved already points at), one PHP-FPM master per PHP version
   (each started with its runtime's `php.ini` and the managed ini layers, plus
   a prepended script that captures `dump()`/`dd()`), the Xdebug pool, the dev
   servers, and Caddy on the HTTP and HTTPS ports from the settings (8080 and
   8443 by default: 80/443 need privileges). On Linux it first runs the
   privileged step (a systemd-resolved drop-in for the local TLD, an
   `/etc/hosts` block for the served names - so they still resolve when no
   network link is up, since systemd-resolved skips DNS then - and, under
   SELinux, the DNS port label) through polkit.

### The background daemon

`lair serve` runs the same server without the window: it loads settings, sites
and certificates, starts everything and answers `run/laird.sock` (`status`,
`stop`) until SIGTERM. `lair daemon install|uninstall|start|stop|status` manages
its systemd user unit (`laird.service`), and the app refuses to start a second
server while it runs.

### Lair's own Caddy modules

`caddy/` is a Go module with two Caddy plugins: `tls.get_certificate.lair`
(issues certificates on demand from Lair's CA for any name under the TLD,
loopback clients only) and `http.handlers.lair_wake` (tells Lair a site is
wanted over `run/wake.sock` and shows a starting page until the dev server
answers). `scripts/build-caddy.sh` builds them into a Caddy binary with
`xcaddy`; the app detects them at startup (`list-modules`) and falls back to
static certificates and eager dev servers when the binary is stock.

### Data and files

| Path | Contents |
| ---- | -------- |
| `~/Lair/` | Projects (the Laravel installer creates them here) |
| `~/.local/share/lair/settings.json` | App settings (language, domain, login item…) |
| `~/.local/share/lair/sites.json` | Site registry |
| `~/.local/share/lair/runtimes/` | Installed PHP/Node/FrankenPHP versions, `default` markers |
| `~/.local/share/lair/services/` | Installed service packages (databases, caches…) |
| `~/.local/share/lair/services-data/` | Their data directories |
| `~/.local/share/lair/config/<kind>/<version>/php.ini` | Per-runtime PHP configuration (the user's) |
| `~/.local/share/lair/config/<kind>/<version>/conf.d*/` | Managed ini layers: extensions, pcov (CLI), Xdebug (debug pool) |
| `~/.local/share/lair/cache/binaries/` | Downloaded manifests and archives |
| `~/.local/share/lair/certs/` | Lair's CA and the per-site certificates |
| `~/.local/share/lair/server/` | Caddyfile, Caddy storage, logs, dev server logs, the resolved drop-in and the `/etc/hosts` block |
| `~/.local/share/lair/run/` | PHP-FPM sockets and pid files, `wake.sock` and `laird.sock` |
| `~/.local/share/lair/mail/` | Captured mail |
| `~/.local/share/lair/dumps/` | Captured `dump()`/`dd()` entries |
| `~/.local/share/lair/debugger.json` | Debugger port, IDE and breakpoints |
| `~/.local/share/com.jhony.lair/logs/lair.log` | App log |

## Testing and quality

```bash
cd src-tauri && cargo test    # Rust unit tests (server, DNS, sites, databases, dumps…)
cd caddy && go test ./...     # Lair's Caddy modules
bun run typecheck            # tsc for both projects
bun run lint                 # ESLint
bun run build                # the production frontend build
```

There is no frontend test runner configured yet.

## Release

Releases are built by GitHub Actions (`.github/workflows/release.yml`):

1. The `quality` job runs typecheck, lint, the frontend build and the Rust
   tests on Ubuntu.
2. Pushing a tag `v*` (or a manual dispatch) builds:
   - **Windows** - NSIS and MSI installers (plus a portable executable),
   - **macOS** - DMG for Apple Silicon and Intel,
   - **Linux** - AppImage, deb and rpm.
3. `tauri-action` creates a **draft** release named after the version with all
   the artifacts attached.

```bash
git tag v1.0.0
git push origin v1.0.0
```

The version lives in three places and must match: `package.json`,
`src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` (`src-tauri/Cargo.lock`
follows on the next build).

### In-app updates

The app updates itself with `tauri-plugin-updater` (About → *Check for
updates*, and General → Updates). The update feed is the `latest.json` that
`tauri-action` uploads with every release, at:

```
https://github.com/LC-jhony/lair/releases/latest/download/latest.json
```

Two repository secrets are required for signed releases:

- `TAURI_SIGNING_PRIVATE_KEY` - the private key (the file
  `~/.tauri/lair-updater.key` on the machine that generated it),
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` - its password (empty if none).

The matching public key lives in `src-tauri/tauri.conf.json`
(`plugins.updater.pubkey`). Losing the private key means published updates can
no longer be signed, so keep a backup. A local `bun tauri build` also needs the
key in the environment because `createUpdaterArtifacts` is enabled.

Draft releases are invisible to the updater: publish the draft before clients
can see the update.

Installing unsigned artifacts shows Gatekeeper (macOS) or SmartScreen
(Windows) warnings; signing certificates are configured through the workflow's
secrets.
