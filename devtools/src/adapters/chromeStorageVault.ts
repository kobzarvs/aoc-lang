import type {
  RecordNamespace,
  RecordVaultSchema,
  VaultSchema,
} from '../core/domain/schemas';
import type { IStorageVault } from '../core/ports';

const LOCAL_PREFIX = 'aoc-studio:v1:';

const LEGACY_MAP_KEY: Partial<Record<RecordNamespace, keyof VaultSchema>> = {
  code: 'codeByDay',
  customTests: 'customTestsByDay',
  personalInput: 'personalInputByKey',
  submittedAnswers: 'submittedAnswersByKey',
  dayTitle: 'dayTitlesByKey',
};

function hasChromeStorage(): boolean {
  return (
    typeof chrome !== 'undefined' &&
    typeof chrome.storage !== 'undefined' &&
    typeof chrome.storage.local !== 'undefined'
  );
}

function toPlainJson<T>(value: T): T {
  if (value === undefined) return value;
  return JSON.parse(JSON.stringify(value)) as T;
}

function recordStorageKey(ns: RecordNamespace, id: string): string {
  return `${ns}:${id}`;
}

function hasOwn(obj: object, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

export class ChromeStorageVault implements IStorageVault {
  async get<K extends keyof VaultSchema>(key: K): Promise<VaultSchema[K] | undefined> {
    if (hasChromeStorage()) {
      const result = await chrome.storage.local.get(key);
      return result[key] as VaultSchema[K] | undefined;
    }
    try {
      const raw = globalThis.localStorage?.getItem(`${LOCAL_PREFIX}${String(key)}`);
      return raw ? (JSON.parse(raw) as VaultSchema[K]) : undefined;
    } catch {
      return undefined;
    }
  }

  async set<K extends keyof VaultSchema>(key: K, value: VaultSchema[K]): Promise<void> {
    const plain = toPlainJson(value);
    if (hasChromeStorage()) {
      await chrome.storage.local.set({ [key]: plain });
      return;
    }
    if (!globalThis.localStorage) return;
    globalThis.localStorage.setItem(`${LOCAL_PREFIX}${String(key)}`, JSON.stringify(plain));
  }

  async getRecord<N extends RecordNamespace>(
    ns: N,
    id: string,
  ): Promise<RecordVaultSchema[N] | undefined> {
    const key = recordStorageKey(ns, id);
    let direct: unknown;
    if (hasChromeStorage()) {
      const result = await chrome.storage.local.get(key);
      direct = result[key];
    } else {
      try {
        const raw = globalThis.localStorage?.getItem(`${LOCAL_PREFIX}${key}`);
        direct = raw ? JSON.parse(raw) : undefined;
      } catch {
        direct = undefined;
      }
    }
    if (direct !== undefined) {
      return direct as RecordVaultSchema[N];
    }

    const legacyKey = LEGACY_MAP_KEY[ns];
    if (!legacyKey) return undefined;
    const legacyMap = (await this.get(legacyKey)) as Record<string, unknown> | undefined;
    if (legacyMap && typeof legacyMap === 'object' && hasOwn(legacyMap, id)) {
      return legacyMap[id] as RecordVaultSchema[N] | undefined;
    }
    return undefined;
  }

  async setRecord<N extends RecordNamespace>(
    ns: N,
    id: string,
    value: RecordVaultSchema[N],
  ): Promise<void> {
    const key = recordStorageKey(ns, id);
    const plain = toPlainJson(value);
    if (hasChromeStorage()) {
      await chrome.storage.local.set({ [key]: plain });
      return;
    }
    if (!globalThis.localStorage) return;
    globalThis.localStorage.setItem(`${LOCAL_PREFIX}${key}`, JSON.stringify(plain));
  }

  async removeRecord<N extends RecordNamespace>(ns: N, id: string): Promise<void> {
    const key = recordStorageKey(ns, id);
    if (hasChromeStorage()) {
      if (typeof chrome.storage.local.remove === 'function') {
        await chrome.storage.local.remove(key);
      }
    } else {
      try {
        globalThis.localStorage?.removeItem(`${LOCAL_PREFIX}${key}`);
      } catch {
        // Ignore storage access errors in restricted contexts
      }
    }

    const legacyKey = LEGACY_MAP_KEY[ns];
    if (!legacyKey) return;
    const legacyMap = (await this.get(legacyKey)) as Record<string, unknown> | undefined;
    if (legacyMap && typeof legacyMap === 'object' && hasOwn(legacyMap, id)) {
      const nextMap: Record<string, unknown> = { ...legacyMap };
      delete nextMap[id];
      if (Object.keys(nextMap).length === 0) {
        if (hasChromeStorage()) {
          if (typeof chrome.storage.local.remove === 'function') {
            await chrome.storage.local.remove(String(legacyKey));
          } else {
            await this.set(legacyKey, nextMap as VaultSchema[typeof legacyKey]);
          }
        } else {
          try {
            globalThis.localStorage?.removeItem(`${LOCAL_PREFIX}${String(legacyKey)}`);
          } catch {
            // Ignore storage access errors in restricted contexts
          }
        }
      } else {
        await this.set(legacyKey, nextMap as VaultSchema[typeof legacyKey]);
      }
    }
  }

  async listRecordIds<N extends RecordNamespace>(ns: N): Promise<string[]> {
    const prefix = `${ns}:`;
    if (hasChromeStorage()) {
      const local = chrome.storage.local as typeof chrome.storage.local & {
        getKeys?: () => Promise<string[]>;
      };
      let keys: string[];
      if (typeof local.getKeys === 'function') {
        keys = await local.getKeys();
      } else {
        const all = await local.get(null);
        keys = Object.keys(all ?? {});
      }
      return keys.filter((k) => k.startsWith(prefix)).map((k) => k.slice(prefix.length));
    }

    const storage = globalThis.localStorage;
    if (!storage) return [];
    const fullPrefix = `${LOCAL_PREFIX}${prefix}`;
    const ids: string[] = [];
    for (let i = 0; i < storage.length; i += 1) {
      const k = storage.key(i);
      if (k && k.startsWith(fullPrefix)) {
        ids.push(k.slice(fullPrefix.length));
      }
    }
    return ids;
  }
}

export class InMemoryStorageVault implements IStorageVault {
  private readonly store = new Map<string, unknown>();

  async get<K extends keyof VaultSchema>(key: K): Promise<VaultSchema[K] | undefined> {
    const val = this.store.get(String(key));
    return val === undefined ? undefined : (toPlainJson(val) as VaultSchema[K]);
  }

  async set<K extends keyof VaultSchema>(key: K, value: VaultSchema[K]): Promise<void> {
    this.store.set(String(key), toPlainJson(value));
  }

  async getRecord<N extends RecordNamespace>(
    ns: N,
    id: string,
  ): Promise<RecordVaultSchema[N] | undefined> {
    const key = recordStorageKey(ns, id);
    if (this.store.has(key)) {
      return toPlainJson(this.store.get(key)) as RecordVaultSchema[N];
    }
    const legacyKey = LEGACY_MAP_KEY[ns];
    if (!legacyKey) return undefined;
    const legacyMap = this.store.get(String(legacyKey)) as Record<string, unknown> | undefined;
    if (legacyMap && typeof legacyMap === 'object' && hasOwn(legacyMap, id)) {
      return toPlainJson(legacyMap[id]) as RecordVaultSchema[N];
    }
    return undefined;
  }

  async setRecord<N extends RecordNamespace>(
    ns: N,
    id: string,
    value: RecordVaultSchema[N],
  ): Promise<void> {
    this.store.set(recordStorageKey(ns, id), toPlainJson(value));
  }

  async removeRecord<N extends RecordNamespace>(ns: N, id: string): Promise<void> {
    this.store.delete(recordStorageKey(ns, id));
    const legacyKey = LEGACY_MAP_KEY[ns];
    if (!legacyKey) return;
    const legacyMap = this.store.get(String(legacyKey)) as Record<string, unknown> | undefined;
    if (legacyMap && typeof legacyMap === 'object' && hasOwn(legacyMap, id)) {
      const nextMap: Record<string, unknown> = { ...legacyMap };
      delete nextMap[id];
      if (Object.keys(nextMap).length === 0) {
        this.store.delete(String(legacyKey));
      } else {
        this.store.set(String(legacyKey), nextMap);
      }
    }
  }

  async listRecordIds<N extends RecordNamespace>(ns: N): Promise<string[]> {
    const prefix = `${ns}:`;
    const ids: string[] = [];
    for (const k of this.store.keys()) {
      if (k.startsWith(prefix)) {
        ids.push(k.slice(prefix.length));
      }
    }
    return ids;
  }
}
