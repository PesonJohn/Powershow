import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'
export default defineConfig({
  plugins: [vue(),tailwindcss()],
  build: { outDir: 'web-dist', target: 'es2022', reportCompressedSize: true },
  clearScreen: false,
})
