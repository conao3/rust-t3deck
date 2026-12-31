import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig, type Plugin } from "vite-plus"

/** `vp dev` serves the page and leaves the API to `t3deck server start-server --port 4000`. */
const deck = process.env["T3DECK_URL"] ?? "http://127.0.0.1:4000"

/** The path of the deck. T3 Code has all other paths of the origin. */
const base = "/__t3deck__/"

/** Copies the token of the running deck into the page of `vp dev`. */
const token: Plugin = {
  name: "t3deck-token",
  apply: "serve",
  async transformIndexHtml() {
    const page = await (await fetch(deck + base)).text()
    const content = /<meta name="t3deck-token" content="([0-9a-f]+)">/.exec(page)?.[1]
    return content ? [{ tag: "meta", attrs: { name: "t3deck-token", content } }] : []
  },
}

export default defineConfig({
  base,
  plugins: [react(), tailwindcss(), token],
  server: {
    proxy: { [`${base}api`]: { target: deck, changeOrigin: true, headers: { origin: deck } } },
  },
  // The page loads from the same machine, so one file is fine.
  build: { target: "es2023", chunkSizeWarningLimit: 1000 },
  fmt: {
    semi: false,
    singleQuote: false,
    trailingComma: "all",
    sortPackageJson: false,
    ignorePatterns: ["dist/**", "src/key-vectors.json"],
  },
  lint: {
    ignorePatterns: ["dist/**"],
    categories: { correctness: "error", suspicious: "warn" },
    rules: { "no-underscore-dangle": ["warn", { allow: ["__typename"] }] },
    options: { typeAware: true, typeCheck: true },
  },
  test: { include: ["src/**/*.test.ts"], maxWorkers: 2 },
})
