import {
  RawPuzzleSnapshotSchema,
  type AnswerSubmitResult,
  type AvailableDay,
  type AvailableDaysFetchResult,
  type AvailableYear,
  type AvailableYearsFetchResult,
  type RawPuzzleSnapshot,
} from '../core/domain/schemas';
import {
  computeFallbackAvailableDays,
  computeFallbackAvailableYears,
} from '../core/extractor/domExtractor';
import { isAllowedAocTabUrl } from '../core/messaging/mv3Policy';
import type { IAocPageClient, IStorageVault } from '../core/ports';

interface PanelRelayResponse<T = unknown> {
  ok: boolean;
  data?: T;
  error?: string;
}

const CALENDAR_CACHE_TTL_MS = 120_000;
const MAX_CACHED_PERSONAL_INPUTS = 25;
const PORT_RECONNECT_BASE_MS = 350;
const PORT_RECONNECT_MAX_MS = 8_000;
const RELAY_TIMEOUT_MS = 15_000;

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
  private reconnectTimer: number | undefined;
  private reconnectAttempts = 0;
  private navSeq = 0;
  private disposed = false;
  private onNavigatedListener: ((url: string) => void) | null = null;

  constructor(private readonly vault: IStorageVault) {
    this.connectPort();
    this.bindNavigationListener();
  }

  private getTabId(): number {
    return chrome.devtools?.inspectedWindow?.tabId ?? -1;
  }

  private ensurePortConnected(): void {
    if (this.disposed || this.port) return;
    this.connectPort();
  }

  private schedulePortReconnect(): void {
    if (this.disposed) return;
    window.clearTimeout(this.reconnectTimer);
    const delay = Math.min(
      PORT_RECONNECT_MAX_MS,
      PORT_RECONNECT_BASE_MS * Math.pow(2, Math.min(this.reconnectAttempts, 5)),
    );
    this.reconnectAttempts += 1;
    this.reconnectTimer = window.setTimeout(() => {
      if (!this.disposed && !this.port) {
        this.connectPort();
      }
    }, delay);
  }

  private connectPort(): void {
    if (this.disposed) return;
    if (typeof chrome === 'undefined' || !chrome.runtime?.connect || !chrome.runtime.id) return;
    const tabId = this.getTabId();
    if (tabId < 0) return;

    try {
      const port = chrome.runtime.connect({ name: 'aoc-studio-panel' });
      this.port = port;
      this.reconnectAttempts = 0;
      port.postMessage({ type: 'PANEL_INIT', tabId });
      port.onMessage.addListener((msg: unknown) => {
        if (this.disposed) return;
        if (
          msg &&
          typeof msg === 'object' &&
          (msg as { type?: string }).type === 'AOC_SNAPSHOT_UPDATED' &&
          'snapshot' in msg
        ) {
          const parsed = RawPuzzleSnapshotSchema.safeParse(
            (msg as { snapshot?: unknown }).snapshot,
          );
          if (!parsed.success) return;
          this.navSeq += 1;
          window.clearTimeout(this.navFallbackTimer);
          const snap = parsed.data;
          this.lastSnapshot = snap;
          this.syncSnapshotIntoCache(snap);
          for (const fn of this.listeners) fn(snap);
        }
      });
      port.onDisconnect.addListener(() => {
        if (this.port === port) {
          this.port = null;
        }
        if (!this.disposed) {
          this.schedulePortReconnect();
        }
      });
    } catch {
      this.port = null;
      if (!this.disposed) {
        this.schedulePortReconnect();
      }
    }
  }

  private bindNavigationListener(): void {
    if (typeof chrome === 'undefined' || !chrome.devtools?.network?.onNavigated) return;
    this.onNavigatedListener = (url: string) => {
      if (this.disposed) return;
      if (!isAllowedAocTabUrl(url)) return;
      this.ensurePortConnected();
      const targetKey = normalizeAocUrl(url);
      if (this.lastSnapshot && normalizeAocUrl(this.lastSnapshot.url) === targetKey) {
        return;
      }

      const seq = ++this.navSeq;
      window.clearTimeout(this.navFallbackTimer);
      const attemptSync = (attempt: number) => {
        if (this.disposed || seq !== this.navSeq) return;
        if (this.lastSnapshot && normalizeAocUrl(this.lastSnapshot.url) === targetKey) {
          return;
        }
        this.getSnapshot()
          .then((snap) => {
            if (this.disposed || seq !== this.navSeq) return;
            if (normalizeAocUrl(snap.url) === targetKey || attempt >= 3) {
              for (const fn of this.listeners) fn(snap);
            } else {
              this.navFallbackTimer = window.setTimeout(() => attemptSync(attempt + 1), 400);
            }
          })
          .catch(() => {
            if (!this.disposed && seq === this.navSeq && attempt < 4) {
              this.navFallbackTimer = window.setTimeout(() => attemptSync(attempt + 1), 400);
            }
          });
      };

      this.navFallbackTimer = window.setTimeout(() => attemptSync(0), 500);
    };
    chrome.devtools.network.onNavigated.addListener(this.onNavigatedListener);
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
    const resp = await new Promise<PanelRelayResponse<T>>((resolve, reject) => {
      const timer = globalThis.setTimeout(() => {
        reject(new Error('Превышено время ожидания ответа от вкладки Advent of Code'));
      }, RELAY_TIMEOUT_MS);
      chrome.runtime
        .sendMessage({
          type: 'PANEL_RELAY',
          tabId,
          payload,
        })
        .then(
          (val) => {
            globalThis.clearTimeout(timer);
            resolve(val as PanelRelayResponse<T>);
          },
          (err) => {
            globalThis.clearTimeout(timer);
            reject(err);
          },
        );
    });

    if (!resp?.ok) {
      throw new Error(resp?.error ?? 'Не удалось связаться со страницей adventofcode.com');
    }
    return resp.data as T;
  }

  async getSnapshot(): Promise<RawPuzzleSnapshot> {
    const raw = await this.relay<unknown>({ type: 'AOC_GET_SNAPSHOT' });
    const parsed = RawPuzzleSnapshotSchema.safeParse(raw);
    if (!parsed.success) {
      throw new Error('Получен повреждённый снимок страницы Advent of Code');
    }
    const snap = parsed.data;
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

  private async cachePersonalInput(cacheKey: string, inputText: string): Promise<void> {
    try {
      const knownOrder = (await this.vault.get('personalInputOrder').catch(() => undefined)) ?? [];
      const existingIds = (await this.vault.listRecordIds?.('personalInput').catch(() => [])) ?? [];
      const order: string[] = [];
      const seen = new Set<string>();
      for (const id of [...knownOrder, ...existingIds]) {
        if (id && id !== cacheKey && !seen.has(id)) {
          seen.add(id);
          order.push(id);
        }
      }

      // Proactively keep personal input cache bounded
      while (order.length >= MAX_CACHED_PERSONAL_INPUTS) {
        const oldest = order.shift();
        if (oldest) {
          await this.vault.removeRecord('personalInput', oldest).catch(() => undefined);
        }
      }

      // Write atomically; on quota error evict oldest cached inputs and retry
      let saved = false;
      while (!saved) {
        try {
          await this.vault.setRecord('personalInput', cacheKey, inputText);
          saved = true;
        } catch {
          const oldest = order.shift();
          if (!oldest) {
            break;
          }
          await this.vault.removeRecord('personalInput', oldest).catch(() => undefined);
        }
      }

      if (saved) {
        order.push(cacheKey);
        await this.vault.set('personalInputOrder', order).catch(() => undefined);
      }
    } catch {
      // Never fail personal input fetch when local cache write hits quota or sandbox limits
    }
  }

  async fetchPersonalInput(userHash: string, year: number, day: number): Promise<string> {
    const effectiveHash = userHash || this.lastSnapshot?.userHash || 'auth';
    const cacheKey = `${effectiveHash}:${year}:${day}`;
    try {
      const cached = await this.vault.getRecord('personalInput', cacheKey);
      if (cached !== undefined && cached.length > 0) {
        return cached;
      }
    } catch {
      // Fall through to live fetch if storage read fails
    }

    const inputText = await this.relay<string>({
      type: 'AOC_FETCH_INPUT',
      year,
      day,
    });
    await this.cachePersonalInput(cacheKey, inputText);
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
    year: number,
    day: number,
    part: 1 | 2,
    value: string,
  ): Promise<{ ok: boolean; reason?: string }> {
    return this.relay<{ ok: boolean; reason?: string }>({
      type: 'AOC_FILL_ANSWER',
      year,
      day,
      part,
      value,
    });
  }

  async submitAnswer(
    year: number,
    day: number,
    part: 1 | 2,
    value: string,
  ): Promise<AnswerSubmitResult> {
    return this.relay<AnswerSubmitResult>({
      type: 'AOC_SUBMIT_ANSWER',
      year,
      day,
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

  dispose(): void {
    this.disposed = true;
    this.navSeq += 1;
    window.clearTimeout(this.navFallbackTimer);
    window.clearTimeout(this.reconnectTimer);
    if (this.onNavigatedListener && typeof chrome !== 'undefined') {
      try {
        chrome.devtools?.network?.onNavigated?.removeListener?.(this.onNavigatedListener);
      } catch {
        // Ignore teardown errors
      }
      this.onNavigatedListener = null;
    }
    if (this.port) {
      try {
        this.port.disconnect();
      } catch {
        // Ignore teardown errors
      }
      this.port = null;
    }
    this.listeners.clear();
  }
}
