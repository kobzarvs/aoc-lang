import { inject, type InjectionKey } from 'vue';
import type {
  IAlgorithmAdvisor,
  IAocPageClient,
  IBriefPurifier,
  IPuzzleExtractor,
  IStorageVault,
  ITranslator,
  IWasmRunner,
} from '../core/ports';
import type { MockAocPageClient } from '../adapters/mockAocPageClient';

export const EXTRACTOR_KEY: InjectionKey<IPuzzleExtractor> = Symbol('IPuzzleExtractor');
export const PURIFIER_KEY: InjectionKey<IBriefPurifier> = Symbol('IBriefPurifier');
export const TRANSLATOR_KEY: InjectionKey<ITranslator> = Symbol('ITranslator');
export const ADVISOR_KEY: InjectionKey<IAlgorithmAdvisor> = Symbol('IAlgorithmAdvisor');
export const WASM_RUNNER_KEY: InjectionKey<IWasmRunner> = Symbol('IWasmRunner');
export const PAGE_CLIENT_KEY: InjectionKey<IAocPageClient> = Symbol('IAocPageClient');
export const VAULT_KEY: InjectionKey<IStorageVault> = Symbol('IStorageVault');
export const HARNESS_CLIENT_KEY: InjectionKey<MockAocPageClient | null> =
  Symbol('MockAocPageClient');

export function usePort<T>(key: InjectionKey<T>): T {
  const port = inject(key);
  if (port === undefined) {
    throw new Error(`DI port not provided for key: ${String(key.description ?? key)}`);
  }
  return port;
}
