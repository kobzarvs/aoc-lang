import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import StudioApp from '@/components/StudioApp.vue';
import { normalizeModuleFilename } from '@/composables/useStudioState';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import type { IWasmRunner } from '@/core/ports';
import { FallbackGlossaryTranslator } from '@/core/translator/fallbackTranslator';
import {
  ADVISOR_KEY,
  EXTRACTOR_KEY,
  HARNESS_CLIENT_KEY,
  PAGE_CLIENT_KEY,
  PURIFIER_KEY,
  TRANSLATOR_KEY,
  VAULT_KEY,
  WASM_RUNNER_KEY,
} from '@/di/keys';

describe('Studio Profile Selector & Multi-file VFS Modules', () => {
  it('normalizes module filenames and rejects unsafe paths', () => {
    expect(normalizeModuleFilename('./helper')).toBe('helper.aoc');
    expect(normalizeModuleFilename('helper.aoc')).toBe('helper.aoc');
    expect(normalizeModuleFilename('/utils/math')).toBe('utils/math.aoc');
    expect(normalizeModuleFilename('')).toBeNull();
    expect(normalizeModuleFilename('../secret.aoc')).toBeNull();
    expect(normalizeModuleFilename('main.aoc')).toBeNull();
    expect(normalizeModuleFilename('././main')).toBeNull();
    expect(normalizeModuleFilename('util//./x')).toBe('util/x.aoc');
    expect(normalizeModuleFilename('day01', 'day01')).toBeNull();
    expect(normalizeModuleFilename('sub/../day01', 'day01')).toBeNull();
    expect(normalizeModuleFilename('bad\\path.aoc')).toBeNull();
  });

  it('defaults to AoC profile, switches Core/AoC profile, manages VFS module tabs with single CodeEditor, and passes project options to WASM', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day1');
    const lintSpy = vi.fn(async (blockName: string) => ({
      ok: true,
      block_name: blockName,
      diagnostics: [],
      warnings: [],
      symbols: [],
    }));
    const checkSpy = vi.fn(async () => ({
      ok: true,
      diagnostics: [],
      warnings: [],
      generated_rust: 'fn main() {}',
    }));
    const runSuiteSpy = vi.fn(async () => ({
      check: { ok: true, diagnostics: [], warnings: [], generated_rust: '' },
      results: [],
      cancelled: false,
    }));
    const fakeWasm: IWasmRunner = {
      init: vi.fn(async () => undefined),
      lint: lintSpy,
      check: checkSpy,
      runSuite: runSuiteSpy,
      kill: vi.fn(),
      dispose: vi.fn(),
    };

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [VAULT_KEY]: vault,
          [PAGE_CLIENT_KEY]: mockClient,
          [HARNESS_CLIENT_KEY]: mockClient,
          [EXTRACTOR_KEY]: new DomPuzzleExtractor(),
          [PURIFIER_KEY]: new DeterministicBriefPurifier(),
          [ADVISOR_KEY]: new OfflineAlgorithmAdvisor(),
          [TRANSLATOR_KEY]: new FallbackGlossaryTranslator(),
          [WASM_RUNNER_KEY]: fakeWasm,
        },
      },
    });

    await flushPromises();

    // Default profile is 'aoc' and only 1 CodeEditor is mounted
    const profileSelect = wrapper.get<HTMLSelectElement>('[data-testid="profile-select"]');
    expect(profileSelect.element.value).toBe('aoc');
    expect(wrapper.findAll('[data-testid="code-editor"]')).toHaveLength(1);
    expect(lintSpy).toHaveBeenCalledWith('day01', expect.any(String));

    // Switch profile to 'core'
    lintSpy.mockClear();
    await profileSelect.setValue('core');
    await flushPromises();
    expect(profileSelect.element.value).toBe('core');
    expect(await vault.getRecord('profile', '2026-01')).toBe('core');
    expect(lintSpy).toHaveBeenCalledWith(
      'day01',
      expect.any(String),
      expect.objectContaining({ profile: 'core', files: {} }),
    );

    // Add a VFS module `helper.aoc`
    lintSpy.mockClear();
    await wrapper.get('[data-testid="add-vfs-file-btn"]').trigger('click');
    await wrapper.get('[data-testid="new-vfs-filename-input"]').setValue('./helper');
    await wrapper.get('[data-testid="confirm-vfs-file-btn"]').trigger('click');
    await flushPromises();

    const helperTab = wrapper.get('[data-testid="tab-vfs-helper.aoc"]');
    expect(helperTab.attributes('aria-selected')).toBe('true');
    expect(wrapper.get('[data-testid="tab-aoc"]').attributes('aria-selected')).toBe('false');
    expect(wrapper.findAll('[data-testid="code-editor"]')).toHaveLength(1);

    const storedFiles = await vault.getRecord('projectFiles', '2026-01');
    expect(storedFiles).toBeDefined();
    expect(Object.keys(storedFiles ?? {})).toEqual(['helper.aoc']);
    expect(storedFiles?.['helper.aoc']).toContain('pub fn helper(x: int) -> int:');
    expect(storedFiles?.['helper.aoc']).toContain('return x + 1');

    // Switch to generated.rs forwards profile & VFS files to check()
    checkSpy.mockClear();
    await wrapper.get('[data-testid="tab-rust"]').trigger('click');
    await flushPromises();
    expect(checkSpy).toHaveBeenCalledWith(
      'day01',
      expect.any(String),
      expect.objectContaining({
        profile: 'core',
        files: expect.objectContaining({ 'helper.aoc': expect.any(String) }),
      }),
    );

    const writeText=vi.fn(async (_text:string)=>undefined);
    Object.defineProperty(navigator,'clipboard',{value:{writeText},configurable:true});
    await wrapper.get('[data-testid="copy-rust-btn"]').trigger('click');
    await flushPromises();
    expect(writeText).toHaveBeenCalledWith('fn main() {}');
    writeText.mockClear();
    const pane = wrapper.getComponent({ name: 'PlaygroundPane' });
    checkSpy.mockImplementationOnce(async ()=>{
      pane.vm.$emit('updateProjectFile','helper.aoc','edited');
      return {ok:true,diagnostics:[],warnings:[],generated_rust:'stale'};
    });
    await wrapper.get('[data-testid="copy-rust-btn"]').trigger('click');
    await flushPromises();
    expect(writeText).not.toHaveBeenCalled();

    // Return to main AoC tab and close helper.aoc
    await wrapper.get('[data-testid="tab-aoc"]').trigger('click');
    await wrapper.get('[data-testid="close-vfs-helper.aoc"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="tab-vfs-helper.aoc"]').exists()).toBe(false);
    expect(await vault.getRecord('projectFiles', '2026-01')).toEqual({});

    wrapper.unmount();
  });

  it('isolates module history, pending saves and day changes', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day1');
    const lintSpy = vi.fn(async (blockName: string) => ({
      ok: true,
      block_name: blockName,
      diagnostics: [],
      warnings: [],
      symbols: [],
    }));
    const checkSpy = vi.fn(async () => ({
      ok: true,
      diagnostics: [],
      warnings: [],
      generated_rust: 'fn main() {}',
    }));
    const runSuiteSpy = vi.fn(async () => ({
      check: { ok: true, diagnostics: [], warnings: [], generated_rust: '' },
      results: [],
      cancelled: false,
    }));
    const fakeWasm: IWasmRunner = {
      init: vi.fn(async () => undefined),
      lint: lintSpy,
      check: checkSpy,
      runSuite: runSuiteSpy,
      kill: vi.fn(),
      dispose: vi.fn(),
    };

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [VAULT_KEY]: vault,
          [PAGE_CLIENT_KEY]: mockClient,
          [HARNESS_CLIENT_KEY]: mockClient,
          [EXTRACTOR_KEY]: new DomPuzzleExtractor(),
          [PURIFIER_KEY]: new DeterministicBriefPurifier(),
          [ADVISOR_KEY]: new OfflineAlgorithmAdvisor(),
          [TRANSLATOR_KEY]: new FallbackGlossaryTranslator(),
          [WASM_RUNNER_KEY]: fakeWasm,
        },
      },
    });

    await flushPromises();

    // Add a VFS module `helper.aoc`
    lintSpy.mockClear();
    await wrapper.get('[data-testid="add-vfs-file-btn"]').trigger('click');
    await wrapper.get('[data-testid="new-vfs-filename-input"]').setValue('./helper');
    await wrapper.get('[data-testid="confirm-vfs-file-btn"]').trigger('click');
    await flushPromises();

    const helperTab = wrapper.get('[data-testid="tab-vfs-helper.aoc"]');
    expect(helperTab.attributes('aria-selected')).toBe('true');
    expect(wrapper.get('[data-testid="tab-aoc"]').attributes('aria-selected')).toBe('false');
    expect(wrapper.findAll('[data-testid="code-editor"]')).toHaveLength(1);

    const storedFiles = await vault.getRecord('projectFiles', '2026-01');
    expect(storedFiles).toBeDefined();
    expect(Object.keys(storedFiles ?? {})).toEqual(['helper.aoc']);
    expect(storedFiles?.['helper.aoc']).toContain('pub fn helper(x: int) -> int:');
    expect(storedFiles?.['helper.aoc']).toContain('return x + 1');


    const pane = wrapper.getComponent({ name: 'PlaygroundPane' });
    const { EditorView } = await import('@codemirror/view');
    const { undo } = await import('@codemirror/commands');
    const view = EditorView.findFromDOM(wrapper.get('.cm-content').element as HTMLElement)!;
    expect(undo(view)).toBe(false);
    view.dispatch({changes:{from:0,to:view.state.doc.length,insert:'EDIT'}});
    await flushPromises();
    await wrapper.get('[data-testid="tab-aoc"]').trigger('click');
    await flushPromises();
    expect(undo(view)).toBe(false);
    await helperTab.trigger('click');
    await flushPromises();
    expect(undo(view)).toBe(true);
    await flushPromises();
    expect(view.state.doc.toString()).toContain('pub fn helper');
    await vault.setRecord('projectFiles','2026-02',{'b.aoc':'DAY2'});
    pane.vm.$emit('updateProjectFile','helper.aoc','EDIT');
    pane.vm.$emit('removeProjectFile','helper.aoc');
    await mockClient.navigateToDay(2026,2);
    await flushPromises();
    await new Promise(resolve=>window.setTimeout(resolve,350));
    expect(await vault.getRecord('projectFiles','2026-01')).toEqual({});
    const set = vi.spyOn(vault,'setRecord');
    set.mockRejectedValueOnce(new Error('quota'));
    pane.vm.$emit('updateProjectFile','b.aoc','retry');
    await flushPromises();
    expect(wrapper.find('[data-testid="save-error-banner"]').exists()).toBe(true);
    await wrapper.get('[data-testid="retry-save-btn"]').trigger('click');
    await flushPromises();
    expect(await vault.getRecord('projectFiles','2026-02')).toEqual({'b.aoc':'retry'});
    pane.vm.$emit('updateProjectFile','b.aoc','last');
    window.dispatchEvent(new Event('pagehide'));
    wrapper.unmount();
    await flushPromises();
    expect(await vault.getRecord('projectFiles','2026-02')).toEqual({'b.aoc':'last'});
  });

  it('filters CodeEditor diagnostics/warnings by active file and awaits nextTick before jumping across VFS tabs', async () => {
    const PlaygroundPane = (await import('@/components/PlaygroundPane.vue')).default;
    const CodeEditorStub = {
      name: 'CodeEditor',
      props: ['modelValue', 'diagnostics', 'warnings', 'theme', 'symbols', 'profile', 'readOnly'],
      template: '<div data-testid="code-editor-stub">{{ modelValue }}</div>',
      methods: {
        jumpToLine(line: number) {
          jumpedWith.push({ line, doc: (this as unknown as { modelValue: string }).modelValue });
        },
      },
    };
    const jumpedWith: Array<{ line: number; doc: string }> = [];

    const wrapper = mount(PlaygroundPane, {
      props: {
        code: 'import ./helper\nfn main():\n    pass\n',
        generatedRust: '',
        blockName: 'day01',
        profile: 'core',
        projectFiles: {
          'helper.aoc': 'pub fn helper(x: int) -> int:\n    return x + "bad"\n',
        },
        activeFile: null,
        theme: 'dark',
        diagnostics: [
          { line: 2, col: 5, stage: 'type', file: '././helper.aoc', message: 'Ошибка в helper.aoc' },
          { line: 3, col: 5, stage: 'type', file: 'main.aoc', message: 'Ошибка в main.aoc' },
        ],
        warnings: [
          { line: 1, col: 1, stage: 'warning', file: 'helper.aoc', message: 'Warn helper' },
        ],
        symbols: [],
        lintOk: false,
        isRunning: false,
        wasmReady: true,
        'onUpdate:activeFile': (file: string | null) => {
          void wrapper.setProps({ activeFile: file });
        },
      },
      global: {
        stubs: {
          CodeEditor: CodeEditorStub,
        },
      },
    });

    // When activeFile is null (main.aoc), CodeEditor only receives main.aoc diagnostics & no helper.aoc warnings,
    // while diagnostics tray still displays all diagnostics so the user can click to jump.
    const editorComp = wrapper.findComponent(CodeEditorStub);
    expect(editorComp.props('diagnostics')).toEqual([
      { line: 3, col: 5, stage: 'type', file: 'main.aoc', message: 'Ошибка в main.aoc' },
    ]);
    expect(editorComp.props('warnings')).toEqual([]);
    expect(wrapper.findAll('.diag-tray .diag-row')).toHaveLength(3);

    // Click the helper.aoc diagnostic row: switches activeFile to helper.aoc, awaits nextTick, then jumps on the helper.aoc doc!
    await wrapper.findAll('.diag-tray .diag-row')[0]!.trigger('click');
    await flushPromises();
    expect(jumpedWith).toEqual([
      {
        line: 2,
        doc: 'pub fn helper(x: int) -> int:\n    return x + "bad"\n',
      },
    ]);
    expect(editorComp.props('diagnostics')).toEqual([
      { line: 2, col: 5, stage: 'type', file: '././helper.aoc', message: 'Ошибка в helper.aoc' },
    ]);
    expect(editorComp.props('warnings')).toEqual([
      { line: 1, col: 1, stage: 'warning', file: 'helper.aoc', message: 'Warn helper' },
    ]);

    wrapper.unmount();
  });
});
