import { resolve } from 'node:path';
import { defineConfig } from 'vitest/config';
import vue from '@vitejs/plugin-vue';

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: {
      '@': resolve(__dirname, 'src'),
    },
  },
  test: {
    environment: 'happy-dom',
    globals: true,
    include: ['tests/unit/**/*.spec.ts'],
    coverage: {
      provider: 'v8',
      include: [
        'entrypoints/**/*.ts',
        'src/adapters/**/*.ts',
        'src/composables/**/*.ts',
        'src/core/**/*.ts',
        'src/editor/**/*.ts',
        'src/components/**/*.vue',
      ],
      exclude: ['src/adapters/wasm-pkg/**'],
    },
  },
});
