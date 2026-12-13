import { z } from 'zod';

export type PuzzleStarState = 0 | 1 | 2;

export interface AvailableDay {
  day: number;
  stars: PuzzleStarState;
  title?: string;
}

export interface AvailableDaysFetchResult {
  hasCalendar: boolean;
  days: AvailableDay[];
}

export interface AvailableYear {
  year: number;
  maxDays: 12 | 25;
  maxStars: 24 | 50;
  stars: number | null;
}

export interface AvailableYearsFetchResult {
  hasEventsList: boolean;
  years: AvailableYear[];
}

export type AnswerSubmitVerdict =
  | 'correct'
  | 'wrong'
  | 'too-high'
  | 'too-low'
  | 'cooldown'
  | 'already-solved'
  | 'unknown';

export interface AnswerSubmitResult {
  ok: boolean;
  verdict: AnswerSubmitVerdict;
  message: string;
  reason?: string;
}

export interface SubmittedAnswerRecord {
  value: string;
  verdict: AnswerSubmitVerdict;
  message: string;
  submittedAt: number;
}

export type BlockRole =
  | 'fluff-preamble'
  | 'fluff-meta'
  | 'fluff-aside'
  | 'fluff-epilogue'
  | 'rule'
  | 'input-anchor'
  | 'rule-intro'
  | 'example-or-list'
  | 'question';

export interface ArticleBlock {
  id: string;
  idx: number;
  tag: 'p' | 'pre' | 'ul' | 'ol';
  html: string;
  text: string;
  role: BlockRole;
  keep: boolean;
  easterEggs: Array<{ text: string; title: string }>;
}

export interface RawPartSnapshot {
  part: 1 | 2;
  heading: string;
  html: string;
}

export interface RawPuzzleSnapshot {
  url: string;
  isPuzzlePage: boolean;
  isCalendarPage: boolean;
  year: number | null;
  day: number | null;
  maxDays: 12 | 25;
  isFinalDay: boolean;
  title: string;
  userLabel: string | null;
  userHash: string;
  stars: PuzzleStarState;
  solvedAnswers: {
    part1: string | null;
    part2: string | null;
  };
  activeSubmitLevel: 1 | 2 | null;
  hasInputLink: boolean;
  parts: RawPartSnapshot[];
  calendarDays?: AvailableDay[];
}

export interface TestCase {
  id: string;
  part: 1 | 2;
  label: string;
  input: string;
  expectedAnswer: string;
  confidence: 'high' | 'medium' | 'custom';
  source:
    | 'caption-before-pre'
    | 'pre+code-em'
    | 'part1-reuse+code-em'
    | 'inline-p-example'
    | 'ul-li+code-em'
    | 'ul-li-legacy'
    | 'custom';
  contextSnippet: string;
  isCustom?: boolean;
}

export interface LoreGroup {
  kind: 'lore-group';
  id: string;
  role: BlockRole;
  blocks: ArticleBlock[];
}

export interface KeptBlockItem {
  kind: 'block';
  block: ArticleBlock;
}

export type PurifiedBriefItem = LoreGroup | KeptBlockItem;

export interface PurifiedPartBrief {
  part: 1 | 2;
  heading: string;
  isStoryEpilogue: boolean;
  totalBlocks: number;
  hiddenLoreBlocks: number;
  items: PurifiedBriefItem[];
  questionBlock: ArticleBlock | null;
}

export interface PurifiedBrief {
  year: number | null;
  day: number | null;
  title: string;
  parts: PurifiedPartBrief[];
  testCases: TestCase[];
  primaryExampleInput: string | null;
  expectsAsciiArt: boolean;
}

export type TranslatorAvailability =
  | 'ready'
  | 'downloadable'
  | 'downloading'
  | 'fallback';

export interface CachedTranslationEntry {
  blockId: string;
  translatedHtml: string;
  translatedText: string;
  engine: 'chrome-builtin' | 'fallback-glossary';
  glossaryHits: Array<{ en: string; ru: string }>;
  originalHtml?: string;
  originalText?: string;
}

export interface TranslatedBlock {
  blockId: string;
  originalHtml: string;
  originalText: string;
  translatedHtml: string;
  translatedText: string;
  engine: 'chrome-builtin' | 'fallback-glossary';
  glossaryHits: Array<{ en: string; ru: string }>;
}

export interface ExtractedTestOverride {
  input?: string;
  expectedAnswer?: string;
  part?: 1 | 2;
  label?: string;
}

export interface TranslationProgress {
  availability: TranslatorAvailability;
  downloadPercent: number | null;
  engineLabel: string;
}

export interface InputShape {
  source: 'example' | 'personal';
  lineCount: number;
  blockCount: number;
  isRectangularGrid: boolean;
  gridWidth?: number;
  gridHeight?: number;
  gridCharset?: string;
  isDigitGrid: boolean;
  isSingleLineCsvInts: boolean;
  avgIntsPerLine: number;
  maxAbsInt: number;
  hasNegativeInts: boolean;
  delimiterSignature: string[];
}

export type ArchetypeId =
  | 'grid-bfs-regions'
  | 'state-dijkstra-astar'
  | 'dag-topo-paths'
  | 'graph-clique-mincut-dsu'
  | 'intervals-1d-bsearch'
  | 'hyperbox-nd-split'
  | 'coord-compress-polygon'
  | 'dp-memo-multiset'
  | 'sim-cycle-glider'
  | 'vm-assembly-circuit'
  | 'math-crt-linear'
  | 'sparse-vec-comb';

export interface AlgoRecommendation {
  archetypeId: ArchetypeId;
  titleRu: string;
  summaryRu: string;
  confidence: number;
  whyMatchedRu: string[];
  complexity: string;
  aoclangCalls: string[];
  part2TrapWarningRu: string;
  templateIds: string[];
  exampleDays: string[];
}

export interface TemplateEntry {
  id: string;
  title: string;
  category: string;
  archetypeId: ArchetypeId;
  blockName: string;
  description: string;
  code: string;
  sampleInput: string;
  expectedPart1?: string;
  expectedPart2?: string;
}

export type CompileProfile = 'aoc' | 'core';
export type BuiltinProfile = 'core' | 'std' | 'aoc';
export type ProjectFilesMap = Record<string, string>;

export const ReceiverKindSchema = z.enum([
  'List',
  'Slice',
  'Array',
  'Str',
  'str',
  'Bytes',
  'Result',
  'Dict',
  'Set',
  'Grid',
  'RectIndex',
  'Bits',
  'Rectangle',
  'Box3',
  'Segment',
  'Segment3',
  'Ray',
  'Ray3',
  'Line',
  'Line3',
  'Circle',
  'Sphere',
  'VisScene',
  'Char',
  'Int',
  'i8',
  'i16',
  'i32',
  'i128',
  'isize',
  'u8',
  'u16',
  'u32',
  'u64',
  'u128',
  'usize',
  'f32',
]);

export type ReceiverKind = z.infer<typeof ReceiverKindSchema>;

export interface MemberDoc {
  name: string;
  receiver: ReceiverKind;
  kind: 'method' | 'property';
  params: string;
  returnType: string;
  summaryRu: string;
  takesArgs?: 'none' | 'optional' | 'required';
  itemConstraint?: 'Str' | 'Int';
  mutates?: boolean;
  boost?: number;
  profile?: BuiltinProfile;
}

export interface BuiltinDoc {
  name: string;
  kind: 'fn' | 'method' | 'const' | 'keyword' | 'snippet';
  signature: string;
  summaryRu: string;
  snippet?: string;
  profile?: BuiltinProfile;
}

export const DiagnosticSchema = z.object({
  line: z.number().int().nonnegative(),
  col: z.number().int().nonnegative().optional(),
  stage: z.string().optional(),
  file: z.string().optional(),
  message: z.string(),
});
export type WasmDiagnostic = z.infer<typeof DiagnosticSchema>;

export const SymbolInfoSchema = z.object({
  name: z.string(),
  scope: z.string(),
  kind: z.string(),
  detail: z.string(),
  ru_type: z.string(),
  file: z.string().optional(),
  line: z.number().int().nonnegative().optional(),
});
export type WasmSymbolInfo = z.infer<typeof SymbolInfoSchema>;

export const LintResultSchema = z.object({
  ok: z.boolean(),
  block_name: z.string(),
  diagnostics: z.array(DiagnosticSchema),
  warnings: z.array(DiagnosticSchema).optional(),
  symbols: z.array(SymbolInfoSchema),
});
export type WasmLintResult = z.infer<typeof LintResultSchema>;

export const CheckResultSchema = z.object({
  ok: z.boolean(),
  diagnostics: z.array(DiagnosticSchema),
  warnings: z.array(DiagnosticSchema).optional(),
  generated_rust: z.string(),
});
export type WasmCheckResult = z.infer<typeof CheckResultSchema>;

const optVisStr = z
  .string()
  .nullish()
  .transform((v) => v ?? undefined);
const optVisBool = z
  .boolean()
  .nullish()
  .transform((v) => v ?? undefined);
const optVisNum = z
  .number()
  .nullish()
  .transform((v) => v ?? undefined);
const VisPtTupleSchema = z.tuple([z.number(), z.number()]);
const VisBBoxTupleSchema = z.tuple([z.number(), z.number(), z.number(), z.number()]);

export const VisGroupIRSchema = z.object({
  name: z.string(),
  color: z.string(),
});
export type VisGroupIR = z.infer<typeof VisGroupIRSchema>;

export const VisStepIRSchema = z.object({
  index: z.number().int().min(1),
  caption: z.string().default(''),
  ms: optVisNum,
  focus: VisBBoxTupleSchema.nullish().transform((v) => v ?? undefined),
});
export type VisStepIR = z.infer<typeof VisStepIRSchema>;

export const VisItemBaseSchema = z.object({
  bornStep: z.number().int().nonnegative(),
  untilStep: z
    .number()
    .int()
    .nonnegative()
    .nullish()
    .transform((v) => v ?? undefined),
  bg: optVisBool,
  id: optVisStr,
  group: optVisStr,
  color: optVisStr,
});
export type VisItemBase = z.infer<typeof VisItemBaseSchema>;

export const VisItemIRSchema = z.discriminatedUnion('op', [
  VisItemBaseSchema.extend({
    op: z.literal('point'),
    x: z.number(),
    y: z.number(),
    label: optVisStr,
    coords: optVisBool,
    target: optVisBool,
    axes: optVisBool,
    size: optVisNum,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('points'),
    coords: z.array(z.number()),
    size: optVisNum,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('segment'),
    a: VisPtTupleSchema,
    b: VisPtTupleSchema,
    label: optVisStr,
    dashed: optVisBool,
    width: optVisNum,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('midpoint'),
    a: VisPtTupleSchema,
    b: VisPtTupleSchema,
    mid: VisPtTupleSchema,
    label: z.string(),
  }),
  VisItemBaseSchema.extend({
    op: z.literal('arrow'),
    from: VisPtTupleSchema,
    to: VisPtTupleSchema,
    label: optVisStr,
    delta: optVisBool,
    curve: optVisNum,
    dashed: optVisBool,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('measure'),
    a: VisPtTupleSchema,
    b: VisPtTupleSchema,
    label: optVisStr,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('poly'),
    coords: z.array(z.number()),
    closed: z.boolean(),
    fill: optVisBool,
    dashed: optVisBool,
    label: optVisStr,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('rect'),
    min: VisPtTupleSchema,
    max: VisPtTupleSchema,
    fill: optVisBool,
    dashed: optVisBool,
    label: optVisStr,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('grid'),
    w: z.number().int().nonnegative(),
    h: z.number().int().nonnegative(),
    rows: z.array(z.string()),
    palette: z
      .union([z.string(), z.record(z.string(), z.string())])
      .nullish()
      .transform((v) => v ?? undefined),
    chars: optVisBool,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('cells'),
    coords: z.array(z.number()),
    label: optVisStr,
    target: optVisBool,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('path'),
    coords: z.array(z.number()),
    arrows: optVisBool,
    dashed: optVisBool,
    label: optVisStr,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('graph'),
    directed: z.boolean(),
    layout: z.enum(['auto', 'layered', 'force', 'circle']),
    nodes: z.array(z.string()),
    edges: z.array(z.tuple([z.string(), z.string(), z.string().nullable()])),
  }),
  VisItemBaseSchema.extend({
    op: z.literal('node'),
    key: z.string(),
    label: optVisStr,
    pos: VisPtTupleSchema.nullish().transform((v) => v ?? undefined),
    target: optVisBool,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('edge'),
    u: z.string(),
    v: z.string(),
    label: optVisStr,
    directed: optVisBool,
    dashed: optVisBool,
    curve: optVisNum,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('chart'),
    chartKind: z.enum(['bar', 'line', 'area']),
    values: z.array(z.number()),
    labels: z
      .array(z.string())
      .nullish()
      .transform((v) => v ?? undefined),
    label: optVisStr,
  }),
  VisItemBaseSchema.extend({
    op: z.literal('intervals'),
    spans: z.array(VisPtTupleSchema),
    track: z.number().int(),
    label: optVisStr,
  }),
]);
export type VisItemIR = z.infer<typeof VisItemIRSchema>;

export const VisSceneIRSchema = z.object({
  id: z.number().int().nonnegative(),
  name: z.string(),
  section: z.enum(['common', 'part1', 'part2', 'main']),
  kind: z.enum(['plane', 'grid', 'graph', 'chart']),
  scale: z.enum(['1:1', 'auto']),
  yAxis: z.enum(['up', 'down']),
  showGrid: z.boolean(),
  accumulate: z.boolean(),
  caption: optVisStr,
  groups: z.array(VisGroupIRSchema),
  steps: z.array(VisStepIRSchema),
  items: z.array(VisItemIRSchema),
});
export type VisSceneIR = z.infer<typeof VisSceneIRSchema>;

export const VisTraceSchema = z.object({
  version: z.literal(1),
  title: optVisStr,
  truncated: optVisBool,
  scenes: z.array(VisSceneIRSchema),
});
export type VisTrace = z.infer<typeof VisTraceSchema>;

export const PartResultSchema = z.object({
  output: z.string(),
  ms: z.number(),
  interrupted: z.boolean().default(false),
});
export type WasmPartResult = z.infer<typeof PartResultSchema>;

export const RunResultSchema = z.object({
  ok: z.boolean(),
  diagnostics: z.array(DiagnosticSchema),
  warnings: z.array(DiagnosticSchema).optional(),
  generated_rust: z.string(),
  setup_ms: z.number().default(0),
  setup_output: z.string().nullable().optional(),
  main_output: z.string().nullable().optional(),
  stdout: z.string().nullable().optional(),
  output: z.string().nullable().optional(),
  part1: PartResultSchema.nullable(),
  part2: PartResultSchema.nullable(),
  runtime_error: z.string().nullable(),
  runtime_error_line: z.number().int().nullable().optional(),
  vis: VisTraceSchema.nullable().optional(),
});
export type WasmRunResult = z.infer<typeof RunResultSchema>;

export interface SuiteTestCaseInput {
  id: string;
  label: string;
  kind: 'example' | 'personal';
  partFilter: 0 | 1 | 2;
  input: string;
  expectedPart1?: string;
  expectedPart2?: string;
  maxSteps: number;
}

export const CaseStatusSchema = z.enum([
  'idle',
  'running',
  'pass',
  'fail',
  'done',
  'error',
  'cancelled',
]);
export type CaseStatus = z.infer<typeof CaseStatusSchema>;

export const CasePartExecutionResultSchema = z.object({
  output: z.string(),
  answer: z.string().nullable(),
  expected: z.string().optional(),
  matched: z.boolean().optional(),
  ms: z.number(),
  interrupted: z.boolean(),
});

export const CaseExecutionResultSchema = z.object({
  caseId: z.string(),
  label: z.string(),
  kind: z.enum(['example', 'personal']),
  partFilter: z.union([z.literal(0), z.literal(1), z.literal(2)]),
  status: CaseStatusSchema,
  setupMs: z.number(),
  setupOutput: z.string().nullable(),
  part1: CasePartExecutionResultSchema.nullable(),
  part2: CasePartExecutionResultSchema.nullable(),
  runtimeError: z.string().nullable(),
  runtimeErrorLine: z.number().int().nullable(),
  vis: VisTraceSchema.nullable().optional(),
});

export interface CaseExecutionResult {
  caseId: string;
  label: string;
  kind: 'example' | 'personal';
  partFilter: 0 | 1 | 2;
  status: CaseStatus;
  setupMs: number;
  setupOutput: string | null;
  part1: {
    output: string;
    answer: string | null;
    expected?: string;
    matched?: boolean;
    ms: number;
    interrupted: boolean;
  } | null;
  part2: {
    output: string;
    answer: string | null;
    expected?: string;
    matched?: boolean;
    ms: number;
    interrupted: boolean;
  } | null;
  runtimeError: string | null;
  runtimeErrorLine: number | null;
  vis?: VisTrace | null;
}

export interface VaultSchema {
  theme: 'auto' | 'dark' | 'light';
  briefViewMode: 'ru' | 'en';
  splitRatios: [number, number, number];
  leftSidebarSplitPct: number;
  exampleOutputSplitPct: number;
  codeByDay: Record<string, string>;
  customTestsByDay: Record<string, TestCase[]>;
  personalInputByKey: Record<string, string>;
  personalInputOrder: string[];
  translationCache: Record<string, CachedTranslationEntry>;
  dayTitlesByKey: Record<string, string>;
  submittedAnswersByKey: Record<string, SubmittedAnswerRecord[]>;
  leftSidebarSections: { brief: boolean; advisor: boolean };
  profileByDay?: Record<string, CompileProfile>;
  projectFilesByDay?: Record<string, ProjectFilesMap>;
}

export interface RecordVaultSchema {
  code: string;
  profile: CompileProfile;
  projectFiles: ProjectFilesMap;
  customTests: TestCase[];
  extractedOverrides: Record<string, ExtractedTestOverride>;
  personalInput: string;
  submittedAnswers: SubmittedAnswerRecord[];
  dayTitle: string;
}

export type RecordNamespace = keyof RecordVaultSchema;

const AocYearSchema = z.number().int().min(2015).max(2100);
const AocDaySchema = z.number().int().min(1).max(25);
const PuzzleStarStateSchema = z.union([z.literal(0), z.literal(1), z.literal(2)]);

export const AvailableDaySchema = z.object({
  day: AocDaySchema,
  stars: PuzzleStarStateSchema,
  title: z.string().optional(),
});

export const RawPartSnapshotSchema = z.object({
  part: z.union([z.literal(1), z.literal(2)]),
  heading: z.string(),
  html: z.string(),
});

export const RawPuzzleSnapshotSchema: z.ZodType<RawPuzzleSnapshot> = z.object({
  url: z.string(),
  isPuzzlePage: z.boolean(),
  isCalendarPage: z.boolean(),
  year: AocYearSchema.nullable(),
  day: AocDaySchema.nullable(),
  maxDays: z.union([z.literal(12), z.literal(25)]),
  isFinalDay: z.boolean(),
  title: z.string(),
  userLabel: z.string().nullable(),
  userHash: z.string(),
  stars: PuzzleStarStateSchema,
  solvedAnswers: z.object({
    part1: z.string().nullable(),
    part2: z.string().nullable(),
  }),
  activeSubmitLevel: z.union([z.literal(1), z.literal(2)]).nullable(),
  hasInputLink: z.boolean(),
  parts: z.array(RawPartSnapshotSchema),
  calendarDays: z.array(AvailableDaySchema).optional(),
});

export const PageMessageSchema = z
  .discriminatedUnion('type', [
    z.object({ type: z.literal('AOC_PING') }),
    z.object({ type: z.literal('AOC_GET_SNAPSHOT') }),
    z.object({
      type: z.literal('AOC_FETCH_INPUT'),
      year: AocYearSchema,
      day: AocDaySchema,
    }),
    z.object({
      type: z.literal('AOC_FETCH_AVAILABLE_DAYS'),
      year: AocYearSchema,
    }),
    z.object({
      type: z.literal('AOC_FETCH_AVAILABLE_YEARS'),
    }),
    z.object({
      type: z.literal('AOC_HIGHLIGHT_BLOCK'),
      blockId: z.string().nullable(),
    }),
    z.object({
      type: z.literal('AOC_FILL_ANSWER'),
      year: AocYearSchema,
      day: AocDaySchema,
      part: z.union([z.literal(1), z.literal(2)]),
      value: z.string(),
    }),
    z.object({
      type: z.literal('AOC_SUBMIT_ANSWER'),
      year: AocYearSchema,
      day: AocDaySchema,
      part: z.union([z.literal(1), z.literal(2)]),
      value: z.string().min(1),
    }),
  ])
  .superRefine((msg, ctx) => {
    if (
      msg.type === 'AOC_FETCH_INPUT' ||
      msg.type === 'AOC_FILL_ANSWER' ||
      msg.type === 'AOC_SUBMIT_ANSWER'
    ) {
      const maxDays = msg.year >= 2025 ? 12 : 25;
      if (msg.day > maxDays) {
        ctx.addIssue({
          code: z.ZodIssueCode.custom,
          path: ['day'],
          message: `День ${msg.day} превышает максимум (${maxDays}) для ${msg.year} года`,
        });
      }
    }
  });
export type PageMessage = z.infer<typeof PageMessageSchema>;
