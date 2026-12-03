import type { VaultSchema } from '../core/domain/schemas';
import type { IStorageVault } from '../core/ports';

const LOCAL_PREFIX = 'aoc-studio:v1:';

function hasChromeStorage(): boolean {
  return (
    typeof chrome !== 'undefined' &&
    typeof chrome.storage !== 'undefined' &&
    typeof chrome.storage.local !== 'undefined'
  );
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
    if (hasChromeStorage()) {
      await chrome.storage.local.set({ [key]: value });
      return;
    }
    try {
      globalThis.localStorage?.setItem(`${LOCAL_PREFIX}${String(key)}`, JSON.stringify(value));
    } catch {
      // Ignore quota errors in sandboxed/private tabs
    }
  }
}

export class InMemoryStorageVault implements IStorageVault {
  private readonly store = new Map<string, unknown>();

  async get<K extends keyof VaultSchema>(key: K): Promise<VaultSchema[K] | undefined> {
    return this.store.get(String(key)) as VaultSchema[K] | undefined;
  }

  async set<K extends keyof VaultSchema>(key: K, value: VaultSchema[K]): Promise<void> {
    this.store.set(String(key), structuredClone(value));
  }
}
