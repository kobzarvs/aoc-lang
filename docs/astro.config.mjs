import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import remarkMath from 'remark-math';
import rehypeKatex from 'rehype-katex';
import fs from 'node:fs';

const aoclangGrammar = JSON.parse(
  fs.readFileSync(new URL('./src/grammars/aoclang.tmLanguage.json', import.meta.url), 'utf-8')
);

const site = process.env.DOCS_SITE || 'https://kobzarvs.github.io';
const base = process.env.DOCS_BASE || '/';

export default defineConfig({
  site,
  base,
  markdown: {
    remarkPlugins: [remarkMath],
    rehypePlugins: [rehypeKatex],
  },
  integrations: [
    starlight({
      title: 'aoclang',
      description:
        'Язык для олимпиадных задач и Advent of Code — читается как псевдокод, компилируется в нативный Rust.',
      defaultLocale: 'root',
      locales: {
        root: {
          label: 'Русский',
          lang: 'ru',
        },
      },
      logo: {
        src: './src/assets/images/aoclang-logo.svg',
        alt: 'aoclang',
      },
      favicon: '/favicon.svg',
      pagefind: true,
      social: [
        {
          icon: 'github',
          label: 'GitHub',
          href: 'https://github.com/kobzarvs/aoc-lang',
        },
      ],
      components: {
        ThemeProvider: './src/components/ThemeProvider.astro',
      },
      head: [
        {
          tag: 'link',
          attrs: {
            rel: 'preconnect',
            href: 'https://fonts.googleapis.com',
          },
        },
        {
          tag: 'link',
          attrs: {
            rel: 'preconnect',
            href: 'https://fonts.gstatic.com',
            crossorigin: '',
          },
        },
        {
          tag: 'link',
          attrs: {
            rel: 'stylesheet',
            href: 'https://fonts.googleapis.com/css2?family=Cormorant+Garamond:ital,wght@0,600;0,700;1,600;1,700&family=IBM+Plex+Sans:ital,wght@0,400;0,500;0,600;0,700;1,400&family=IBM+Plex+Serif:ital,wght@0,500;0,600;0,700;1,500;1,600&family=JetBrains+Mono:wght@400;500;600&display=swap',
          },
        },
      ],
      customCss: ['katex/dist/katex.min.css', './src/styles/custom.css'],
      expressiveCode: {
        themes: ['everforest-dark', 'everforest-light'],
        shiki: {
          langs: [aoclangGrammar],
        },
        styleOverrides: {
          borderRadius: '4px',
          codeFontFamily: "'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, monospace",
          codeFontSize: '0.875rem',
          codeLineHeight: '1.6',
          uiFontFamily: "'IBM Plex Sans', sans-serif",
          uiFontSize: '0.8125rem',
        },
      },
      sidebar: [
        {
          label: 'Тур и основы',
          autogenerate: { directory: 'guide' },
        },
        {
          label: 'Справочник языка',
          autogenerate: { directory: 'reference' },
        },
        {
          label: 'Алгоритмы и приёмы',
          autogenerate: { directory: 'algorithms' },
        },
        {
          label: 'Практика и среда',
          items: [
            { label: 'Галерея задач AoC', slug: 'examples' },
            {
              label: 'Playground в браузере',
              slug: 'playground',
              badge: { text: 'WASM', variant: 'tip' },
            },
            { label: 'IDE и Dev Container', slug: 'ide' },
            { label: 'Расширение документации', slug: 'contributing' },
          ],
        },
      ],
    }),
  ],
});
