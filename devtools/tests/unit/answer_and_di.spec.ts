import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import StudioApp from '@/components/StudioApp.vue';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import { detectAsciiGrid, normalizeAnswerOutput } from '@/core/domain/answer';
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

describe('Answer Normalizer, ASCII-Art Detector & Vue 3.5 Native DI Mount', () => {
  it('normalizes bare and prefixed answers from part stdout', () => {
    expect(normalizeAnswerOutput('42\n')).toBe('42');
    expect(normalizeAnswerOutput('debug trace\npart1: 125968030\n')).toBe('125968030');
    expect(normalizeAnswerOutput('Part 2 = 40129375')).toBe('40129375');
    expect(normalizeAnswerOutput('Ответ: ABCDEF')).toBe('ABCDEF');
    expect(normalizeAnswerOutput('   \n  ')).toBeNull();
  });

  it('detects multi-line ASCII-art pixel banners and ignores scalar answers', () => {
    const banner = [
      '####..##..',
      '#....#..#.',
      '###..#....',
      '#....#....',
      '#....#..#.',
      '#.....##..',
    ].join('\n');
    const detected = detectAsciiGrid(banner);
    expect(detected).not.toBeNull();
    expect(detected?.width).toBe(10);
    expect(detected?.height).toBe(6);

    expect(detectAsciiGrid('12345\n')).toBeNull();
  });

  it('mounts StudioApp cleanly with Vue 3.5 InjectionKey DI mocks', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const fakeWasm: IWasmRunner = {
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
      runSuite: vi.fn(async () => ({
        check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
        results: [],
        cancelled: false,
      })),
      kill: vi.fn(),
      dispose: vi.fn(),
    };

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

    expect(wrapper.get('[data-testid="day-badge"]').text()).toContain('2026');
    expect(wrapper.get('[data-testid="day-badge"]').text()).toContain('День 3');
    expect(wrapper.findAll('[data-testid="lore-group"]').length).toBeGreaterThan(0);
    expect(wrapper.find('[data-testid="algo-card-sparse-vec-comb"]').exists()).toBe(true);

    wrapper.unmount();
    expect(fakeWasm.dispose).toHaveBeenCalledTimes(1);
  });
});
