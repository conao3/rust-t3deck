import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vite-plus"

/** `vp dev` serves the page and leaves the API to `t3deck server start-server --port 4000`. */
const deck = process.env["T3DECK_URL"] ?? "http://127.0.0.1:4000"

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    proxy: { "/api": { target: deck, changeOrigin: true, headers: { origin: deck } } },
  },
  build: { target: "es2023" },
  fmt: {
    semi: false,
    singleQuote: false,
    trailingComma: "all",
    sortPackageJson: false,
    ignorePatterns: ["dist/**"],
  },
  lint: {
    ignorePatterns: ["dist/**"],
    categories: { correctness: "error", suspicious: "warn" },
    options: { typeAware: true, typeCheck: true },
  },
  test: { include: ["src/**/*.test.ts"], maxWorkers: 2 },
})
