import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import StudioApp from '@/components/StudioApp.vue';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import type { SuiteTestCaseInput } from '@/core/domain/schemas';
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

function makeStubWasm(answerBox: { part1: string; part2: string }): IWasmRunner {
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
        const res = {
          caseId: c.id,
          label: c.label,
          kind: c.kind,
          partFilter: c.partFilter,
          status: 'done' as const,
          setupMs: 0.2,
          setupOutput: null,
          part1: {
            output: `${answerBox.part1}\n`,
            answer: answerBox.part1,
            ms: 0.4,
            interrupted: false,
          },
          part2: answerBox.part2
            ? {
                output: `${answerBox.part2}\n`,
                answer: answerBox.part2,
                ms: 0.3,
                interrupted: false,
              }
            : null,
          runtimeError: null,
          runtimeErrorLine: null,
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

    expect(mockClient.lastSubmittedAnswer).toEqual({ part: 1, value: '100' });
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
});
