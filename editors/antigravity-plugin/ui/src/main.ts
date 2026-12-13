import { editedPayload } from './revisions';
import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
  type McpUiHostCapabilities,
  type McpUiHostContext,
} from '@modelcontextprotocol/ext-apps';
import { DEMO_ERROR_PAYLOAD, DEMO_PAYLOAD } from './demo';
import {
  escapeHtml,
  highlightAocLine,
  highlightAocLineRaw,
  highlightRustLines,
} from './highlight';
import './styles.css';
import {
  formatMs,
  normalizePayload,
  type AoclangPayload,
  type DiagnosticItem,
  type PartResult,
} from './types';

type ActiveTab = 'code' | 'rust';
type StudioStatus = 'idle' | 'loading' | 'checking' | 'running' | 'ok' | 'warning' | 'error' | 'cancelled';

interface StudioState {
  payload: AoclangPayload;
  code: string;
  input: string;
  activeTab: ActiveTab;
  editing: boolean;
  inputOpen: boolean;
  status: StudioStatus;
  statusNote: string | null;
  connected: boolean;
  standalone: boolean;
  canRunTools: boolean;
  canSendMessage: boolean;
  canUpdateContext: boolean;
  flashLine: number | null;
}

const SVG_PLAY = `<svg class="btn-icon" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M4 2.75a.75.75 0 0 1 1.14-.64l8.5 5.25a.75.75 0 0 1 0 1.28l-8.5 5.25A.75.75 0 0 1 4 13.25V2.75Z"/></svg>`;
const SVG_EDIT = `<svg class="btn-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11.4 2.6a1.7 1.7 0 0 1 2.4 2.4L5.6 13.2l-3.3.9.9-3.3 8.2-8.2Z"/></svg>`;
const SVG_COPY = `<svg class="btn-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V3.5A1.5 1.5 0 0 0 9 2H3.5A1.5 1.5 0 0 0 2 3.5V9a1.5 1.5 0 0 0 1.5 1.5h2"/></svg>`;
const SVG_SEND = `<svg class="btn-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 2 7.2 8.8"/><path d="M14 2 9.6 14 7.2 8.8 2 6.4 14 2Z"/></svg>`;
const SVG_ATTACH = `<svg class="btn-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M13.2 7.4 7.5 13.1a3.2 3.2 0 0 1-4.5-4.5l6.2-6.2a2.1 2.1 0 0 1 3 3L6 11.6a1.1 1.1 0 0 1-1.5-1.5l5.4-5.4"/></svg>`;
const SVG_CHEVRON = `<svg class="chevron" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 3.5 4.5 4.5L6 12.5"/></svg>`;

function formatMessageHtml(text: string): string {
  return escapeHtml(text).replace(/`([^`]+)`/g, '<code>$1</code>');
}

async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall back to execCommand in opaque/sandboxed iframes
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.left = '-9999px';
    ta.style.top = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

function countLines(text: string): number {
  if (!text) return 0;
  return text.split('\n').length;
}

function getLineSeverityMap(payload: AoclangPayload): {
  errors: Map<number, DiagnosticItem[]>;
  warnings: Map<number, DiagnosticItem[]>;
} {
  const errors = new Map<number, DiagnosticItem[]>();
  const warnings = new Map<number, DiagnosticItem[]>();

  for (const d of payload.diagnostics) {
    const line = Math.max(1, d.line);
    const list = errors.get(line) ?? [];
    list.push(d);
    errors.set(line, list);
  }
  for (const w of payload.lints) {
    const line = Math.max(1, w.line);
    const list = warnings.get(line) ?? [];
    list.push(w);
    warnings.set(line, list);
  }
  if (payload.runtimeError && payload.runtimeErrorLine) {
    const line = Math.max(1, payload.runtimeErrorLine);
    const list = errors.get(line) ?? [];
    list.push({
      line,
      col: null,
      end_line: null,
      end_col: null,
      message: payload.runtimeError,
      severity: 'error',
      code: 'runtime',
      suggestion: null,
    });
    errors.set(line, list);
  }

  return { errors, warnings };
}

function computeTotalMs(payload: AoclangPayload): number | null {
  if (!payload.ran) return null;
  let total = 0;
  let hasAny = false;
  if (typeof payload.setupMs === 'number') {
    total += payload.setupMs;
    hasAny = true;
  }
  if (payload.part1) {
    total += payload.part1.ms;
    hasAny = true;
  }
  if (payload.part2) {
    total += payload.part2.ms;
    hasAny = true;
  }
  return hasAny ? total : null;
}

function computeDerivedStatus(payload: AoclangPayload): StudioStatus {
  if (!payload.ok || payload.diagnostics.length > 0 || payload.runtimeError) {
    return 'error';
  }
  if (payload.lints.length > 0) {
    return 'warning';
  }
  if (payload.ran || payload.code.trim().length > 0) {
    return 'ok';
  }
  return 'idle';
}

function buildContextSummary(state: StudioState): string {
  const { payload, code, input } = state;
  const sections: string[] = [];
  sections.push(`# aoclang Studio: ${payload.title}`);
  if (payload.filePath) {
    sections.push(`File: \`${payload.filePath}\``);
  }
  sections.push(`\`\`\`aoclang\n${code}\n\`\`\``);
  if (input.trim().length > 0) {
    const preview = input.length > 1200 ? input.slice(0, 1200) + '\n…(truncated)' : input;
    sections.push(`Input (${countLines(input)} lines):\n\`\`\`text\n${preview}\n\`\`\``);
  }
  if (payload.diagnostics.length > 0) {
    const lines = payload.diagnostics.map(
      (d) => `- L${d.line}${d.col ? `:${d.col}` : ''} [${d.code ?? 'error'}]: ${d.message}`
    );
    sections.push(`Diagnostics:\n${lines.join('\n')}`);
  }
  if (payload.runtimeError) {
    sections.push(
      `Runtime error${payload.runtimeErrorLine ? ` (line ${payload.runtimeErrorLine})` : ''}: ${payload.runtimeError}`
    );
  }
  if (payload.part1 || payload.part2) {
    const parts: string[] = [];
    if (payload.part1) parts.push(`- Part 1: \`${payload.part1.output.trim()}\` (${formatMs(payload.part1.ms)})`);
    if (payload.part2) parts.push(`- Part 2: \`${payload.part2.output.trim()}\` (${formatMs(payload.part2.ms)})`);
    sections.push(`Outputs:\n${parts.join('\n')}`);
  }
  return sections.join('\n\n');
}

function buildChatMessage(state: StudioState): string {
  const summary = buildContextSummary(state);
  if (!state.payload.ok || state.payload.diagnostics.length > 0 || state.payload.runtimeError) {
    return `Help me fix this aoclang program:\n\n${summary}`;
  }
  return `Here is my current aoclang program from aoclang Studio:\n\n${summary}`;
}

function extractTextFromResult(result: { content?: Array<{ type: string; text?: string }> }): string | null {
  if (!Array.isArray(result.content)) return null;
  const texts = result.content
    .filter((block) => block.type === 'text' && typeof block.text === 'string')
    .map((block) => block.text as string);
  return texts.length > 0 ? texts.join('\n') : null;
}

function createEmptyPayload(): AoclangPayload {
  return {
    mode: 'studio',
    title: 'aoclang Studio',
    code: '',
    input: '',
    filePath: null,
    ok: true,
    diagnostics: [],
    lints: [],
    generatedRust: '',
    setupMs: null,
    setupOutput: null,
    part1: null,
    part2: null,
    runtimeError: null,
    runtimeErrorLine: null,
    ran: false,
  };
}

function bootstrap(): void {
  const root = document.getElementById('app');
  if (!root) return;

  const params = new URLSearchParams(window.location.search);
  const demoParam = params.get('demo');
  const themeParam = params.get('theme');
  const layoutParam = params.get('layout');
  const modeParam = params.get('mode');
  const capsParam = params.get('caps');
  const editParam = params.get('edit');
  const tabParam = params.get('tab');
  const inputParam = params.get('input');

  const isStandalone = demoParam !== null || window.parent === window;

  // Apply initial theme immediately (before first paint)
  if (themeParam === 'light' || themeParam === 'dark') {
    applyDocumentTheme(themeParam);
  } else {
    const prefersLight =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-color-scheme: light)').matches;
    applyDocumentTheme(prefersLight ? 'light' : 'dark');
  }

  // Apply initial layout mode
  if (layoutParam === 'inline' || layoutParam === 'pane') {
    document.documentElement.dataset.layout = layoutParam;
  } else {
    document.documentElement.dataset.layout = isStandalone ? 'pane' : 'inline';
  }

  const initialPayload = isStandalone
    ? demoParam === 'error'
      ? structuredClone(DEMO_ERROR_PAYLOAD)
      : structuredClone(DEMO_PAYLOAD)
    : createEmptyPayload();

  if (modeParam === 'code' || modeParam === 'studio') {
    initialPayload.mode = modeParam;
  }

  const state: StudioState = {
    payload: initialPayload,
    code: initialPayload.code,
    input: initialPayload.input,
    activeTab: tabParam === 'rust' ? 'rust' : 'code',
    editing: editParam === '1' || editParam === 'true',
    inputOpen: inputParam === 'open' || inputParam === '1',
    status: isStandalone ? computeDerivedStatus(initialPayload) : 'loading',
    statusNote: isStandalone ? null : 'Connecting to aoclang Studio…',
    connected: false,
    standalone: isStandalone,
    canRunTools: isStandalone,
    canSendMessage: isStandalone && capsParam === 'all',
    canUpdateContext: isStandalone && capsParam === 'all',
    flashLine: null,
  };

  // Build persistent shell DOM (no full re-render on edit -> preserves caret/scroll/undo)
  root.innerHTML = `
    <div class="studio-shell">
      <header class="studio-topbar">
        <div class="topbar-left">
          <span class="studio-brand-dot" data-role="brand-dot" data-state="ok" aria-hidden="true"></span>
          <div class="studio-title-wrap">
            <h1 class="studio-title" data-role="title">aoclang Studio</h1>
            <span class="lang-badge">aoclang</span>
            <span class="filepath-btn" data-role="filepath" hidden></span>
          </div>
        </div>
        <div class="topbar-controls">
          <div class="view-tabs" role="tablist" aria-label="Source view">
            <button
              type="button"
              id="tab-code"
              class="view-tab is-active"
              role="tab"
              aria-selected="true"
              aria-controls="panel-code"
              tabindex="0"
              data-tab="code"
            >Code</button>
            <button
              type="button"
              id="tab-rust"
              class="view-tab"
              role="tab"
              aria-selected="false"
              aria-controls="panel-rust"
              tabindex="-1"
              data-tab="rust"
            >Rust</button>
          </div>
          <button
            type="button"
            class="btn btn--toggle"
            data-role="edit-btn"
            aria-pressed="false"
            title="Toggle live editor"
          >${SVG_EDIT}<span>Edit</span></button>
          <button
            type="button"
            class="btn btn--primary"
            data-role="run-btn"
            title="Run program (Ctrl/Cmd + Enter)"
          >${SVG_PLAY}<span data-role="run-label">Run</span></button>
          <button
            type="button"
            class="btn"
            data-role="copy-btn"
            title="Copy visible code"
          >${SVG_COPY}<span data-role="copy-label">Copy</span></button>
          <button
            type="button"
            class="btn btn--ghost"
            data-role="attach-btn"
            title="Attach code and results to next message context"
            hidden
          >${SVG_ATTACH}<span data-role="attach-label">Attach</span></button>
          <button
            type="button"
            class="btn btn--ghost"
            data-role="send-btn"
            title="Send code and results to chat"
            hidden
          >${SVG_SEND}<span data-role="send-label">Send</span></button>
        </div>
      </header>

      <div class="loading-bar" data-role="loading-bar" hidden>
        <span data-role="loading-text">Loading aoclang program…</span>
      </div>

      <main class="studio-workspace" data-role="workspace">
        <section
          id="panel-code"
          role="tabpanel"
          aria-labelledby="tab-code"
          class="code-reader"
          data-role="code-reader"
        ></section>

        <section
          class="code-editor-wrap"
          data-role="code-editor"
          aria-label="aoclang code editor"
          hidden
        >
          <div class="editor-gutter" data-role="editor-gutter" aria-hidden="true"></div>
          <div class="editor-stage">
            <pre class="editor-highlight" data-role="editor-highlight" aria-hidden="true"></pre>
            <textarea
              class="editor-textarea code-font"
              data-role="editor-textarea"
              aria-label="aoclang source code"
              spellcheck="false"
              autocomplete="off"
              autocorrect="off"
              autocapitalize="off"
            ></textarea>
          </div>
        </section>

        <section
          id="panel-rust"
          role="tabpanel"
          aria-labelledby="tab-rust"
          class="code-reader"
          data-role="rust-reader"
          hidden
        ></section>
      </main>

      <section class="input-drawer" data-role="input-drawer">
        <div class="input-drawer-bar">
          <button
            type="button"
            class="input-toggle-btn"
            data-role="input-toggle"
            aria-expanded="false"
            aria-controls="input-drawer-body"
          >
            ${SVG_CHEVRON}
            <span>Input</span>
            <span class="meta-pill" data-role="input-count">Empty</span>
          </button>
          <button
            type="button"
            class="part-copy-btn"
            data-role="input-clear"
            hidden
          >Clear</button>
        </div>
        <div id="input-drawer-body" class="input-drawer-body" data-role="input-body" hidden>
          <label class="sr-only" for="puzzle-input-ta">Puzzle input</label>
          <textarea
            id="puzzle-input-ta"
            class="input-textarea code-font"
            data-role="input-textarea"
            placeholder="Paste puzzle input here…"
            spellcheck="false"
          ></textarea>
        </div>
      </section>

      <section class="output-panel" data-role="output-panel" aria-live="polite">
        <div class="output-header">
          <div class="output-header-left">
            <span class="status-pill" data-role="status-pill" data-kind="ok">Ready</span>
            <span class="meta-pill" data-role="diag-summary" hidden></span>
            <span class="toast-msg" data-role="toast" hidden></span>
          </div>
          <div class="output-header-right">
            <span class="meta-pill" data-role="timing-pill" hidden></span>
          </div>
        </div>
        <div class="output-body" data-role="output-body"></div>
      </section>
    </div>
  `;

  // Query persistent refs
  const brandDot = root.querySelector<HTMLElement>('[data-role="brand-dot"]')!;
  const titleEl = root.querySelector<HTMLElement>('[data-role="title"]')!;
  const langBadgeEl = root.querySelector<HTMLElement>('.lang-badge')!;
  const filePathEl = root.querySelector<HTMLElement>('[data-role="filepath"]')!;
  const viewTabsEl = root.querySelector<HTMLElement>('.view-tabs')!;
  const tabCodeBtn = root.querySelector<HTMLButtonElement>('#tab-code')!;
  const tabRustBtn = root.querySelector<HTMLButtonElement>('#tab-rust')!;
  const editBtn = root.querySelector<HTMLButtonElement>('[data-role="edit-btn"]')!;
  const runBtn = root.querySelector<HTMLButtonElement>('[data-role="run-btn"]')!;
  const runLabel = root.querySelector<HTMLElement>('[data-role="run-label"]')!;
  const copyBtn = root.querySelector<HTMLButtonElement>('[data-role="copy-btn"]')!;
  const copyLabel = root.querySelector<HTMLElement>('[data-role="copy-label"]')!;
  const attachBtn = root.querySelector<HTMLButtonElement>('[data-role="attach-btn"]')!;
  const attachLabel = root.querySelector<HTMLElement>('[data-role="attach-label"]')!;
  const sendBtn = root.querySelector<HTMLButtonElement>('[data-role="send-btn"]')!;
  const sendLabel = root.querySelector<HTMLElement>('[data-role="send-label"]')!;

  const loadingBar = root.querySelector<HTMLElement>('[data-role="loading-bar"]')!;
  const loadingText = root.querySelector<HTMLElement>('[data-role="loading-text"]')!;
  const workspaceEl = root.querySelector<HTMLElement>('[data-role="workspace"]')!;
  const codeReaderEl = root.querySelector<HTMLElement>('[data-role="code-reader"]')!;
  const codeEditorWrap = root.querySelector<HTMLElement>('[data-role="code-editor"]')!;
  const editorGutterEl = root.querySelector<HTMLElement>('[data-role="editor-gutter"]')!;
  const editorHighlightEl = root.querySelector<HTMLPreElement>('[data-role="editor-highlight"]')!;
  const editorTextarea = root.querySelector<HTMLTextAreaElement>('[data-role="editor-textarea"]')!;
  const rustReaderEl = root.querySelector<HTMLElement>('[data-role="rust-reader"]')!;

  const inputDrawerEl = root.querySelector<HTMLElement>('[data-role="input-drawer"]')!;
  const outputPanelEl = root.querySelector<HTMLElement>('[data-role="output-panel"]')!;
  const inputToggleBtn = root.querySelector<HTMLButtonElement>('[data-role="input-toggle"]')!;
  const inputCountEl = root.querySelector<HTMLElement>('[data-role="input-count"]')!;
  const inputClearBtn = root.querySelector<HTMLButtonElement>('[data-role="input-clear"]')!;
  const inputBodyEl = root.querySelector<HTMLElement>('[data-role="input-body"]')!;
  const inputTextarea = root.querySelector<HTMLTextAreaElement>('[data-role="input-textarea"]')!;

  const statusPillEl = root.querySelector<HTMLElement>('[data-role="status-pill"]')!;
  const diagSummaryEl = root.querySelector<HTMLElement>('[data-role="diag-summary"]')!;
  const toastEl = root.querySelector<HTMLElement>('[data-role="toast"]')!;
  const timingPillEl = root.querySelector<HTMLElement>('[data-role="timing-pill"]')!;
  const outputBodyEl = root.querySelector<HTMLElement>('[data-role="output-body"]')!;

  let appInstance: App | null = null;
  let toastTimer: number | null = null;
  let checkDebounceTimer: number | null = null;
  let checkRequestSeq = 0;
  let runRequestSeq = 0;
  let flashTimer: number | null = null;
  const copyValueMap = new Map<string, string>();
  let nextCopyId = 1;
  const labelTimers = new WeakMap<HTMLElement, number>();

  function flashButtonLabel(el: HTMLElement, tempLabel: string, fallbackLabel: string, ms: number): void {
    const orig = el.dataset.origLabel ?? (el.textContent || fallbackLabel);
    el.dataset.origLabel = orig;
    const prevTimer = labelTimers.get(el);
    if (prevTimer !== undefined) {
      window.clearTimeout(prevTimer);
    }
    el.textContent = tempLabel;
    const timer = window.setTimeout(() => {
      el.textContent = orig;
      labelTimers.delete(el);
    }, ms);
    labelTimers.set(el, timer);
  }

  function showToast(message: string, durationMs = 2200): void {
    toastEl.textContent = message;
    toastEl.hidden = false;
    if (toastTimer !== null) window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toastEl.hidden = true;
      toastTimer = null;
    }, durationMs);
  }

  function applyHostContext(ctx: McpUiHostContext, isInitial = false): void {
    if (ctx.theme === 'light' || ctx.theme === 'dark') {
      applyDocumentTheme(ctx.theme);
    }
    if (ctx.styles?.variables) {
      applyHostStyleVariables(ctx.styles.variables);
    }
    // Determine inline vs full-height pane layout from host containerDimensions.
    // Note: host-context-changed sends partial updates, so only change layout
    // on initial context or when containerDimensions is explicitly present.
    if (!layoutParam && (isInitial || ctx.containerDimensions !== undefined)) {
      const dims = ctx.containerDimensions as
        | { maxHeight?: number; height?: number }
        | undefined;
      if (dims && typeof dims.maxHeight === 'number') {
        document.documentElement.dataset.layout = 'inline';
        const codeCap = Math.max(220, Math.min(460, dims.maxHeight - 280));
        document.documentElement.style.setProperty('--inline-code-max-height', `${codeCap}px`);
        document.documentElement.style.setProperty(
          '--inline-edit-height',
          `${Math.min(360, codeCap)}px`
        );
      } else {
        document.documentElement.dataset.layout = 'pane';
      }
    }
  }

  function applyCapabilities(caps: McpUiHostCapabilities | undefined): void {
    state.canRunTools = caps?.serverTools !== undefined ? Boolean(caps.serverTools) : true;
    state.canSendMessage = Boolean(caps?.message);
    state.canUpdateContext = Boolean(caps?.updateModelContext);
    renderHeaderControls();
  }

  function renderHeaderControls(): void {
    const isCodeOnly = state.payload.mode === 'code';
    document.documentElement.dataset.mode = state.payload.mode;

    if (isCodeOnly) {
      state.activeTab = 'code';
      state.editing = false;
    }

    const rawTitle = (state.payload.title || '').trim();
    const hideGenericTitle =
      isCodeOnly && (!rawTitle || rawTitle.toLowerCase() === 'aoclang' || rawTitle === 'aoclang Studio');
    titleEl.textContent = rawTitle || 'aoclang Studio';
    titleEl.title = rawTitle || 'aoclang Studio';
    titleEl.hidden = hideGenericTitle;

    if (state.payload.filePath) {
      filePathEl.textContent = state.payload.filePath;
      filePathEl.title = state.payload.filePath;
      filePathEl.hidden = false;
    } else {
      filePathEl.hidden = true;
    }

    brandDot.hidden = isCodeOnly;
    langBadgeEl.hidden = false;
    viewTabsEl.hidden = isCodeOnly;
    editBtn.hidden = isCodeOnly;
    runBtn.hidden = isCodeOnly;
    inputDrawerEl.hidden = isCodeOnly;
    outputPanelEl.hidden = isCodeOnly;

    const dotState =
      state.status === 'running' || state.status === 'checking' || state.status === 'loading'
        ? 'running'
        : state.status === 'error'
          ? 'error'
          : state.status === 'warning'
            ? 'warning'
            : 'ok';
    brandDot.dataset.state = dotState;

    // Tabs
    const isCode = state.activeTab === 'code';
    tabCodeBtn.classList.toggle('is-active', isCode);
    tabCodeBtn.setAttribute('aria-selected', String(isCode));
    tabCodeBtn.tabIndex = isCode ? 0 : -1;

    tabRustBtn.classList.toggle('is-active', !isCode);
    tabRustBtn.setAttribute('aria-selected', String(!isCode));
    tabRustBtn.tabIndex = !isCode ? 0 : -1;

    // Edit toggle
    editBtn.setAttribute('aria-pressed', String(state.editing && isCode));

    // Run button
    const isBusy = state.status === 'running';
    runBtn.disabled = isBusy || (!state.standalone && !state.canRunTools);
    runLabel.textContent = isBusy ? 'Running…' : 'Run';

    // Conditional host capability buttons
    attachBtn.hidden = isCodeOnly || !state.canUpdateContext;
    sendBtn.hidden = isCodeOnly || !state.canSendMessage;

    // Loading bar
    if (state.status === 'loading' && !isCodeOnly) {
      loadingText.textContent = state.statusNote || 'Loading aoclang program…';
      loadingBar.hidden = false;
    } else {
      loadingBar.hidden = true;
    }
  }

  function syncEditorScroll(): void {
    editorHighlightEl.scrollTop = editorTextarea.scrollTop;
    editorHighlightEl.scrollLeft = editorTextarea.scrollLeft;
    editorGutterEl.scrollTop = editorTextarea.scrollTop;
  }

  function renderEditorOverlay(): void {
    const lines = state.code.split('\n');
    const { errors, warnings } = getLineSeverityMap(state.payload);

    let gutterHtml = '';
    let highlightHtml = '';

    for (let i = 0; i < lines.length; i += 1) {
      const lineNum = i + 1;
      const lineErrors = errors.get(lineNum);
      const lineWarnings = warnings.get(lineNum);
      const hasErr = Boolean(lineErrors && lineErrors.length > 0);
      const hasWarn = !hasErr && Boolean(lineWarnings && lineWarnings.length > 0);

      const gutterCls = hasErr ? ' is-error' : hasWarn ? ' is-warning' : '';
      const markerHtml = hasErr
        ? `<span class="gutter-marker gutter-marker--error" title="${escapeHtml(lineErrors![0].message)}"></span>`
        : hasWarn
          ? `<span class="gutter-marker gutter-marker--warning" title="${escapeHtml(lineWarnings![0].message)}"></span>`
          : '';
      gutterHtml += `<div class="editor-gutter-ln${gutterCls}">${markerHtml}<span>${lineNum}</span></div>`;

      const lineCls = hasErr ? ' is-error-line' : hasWarn ? ' is-warning-line' : '';
      highlightHtml += `<div class="editor-line${lineCls}">${highlightAocLine(lines[i])}</div>`;
    }

    editorGutterEl.innerHTML = gutterHtml;
    editorHighlightEl.innerHTML = highlightHtml;
    syncEditorScroll();
  }

  function renderCodeReader(): void {
    if (!state.code && state.status === 'loading') {
      codeReaderEl.innerHTML = `<div class="empty-pane">Waiting for aoclang source…</div>`;
      return;
    }
    if (!state.code) {
      codeReaderEl.innerHTML = `<div class="empty-pane">No aoclang code yet. Click <strong>Edit</strong> to write a program.</div>`;
      return;
    }

    const lines = state.code.split('\n');
    const { errors, warnings } = getLineSeverityMap(state.payload);

    let rowsHtml = '';
    for (let i = 0; i < lines.length; i += 1) {
      const lineNum = i + 1;
      const lineErrors = errors.get(lineNum) ?? [];
      const lineWarnings = warnings.get(lineNum) ?? [];
      const hasErr = lineErrors.length > 0;
      const hasWarn = !hasErr && lineWarnings.length > 0;
      const isFlash = state.flashLine === lineNum;

      const rowCls = [
        'code-line-row',
        hasErr ? 'is-error-line' : hasWarn ? 'is-warning-line' : '',
        isFlash ? 'is-flash' : '',
      ]
        .filter(Boolean)
        .join(' ');

      const markerHtml = hasErr
        ? `<span class="gutter-marker gutter-marker--error" title="${escapeHtml(lineErrors[0].message)}"></span>`
        : hasWarn
          ? `<span class="gutter-marker gutter-marker--warning" title="${escapeHtml(lineWarnings[0].message)}"></span>`
          : '';

      const highlighted = highlightAocLineRaw(lines[i]);
      rowsHtml += `<div class="${rowCls}" data-line="${lineNum}"><span class="code-gutter-cell">${markerHtml}<span>${lineNum}</span></span><span class="code-line-text">${highlighted || ' '}</span></div>`;

      // Inline diagnostic banners directly beneath offending lines in Read mode
      const allLineDiags = [...lineErrors, ...lineWarnings];
      for (const d of allLineDiags) {
        const isWarn = d.severity === 'warning';
        const tagLabel = d.code ? d.code : isWarn ? 'warning' : 'error';
        const colSuffix = d.col ? ` col ${d.col}` : '';
        const suggestionHtml = d.suggestion
          ? `<span class="diag-suggestion">Hint: ${formatMessageHtml(d.suggestion)}</span>`
          : '';
        rowsHtml += `<div class="inline-diag-row"><span class="inline-diag-gutter"></span><div class="inline-diag-box${isWarn ? ' is-warning' : ''}"><span class="diag-tag">${escapeHtml(tagLabel)}${escapeHtml(colSuffix)}</span><span class="diag-msg">${formatMessageHtml(d.message)}</span>${suggestionHtml}</div></div>`;
      }
    }

    codeReaderEl.innerHTML = `<div class="code-lines-inner">${rowsHtml}</div>`;
  }

  function renderRustReader(): void {
    const rust = state.payload.generatedRust;
    if (!rust || !rust.trim()) {
      const reason =
        state.payload.diagnostics.length > 0
          ? 'Fix compilation diagnostics to inspect generated Rust output.'
          : 'No generated Rust available yet. Edit or run the program to compile.';
      rustReaderEl.innerHTML = `<div class="empty-pane">${escapeHtml(reason)}</div>`;
      return;
    }

    const lines = highlightRustLines(rust);
    let rowsHtml = '';
    for (let i = 0; i < lines.length; i += 1) {
      const lineNum = i + 1;
      rowsHtml += `<div class="code-line-row"><span class="code-gutter-cell"><span>${lineNum}</span></span><span class="code-line-text">${lines[i] || ' '}</span></div>`;
    }
    rustReaderEl.innerHTML = `<div class="code-lines-inner">${rowsHtml}</div>`;
  }

  function renderWorkspaceVisibility(): void {
    const isCode = state.activeTab === 'code';
    const isEditingCode = isCode && state.editing;

    workspaceEl.classList.toggle('is-editing', isEditingCode);
    codeReaderEl.hidden = !isCode || isEditingCode;
    codeEditorWrap.hidden = !isEditingCode;
    rustReaderEl.hidden = isCode;

    if (isCode) {
      if (isEditingCode) {
        if (editorTextarea.value !== state.code) {
          editorTextarea.value = state.code;
        }
        renderEditorOverlay();
      } else {
        renderCodeReader();
      }
    } else {
      renderRustReader();
    }
  }

  function renderInputDrawer(): void {
    const lines = countLines(state.input);
    inputCountEl.textContent = lines === 0 ? 'Empty' : `${lines} ${lines === 1 ? 'line' : 'lines'}`;
    inputDrawerEl.classList.toggle('is-open', state.inputOpen);
    inputToggleBtn.setAttribute('aria-expanded', String(state.inputOpen));
    inputBodyEl.hidden = !state.inputOpen;
    inputClearBtn.hidden = !state.inputOpen || state.input.length === 0;
    if (inputTextarea.value !== state.input) {
      inputTextarea.value = state.input;
    }
  }

  function renderPartCard(label: string, part: PartResult): string {
    const cleanOut = part.output.replace(/\n$/, '');
    const displayOut = cleanOut.length > 0 ? cleanOut : '(empty)';
    const copyId = `copy-${nextCopyId++}`;
    copyValueMap.set(copyId, cleanOut);
    const interruptedHtml = part.interrupted
      ? `<div class="part-interrupted">Interrupted (step limit reached)</div>`
      : '';
    return `
      <div class="part-card">
        <div class="part-card-head">
          <span class="part-label">${escapeHtml(label)}</span>
          <span class="part-meta">
            <span class="part-timing">${escapeHtml(formatMs(part.ms))}</span>
            <button type="button" class="part-copy-btn" data-copy-id="${copyId}">Copy</button>
          </span>
        </div>
        <pre class="part-value">${escapeHtml(displayOut)}</pre>
        ${interruptedHtml}
      </div>
    `;
  }

  function renderOutputPanel(): void {
    copyValueMap.clear();
    const p = state.payload;
    const errCount = p.diagnostics.length + (p.runtimeError ? 1 : 0);
    const warnCount = p.lints.length;

    // Status pill
    let statusText = 'Ready';
    let statusKind: string = 'ok';
    switch (state.status) {
      case 'loading':
        statusText = 'Loading…';
        statusKind = 'running';
        break;
      case 'checking':
        statusText = 'Checking…';
        statusKind = 'running';
        break;
      case 'running':
        statusText = 'Running…';
        statusKind = 'running';
        break;
      case 'cancelled':
        statusText = 'Cancelled';
        statusKind = 'warning';
        break;
      case 'error':
        statusText = p.runtimeError ? 'Runtime Error' : 'Compile Error';
        statusKind = 'error';
        break;
      case 'warning':
        statusText = p.ran ? 'OK (with lints)' : 'Checked (with lints)';
        statusKind = 'warning';
        break;
      case 'ok':
        statusText = p.ran ? 'OK' : 'Compiled';
        statusKind = 'ok';
        break;
      default:
        statusText = 'Ready';
        statusKind = 'ok';
        break;
    }

    statusPillEl.textContent = statusText;
    statusPillEl.dataset.kind = statusKind;

    // Diagnostic count pill
    const summaryParts: string[] = [];
    if (errCount > 0) summaryParts.push(`${errCount} ${errCount === 1 ? 'error' : 'errors'}`);
    if (warnCount > 0) summaryParts.push(`${warnCount} ${warnCount === 1 ? 'lint' : 'lints'}`);
    if (summaryParts.length > 0) {
      diagSummaryEl.textContent = summaryParts.join(' · ');
      diagSummaryEl.hidden = false;
    } else {
      diagSummaryEl.hidden = true;
    }

    // Total timing pill
    const totalMs = computeTotalMs(p);
    if (totalMs !== null) {
      timingPillEl.textContent = formatMs(totalMs);
      timingPillEl.hidden = false;
    } else {
      timingPillEl.hidden = true;
    }

    // Output body
    const blocks: string[] = [];

    if (p.part1 || p.part2) {
      const cards: string[] = [];
      if (p.part1) cards.push(renderPartCard('Part 1', p.part1));
      if (p.part2) cards.push(renderPartCard('Part 2', p.part2));
      blocks.push(`<div class="parts-grid">${cards.join('')}</div>`);
    }

    if (p.setupOutput && p.setupOutput.trim().length > 0) {
      const setupTiming =
        typeof p.setupMs === 'number' ? `<span class="part-timing">${escapeHtml(formatMs(p.setupMs))}</span>` : '';
      blocks.push(`
        <div class="setup-output-card">
          <div class="part-card-head">
            <span class="part-label">Setup Output</span>
            ${setupTiming}
          </div>
          <pre class="setup-output-pre">${escapeHtml(p.setupOutput.replace(/\n$/, ''))}</pre>
        </div>
      `);
    }

    if (p.runtimeError) {
      const lineBtn = p.runtimeErrorLine
        ? `<button type="button" class="part-copy-btn" data-jump-line="${p.runtimeErrorLine}">Line ${p.runtimeErrorLine}</button>`
        : '';
      blocks.push(`
        <div class="runtime-error-card">
          <span class="runtime-error-text">${escapeHtml(p.runtimeError)}</span>
          ${lineBtn}
        </div>
      `);
    }

    const allDiags: Array<{ item: DiagnosticItem; isWarning: boolean }> = [
      ...p.diagnostics.map((item) => ({ item, isWarning: false })),
      ...p.lints.map((item) => ({ item, isWarning: true })),
    ];

    if (allDiags.length > 0) {
      const itemsHtml = allDiags
        .map(({ item, isWarning }) => {
          const loc = `L${item.line}${item.col ? `:${item.col}` : ''}`;
          const codeBadge = item.code
            ? `<span class="diag-code-badge">${escapeHtml(item.code)}</span> `
            : '';
          const suggestion = item.suggestion
            ? `<span class="diag-suggestion">Hint: ${formatMessageHtml(item.suggestion)}</span>`
            : '';
          return `
            <li>
              <button
                type="button"
                class="diag-list-item ${isWarning ? 'is-warning' : 'is-error'}"
                data-jump-line="${item.line}"
              >
                <span class="diag-loc">${escapeHtml(loc)}</span>
                <span class="diag-content">
                  <span class="diag-msg">${codeBadge}${formatMessageHtml(item.message)}</span>
                  ${suggestion}
                </span>
              </button>
            </li>
          `;
        })
        .join('');
      blocks.push(`<ul class="diag-list">${itemsHtml}</ul>`);
    }

    if (blocks.length === 0) {
      const note =
        state.status === 'cancelled'
          ? state.statusNote || 'Execution cancelled.'
          : state.status === 'loading'
            ? 'Waiting for tool result…'
            : state.status === 'running'
              ? 'Executing aoclang program…'
              : 'Compiled cleanly — press Run (Ctrl/Cmd + Enter) to execute.';
      blocks.push(`<div class="output-hint">${escapeHtml(note)}</div>`);
    }

    outputBodyEl.innerHTML = blocks.join('');
  }

  function renderAll(): void {
    renderHeaderControls();
    renderWorkspaceVisibility();
    renderInputDrawer();
    renderOutputPanel();
  }

  function jumpToLine(lineNum: number): void {
    const safeLine = Math.max(1, lineNum);
    state.activeTab = 'code';
    renderHeaderControls();
    renderWorkspaceVisibility();

    if (state.editing) {
      const lines = state.code.split('\n');
      const targetIdx = Math.min(safeLine - 1, Math.max(0, lines.length - 1));
      let charOffset = 0;
      for (let i = 0; i < targetIdx; i += 1) {
        charOffset += lines[i].length + 1;
      }
      editorTextarea.focus();
      editorTextarea.setSelectionRange(charOffset, charOffset + (lines[targetIdx]?.length ?? 0));
      const lineHeightPx = 19;
      editorTextarea.scrollTop = Math.max(0, targetIdx * lineHeightPx - 76);
      syncEditorScroll();
    } else {
      state.flashLine = safeLine;
      renderCodeReader();
      const row = codeReaderEl.querySelector<HTMLElement>(`.code-line-row[data-line="${safeLine}"]`);
      if (row) {
        row.scrollIntoView({ block: 'center', behavior: 'smooth' });
      }
      if (flashTimer !== null) window.clearTimeout(flashTimer);
      flashTimer = window.setTimeout(() => {
        state.flashLine = null;
        const flashed = codeReaderEl.querySelector<HTMLElement>('.code-line-row.is-flash');
        flashed?.classList.remove('is-flash');
        flashTimer = null;
      }, 1500);
    }
  }

  let revision = 0;
  let hostRevision = 0;
  function edited(): void {
    ++revision;
    ++runRequestSeq;
    ++checkRequestSeq;
    state.payload = editedPayload(state.payload, state.code, state.input);
    state.status = 'idle';
    state.statusNote = null;
    renderHeaderControls();
    renderOutputPanel();
    if (state.activeTab === 'rust') renderRustReader();
    else if (state.editing) renderEditorOverlay();
    else renderCodeReader();
    scheduleLiveCheck();
  }

  function scheduleLiveCheck(): void {
    if (checkDebounceTimer !== null) {
      window.clearTimeout(checkDebounceTimer);
      checkDebounceTimer = null;
    }

    if (!appInstance || !state.connected || !state.canRunTools) {
      return;
    }

    const codeSnapshot = state.code;
    checkDebounceTimer = window.setTimeout(async () => {
      checkDebounceTimer = null;
      const seq = ++checkRequestSeq;
      state.status = 'checking';
      renderHeaderControls();
      renderOutputPanel();

      try {
        const result = await appInstance!.callServerTool({
          name: 'check_aoclang',
          arguments: { code: codeSnapshot },
        });
        // Ignore stale response if user edited further or a newer check/run ran
        if (seq !== checkRequestSeq || state.code !== codeSnapshot) return;

        if (result.structuredContent) {
          const checked = normalizePayload(result.structuredContent, state.payload);
          state.payload = {
            ...state.payload,
            ok: checked.ok,
            diagnostics: checked.diagnostics,
            lints: checked.lints,
            generatedRust: checked.generatedRust,
            runtimeError: checked.ok ? state.payload.runtimeError : null,
            runtimeErrorLine: checked.ok ? state.payload.runtimeErrorLine : null,
          };
          state.status = computeDerivedStatus(state.payload);
        } else if (result.isError) {
          state.status = 'error';
          state.statusNote = extractTextFromResult(result as { content?: Array<{ type: string; text?: string }> }) || 'Check failed';
        }
      } catch (err) {
        if (seq !== checkRequestSeq) return;
        state.status = 'error';
        state.statusNote = err instanceof Error ? err.message : String(err);
      }

      renderHeaderControls();
      if (state.activeTab === 'code' && state.editing) {
        renderEditorOverlay();
      } else if (state.activeTab === 'rust') {
        renderRustReader();
      } else {
        renderCodeReader();
      }
      renderOutputPanel();
    }, 350);
  }

  async function runProgram(): Promise<void> {
    if (state.payload.mode === 'code') return;
    if (checkDebounceTimer !== null) {
      window.clearTimeout(checkDebounceTimer);
      checkDebounceTimer = null;
    }
    checkRequestSeq += 1;

    if (state.standalone || !appInstance || !state.connected) {
      showToast('Preview mode — connect in Antigravity to execute via WASM');
      return;
    }
    if (!state.canRunTools) {
      showToast('Server tools unavailable on this surface');
      return;
    }

    const seq = ++runRequestSeq;
    const codeSnapshot = state.code;
    const inputSnapshot = state.input;
    const runRevision = revision;

    state.status = 'running';
    state.statusNote = null;
    renderHeaderControls();
    renderOutputPanel();

    try {
      const result = await appInstance.callServerTool({
        name: 'run_aoclang',
        arguments: {
          code: codeSnapshot,
          input: inputSnapshot,
          title: state.payload.title,
        },
      });
      if (seq !== runRequestSeq || revision !== runRevision) return;

      if (result.structuredContent) {
        const next = normalizePayload(result.structuredContent, {
          ...state.payload,
          code: codeSnapshot,
          input: inputSnapshot,
        });
        state.payload = { ...next, code: codeSnapshot, input: inputSnapshot };
        state.status = computeDerivedStatus(state.payload);
      } else if (result.isError) {
        const errText =
          extractTextFromResult(result as { content?: Array<{ type: string; text?: string }> }) ||
          'Execution failed';
        state.payload = {
          ...state.payload,
          ok: false,
          runtimeError: errText,
          runtimeErrorLine: null,
          ran: true,
        };
        state.status = 'error';
      }
    } catch (err) {
      if (seq !== runRequestSeq || revision !== runRevision) return;
      state.payload = {
        ...state.payload,
        ok: false,
        runtimeError: err instanceof Error ? err.message : String(err),
        runtimeErrorLine: null,
        ran: true,
      };
      state.status = 'error';
    }

    renderAll();
  }

  // =========================================================================
  // Event Listeners
  // =========================================================================

  // Accessible roving-tabindex tablist
  const tabs: HTMLButtonElement[] = [tabCodeBtn, tabRustBtn];
  function activateTab(tab: ActiveTab, focusTab = false): void {
    state.activeTab = tab;
    renderHeaderControls();
    renderWorkspaceVisibility();
    if (focusTab) {
      (tab === 'code' ? tabCodeBtn : tabRustBtn).focus();
    }
  }

  tabs.forEach((btn, idx) => {
    btn.addEventListener('click', () => {
      const target = btn.dataset.tab === 'rust' ? 'rust' : 'code';
      activateTab(target, false);
    });
    btn.addEventListener('keydown', (e) => {
      let next = -1;
      if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
      else if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
      else if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = tabs.length - 1;
      if (next >= 0) {
        e.preventDefault();
        const target = tabs[next].dataset.tab === 'rust' ? 'rust' : 'code';
        activateTab(target, true);
      }
    });
  });

  // Edit toggle
  editBtn.addEventListener('click', () => {
    if (state.activeTab !== 'code') {
      state.activeTab = 'code';
      state.editing = true;
    } else {
      state.editing = !state.editing;
    }
    renderHeaderControls();
    renderWorkspaceVisibility();
    if (state.editing) {
      editorTextarea.focus();
      syncEditorScroll();
    }
  });

  // Synchronized editor events
  editorTextarea.addEventListener('scroll', () => {
    syncEditorScroll();
  });

  editorTextarea.addEventListener('input', () => {
    state.code = editorTextarea.value;
    edited();
  });

  editorTextarea.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
      e.preventDefault();
      void runProgram();
      return;
    }

    if (e.key === 'Tab') {
      e.preventDefault();
      const start = editorTextarea.selectionStart;
      const end = editorTextarea.selectionEnd;
      const val = editorTextarea.value;
      if (!e.shiftKey) {
        editorTextarea.value = val.slice(0, start) + '    ' + val.slice(end);
        editorTextarea.selectionStart = editorTextarea.selectionEnd = start + 4;
      } else {
        const lineStart = start === 0 ? 0 : val.lastIndexOf('\n', start - 1) + 1;
        const prefix = val.slice(lineStart, lineStart + 4);
        const spaces = prefix.match(/^ {1,4}/)?.[0].length ?? 0;
        if (spaces > 0) {
          editorTextarea.value = val.slice(0, lineStart) + val.slice(lineStart + spaces);
          editorTextarea.selectionStart = Math.max(lineStart, start - spaces);
          editorTextarea.selectionEnd = Math.max(lineStart, end - spaces);
        } else {
          return;
        }
      }
      state.code = editorTextarea.value;
      edited();
      return;
    }

    if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
      const start = editorTextarea.selectionStart;
      const end = editorTextarea.selectionEnd;
      const val = editorTextarea.value;
      const lineStart = start === 0 ? 0 : val.lastIndexOf('\n', start - 1) + 1;
      const currentLine = val.slice(lineStart, start);
      const baseIndent = currentLine.match(/^ */)?.[0] ?? '';
      const extra = currentLine.trimEnd().endsWith(':') ? '    ' : '';
      if (baseIndent.length > 0 || extra.length > 0) {
        e.preventDefault();
        const insert = '\n' + baseIndent + extra;
        editorTextarea.value = val.slice(0, start) + insert + val.slice(end);
        editorTextarea.selectionStart = editorTextarea.selectionEnd = start + insert.length;
        state.code = editorTextarea.value;
        edited();
      }
    }
  });

  // Run button & global Cmd/Ctrl+Enter shortcut
  runBtn.addEventListener('click', () => {
    void runProgram();
  });

  document.addEventListener('keydown', (e) => {
    if (state.payload.mode === 'code') return;
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && e.target !== editorTextarea) {
      e.preventDefault();
      void runProgram();
    }
  });

  // Copy button
  copyBtn.addEventListener('click', async () => {
    const content = state.activeTab === 'rust' ? state.payload.generatedRust : state.code;
    if (!content) {
      showToast('Nothing to copy');
      return;
    }
    const ok = await copyToClipboard(content);
    if (ok) {
      flashButtonLabel(copyLabel, 'Copied!', 'Copy', 1500);
    } else {
      showToast('Clipboard unavailable');
    }
  });

  // Attach Context button (capability-gated)
  attachBtn.addEventListener('click', async () => {
    if (!state.canUpdateContext) return;
    if (state.standalone || !appInstance || !state.connected) {
      showToast('Context attached (preview)');
      return;
    }
    try {
      await appInstance.updateModelContext({
        content: [{ type: 'text', text: buildContextSummary(state) }],
      });
      showToast('Context attached to next message');
      flashButtonLabel(attachLabel, 'Attached!', 'Attach', 1600);
    } catch (err) {
      showToast(err instanceof Error ? `Attach failed: ${err.message}` : 'Attach failed');
    }
  });

  // Send to Chat button (capability-gated)
  sendBtn.addEventListener('click', async () => {
    if (!state.canSendMessage) return;
    if (state.standalone || !appInstance || !state.connected) {
      showToast('Sent to chat (preview)');
      return;
    }
    try {
      const res = await appInstance.sendMessage({
        role: 'user',
        content: [{ type: 'text', text: buildChatMessage(state) }],
      });
      if (res?.isError) {
        showToast('Host declined message');
      } else {
        flashButtonLabel(sendLabel, 'Sent!', 'Send', 1600);
      }
    } catch (err) {
      showToast(err instanceof Error ? `Send failed: ${err.message}` : 'Send failed');
    }
  });

  // Input drawer events
  inputToggleBtn.addEventListener('click', () => {
    state.inputOpen = !state.inputOpen;
    renderInputDrawer();
    if (state.inputOpen) {
      inputTextarea.focus();
    }
  });

  inputClearBtn.addEventListener('click', () => {
    state.input = '';
    edited();
    renderInputDrawer();
    inputTextarea.focus();
  });

  inputTextarea.addEventListener('input', () => {
    state.input = inputTextarea.value;
    edited();
    const lines = countLines(state.input);
    inputCountEl.textContent = lines === 0 ? 'Empty' : `${lines} ${lines === 1 ? 'line' : 'lines'}`;
    inputClearBtn.hidden = state.input.length === 0;
  });

  // Delegated clicks inside output panel (Copy part answer / Jump to diagnostic line)
  outputBodyEl.addEventListener('click', async (e) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;

    const copyEl = target.closest<HTMLButtonElement>('[data-copy-id]');
    if (copyEl) {
      const copyId = copyEl.dataset.copyId ?? '';
      const value = copyValueMap.get(copyId) ?? '';
      const ok = await copyToClipboard(value);
      if (ok) {
        flashButtonLabel(copyEl, 'Copied', 'Copy', 1200);
      }
      return;
    }

    const jumpEl = target.closest<HTMLElement>('[data-jump-line]');
    if (jumpEl) {
      const lineNum = Number(jumpEl.dataset.jumpLine);
      if (Number.isFinite(lineNum) && lineNum > 0) {
        jumpToLine(lineNum);
      }
    }
  });

  // Initial render
  renderAll();

  // =========================================================================
  // MCP App SDK Connection Lifecycle
  // =========================================================================
  if (state.standalone) {
    return;
  }

  const app = new App({ name: 'aoclang Studio', version: '0.1.0' }, {});
  appInstance = app;

  // Register ALL handlers BEFORE await app.connect() so no notifications are missed!
  app.ontoolinput = ({ arguments: args }) => {
    if (checkDebounceTimer !== null) {
      window.clearTimeout(checkDebounceTimer);
      checkDebounceTimer = null;
    }
    checkRequestSeq += 1;

    const a = (args && typeof args === 'object' ? args : {}) as Record<string, unknown>;
    const previewCode = typeof a.code === 'string' ? a.code : state.code;
    const previewInput = typeof a.input === 'string' ? a.input : state.input;
    const previewTitle =
      typeof a.title === 'string' && a.title.trim().length > 0
        ? a.title
        : typeof a.file_path === 'string' && a.file_path.trim().length > 0
          ? a.file_path.split('/').pop() || 'aoclang Studio'
          : state.payload.title;

    const hasRunnerArgs = typeof a.input === 'string' || a.run === true;
    const isLikelyCodeOnly =
      document.documentElement.dataset.layout === 'inline' && !hasRunnerArgs && typeof a.code === 'string';

    ++runRequestSeq;
    hostRevision = ++revision;
    state.code = previewCode;
    state.input = previewInput;
    state.payload = {
      ...editedPayload(state.payload, previewCode, previewInput),
      mode: isLikelyCodeOnly ? 'code' : state.payload.mode,
      title: previewTitle,
      code: previewCode,
      input: previewInput,
      filePath: typeof a.file_path === 'string' ? a.file_path : null,
    };
    state.status = isLikelyCodeOnly ? 'ok' : 'loading';
    state.statusNote = isLikelyCodeOnly ? null : 'Compiling & running aoclang…';
    renderAll();
  };

  app.ontoolresult = (result) => {
    if (revision !== hostRevision) return;
    if (checkDebounceTimer !== null) {
      window.clearTimeout(checkDebounceTimer);
      checkDebounceTimer = null;
    }
    checkRequestSeq += 1;
    runRequestSeq += 1;

    if (result.structuredContent) {
      const next = normalizePayload(result.structuredContent, state.payload);
      state.payload = next;
      state.code = next.code;
      state.input = next.input;
      state.status = computeDerivedStatus(next);
      state.statusNote = null;
    } else if (result.isError) {
      const errText =
        extractTextFromResult(result as { content?: Array<{ type: string; text?: string }> }) ||
        'Tool returned an error';
      state.payload = {
        ...state.payload,
        ok: false,
        runtimeError: errText,
      };
      state.status = 'error';
      state.statusNote = errText;
    } else {
      state.status = computeDerivedStatus(state.payload);
      state.statusNote = null;
    }
    renderAll();
  };

  app.ontoolcancelled = ({ reason }) => {
    if (revision !== hostRevision) return;
    state.status = 'cancelled';
    state.statusNote = reason || 'Tool execution was cancelled.';
    renderAll();
  };

  app.onhostcontextchanged = (ctx) => {
    applyHostContext(ctx, false);
  };

  void (async () => {
    try {
      await app.connect();
      state.connected = true;
      const ctx = app.getHostContext();
      if (ctx) {
        applyHostContext(ctx, true);
      }
      applyCapabilities(app.getHostCapabilities());
      renderHeaderControls();
    } catch {
      // Graceful fallback if loaded inside a non-MCP preview iframe
      state.standalone = true;
      state.connected = false;
      state.payload = structuredClone(DEMO_PAYLOAD);
      state.code = state.payload.code;
      state.input = state.payload.input;
      state.status = computeDerivedStatus(state.payload);
      state.statusNote = null;
      renderAll();
    }
  })();
}

bootstrap();
