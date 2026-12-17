import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;

// Vite options tailored for Tauri development.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    // 1420 falls inside a default Windows excluded port range (1375–1474),
    // which makes Vite fail with EACCES on many machines. 5173 is outside it.
    port: 5173,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 5174,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "chrome110",
    minify: true,
    sourcemap: false,
  },
});
