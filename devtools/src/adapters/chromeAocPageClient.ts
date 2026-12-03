import type {
  AnswerSubmitResult,
  AvailableDay,
  AvailableDaysFetchResult,
  AvailableYear,
  AvailableYearsFetchResult,
  RawPuzzleSnapshot,
} from '../core/domain/schemas';
import {
  computeFallbackAvailableDays,
  computeFallbackAvailableYears,
} from '../core/extractor/domExtractor';
import type { IAocPageClient, IStorageVault } from '../core/ports';

interface PanelRelayResponse<T = unknown> {
  ok: boolean;
  data?: T;
  error?: string;
}

const CALENDAR_CACHE_TTL_MS = 120_000;

function normalizeAocUrl(rawUrl: string): string {
  try {
    const parsed = new URL(rawUrl, 'https://adventofcode.com');
    const cleanPath = parsed.pathname.replace(/\/+$/, '') || '/';
    return `${parsed.origin}${cleanPath}`;
  } catch {
    return rawUrl.replace(/\/+$/, '');
  }
}

export class ChromeAocPageClient implements IAocPageClient {
  private readonly listeners = new Set<(snapshot: RawPuzzleSnapshot) => void>();
  private readonly availableDaysCache = new Map<
    string,
    { fetchedAt: number; days: AvailableDay[] }
  >();
  private readonly availableYearsCache = new Map<
    string,
    { fetchedAt: number; years: AvailableYear[] }
  >();
  private port: chrome.runtime.Port | null = null;
  private lastSnapshot: RawPuzzleSnapshot | null = null;
  private navFallbackTimer: number | undefined;

  constructor(private readonly vault: IStorageVault) {
    this.connectPort();
    this.bindNavigationListener();
  }

  private getTabId(): number {
    return chrome.devtools?.inspectedWindow?.tabId ?? -1;
  }

  private ensurePortConnected(): void {
    if (this.port) return;
    this.connectPort();
  }

  private connectPort(): void {
    if (typeof chrome === 'undefined' || !chrome.runtime?.connect || !chrome.runtime.id) return;
    const tabId = this.getTabId();
    if (tabId < 0) return;

    try {
      this.port = chrome.runtime.connect({ name: 'aoc-studio-panel' });
      this.port.postMessage({ type: 'PANEL_INIT', tabId });
      this.port.onMessage.addListener((msg: unknown) => {
        if (
          msg &&
          typeof msg === 'object' &&
          (msg as { type?: string }).type === 'AOC_SNAPSHOT_UPDATED' &&
          (msg as { snapshot?: RawPuzzleSnapshot }).snapshot
        ) {
          window.clearTimeout(this.navFallbackTimer);
          const snap = (msg as { snapshot: RawPuzzleSnapshot }).snapshot;
          this.lastSnapshot = snap;
          this.syncSnapshotIntoCache(snap);
          for (const fn of this.listeners) fn(snap);
        }
      });
      this.port.onDisconnect.addListener(() => {
        this.port = null;
      });
    } catch {
      this.port = null;
    }
  }

  private bindNavigationListener(): void {
    if (typeof chrome === 'undefined' || !chrome.devtools?.network?.onNavigated) return;
    chrome.devtools.network.onNavigated.addListener((url) => {
      if (!url.startsWith('https://adventofcode.com')) return;
      this.ensurePortConnected();
      const targetKey = normalizeAocUrl(url);
      if (this.lastSnapshot && normalizeAocUrl(this.lastSnapshot.url) === targetKey) {
        return;
      }

      window.clearTimeout(this.navFallbackTimer);
      const attemptSync = (attempt: number) => {
        if (this.lastSnapshot && normalizeAocUrl(this.lastSnapshot.url) === targetKey) {
          return;
        }
        this.getSnapshot()
          .then((snap) => {
            if (normalizeAocUrl(snap.url) === targetKey || attempt >= 3) {
              for (const fn of this.listeners) fn(snap);
            } else {
              this.navFallbackTimer = window.setTimeout(() => attemptSync(attempt + 1), 400);
            }
          })
          .catch(() => {
            if (attempt < 4) {
              this.navFallbackTimer = window.setTimeout(() => attemptSync(attempt + 1), 400);
            }
          });
      };

      this.navFallbackTimer = window.setTimeout(() => attemptSync(0), 500);
    });
  }

  private syncSnapshotIntoCache(snap: RawPuzzleSnapshot): void {
    if (snap.year === null) return;
    const cacheKey = `${snap.userHash}:${snap.year}`;

    if (snap.isCalendarPage && snap.calendarDays) {
      this.availableDaysCache.set(cacheKey, {
        fetchedAt: Date.now(),
        days: snap.calendarDays.map((item) => ({ ...item })),
      });
      return;
    }

    if (snap.isPuzzlePage && snap.day !== null) {
      const existing = this.availableDaysCache.get(cacheKey);
      if (!existing) return;
      const idx = existing.days.findIndex((item) => item.day === snap.day);
      if (idx >= 0) {
        existing.days[idx] = {
          ...existing.days[idx]!,
          stars: snap.stars,
          title: snap.title || existing.days[idx]!.title,
        };
      } else {
        existing.days = [
          ...existing.days,
          { day: snap.day, stars: snap.stars, title: snap.title || undefined },
        ].sort((a, b) => a.day - b.day);
      }
    }
  }

  private async relay<T>(payload: Record<string, unknown>): Promise<T> {
    this.ensurePortConnected();
    const tabId = this.getTabId();
    if (tabId < 0) {
      throw new Error('Вкладка Advent of Code не обнаружена');
    }
    const resp = (await chrome.runtime.sendMessage({
      type: 'PANEL_RELAY',
      tabId,
      payload,
    })) as PanelRelayResponse<T>;

    if (!resp?.ok) {
      throw new Error(resp?.error ?? 'Не удалось связаться со страницей adventofcode.com');
    }
    return resp.data as T;
  }

  async getSnapshot(): Promise<RawPuzzleSnapshot> {
    const snap = await this.relay<RawPuzzleSnapshot>({ type: 'AOC_GET_SNAPSHOT' });
    this.lastSnapshot = snap;
    this.syncSnapshotIntoCache(snap);
    return snap;
  }

  async getAvailableYears(options?: { forceRefresh?: boolean }): Promise<AvailableYear[]> {
    const userHash = this.lastSnapshot?.userHash ?? 'auth';
    if (!options?.forceRefresh) {
      const cached = this.availableYearsCache.get(userHash);
      if (cached && Date.now() - cached.fetchedAt < CALENDAR_CACHE_TTL_MS) {
        return cached.years.map((item) => ({ ...item }));
      }
    }

    try {
      const res = await this.relay<AvailableYearsFetchResult>({
        type: 'AOC_FETCH_AVAILABLE_YEARS',
      });
      if (res?.hasEventsList && res.years.length > 0) {
        const cloned = res.years.map((item) => ({ ...item }));
        this.availableYearsCache.set(userHash, {
          fetchedAt: Date.now(),
          years: cloned,
        });
        return cloned.map((item) => ({ ...item }));
      }
    } catch {
      // Fall back to deterministic EST-based list of AoC event years (2015..latest)
    }

    return computeFallbackAvailableYears(this.lastSnapshot?.year ?? null);
  }

  async getAvailableDays(
    year: number,
    options?: { forceRefresh?: boolean },
  ): Promise<AvailableDay[]> {
    const userHash = this.lastSnapshot?.userHash ?? 'auth';
    const cacheKey = `${userHash}:${year}`;

    if (!options?.forceRefresh) {
      const cached = this.availableDaysCache.get(cacheKey);
      if (cached && Date.now() - cached.fetchedAt < CALENDAR_CACHE_TTL_MS) {
        return cached.days.map((item) => ({ ...item }));
      }
    }

    try {
      const res = await this.relay<AvailableDaysFetchResult>({
        type: 'AOC_FETCH_AVAILABLE_DAYS',
        year,
      });
      if (res?.hasCalendar) {
        const cloned = res.days.map((item) => ({ ...item }));
        this.availableDaysCache.set(cacheKey, {
          fetchedAt: Date.now(),
          days: cloned,
        });
        if (this.lastSnapshot) {
          this.syncSnapshotIntoCache(this.lastSnapshot);
        }
        return (this.availableDaysCache.get(cacheKey)?.days ?? cloned).map((item) => ({
          ...item,
        }));
      }
    } catch {
      // Fall back to deterministic AoC EST unlock schedule
    }

    const sameYearSnap = this.lastSnapshot?.year === year ? this.lastSnapshot : null;
    return computeFallbackAvailableDays(
      year,
      sameYearSnap?.day ?? null,
      sameYearSnap?.stars ?? 0,
    );
  }

  async navigateToYear(year: number): Promise<void> {
    this.ensurePortConnected();
    const tabId = this.getTabId();
    if (tabId < 0) {
      throw new Error('Вкладка Advent of Code не обнаружена');
    }
    const resp = (await chrome.runtime.sendMessage({
      type: 'PANEL_NAVIGATE_YEAR',
      tabId,
      year,
    })) as PanelRelayResponse<{ url: string }>;

    if (!resp?.ok) {
      throw new Error(resp?.error ?? 'Не удалось перейти на выбранный год Advent of Code');
    }
  }

  async navigateToDay(year: number, day: number): Promise<void> {
    this.ensurePortConnected();
    const tabId = this.getTabId();
    if (tabId < 0) {
      throw new Error('Вкладка Advent of Code не обнаружена');
    }
    const resp = (await chrome.runtime.sendMessage({
      type: 'PANEL_NAVIGATE_DAY',
      tabId,
      year,
      day,
    })) as PanelRelayResponse<{ url: string }>;

    if (!resp?.ok) {
      throw new Error(resp?.error ?? 'Не удалось перейти на выбранный день Advent of Code');
    }
  }

  async fetchPersonalInput(year: number, day: number): Promise<string> {
    const userHash = this.lastSnapshot?.userHash ?? 'auth';
    const cacheKey = `${userHash}:${year}:${day}`;
    const existing = (await this.vault.get('personalInputByKey')) ?? {};
    const cached = existing[cacheKey];
    if (cached !== undefined && cached.length > 0) {
      return cached;
    }

    const inputText = await this.relay<string>({
      type: 'AOC_FETCH_INPUT',
      year,
      day,
    });
    await this.vault.set('personalInputByKey', {
      ...existing,
      [cacheKey]: inputText,
    });
    return inputText;
  }

  async highlightSourceNode(blockId: string | null): Promise<void> {
    try {
      await this.relay<void>({
        type: 'AOC_HIGHLIGHT_BLOCK',
        blockId,
      });
    } catch {
      // Non-fatal if tab navigated away
    }
  }

  async fillAnswerInput(
    part: 1 | 2,
    value: string,
  ): Promise<{ ok: boolean; reason?: string }> {
    return this.relay<{ ok: boolean; reason?: string }>({
      type: 'AOC_FILL_ANSWER',
      part,
      value,
    });
  }

  async submitAnswer(part: 1 | 2, value: string): Promise<AnswerSubmitResult> {
    return this.relay<AnswerSubmitResult>({
      type: 'AOC_SUBMIT_ANSWER',
      part,
      value,
    });
  }

  onSnapshotChanged(listener: (snapshot: RawPuzzleSnapshot) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }
}
