// Paints the right theme before the first frame: a white flash on a dark
// desktop is the first thing a new user would see. Kept as an external file so
// the production CSP (script-src 'self' plus Tauri's nonce) allows it.
;(() => {
  try {
    const stored = localStorage.getItem("theme")
    const dark =
      stored === "dark" ||
      (stored !== "light" &&
        window.matchMedia("(prefers-color-scheme: dark)").matches)
    document.documentElement.classList.add(dark ? "dark" : "light")
  } catch {
    // No storage: the React theme provider decides.
  }
})()
