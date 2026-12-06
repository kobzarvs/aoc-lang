import { flushPromises, mount } from '@vue/test-utils';
import { types as nodeTypes } from 'node:util';
import { ref } from 'vue';
import { describe, expect, it, vi } from 'vitest';
import { ChromeStorageVault, InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import StudioApp from '@/components/StudioApp.vue';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import type { SuiteTestCaseInput, TestCase } from '@/core/domain/schemas';
import { classifyAocSubmitResponse, DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import type { IWasmRunner, SuiteRunHandlers } from '@/core/ports';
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

function makeStubWasm(answerBox: {
  part1: string;
  part2: string;
  part1FullOutput?: string;
  setupOutput?: string | null;
  runtimeError?: string | null;
}): IWasmRunner {
  return {
    init: vi.fn(async () => undefined),
    lint: vi.fn(async (blockName) => ({
      ok: true,
      block_name: blockName,
      diagnostics: [],
      symbols: [],
    })),
    check: vi.fn(async () => ({
      ok: true,
      diagnostics: [],
      generated_rust: 'fn main() {}',
    })),
    runSuite: vi.fn(
      async (
        _blockName: string,
        _source: string,
        cases: SuiteTestCaseInput[],
        handlers?: SuiteRunHandlers,
      ) => {
      const results = cases.map((c) => {
        const p1Out = answerBox.part1FullOutput ?? `${answerBox.part1}\n`;
        const p1Matched =
          c.expectedPart1 !== undefined ? answerBox.part1.trim() === c.expectedPart1.trim() : undefined;
        const p2Matched =
          c.expectedPart2 !== undefined ? answerBox.part2.trim() === c.expectedPart2.trim() : undefined;
        const status = answerBox.runtimeError
          ? ('error' as const)
          : c.kind === 'example' && (p1Matched !== undefined || p2Matched !== undefined)
            ? ((p1Matched ?? true) && (p2Matched ?? true) ? ('pass' as const) : ('fail' as const))
            : ('done' as const);
        const res = {
          caseId: c.id,
          label: c.label,
          kind: c.kind,
          partFilter: c.partFilter,
          status,
          setupMs: 0.2,
          setupOutput: answerBox.setupOutput ?? null,
          part1:
            c.partFilter === 0 || c.partFilter === 1
              ? {
                  output: p1Out,
                  answer: answerBox.part1,
                  expected: c.expectedPart1,
                  matched: p1Matched,
                  ms: 0.4,
                  interrupted: false,
                }
              : null,
          part2:
            (c.partFilter === 0 || c.partFilter === 2) && answerBox.part2
              ? {
                  output: `${answerBox.part2}\n`,
                  answer: answerBox.part2,
                  expected: c.expectedPart2,
                  matched: p2Matched,
                  ms: 0.3,
                  interrupted: false,
                }
              : null,
          runtimeError: answerBox.runtimeError ?? null,
          runtimeErrorLine: answerBox.runtimeError ? 3 : null,
        };
        handlers?.onCaseDone?.(res);
        return res;
      });
      return {
        check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
        results,
        cancelled: false,
      };
    }),
    kill: vi.fn(),
    dispose: vi.fn(),
  };
}

describe('AoC Answer Submit Verdict Classifier', () => {
  it('classifies official Advent of Code answer response HTML accurately', () => {
    expect(
      classifyAocSubmitResponse(
        '<main><article><p>That\'s the right answer! You are one gold star closer. <a href="/2026/day/3#part2">[Continue to Part Two]</a></p></article></main>',
      ).verdict,
    ).toBe('correct');

    expect(
      classifyAocSubmitResponse(
        '<main><article><p>That\'s not the right answer; your answer is too high. <a href="/2026/day/3">[Return to Day 3]</a></p></article></main>',
      ).verdict,
    ).toBe('too-high');

    expect(
      classifyAocSubmitResponse(
        '<main><article><p>That\'s not the right answer; your answer is too low.</p></article></main>',
      ).verdict,
    ).toBe('too-low');

    expect(
      classifyAocSubmitResponse(
        '<main><article><p>That\'s not the right answer. If you\'re stuck, make sure you\'re using the full input data.</p></article></main>',
      ).verdict,
    ).toBe('wrong');

    expect(
      classifyAocSubmitResponse(
        '<main><article><p>You gave an answer too recently; you have to wait after submitting an answer before trying again. You have 45s left to wait.</p></article></main>',
      ).verdict,
    ).toBe('cooldown');

    expect(
      classifyAocSubmitResponse(
        '<main><article><p>You don\'t seem to be solving the right level. Did you already complete it?</p></article></main>',
      ).verdict,
    ).toBe('already-solved');
  });
});

describe('Submit Button, VS Code Collapsible Left Sidebar & Full-Window Editor', () => {
  it('shows Submit next to Copy only for never-submitted results and hides it after submission', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const answerBox = { part1: '100', part2: '' };
    const fakeWasm = makeStubWasm(answerBox);

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: fakeWasm,
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    // Run personal input -> answer '100' has never been submitted -> Submit button is visible next to Copy
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="personal-card-run-btn"]')
      .trigger('click');
    await flushPromises();

    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="copy-answer-p1"]').exists(),
    ).toBe(true);
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists(),
    ).toBe(true);

    // First submit returns cooldown -> should NOT permanently hide Submit button
    mockClient.nextSubmitResponse = {
      ok: true,
      verdict: 'cooldown',
      message: 'You gave an answer too recently; you have 10s left to wait.',
    };
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]')
      .trigger('click');
    await flushPromises();
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists(),
    ).toBe(true);

    // Evaluated wrong submit ('too-high') -> records '100', hides Submit button, shows verdict badge
    mockClient.nextSubmitResponse = {
      ok: true,
      verdict: 'too-high',
      message: "That's not the right answer; your answer is too high.",
    };
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]')
      .trigger('click');
    await flushPromises();

    expect(mockClient.lastSubmittedAnswer).toEqual({
      year: 2026,
      day: 3,
      part: 1,
      value: '100',
    });
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists(),
    ).toBe(false);
    expect(
      wrapper.get('[data-testid="layout-wide"] [data-testid="submitted-badge-p1"]').text(),
    ).toContain('Слишком велико');

    // Re-running with the SAME answer '100' keeps Submit hidden
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="personal-card-run-btn"]')
      .trigger('click');
    await flushPromises();
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists(),
    ).toBe(false);

    // Re-running with a BRAND NEW answer '42' shows Submit again!
    answerBox.part1 = '42';
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="personal-card-run-btn"]')
      .trigger('click');
    await flushPromises();
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists(),
    ).toBe(true);

    // On an already-solved puzzle (2026-day1, 2*), Submit is NEVER shown
    mockClient.selectScenario('2026-day1');
    await flushPromises();
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="personal-card-run-btn"]')
      .trigger('click');
    await flushPromises();
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists(),
    ).toBe(false);
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p2"]').exists(),
    ).toBe(false);

    wrapper.unmount();
  });

  it('collapses/expands left sidebar sections like VS Code and expands editor to full window', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const fakeWasm = makeStubWasm({ part1: '14', part2: '' });

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: fakeWasm,
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    // Initially both left sections are open with horizontal sash between them
    const briefToggle = wrapper.get('[data-testid="layout-wide"] [data-testid="toggle-section-brief"]');
    const advisorToggle = wrapper.get('[data-testid="layout-wide"] [data-testid="toggle-section-advisor"]');
    expect(briefToggle.attributes('aria-expanded')).toBe('true');
    expect(advisorToggle.attributes('aria-expanded')).toBe('true');
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="left-sidebar-resizer"]').exists()).toBe(true);

    // Collapse Advisor -> Brief expands to fill, sash disappears, persisted in vault
    await advisorToggle.trigger('click');
    await flushPromises();
    expect(advisorToggle.attributes('aria-expanded')).toBe('false');
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="left-sidebar-resizer"]').exists()).toBe(false);
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="algo-card-sparse-vec-comb"]').exists()).toBe(false);
    expect(await vault.get('leftSidebarSections')).toEqual({ brief: true, advisor: false });

    // Collapse Brief too -> both collapsed
    await briefToggle.trigger('click');
    await flushPromises();
    expect(briefToggle.attributes('aria-expanded')).toBe('false');
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="brief-body"]').exists()).toBe(false);
    expect(await vault.get('leftSidebarSections')).toEqual({ brief: false, advisor: false });

    // Expand Advisor alone -> Advisor visible and fills sidebar
    await advisorToggle.trigger('click');
    await flushPromises();
    expect(advisorToggle.attributes('aria-expanded')).toBe('true');
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="algo-card-sparse-vec-comb"]').exists()).toBe(true);

    // Toggle full-window editor maximize -> hides left and right split panes, expands center
    const expandBtn = wrapper.get('[data-testid="layout-wide"] [data-testid="toggle-editor-expand-btn"]');
    expect(expandBtn.attributes('aria-pressed')).toBe('false');
    await expandBtn.trigger('click');
    await flushPromises();

    expect(expandBtn.attributes('aria-pressed')).toBe('true');
    expect(expandBtn.text()).toContain('Свернуть');
    expect(wrapper.get('[data-testid="split-pane-left"]').attributes('style')).toContain('display: none');
    expect(wrapper.get('[data-testid="split-pane-right"]').attributes('style')).toContain('display: none');
    expect(wrapper.get('[data-testid="split-pane-center"]').classes()).toContain('is-expanded');

    // Restore sidebars
    await expandBtn.trigger('click');
    await flushPromises();
    expect(expandBtn.attributes('aria-pressed')).toBe('false');
    expect(wrapper.get('[data-testid="split-pane-left"]').attributes('style')).not.toContain('display: none');
    expect(wrapper.get('[data-testid="split-pane-right"]').attributes('style')).not.toContain('display: none');

    wrapper.unmount();
  });

  it('opens collapsible, mouse-resizable full-output split pane under code when running a specific example', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const answerBox = {
      part1: '1',
      part2: '',
      part1FullOutput: 'debug line 1: corners=4\ndebug line 2: side=2\n1\n',
    };
    const fakeWasm = makeStubWasm(answerBox);

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: fakeWasm,
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    // Initially hidden; running ALL examples does not pop open the single-example split pane
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-pane"]').exists()).toBe(false);
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-examples-btn"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-pane"]').exists()).toBe(false);

    // Running a SPECIFIC example opens the split output pane with full multi-line stdout
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-case-p1-ex1"]').trigger('click');
    await flushPromises();

    const outputPane = wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-pane"]');
    expect(outputPane.isVisible()).toBe(true);
    expect(wrapper.get('[data-testid="layout-wide"] [data-testid="test-card-p1-ex1"]').classes()).toContain(
      'is-inspected',
    );
    expect(
      wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-pre"]').element.textContent,
    ).toBe(answerBox.part1FullOutput);
    expect(wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-lines"]').text()).toContain(
      '3 стр.',
    );
    expect(wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-status"]').text()).toBe(
      'PASS',
    );
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-resizer"]').exists()).toBe(
      true,
    );

    // Mouse drag on the horizontal sash resizes the split pane and persists height in vault
    const splitHost = wrapper.get('[data-testid="layout-wide"] [data-testid="playground-split-host"]');
    vi.spyOn(splitHost.element, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      top: 0,
      left: 0,
      right: 500,
      bottom: 507,
      width: 500,
      height: 507,
      toJSON: () => ({}),
    });

    const resizer = wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-resizer"]');
    resizer.element.dispatchEvent(
      new PointerEvent('pointerdown', { clientY: 300, button: 0, pointerType: 'mouse', pointerId: 1 }),
    );
    window.dispatchEvent(new PointerEvent('pointermove', { clientY: 200, pointerId: 1 }));
    window.dispatchEvent(new PointerEvent('pointerup', { clientY: 200, pointerId: 1 }));
    await flushPromises();

    expect(outputPane.attributes('style')).toContain('flex-basis: 58%');
    expect(await vault.get('exampleOutputSplitPct')).toBe(58);

    // Double-clicking the sash resets to default 38%
    await resizer.trigger('dblclick');
    await flushPromises();
    expect(outputPane.attributes('style')).toContain('flex-basis: 38%');
    expect(await vault.get('exampleOutputSplitPct')).toBe(38);

    // Keyboard ArrowUp resizes upward
    await resizer.trigger('keydown', { key: 'ArrowUp' });
    await flushPromises();
    expect(outputPane.attributes('style')).toContain('flex-basis: 42%');

    // Collapse hides output body & resizer, keeping docked header bar
    const toggleBtn = wrapper.get('[data-testid="layout-wide"] [data-testid="toggle-example-output"]');
    expect(toggleBtn.attributes('aria-expanded')).toBe('true');
    await toggleBtn.trigger('click');
    await flushPromises();

    expect(toggleBtn.attributes('aria-expanded')).toBe('false');
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-body"]').exists()).toBe(false);
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-resizer"]').exists()).toBe(
      false,
    );

    // Running another specific example while collapsed automatically re-expands and updates content
    answerBox.part1 = '5';
    answerBox.part1FullOutput = 'trace: dense 3x3\nfound=5\n5\n';
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-case-p1-ex4"]').trigger('click');
    await flushPromises();

    expect(toggleBtn.attributes('aria-expanded')).toBe('true');
    expect(
      wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-pre"]').element.textContent,
    ).toBe(answerBox.part1FullOutput);
    expect(wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-pane"]').attributes('style')).toContain(
      'flex-basis: 42%',
    );

    // Re-run directly from output pane header picks up updated output
    answerBox.part1FullOutput = 'rerun trace\n5\n';
    await wrapper.get('[data-testid="layout-wide"] [data-testid="rerun-example-output-btn"]').trigger('click');
    await flushPromises();
    expect(
      wrapper.get('[data-testid="layout-wide"] [data-testid="example-output-pre"]').element.textContent,
    ).toBe('rerun trace\n5\n');

    // Closing dismisses the split pane completely
    await wrapper.get('[data-testid="layout-wide"] [data-testid="close-example-output-btn"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-pane"]').exists()).toBe(false);

    // Switching day resets an open output pane cleanly
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-case-p1-ex1"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-pane"]').exists()).toBe(true);
    mockClient.selectScenario('2026-day1');
    await flushPromises();
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-pane"]').exists()).toBe(false);

    wrapper.unmount();
  });

  it('strips Vue reactive Proxy(Array) in ChromeStorageVault and recovers +Тест from object-corrupted storage', async () => {
    const rawChromeStore: Record<string, unknown> = {};
    const setSpy = vi.fn(async (items: Record<string, unknown>) => {
      Object.assign(rawChromeStore, items);
    });
    const getSpy = vi.fn(async (key: string) => ({ [key]: rawChromeStore[key] }));
    const prevChrome = (globalThis as Record<string, unknown>).chrome;
    (globalThis as Record<string, unknown>).chrome = {
      storage: { local: { set: setSpy, get: getSpy } },
    };

    try {
      const chromeVault = new ChromeStorageVault();
      const reactiveTests = ref<TestCase[]>([
        {
          id: 'custom-1',
          part: 1,
          label: 'Свой тест #1',
          input: '1 2 3',
          expectedAnswer: '6',
          confidence: 'custom',
          source: 'custom',
          contextSnippet: 'Пользовательский тест',
          isCustom: true,
        },
      ]);
      expect(nodeTypes.isProxy(reactiveTests.value)).toBe(true);

      await chromeVault.set('customTestsByDay', { '2026-05': reactiveTests.value });
      const storedMap = rawChromeStore.customTestsByDay as Record<string, unknown>;
      expect(Array.isArray(storedMap['2026-05'])).toBe(true);
      expect(nodeTypes.isProxy(storedMap['2026-05'])).toBe(false);
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }

    // Also simulate already-corrupted {"0": {...}} entry from prior chrome.storage Proxy serialization
    const vault = new InMemoryStorageVault();
    await vault.set('customTestsByDay', {
      '2026-03': {
        '0': {
          id: 'custom-legacy',
          part: 1,
          label: 'Свой тест #1',
          input: '99\n',
          expectedAnswer: '1',
          confidence: 'custom',
          source: 'custom',
          contextSnippet: 'Пользовательский тест',
          isCustom: true,
        },
      } as unknown as TestCase[],
    });

    const mockClient = new MockAocPageClient('2026-day3');
    const fakeWasm = makeStubWasm({ part1: '1', part2: '' });
    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: fakeWasm,
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    // Recovered legacy custom test renders without `S.value is not iterable`
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="test-card-custom-legacy"]').exists(),
    ).toBe(true);

    // Clicking `+ Тест` appends a second custom test without `S.value.push is not a function`
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="add-custom-test-btn"]')
      .trigger('click');
    await flushPromises();

    const healed = await vault.getRecord('customTests', '2026-03');
    expect(Array.isArray(healed)).toBe(true);
    expect(healed).toHaveLength(2);
    expect(healed?.[0]?.id).toBe('custom-legacy');
    expect(healed?.[1]?.label).toBe('Свой тест #2');

    wrapper.unmount();
  });
});
