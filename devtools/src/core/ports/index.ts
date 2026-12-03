import type {
  AlgoRecommendation,
  AnswerSubmitResult,
  ArticleBlock,
  AvailableDay,
  AvailableYear,
  CaseExecutionResult,
  InputShape,
  PurifiedBrief,
  RawPuzzleSnapshot,
  SuiteTestCaseInput,
  TranslatedBlock,
  TranslationProgress,
  VaultSchema,
  WasmCheckResult,
  WasmLintResult,
} from '../domain/schemas';

export interface IPuzzleExtractor {
  extract(doc: Document, url: string, stampDom?: boolean): RawPuzzleSnapshot;
}

export interface IBriefPurifier {
  purify(snapshot: RawPuzzleSnapshot): PurifiedBrief;
}

export interface ITranslator {
  readonly id: string;
  getProgress(): Promise<TranslationProgress>;
  ensureReady(onProgress?: (progress: TranslationProgress) => void): Promise<TranslationProgress>;
  translateBlock(block: ArticleBlock, cacheKey: string): Promise<TranslatedBlock>;
}

export interface IAlgorithmAdvisor {
  computeInputShape(text: string, source: 'example' | 'personal'): InputShape;
  recommend(
    snapshot: RawPuzzleSnapshot,
    brief: PurifiedBrief,
    inputShape?: InputShape,
  ): AlgoRecommendation[];
}

export interface SuiteRunHandlers {
  onCompiled?: (check: WasmCheckResult) => void;
  onCaseStart?: (caseId: string) => void;
  onCaseDone?: (result: CaseExecutionResult) => void;
}

export interface IWasmRunner {
  init(): Promise<void>;
  lint(blockName: string, source: string): Promise<WasmLintResult>;
  check(blockName: string, source: string): Promise<WasmCheckResult>;
  runSuite(
    blockName: string,
    source: string,
    cases: SuiteTestCaseInput[],
    handlers?: SuiteRunHandlers,
  ): Promise<{
    check: WasmCheckResult;
    results: CaseExecutionResult[];
    cancelled: boolean;
  }>;
  kill(): void;
  dispose(): void;
}

export interface IAocPageClient {
  getSnapshot(): Promise<RawPuzzleSnapshot>;
  getAvailableYears(options?: { forceRefresh?: boolean }): Promise<AvailableYear[]>;
  getAvailableDays(year: number, options?: { forceRefresh?: boolean }): Promise<AvailableDay[]>;
  navigateToYear(year: number): Promise<void>;
  navigateToDay(year: number, day: number): Promise<void>;
  fetchPersonalInput(year: number, day: number): Promise<string>;
  highlightSourceNode(blockId: string | null): Promise<void>;
  fillAnswerInput(part: 1 | 2, value: string): Promise<{ ok: boolean; reason?: string }>;
  submitAnswer(part: 1 | 2, value: string): Promise<AnswerSubmitResult>;
  onSnapshotChanged(listener: (snapshot: RawPuzzleSnapshot) => void): () => void;
}

export interface IStorageVault {
  get<K extends keyof VaultSchema>(key: K): Promise<VaultSchema[K] | undefined>;
  set<K extends keyof VaultSchema>(key: K, value: VaultSchema[K]): Promise<void>;
}
