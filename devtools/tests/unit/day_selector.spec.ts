import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import StudioApp from '@/components/StudioApp.vue';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import type { AvailableDay, AvailableYear } from '@/core/domain/schemas';
import {
  computeFallbackAvailableDays,
  computeFallbackAvailableYears,
  DomPuzzleExtractor,
  extractAvailableDaysFromDocument,
  extractAvailableYearsFromDocument,
} from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import type { IAocPageClient, IWasmRunner } from '@/core/ports';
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

function parseDoc(html: string): Document {
  return new DOMParser().parseFromString(html, 'text/html');
}

function makeFakeWasm(): IWasmRunner {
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
    runSuite: vi.fn(async () => ({
      check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
      results: [],
      cancelled: false,
    })),
    kill: vi.fn(),
    dispose: vi.fn(),
  };
}

describe('Calendar Available Days & Years Extraction + EST Fallback', () => {
  it('extracts only unlocked <a> days, ignores locked <span> and sponsor links, and sorts ascending', () => {
    const doc = parseDoc(`
      <html><body>
        <header><h1 class="title-event"><a href="/2026">2026</a></h1></header>
        <main>
          <pre class="calendar">
            <a aria-label="Day 3" href="/2026/day/3" class="calendar-day3">3</a>
            <a aria-label="Day 1, two stars" href="/2026/day/1" class="calendar-day1 calendar-verycomplete">1 **</a>
            <a aria-label="Day 2, one star" href="/2026/day/2" class="calendar-day2 calendar-complete">2 *</a>
            <a href="/2026/sponsors" class="sponsor">Sponsor</a>
            <a href="/2025/day/5" class="calendar-day5">Wrong year</a>
            <a href="/2026/day/4" class="calendar-day4 calendar-locked">Locked anchor</a>
            <span aria-label="Day 4" class="calendar-day4">4</span>
            <span aria-label="Day 12" class="calendar-day12">12</span>
          </pre>
        </main>
      </body></html>
    `);

    const result = extractAvailableDaysFromDocument(doc, 2026);
    expect(result.hasCalendar).toBe(true);
    expect(result.days).toEqual([
      { day: 1, stars: 2 },
      { day: 2, stars: 1 },
      { day: 3, stars: 0 },
    ]);
  });

  it('extracts available years including active year linked via href="/" from /events and computes EST fallback years', () => {
    const eventsDoc = parseDoc(`
      <html><body><main>
        <div class="eventlist-event"><a href="/">[2026]</a> <span class="star-count"> 4*</span></div>
        <div class="eventlist-event"><a href="/2024">[2024]</a> <span class="star-count">50*</span></div>
        <div class="eventlist-event"><a href="/2025">[2025]</a> <span class="star-count">24*</span></div>
        <div class="eventlist-event"><a href="/2015">[2015]</a></div>
        <div class="eventlist-event"><a href="/2026/about">[About]</a></div>
      </main></body></html>
    `);
    const parsed = extractAvailableYearsFromDocument(eventsDoc);
    expect(parsed.hasEventsList).toBe(true);
    expect(parsed.years).toEqual([
      { year: 2026, maxDays: 12, maxStars: 24, stars: 4 },
      { year: 2025, maxDays: 12, maxStars: 24, stars: 24 },
      { year: 2024, maxDays: 25, maxStars: 50, stars: 50 },
      { year: 2015, maxDays: 25, maxStars: 50, stars: null },
    ]);

    // Nov 30 EST -> latest finished year is 2025
    const beforeDec = Date.UTC(2026, 11, 1, 4, 30, 0);
    const fallbackBefore = computeFallbackAvailableYears(null, beforeDec);
    expect(fallbackBefore[0]?.year).toBe(2025);
    expect(fallbackBefore[fallbackBefore.length - 1]?.year).toBe(2015);

    // Dec 1 EST -> includes 2026
    const afterDec = Date.UTC(2026, 11, 1, 5, 1, 0);
    const fallbackAfter = computeFallbackAvailableYears(null, afterDec);
    expect(fallbackAfter[0]?.year).toBe(2026);
    expect(fallbackAfter).toHaveLength(12);
  });

  it('detects stars via aria-label fallback and returns hasCalendar=false on puzzle pages', () => {
    const ariaDoc = parseDoc(`
      <pre class="calendar">
        <a aria-label="Day 25, two stars" href="/2023/day/25">25</a>
        <a aria-label="Day 10, one star" href="/2023/day/10">10</a>
      </pre>
    `);
    const res = extractAvailableDaysFromDocument(ariaDoc, 2023);
    expect(res.hasCalendar).toBe(true);
    expect(res.days).toEqual([
      { day: 10, stars: 1 },
      { day: 25, stars: 2 },
    ]);

    const puzzleDoc = parseDoc('<main><article class="day-desc"><h2>--- Day 1 ---</h2></article></main>');
    expect(extractAvailableDaysFromDocument(puzzleDoc, 2026)).toEqual({
      hasCalendar: false,
      days: [],
    });
  });

  it('computes EST-accurate fallback unlocked days across eras and unlock boundaries', () => {
    const dec3Est = Date.UTC(2026, 11, 3, 19, 0, 0);
    expect(computeFallbackAvailableDays(2026, 3, 1, dec3Est)).toEqual([
      { day: 1, stars: 0 },
      { day: 2, stars: 0 },
      { day: 3, stars: 1 },
    ]);
    expect(computeFallbackAvailableDays(2025, null, 0, dec3Est)).toHaveLength(12);
    expect(computeFallbackAvailableDays(2023, null, 0, dec3Est)).toHaveLength(25);

    const beforeUnlock = Date.UTC(2026, 11, 1, 4, 30, 0);
    expect(computeFallbackAvailableDays(2026, null, 0, beforeUnlock)).toEqual([]);

    const afterUnlock = Date.UTC(2026, 11, 1, 5, 1, 0);
    expect(computeFallbackAvailableDays(2026, null, 0, afterUnlock)).toEqual([
      { day: 1, stars: 0 },
    ]);
  });
});

describe('Stylized YearSelector & DaySelector Dropdowns', () => {
  it('lists only available days, supports keyboard selection, navigates AoC page, preserves per-day code, and switches years', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const fakeWasm = makeFakeWasm();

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

    // Unified pill contains both year and day
    const badge = wrapper.get('[data-testid="day-badge"]');
    expect(badge.text()).toContain('2026');
    expect(badge.text()).toContain('День 3');
    expect(badge.text()).toContain('/12');
    expect(wrapper.find('[data-testid="day-dropdown-menu"]').exists()).toBe(false);

    // Save custom code on Day 3 via template insert (starts debounce timer)
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="insert-template-tpl-sparse-vec2d"]')
      .trigger('click');

    // Open stylized day dropdown
    const dayTrigger = wrapper.get('[data-testid="day-trigger"]');
    await dayTrigger.trigger('click');
    await flushPromises();

    expect(wrapper.find('[data-testid="day-dropdown-menu"]').exists()).toBe(true);
    expect(wrapper.get('[data-testid="day-available-count"]').text().trim()).toBe('3/12');
    expect(wrapper.find('[data-testid="day-option-1"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="day-option-2"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="day-option-3"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="day-option-4"]').exists()).toBe(false);

    // Click Day 1 in dropdown -> navigates AoC page & updates studio state
    await wrapper.get('[data-testid="day-option-1"]').trigger('click');
    await flushPromises();

    expect(mockClient.lastNavigatedTarget).toEqual({
      year: 2026,
      day: 1,
      url: 'https://adventofcode.com/2026/day/1',
    });
    expect(wrapper.find('[data-testid="day-dropdown-menu"]').exists()).toBe(false);
    expect(wrapper.get('[data-testid="day-badge"]').text()).toContain('День 1');
    expect(wrapper.get('[data-testid="stars-badge"]').text()).toContain('Решено');

    // Verify Day 3's edited code was flushed atomically under code:2026-03 and did NOT overwrite 2026-01
    expect(await vault.getRecord('code', '2026-03')).toContain('part1:');
    expect(await vault.getRecord('code', '2026-01')).toBeUndefined();
    expect(await vault.get('codeByDay')).toBeUndefined();

    // Test keyboard navigation on day trigger: ArrowDown opens menu, ArrowDown -> Day 2, Enter selects
    await dayTrigger.trigger('keydown', { key: 'ArrowDown' });
    await flushPromises();
    expect(wrapper.find('[data-testid="day-dropdown-menu"]').exists()).toBe(true);
    await dayTrigger.trigger('keydown', { key: 'ArrowDown' });
    await dayTrigger.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(mockClient.lastNavigatedTarget?.url).toBe('https://adventofcode.com/2026/day/2');
    expect(wrapper.get('[data-testid="day-badge"]').text()).toContain('День 2');
    expect(wrapper.get('[data-testid="stars-badge"]').text()).toContain('Часть 2 открыта');

    // Open stylized Year dropdown and select 2025 -> navigates to https://adventofcode.com/2025
    const yearTrigger = wrapper.get('[data-testid="year-trigger"]');
    await yearTrigger.trigger('click');
    await flushPromises();

    expect(wrapper.find('[data-testid="year-dropdown-menu"]').exists()).toBe(true);
    expect(wrapper.get('[data-testid="year-available-count"]').text().trim()).toBe('12');
    expect(wrapper.find('[data-testid="year-option-2026"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="year-option-2025"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="year-option-2015"]').exists()).toBe(true);

    await wrapper.get('[data-testid="year-option-2025"]').trigger('click');
    await flushPromises();

    expect(mockClient.lastNavigatedTarget).toEqual({
      year: 2025,
      day: null,
      url: 'https://adventofcode.com/2025',
    });
    expect(wrapper.get('[data-testid="year-trigger"]').text()).toContain('2025');
    expect(wrapper.get('[data-testid="day-trigger"]').text()).toContain('Выбрать день');

    // Day dropdown now lists all 12 days of 2025
    await wrapper.get('[data-testid="day-trigger"]').trigger('click');
    await flushPromises();
    expect(wrapper.get('[data-testid="day-available-count"]').text().trim()).toBe('12/12');
    await wrapper.get('[data-testid="day-trigger"]').trigger('keydown', { key: 'Escape' });
    await flushPromises();
    expect(wrapper.find('[data-testid="day-dropdown-menu"]').exists()).toBe(false);

    wrapper.unmount();
  });

  it('shows stylized year + day dropdowns on AoC calendar page (day === null) and navigates to chosen day', async () => {
    const extractor = new DomPuzzleExtractor();
    const calendarDoc = parseDoc(`
      <html><body>
        <header><h1 class="title-event"><a href="/2026">2026</a></h1></header>
        <main><pre class="calendar">
          <a href="/2026/day/1" class="calendar-day1 calendar-verycomplete">1</a>
          <a href="/2026/day/2" class="calendar-day2 calendar-complete">2</a>
          <span class="calendar-day3">3</span>
        </pre></main>
      </body></html>
    `);
    const calendarSnap = extractor.extract(calendarDoc, 'https://adventofcode.com/2026');
    const navigated: Array<{ year: number; day: number | null }> = [];

    const calendarClient: IAocPageClient = {
      getSnapshot: async () => calendarSnap,
      getAvailableYears: async (): Promise<AvailableYear[]> => [
        { year: 2026, maxDays: 12, maxStars: 24, stars: 3 },
        { year: 2025, maxDays: 12, maxStars: 24, stars: 24 },
      ],
      getAvailableDays: async (): Promise<AvailableDay[]> => calendarSnap.calendarDays ?? [],
      navigateToYear: async (year) => {
        navigated.push({ year, day: null });
      },
      navigateToDay: async (year, day) => {
        navigated.push({ year, day });
      },
      fetchPersonalInput: async () => '',
      highlightSourceNode: async () => undefined,
      fillAnswerInput: async () => ({ ok: false }),
      submitAnswer: async () => ({ ok: false, verdict: 'unknown', message: '' }),
      onSnapshotChanged: () => () => undefined,
    };

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: extractor,
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: makeFakeWasm(),
          [PAGE_CLIENT_KEY as symbol]: calendarClient,
          [VAULT_KEY as symbol]: new InMemoryStorageVault(),
          [HARNESS_CLIENT_KEY as symbol]: null,
        },
      },
    });

    await flushPromises();

    expect(wrapper.get('[data-testid="year-trigger"]').text()).toContain('2026');
    const dayTrigger = wrapper.get('[data-testid="day-trigger"]');
    expect(dayTrigger.text()).toContain('Выбрать день');

    await dayTrigger.trigger('click');
    await flushPromises();

    expect(wrapper.get('[data-testid="day-available-count"]').text().trim()).toBe('2/12');
    await wrapper.get('[data-testid="day-option-2"]').trigger('click');
    await flushPromises();

    expect(navigated).toEqual([{ year: 2026, day: 2 }]);

    wrapper.unmount();
  });
});
