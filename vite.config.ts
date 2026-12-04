import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// Tauri 约定：固定端口，禁用自动清屏，避免与 Rust 日志互相覆盖。
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**", "**/crates/**"],
    },
  },
  build: {
    // WebView2 基于 Chromium，可直接用现代语法。
    target: "chrome110",
    sourcemap: false,
    chunkSizeWarningLimit: 1200,
  },
});
