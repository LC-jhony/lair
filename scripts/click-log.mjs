// One-shot click diagnostic for Lair's settings sidebar.
//
// Runs the real Tauri webview (dev build from source) with a click logger
// injected, and appends what actually happens on every click to
// ~/.local/share/lair/dumps/dumps.jsonl:
//   - what element received the click, and what is under the cursor
//   - whether the settings panel heading changed afterwards
//   - any exception thrown by a React click handler (which React swallows)
//
// Usage: node scripts/click-log.mjs   (Ctrl+C when you are done clicking)

import { spawn } from "node:child_process"
import { homedir } from "node:os"
import { join } from "node:path"
import { createInterface } from "node:readline"
import { fileURLToPath } from "node:url"

import { createServer } from "vite"

const root = fileURLToPath(new URL("..", import.meta.url))
const dumpsFile = join(homedir(), ".local/share/lair/dumps/dumps.jsonl")

const INJECT = String.raw`
;(() => {
  if (window.__clickLog) return
  window.__clickLog = true
  const entries = []
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
  const now = () => new Date().toISOString()
  const heading = () => document.querySelector("header .truncate.font-medium")?.textContent ?? "MISSING"

  function describe(el) {
    if (!el) return "none"
    if (el.nodeType !== 1) return el.nodeName + " (text)"
    const cls = typeof el.className === "string" ? el.className.split(" ").slice(0, 5).join(".") : ""
    const role = el.getAttribute("role")
    return el.tagName + (el.id ? "#" + el.id : "") + (cls ? "." + cls : "") + (role ? "[role=" + role + "]" : "")
  }

  function record(line) {
    entries.push(line)
    console.log("[click-log] " + line)
  }

  const invoke = (cmd, args) => (window.__TAURI__ ? window.__TAURI__.core.invoke(cmd, args) : Promise.reject(new Error("no tauri")))

  async function flush() {
    if (!entries.length) return
    const text = entries.splice(0).join("\n")
    try {
      await invoke("dump_append", {
        entry: {
          id: "click-log-" + Date.now(),
          time: now(),
          label: "click-log",
          site: "diagnostic",
          group: "diagnostic",
          method: "CLICK",
          uri: location.href,
          text,
          html: "",
        },
      })
    } catch (error) {
      console.error("[click-log] flush failed", error)
    }
  }

  // React swallows errors from event handlers, so catch them at the source.
  const originalError = console.error
  console.error = function (...args) {
    const text = args.map((a) => (a && a.message ? a.message : String(a))).join(" ")
    if (/error/i.test(text) && text.length < 2000) {
      record("REACT ERROR: " + text.slice(0, 1200))
    }
    return originalError.apply(console, args)
  }
  window.addEventListener("error", (event) => {
    record("WINDOW ERROR: " + (event.message || "") + " at " + (event.filename || "") + ":" + (event.lineno || ""))
  })
  window.addEventListener("unhandledrejection", (event) => {
    record("UNHANDLED REJECTION: " + String(event.reason && event.reason.message ? event.reason.message : event.reason).slice(0, 1200))
  })

  let lastHeading = heading()
  new MutationObserver(() => {
    const next = heading()
    if (next !== lastHeading) {
      record("PANEL CHANGED: " + lastHeading + " -> " + next + " | hash=" + location.hash)
      lastHeading = next
    }
  }).observe(document.documentElement, { subtree: true, childList: true, characterData: true })

  document.addEventListener(
    "click",
    async (event) => {
      const target = event.target
      const anchor = target && target.closest ? target.closest("a") : null
      const button = target && target.closest ? target.closest("button,[role=menuitem],[role=tab]") : null
      const interesting = anchor || button || target
      const rect = interesting && interesting.getBoundingClientRect ? interesting.getBoundingClientRect() : null
      const x = rect ? Math.round(rect.x + rect.width / 2) : 0
      const y = rect ? Math.round(rect.y + rect.height / 2) : 0
      const under = rect ? document.elementFromPoint(x, y) : null
      const before = heading()
      const beforeHash = location.hash
      record(
        "CLICK " + describe(target) +
          " | closest=" + describe(interesting) +
          " | rect=" + (rect ? Math.round(rect.x) + "," + Math.round(rect.y) + " " + Math.round(rect.width) + "x" + Math.round(rect.height) : "-") +
          " | under-cursor=" + describe(under) +
          " | defaultPrevented=" + event.defaultPrevented
      )
      await sleep(700)
      const after = heading()
      const afterHash = location.hash
      record(
        (before !== after || beforeHash !== afterHash ? "  RESULT: changed" : "  RESULT: NOTHING HAPPENED") +
          " heading=" + after + " hash=" + afterHash
      )
      await flush()
    },
    true
  )

  window.addEventListener("keydown", (event) => {
    if (event.key === "L" && event.ctrlKey && event.shiftKey) {
      record("manual flush requested")
      flush()
    }
  })

  record("click logger armed at " + now() + " | viewport=" + innerWidth + "x" + innerHeight + " | hash=" + location.hash)
  flush()
})()
`

const injectPlugin = {
  name: "click-log-inject",
  apply: "serve",
  transformIndexHtml(html) {
    const tag = `<script>${INJECT.replace(/<\/script>/g, "<\\/script>")}</script>`
    return html.replace("</head>", tag + "</head>")
  },
}

const server = await createServer({ root, plugins: [injectPlugin], logLevel: "warn" })
await server.listen()
console.log("dev server ready on " + server.resolvedUrls.local[0] + "; launching Lair…")

const app = spawn("cargo", ["run", "--manifest-path", "src-tauri/Cargo.toml"], {
  cwd: root,
  env: { ...process.env, DISPLAY: process.env.DISPLAY || ":0" },
  stdio: ["ignore", "pipe", "pipe"],
})

createInterface({ input: app.stdout }).on("line", (line) => console.log("[app] " + line))
createInterface({ input: app.stderr }).on("line", (line) => console.log("[app] " + line))

app.on("exit", async (code) => {
  console.log("app exited with code " + code)
  await server.close()
  process.exit(0)
})

process.on("SIGINT", async () => {
  app.kill("SIGTERM")
  await server.close()
  process.exit(0)
})

console.log("Click around in Lair now. Findings go to " + dumpsFile)
console.log("Press Ctrl+C here when you are done.")
