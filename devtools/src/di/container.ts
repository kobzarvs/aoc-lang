import type { App } from 'vue';
import { ChromeAocPageClient } from '../adapters/chromeAocPageClient';
import { ChromeStorageVault } from '../adapters/chromeStorageVault';
import { MockAocPageClient } from '../adapters/mockAocPageClient';
import { WasmWorkerRunner } from '../adapters/wasmWorkerRunner';
import { OfflineAlgorithmAdvisor } from '../core/advisor/archetypes';
import { DomPuzzleExtractor } from '../core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '../core/extractor/testExtractor';
import type {
  IAlgorithmAdvisor,
  IAocPageClient,
  IBriefPurifier,
  IPuzzleExtractor,
  IStorageVault,
  ITranslator,
  IWasmRunner,
} from '../core/ports';
import { ChromeBuiltInTranslator } from '../core/translator/chromeTranslator';
import {
  ADVISOR_KEY,
  EXTRACTOR_KEY,
  HARNESS_CLIENT_KEY,
  PAGE_CLIENT_KEY,
  PURIFIER_KEY,
  TRANSLATOR_KEY,
  VAULT_KEY,
  WASM_RUNNER_KEY,
} from './keys';

export interface StudioPorts {
  extractor: IPuzzleExtractor;
  purifier: IBriefPurifier;
  translator: ITranslator;
  advisor: IAlgorithmAdvisor;
  wasmRunner: IWasmRunner;
  pageClient: IAocPageClient;
  vault: IStorageVault;
  harnessClient: MockAocPageClient | null;
}

export function providePorts(app: App, ports: StudioPorts): void {
  app.provide(EXTRACTOR_KEY, ports.extractor);
  app.provide(PURIFIER_KEY, ports.purifier);
  app.provide(TRANSLATOR_KEY, ports.translator);
  app.provide(ADVISOR_KEY, ports.advisor);
  app.provide(WASM_RUNNER_KEY, ports.wasmRunner);
  app.provide(PAGE_CLIENT_KEY, ports.pageClient);
  app.provide(VAULT_KEY, ports.vault);
  app.provide(HARNESS_CLIENT_KEY, ports.harnessClient);
}

export function provideProductionPorts(app: App): StudioPorts {
  const vault = new ChromeStorageVault();
  const ports: StudioPorts = {
    extractor: new DomPuzzleExtractor(),
    purifier: new DeterministicBriefPurifier(),
    translator: new ChromeBuiltInTranslator(vault),
    advisor: new OfflineAlgorithmAdvisor(),
    wasmRunner: new WasmWorkerRunner(),
    pageClient: new ChromeAocPageClient(vault),
    vault,
    harnessClient: null,
  };
  providePorts(app, ports);
  return ports;
}

export function provideHarnessPorts(
  app: App,
  options: { initialScenario?: string; overrides?: Partial<StudioPorts> } = {},
): { ports: StudioPorts; mockClient: MockAocPageClient } {
  const vault = options.overrides?.vault ?? new ChromeStorageVault();
  const mockClient = new MockAocPageClient(options.initialScenario ?? '2026-day3');
  const ports: StudioPorts = {
    extractor: options.overrides?.extractor ?? new DomPuzzleExtractor(),
    purifier: options.overrides?.purifier ?? new DeterministicBriefPurifier(),
    translator: options.overrides?.translator ?? new ChromeBuiltInTranslator(vault),
    advisor: options.overrides?.advisor ?? new OfflineAlgorithmAdvisor(),
    wasmRunner: options.overrides?.wasmRunner ?? new WasmWorkerRunner(),
    pageClient: options.overrides?.pageClient ?? mockClient,
    vault,
    harnessClient: mockClient,
  };
  providePorts(app, ports);
  return { ports, mockClient };
}
