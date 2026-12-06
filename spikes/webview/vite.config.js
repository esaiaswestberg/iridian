import react from '@vitejs/plugin-react'
import solid from 'vite-plugin-solid'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [react({ include: /src\/react\/.*\.tsx$/ }), solid({ include: /src\/solid\/.*\.tsx$/ })],
  build: { target: 'esnext', chunkSizeWarningLimit: 10000 },
})
