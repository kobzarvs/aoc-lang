import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import type { Extension } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { tags as t } from '@lezer/highlight';

const darkHighlight = HighlightStyle.define([
  { tag: t.comment, color: '#6b7e96', fontStyle: 'italic' },
  { tag: t.definitionKeyword, color: '#ffd166', fontWeight: '700' },
  { tag: t.keyword, color: '#34d399', fontWeight: '600' },
  { tag: t.meta, color: '#f59e0b', fontWeight: '700' },
  { tag: t.atom, color: '#fbbf24' },
  { tag: t.number, color: '#93c5fd' },
  { tag: t.string, color: '#a7f3d0' },
  { tag: t.escape, color: '#fcd34d', fontWeight: '600' },
  { tag: t.special(t.variableName), color: '#f472b6', fontWeight: '600' },
  { tag: t.typeName, color: '#60a5fa', fontWeight: '600' },
  { tag: t.function(t.variableName), color: '#7dd3fc' },
  { tag: t.operator, color: '#f8fafc' },
  { tag: t.variableName, color: '#e2e8f0' },
]);

const lightHighlight = HighlightStyle.define([
  { tag: t.comment, color: '#64748b', fontStyle: 'italic' },
  { tag: t.definitionKeyword, color: '#b45309', fontWeight: '700' },
  { tag: t.keyword, color: '#047857', fontWeight: '600' },
  { tag: t.meta, color: '#c2410c', fontWeight: '700' },
  { tag: t.atom, color: '#a16207' },
  { tag: t.number, color: '#1d4ed8' },
  { tag: t.string, color: '#0f766e' },
  { tag: t.escape, color: '#b45309', fontWeight: '600' },
  { tag: t.special(t.variableName), color: '#be185d', fontWeight: '600' },
  { tag: t.typeName, color: '#2563eb', fontWeight: '600' },
  { tag: t.function(t.variableName), color: '#0369a1' },
  { tag: t.operator, color: '#0f172a' },
  { tag: t.variableName, color: '#1e293b' },
]);

function baseEditorTheme(isDark: boolean): Extension {
  return EditorView.theme(
    {
      '&': {
        height: '100%',
        backgroundColor: 'var(--bg-code)',
        color: 'var(--text-primary)',
        fontFamily: 'var(--font-mono)',
        fontSize: '0.9375rem',
      },
      '.cm-scroller': {
        overflow: 'auto',
        fontFamily: 'var(--font-mono)',
        fontSize: '0.9375rem',
        lineHeight: '1.55',
      },
      '.cm-content': {
        padding: '10px 0',
        caretColor: 'var(--accent-gold)',
      },
      '.cm-gutters': {
        backgroundColor: 'var(--bg-surface)',
        color: 'var(--text-muted)',
        borderRight: '1px solid var(--border-subtle)',
        fontSize: 'max(0.75rem, 0.875em)',
      },
      '.cm-activeLine': {
        backgroundColor: isDark ? 'rgba(52, 211, 153, 0.06)' : 'rgba(4, 120, 87, 0.06)',
      },
      '.cm-activeLineGutter': {
        backgroundColor: isDark ? 'rgba(52, 211, 153, 0.12)' : 'rgba(4, 120, 87, 0.1)',
        color: 'var(--text-primary)',
      },
      '.cm-selectionBackground, ::selection': {
        backgroundColor: isDark ? 'rgba(96, 165, 250, 0.28)' : 'rgba(29, 78, 216, 0.18)',
      },
      '.cm-cursor': {
        borderLeftColor: 'var(--accent-gold)',
        borderLeftWidth: '2px',
      },
      '.cm-tooltip': {
        backgroundColor: 'var(--bg-elevated)',
        border: '1px solid var(--border-strong)',
        borderRadius: '8px',
        color: 'var(--text-primary)',
        boxShadow: 'var(--shadow-md)',
        fontSize: 'max(0.75rem, 0.875rem)',
      },
      '.cm-tooltip-autocomplete > ul > li': {
        padding: '4px 8px',
        fontSize: 'max(0.75rem, 0.875rem)',
      },
      '.cm-tooltip-autocomplete > ul > completion-section': {
        padding: '4px 8px',
        fontSize: 'max(0.75rem, 0.75rem)',
        fontWeight: '600',
        color: 'var(--accent-gold)',
        borderBottom: '1px solid var(--border-subtle)',
        opacity: '1',
      },
      '.cm-tooltip-autocomplete > ul > li[aria-selected]': {
        backgroundColor: 'var(--accent-emerald-soft)',
        color: 'var(--text-primary)',
      },
      '.cm-completionIcon': {
        fontSize: 'max(0.75rem, 0.9em)',
        opacity: '0.85',
      },
      '.cm-completionIcon-text::after': {
        fontSize: 'max(0.75rem, 0.875em)',
      },
      '.cm-completionDetail': {
        color: 'var(--text-muted)',
        fontSize: 'max(0.75rem, 0.75rem)',
        marginLeft: '8px',
      },
      '.cm-tooltip.cm-completionInfo': {
        padding: '6px 10px',
        fontFamily: 'var(--font-sans)',
        fontSize: 'max(0.75rem, 0.8125rem)',
        lineHeight: '1.45',
        color: 'var(--text-secondary)',
      },
      '.cm-tooltip-lint': {
        fontSize: 'max(0.75rem, 0.875rem)',
      },
      '.cm-diagnostic': {
        padding: '6px 10px',
        fontSize: 'max(0.75rem, 0.875rem)',
      },
      '.cm-diagnostic-warning': {
        borderLeft: '4px solid var(--accent-amber)',
      },
      '.cm-diagnosticText': {
        fontSize: 'max(0.75rem, 0.875em)',
      },
      '.cm-diagnosticSource': {
        fontSize: 'max(0.75rem, 0.875em)',
        opacity: '0.85',
        marginTop: '2px',
      },
      '.cm-diagnosticAction': {
        fontSize: 'max(0.75rem, 0.875em)',
      },
      '.cm-panel': {
        backgroundColor: 'var(--bg-surface)',
        color: 'var(--text-primary)',
        fontSize: 'var(--fs-ui)',
      },
      '.cm-panel.cm-search': {
        padding: '6px 8px',
        fontSize: 'var(--fs-ui)',
        display: 'flex',
        flexWrap: 'wrap',
        alignItems: 'center',
        gap: '6px',
      },
      '.cm-panel.cm-search label, .cm-dialog label': {
        fontSize: 'max(0.75rem, 0.875em)',
        display: 'inline-flex',
        alignItems: 'center',
        gap: '4px',
      },
      '.cm-button': {
        fontSize: 'max(0.75rem, 0.875em)',
        padding: '3px 8px',
        backgroundImage: 'none',
        backgroundColor: 'var(--bg-elevated)',
        color: 'var(--text-primary)',
        border: '1px solid var(--border-strong)',
        borderRadius: '4px',
        cursor: 'pointer',
      },
      '.cm-textfield': {
        fontSize: 'max(0.75rem, 0.875em)',
        padding: '3px 6px',
        backgroundColor: 'var(--bg-code)',
        color: 'var(--text-primary)',
        border: '1px solid var(--border-strong)',
        borderRadius: '4px',
      },
      '.cm-panel.cm-search [name=close]': {
        fontSize: 'max(0.75rem, 1rem)',
        color: 'var(--text-muted)',
        backgroundColor: 'transparent',
        border: 'none',
        cursor: 'pointer',
      },
      '.aoc-cm-hover': {
        padding: '8px 10px',
        maxWidth: '340px',
        fontFamily: 'var(--font-sans)',
        fontSize: '0.875rem',
      },
      '.aoc-cm-hover-sig': {
        fontFamily: 'var(--font-mono)',
        fontSize: 'max(0.75rem, 0.875rem)',
        fontWeight: '600',
        color: 'var(--accent-gold)',
        marginBottom: '4px',
      },
      '.aoc-cm-hover-desc': {
        fontSize: '0.875rem',
        color: 'var(--text-secondary)',
      },
    },
    { dark: isDark },
  );
}

export function createAoclangTheme(theme: 'dark' | 'light'): Extension {
  const isDark = theme === 'dark';
  return [baseEditorTheme(isDark), syntaxHighlighting(isDark ? darkHighlight : lightHighlight)];
}
