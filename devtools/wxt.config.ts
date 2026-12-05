import { resolve } from 'node:path';
import { defineConfig } from 'wxt';

export default defineConfig({
  modules: ['@wxt-dev/module-vue'],
  manifestVersion: 3,
  srcDir: 'src',
  entrypointsDir: '../entrypoints',
  manifest: {
    name: 'AoC Studio — aoc-lang DevTools',
    short_name: 'AoC Studio',
    description:
      'Advent of Code DevTools Studio: очистка условий от сюжетного лора, перевод, подбор алгоритмов и WASM-песочница aoc-lang.',
    version: '0.2.0',
    permissions: ['storage', 'scripting'],
    host_permissions: ['https://adventofcode.com/*'],
    icons: {
      16: 'icons/icon-16.png',
      32: 'icons/icon-32.png',
      48: 'icons/icon-48.png',
      128: 'icons/icon-128.png',
    },
    content_security_policy: {
      extension_pages: "script-src 'self' 'wasm-unsafe-eval'; object-src 'self';",
    },
  },
  vite: () => ({
    resolve: {
      alias: [
        {
          find: /^@\//,
          replacement: `${resolve(__dirname, 'src')}/`,
        },
      ],
    },
    worker: {
      format: 'es',
    },
    build: {
      target: 'es2022',
    },
  }),
});
