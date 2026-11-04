import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
// NOTE: the `oxc` top-level field is valid at runtime in Vite 8
// (rolldown-based) but its type isn't yet exposed on `UserConfig`, so we
// assemble the config as-any-then-cast. Keeps the rest of the object
// well-typed while permitting the `oxc` block that oxc-minifier reads.
export default defineConfig(async () => ({
  plugins: [react()],
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: './src/test/setup.ts',
    css: true,
    // `e2e/` is the WebdriverIO harness (Node runtime, tauri-driver).
    // Its `*.spec.ts` files use WDIO globals (`browser`, `$`, `$$`)
    // that don't exist in jsdom, so vitest would otherwise pick them
    // up and fail with `browser is not defined`.
    exclude: ['**/node_modules/**', '**/dist/**', 'e2e/**', 'scripts/**'],
  },
  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
        protocol: "ws",
        host,
        port: 1421,
      }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
  // Production build tuning — Tauri targets a recent WebView2/WebKitGTK, so
  // we can lean on modern JS output and split vendor chunks.
  //
  // NOTES on Vite 8 API differences (learned the hard way — don't revert):
  //  * Vite 8's bundler is rolldown, and `manualChunks` here only accepts
  //    the FUNCTION form. Object form throws "manualChunks is not a function".
  //  * Vite 8 replaces esbuild with oxc. Setting `minify: "esbuild"` or
  //    top-level `esbuild: {...}` triggers the deprecated transformWithEsbuild
  //    path, which errors because esbuild isn't a Vite 8 dependency anymore.
  //    Use `minify: "oxc"` and `oxc: { drop: [...] }` instead.
  build: {
    target: "chrome120",
    minify: "oxc",
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id: string) {
          if (id.includes("node_modules")) {
            if (id.includes("react-dom") || id.includes("/react/") || id.includes("scheduler")) {
              return "react";
            }
            if (id.includes("@tauri-apps")) {
              return "tauri";
            }
          }
          return undefined;
        },
      },
    },
  },
  // `oxc` is a valid runtime option in Vite 8 (rolldown), but its type is not
  // yet on UserConfig. Cast to `any` to silence the TS check while keeping the
  // rest of the config strongly typed.
  ...({ oxc: { drop: ["console", "debugger"] } } as any),
}));
