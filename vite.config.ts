import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
// @ts-expect-error type error without @types/node package
import process from 'node:process'
const host = process.env.TAURI_DEV_HOST
const port = Number(process.env.OBHOD_DEV_PORT || 1420)

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [vue()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port,
    strictPort: Boolean(process.env.OBHOD_DEV_PORT),
    host: host || '127.0.0.1',
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ['**/src-tauri/**'],
    },
  },
}))
