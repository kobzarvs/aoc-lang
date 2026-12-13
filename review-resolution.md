# Итоговое решение по результатам независимого разбора код-ревью `aoc-lang` (`review-neon.md` + `review-astra.md`)

**Аудируемая ревизия:** `/Users/diver/prj/adventofcode/aoc-lang` (`HEAD`: `48fbdbd`)  
**Дата разбора:** 2026-12-12  
**Источники:** `review-neon.md` (227 нумерованных пунктов + раздел «Сомнения и вероятные дефекты»), `review-astra.md` (ответ разработчика и раздел 9), текущее рабочее дерево репозитория `48fbdbd`.

---

## 1. Методология проверки и гарантия неизменности кода

Разбор выполнен в строгом режиме read-only силами 8 профильных шардов верификации (`Shard 1..6B`) и базового прогона всех канонических наборов тестов проекта:

1. **Базовая read-only верификация на `48fbdbd` (`13/13` проверок, `exit 0`):**
   - `cargo fmt --check` (`0.84s`, чисто)
   - `cargo test --offline --locked --workspace` (`120.12s`, **564 passed**, 0 failed)
   - `cargo test --offline --locked --manifest-path aoclang-wasm/Cargo.toml` (`14.96s`, **88 passed**, 0 failed)
   - `node devtools/scripts/test-wasm.mjs --built` (**15 parity checks passed**)
   - `npm --prefix devtools run typecheck` (`vue-tsc --noEmit`: 0 ошибок) и `npm --prefix devtools run test` (**15 files, 124 tests passed**)
   - `npm --prefix docs run check` (`astro check` 22 файла: 0 ошибок/предупреждений)
   - `python3 -I kb/tools/lint.py` (`9 файлов, замечаний: 0`)
   - `python3 editors/vscode/install.py --verify-only` + `node editors/vscode/test-run.cjs` + `python3 -m unittest discover -s editors/helix` + `node editors/antigravity-plugin/test/revisions.mjs` (все `exit 0`)
2. **Эмпирическое воспроизведение и аудит исходников:**
   - Каждый из **229** пунктов (**227** из `review-neon.md` + **`S9-1`**, **`S9-2`** из раздела 9 `review-astra.md`) проверен по актуальным файлам и строкам `48fbdbd`, включая самостоятельные подпункты составных замечаний и родственные ветки кода (сиблинги).
   - Спорные (`🔴`, `🟠`, `🟡`) и воспроизводимые пункты проверялись в изолированной временной песочнице с помощью `./target/debug/aoclangc` (`check`/`emit`/`run`/`build`/`bundle`), `./target/debug/aoc`, `./target/debug/aoclang-lsp` (живой JSON-RPC), настоящего WASM (`devtools/public/wasm/aoclang_wasm_bg.wasm`), `rustc`, `clang`/`clang++`, Node/Vitest, Shiki/`vscode-textmate` и MCP-сервера `editors/antigravity-plugin/server/src/server.mjs`.
   - Пункты для недоступных локально целевых платформ (Windows пути/PowerShell/x64 ABI, Android, iOS, 32-bit `thumbv7em`/`riscv32`, Linux `procps-ng` в DevContainer) проверены точной пошаговой трассировкой кода, проверкой `rustc --print cfg --target` и LLVM IR через `clang --target=... -S -emit-llvm`.
3. **Неизменность репозитория:**
   - Ни один существующий файл исходного кода, тестов, конфигураций, сборок или документации не модифицировался (`git diff` пуст; в `git status --short` присутствуют только `review-astra.md`, `review-neon.md` и настоящий `review-resolution.md`).

---

## 2. Сводная статистика и сравнение вердиктов

### 2.1. Итоговое распределение по 229 пунктам

| Показатель | Значение | Доля | Примечание |
|---|---:|---:|---|
| **Всего рассмотрено пунктов** | **229** | 100,0% | `1..227` (`review-neon.md`) + `S9-1`, `S9-2` (`review-astra.md` §9) |
| **ПРИНЯТЬ** (полностью) | **218** | 95,2% | Все подпункты подтверждены |
| **ПРИНЯТЬ ЧАСТИЧНО** | **11** | 4,8% | `15, 46, 49, 71, 92, 94, 100, 102, 140, 160, 176` |
| **ОТКЛОНИТЬ** (целиком) | **0** | 0,0% | Ни один пункт целиком не оказался пустой гипотезой |

### 2.2. Распределение по валидированным приоритетам

| Приоритет | Кол-во | Номера пунктов |
|---|---:|---|
| **P0** (критические: падения компилятора, UB, потеря пользовательских файлов/данных) | **12** | `1, 2, 3, 4, 5, 7, 8, 25, 26, 46, 159, 163` |
| **P1** (высокие: молчаливые неверные ответы, обход проверок безопасности/драйверов, рассинхрон Native↔WASM, ABI-несовместимость C, гонки Studio/LSP/MCP) | **76** | `6, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 27, 28, 29, 30, 31, 32, 35, 37, 38, 39, 40, 41, 44, 45, 47, 48, 49, 50, 51, 52, 54, 55, 57, 61, 62, 64, 65, 69, 70, 72, 79, 89, 91, 101, 103, 105, 110, 111, 119, 124, 128, 140, 141, 142, 143, 144, 145, 146, 148, 155, 156, 164, 166, 167, 196, 197, 199, S9-1, S9-2` |
| **P2** (средние: ошибки типов/кодогенерации, геометрические допуски, переполнения в `kb`, паритет каталогов/LSP/UI/DevContainer) | **98** | `33, 34, 36, 42, 43, 53, 56, 58, 59, 60, 63, 66, 67, 68, 71, 73, 74, 75, 76, 77, 78, 80, 81, 82, 83, 84, 85, 86, 87, 88, 90, 92, 93, 94, 95, 96, 97, 98, 99, 100, 102, 104, 106, 107, 108, 109, 112, 114, 115, 116, 117, 118, 120, 121, 122, 123, 125, 126, 127, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 147, 149, 150, 151, 152, 153, 157, 158, 160, 161, 162, 165, 168, 169, 173, 174, 175, 176, 186, 192, 198, 208, 210, 211, 214, 219, 223, 226` |
| **P3** (низкие: краевые парсеры, UI-мелочи, подсветка, `kb/tools`, CI/инсталляторы) | **43** | `113, 154, 170, 171, 172, 177, 178, 179, 180, 181, 182, 183, 184, 185, 187, 188, 189, 190, 191, 193, 194, 195, 200, 201, 202, 203, 204, 205, 206, 207, 209, 212, 213, 215, 216, 217, 218, 220, 221, 222, 224, 225, 227` |

### 2.3. Сверка с классификацией `review-astra.md` и `review-neon.md`

| Категория `review-astra.md` | Всего | ПРИНЯТЬ | ПРИНЯТЬ ЧАСТИЧНО | ОТКЛОНИТЬ | Распределение P0 / P1 / P2 / P3 |
|---|---:|---:|---:|---:|---|
| 🟢 Воспроизведено | **130** | 125 | 5 (`46, 92, 100, 102, 140`) | 0 | `11 / 53 / 51 / 15` |
| 🟡 Видно в исходниках | **62** | 61 | 1 (`71`) | 0 | `1 / 8 / 31 / 22` |
| 🟠 Гипотеза (недостаточно доказательств) | **25** | **25** | 0 | 0 | `0 / 7 / 12 / 6` *(все 25 подтверждены!)* |
| 🔴 Контрпример / преувеличение | **10** | **5** (`37, 40, 72, 103, 136`) | **5** (`15, 49, 94, 160, 176`) | 0 | `0 / 6 / 4 / 0` |
| Раздел 9 `review-astra.md` | **2** | **2** (`S9-1, S9-2`) | 0 | 0 | `0 / 2 / 0 / 0` |

| Серьёзность `review-neon.md` | Всего | ПРИНЯТЬ | ПРИНЯТЬ ЧАСТИЧНО | Распределение P0 / P1 / P2 / P3 |
|---|---:|---:|---:|---|
| Critical (`1..3`) | **3** | 3 | 0 | `3 / 0 / 0 / 0` |
| High (`4..73`) | **70** | 66 | 4 | `7 / 47 / 16 / 0` |
| Medium (`74..178`) | **105** | 98 | 7 | `2 / 24 / 72 / 7` |
| Low (`179..227`) | **49** | 49 | 0 | `0 / 3 / 10 / 36` |
| Раздел 9 (`S9-1, S9-2`) | **2** | 2 | 0 | `0 / 2 / 0 / 0` |

**Ключевой вывод сверки с `review-astra.md`:**
- Все **25** пунктов категории `🟠` подтверждены эмпирически (включая гонку записи `.aoclang-build` № 119, обход `allowed_roots` № 132, зависание LSP на циклах симлинков № 133, утечку приватных методов № 138, подмену типов в `documentSymbol` № 192, потерю `captured_locals` № 143, расхождение `NaN` в `PartialOrd`/`PartialEq` № 142/197, гонку перевода № 167, анимацию камеры № 210, залипание `visMaximized` № 211 и др.).
- Из **10** пунктов категории `🔴`:
  - **5 пунктов полностью подтверждены (`37, 40, 72, 103, 136`)**: контрпримеры `review-astra.md` проверяли частные «счастливые» ветки (`do { fail(...) }` с `Code.pre`, `Result<int, str>` со спец-веткой, вызовы без `deferred_effect`, одиночный неглубокий WASM trap без исчерпания 1 MiB shadow stack, `gcd` из `CORE_PRELUDE_ALWAYS` вместо `AOC_PRELUDE`), тогда как указанные в `review-neon.md` классы ошибок реально воспроизводятся.
  - **5 пунктов подтверждены частично (`15, 49, 94, 160, 176`)**: конкретные контрпримеры `review-astra.md` подтвердились (прямое `XS.append()`, симлинк на каталог с `Cargo.toml`, методы `.period_len()`/`.period()`/`.rotate_to()`, блокировка `evil.tld` через MV3 `host_permissions`, Shiki на `x!=0`), однако в каждом из этих 5 пунктов подтвердились остальные самостоятельные дефекты (косвенная мутация `const` через `ParamMode::Mutate` и `ExprKind::Method` № 15, симлинк на пустой/чужой каталог № 49, функции `period_len`/`rle`/`fixpoint` и `xs == xs` на `@derive(PartialEq)` № 94, отсутствие проверки порта/navSeq/fail-open `onConnect` № 160, поломка `x!=0` в CodeMirror/Tree-sitter и `|> sorted!=0` в TextMate № 176).
- Отдельное замечание из раздела 9 `review-astra.md` о нераскрытии `#define N 5` внутри `"{N}"` подтверждено как **соответствующее спецификации** («вне строк и комментариев») и дефектом не считается.

---

## 3. Реестр общих первопричин (`RC-*`)

Дефекты, имеющие общую первопричину, сведены в единые группы (включая кросс-бэкендные связи):

### 3.1. Фронтенд и система типов (`aoclang-core`, Шард 1)
- **`RC-SCOPE-FLOW`** (`1, 2`, P0): `let`-затенение и `for_slice_or_array` не изолируют `FlowState` (`defined`/`nonnull`), не восстанавливают состояние на `break_states`/`continue_states` и безусловно добавляют элементы `Opt<T>` в `nonnull`.
- **`RC-DEADCODE-AST`** (`4`, P0): недостижимый `ExprKind::TemplateArg` после `return`/`break`/`fail` отсутствует в `analysis.lowered` и роняет `hir::Lowerer` и `codegen` в `unreachable!`.
- **`RC-TYPE-UNIFY`** (`5`, P0): `TypeTable::occurs` не разыменовывает `self.links[root]`, а `Null`/`Opt`-ветки `unify_concrete` вызывают `rebind` без `occurs`.
- **`RC-JSON-PARSER`** (`7, 179`, P0/P3): ручные JSON-парсеры (`map.rs`, `meta.rs`) без лимита глубины рекурсии; `[}` зацикливается до OOM в `map.rs`; `meta.rs` не поддерживает `\b`/`\f`/суррогатные пары UTF-16.
- **`RC-PARSER-DEPTH`** (`8`, P0): рекурсивные `parse_type_expr` и `parse_when_item` (а также сиблинги `parse_when_cond`, `pattern_primary`, `assign_targets`) не обёрнуты в `self.nested(...)`.
- **`RC-METHOD-PARITY`** (`25`, P0; связано с `33`): таблицы методов `Bytes`, `CStr` и `Result` расходятся между `infer/collections.rs`, `codegen/data.rs`, `codegen/mod.rs` и `aoclang-wasm/src/eval.rs`.
- **`RC-SLICE-MUT`** (`26`, P0): `mark_mutated` не отклоняет индексированную мутацию неизменяемых срезов `&[T]`.
- **`RC-PARSER-LOOKAHEAD`** (`6`, P1): булев `pending_gt` не интегрирован в `peek()`/`after()`/`bump()` и откат парсера.
- **`RC-PARAMS-MODES`** (`9, 12, 13`, P1): `finish()` передаёт `None` вместо `Some(ROOT_MODULE_ID)` в AoC; `params.rs` игнорирует `bound`/`is_let`/`#`-имена; `infer/mod.rs` сбрасывает `Generic(_)` и поздно применяет `OwnershipMode::Mut`.
- **`RC-GENERIC-IMPL`** (`10, 84, 86`, P1/P2): ошибки инстанциации `impl_method_generics`, пустой `gmap` в `TypedAssign`/`Cast` и пусто-истинная `has_explicit_sig`.
- **`RC-OPT-COERCE`** (`11, 74`, P1/P2): прямая унификация с `Opt<T>` вместо внутреннего `T` и пропуск `Flex::CharLit` / `check_int_lit_bounds` в `TypeTable::bind`.
- **`RC-LOOP-CACHE`** (`14`, P1): `loop_modified_vars` игнорирует мутирующие `impl`-методы и не использует `typed_assign_vars`.
- **`RC-PARAMS-COMMON-CONST`** (`15`, P1): `ExprKind::Method` отсутствует в косвенных мутациях `common`, `module_constants`/`imported_consts` не проверяются в алиасинге и `do`-блоках, а затенение ложно срабатывает в `transitive_common_access`/`ctx_mutable`.
- **`RC-PIPE-IT`** (`23`, P1): `replace_pipe_it_stmt` и `stmt_shadows_it` ломают лексическое затенение `it` в блоках конвейера.
- **`RC-INFER-COLLECTIONS`** (`24`, P1): `flat_map` передаёт `Some(arg_expr)` вместо `None` в `resolved_fresh`.
- **`RC-HIR-SAFETY`** (`79, 82`, P1/P2): пропуски в `is_scoped_borrow` (`Array`/`Dict`/`Future`/`Enum`/`Union`/generic-поля) и `E_PINNED_MOVE` (`Cast`, `Assign.targets`/`AugAssign.target`).
- **`RC-DATASET-CMP`** (`97, S9-2`, P1/P2): `dataset_compare` не различает `Set == Set` и `List == List` (отвергая `{1} == {1}` при работающем `{1} == {1} == {1}`) и затеняет flex-литералы до унификации.
- **`RC-IT-RESERVED`** (`S9-1`, P1): `TypedAssign` (`it: i64 = 1`) обходит запрет `it` в `check_target`, компилируясь нативно и падая в WASM.
- **`RC-NUM-PARITY`** (`93, 95`, P2; связано с `38, 64, 65, 144, 145, 148, 198, 199`): `infer` разрешает произвольные sized-числа в `solve`/`extrapolate` и геометрии, а кодогенерация хардкодит `i64`/`f64`.
- **`RC-EQ-VS-CMP`** (`94`, P2): операции равенства (`xs == xs`, функции `period_len`/`period`/`rotate_to`, `rle`, `fixpoint`) требуют `AocCmp`/`Ord` вместо `PartialEq`.
- Одиночные фронтенд-группы (`P2`/`P3`): `RC-PARSER-PIPE` (`75`), `RC-PARSER-KW` (`76`), `RC-LEXER-BRACKETS` (`77`), `RC-MODULE-PATH` (`78`), `RC-META-LAYOUT` (`80`), `RC-DIRECTIVES` (`81`), `RC-INT-BOUNDS` (`83`), `RC-OPT-FLOW` (`85`), `RC-SHIFT-INFER` (`87`), `RC-TYPED-ASSIGN-WALK` (`88`), `RC-BOUNDS-INFER` (`92`), `RC-GEOM-INFER` (`96`), `RC-HIR-FILEID` (`180`), `RC-HEX-ESCAPE` (`181`), `RC-GRID-INDEX` (`182`).

### 3.2. Безопасность профилей и кодогенерация (`aoclang-core`, Шард 2)
- **`RC-CG-UNINIT`** (`3, 40`, P0/P1): отсутствие безопасной заглушки `ExternC` (UB `mem::zeroed()`) и пропускаемый `uninit`-guard в `emit_test`, `function`, `part`, `lambda` и `lambda_fold`.
- **`RC-LOWERED-BYPASS`** (`17, 19`, P1): `web_taint` и `DriverVerifier` анализируют исходный AST, игнорируя `analysis.lowered` (обход через UFCS и `|>`).
- **`RC-WT-COVERAGE`** (`16, 18, 89, 90`, P1/P2): несовпадение ключа `__impl_{tid}_{name}` и пропуски `MacroCall`, `Enum`, `StructLit` (импортированные типы), `TypedAssign`, `rust_aliases`, `compute_server_only`.
- **`RC-DRV-FLOW` / `RC-DRV-TYPES` / `RC-DRV-PANICS`** (`20, 21, 22, 91`, P1): path-insensitive `fpu_depth`, пропуски полей `Struct`/`Enum`/`Union` и типов `RectIndex`/`Bits`/`VisScene`/`Segment`..`Ball`, пропуски `Method`/`@irql` и `fail_core` (`match`, `**`, `<<`, `>>`).
- **`RC-CG-LAMBDA-STATE`** (`27, 39`, P1): расщепление состояния `common` в сохранённой лямбде и клонирование place-замыкания в `call_value`.
- **`RC-CG-PLACE-EVAL`** (`31, 41`, P1): потеря записи/двойное вычисление в смешанных цепочках `aug_assign_index`/`aug_assign_attr` и затеняющий рукав `ForeignRust Attr`.
- **`RC-CG-DEFERRED-EFFECT`** (`103`, P1): многократное или нулевое вычисление аргументов с `deferred_effect = true` в `len(Grid)`, `!alloc divmod` и `min`/`max(list/set, scalar)`.
- **`RC-CG-NEVER-FLOW`** (`37, 183`, P1/P3): отбрасывание `Code.val` типа `Type::Never` в `do`/`unsafe`/`async` и отсутствие guard в `Bytes*`.
- Прочие `codegen`-группы: `RC-CG-GENERIC-MATCH` (`28`), `RC-CG-DIV-NONZERO` (`29`), `RC-CG-ALWAYS-RET` (`30`), `RC-CG-SLICE-BOUNDS` (`32`), `RC-CG-MUTATING-TABLE` (`33`), `RC-CG-NOSTD-PATHS` (`34`), `RC-CG-FOR-ARRAY` (`35`), `RC-CG-NONCOPY-ARRAY` (`36`), `RC-CG-TUPLE-ARITH` (`38`), `RC-CG-STD-COMPAT` (`98`), `RC-CG-MOVE-OPT` (`99, 100`), `RC-CG-STRSLICE-LEN` (`101`), `RC-CG-WEB-SERDE` (`102`), `RC-CG-POW-CAST` (`104`), `RC-CG-UNION-COPY` (`105`), `RC-CG-SUBMOD-PRELUDE` (`106`), `RC-CG-BORROW-SNAPSHOT` (`107`), `RC-CG-AOCMAP` (`108`).

### 3.3. Рантайм, геометрия и база знаний (`aoclang-rt-*`, `aoclang-aoc`, `kb`, `examples`, Шард 3)
- **`RC-GEOM-TOL`** (`42, 43, 115`, P2): немасштабируемые и квадратичные допуски `EPS` в `aoclang-aoc/src/geom.rs` **и дубле `aoclang-wasm/src/geom.rs`**.
- **`RC-INT-OVERFLOW`** (`149, 150, 151, 152, 153, 186`, P2): непроверенная `i64`/`i128` арифметика и усечения в `kb/rust` и `dot2_int`/`dot3_int` (оба бэкенда геометрии).
- **`RC-ALLOC-GUARD`** (`114, 117, 184, 188`, P2/P3): обход `max_single_alloc_bytes` в `seq.rs`, `Bits::bits`, `comb.rs` (`try_subsets`), раздувание `push_json_f64`.
- **`RC-RT-POLICY`** (`110, 111, 112, 113, 185`, P1..P3): несоблюдение `RuntimePolicy` (`rem_trunc(MIN, -1)`, `trap_abort`, `fail_core` при `Exit101`, реентеральное `RefCell::clone`, нативный вызов `js_i64_string_value`).
- **`RC-32BIT-ATOMICS`** (`109`, P2): `AtomicU64` на 32-bit таргетах в `rt-alloc`, `vis.rs` и сиблинге `aoclang-aoc/src/input.rs:283`.
- **`RC-KB-ALGO`** (`67, 68, 200..203`, P2/P3), **`RC-KB-TOOLS`** (`154, 204..206`, P3), **`RC-NAN-SOLVE`** (`116`, P2), **`RC-IO-BOM-ERR`** (`187`, P3), **`RC-EXAMPLE-WASM-CHECK`** (`207`, P3).

### 3.4. CLI и экстрактор Rust ABI (`aoclang-cli`, `aoclang-rustmeta`, Шард 4A)
- **`RC-CLI-PATH`** (`46, 47, 49, 119`, P0/P1): path traversal/перезапись через `fpu-subcrate`, `linker-script`, `package.name`, `jni-*`, симлинк в `normalized()` и гонка `build_dir::check()`.
- **`RC-CLI-INJECT`** (`44, 45, 48, 118`, P1/P2): неэкранированная интерполяция в `build.rs`, TOML, `package_dmg.sh`, JSON/RC/XML/`.desktop` и `#include`/C++/Kotlin/INF.
- **`RC-ABI-HEADER`** (`50, 51, 52, 53, 120, 189`, P1..P3): несоответствие C-заголовков и Rust ABI (`CStr`, `[T; N]`, `repr(transparent)`, `enum @repr`, `*const *const`, ключевые слова C/C++).
- **`RC-CLI-TARGET`** (`54, 55, 56, 121, 122, 124`, P1/P2): глобальный `lld`/`crt`, iOS/Android флаги/имена, RISC-V `-f,-d`, ключи `driver_blocks`, перезапись именованных `--target`.
- **`RC-CLI-MANIFEST`** (`123, 125`, P2) и **`RC-RUSTMETA`** (`57, 126, 127`, P1/P2).

### 3.5. LSP (`aoclang-lsp`, Шард 4B)
- **`RC-LSP-1`** (`129, 132`, P2): обход буферов оверлея и `allowed_roots`.
- **`RC-LSP-2`** (`130, 137, 193`, P2/P3): сканеры `!`/`?`, `'...'` и `[`/`]`.
- **`RC-LSP-3`** (`60, 131, 139, 191`, P2/P3): неполный обход AST (`find_var_*`, `stmt_max_line`, `Match` паттерны, `TemplateArg`).
- **`RC-LSP-4`** (`136, 138, 190`, P2/P3): видимость `is_pub`, `::` модули, `std::aoc` hover, `.0` кортежей.
- **`RC-LSP-5`** (`192`, P2), **`RC-LSP-6`** (`134, 195`, P2/P3), **`RC-LSP-7`** (`128, 194`, P1/P3), плюс одиночные (`58, 59, 133, 135`, P2).

### 3.6. WASM-интерпретатор (`aoclang-wasm`, Шард 5)
- **`RC-WASM-NUM-PARITY`** (`64, 65, 144, 145, 148, 198, 199`, P1/P2): паритет приведений, кортежей, унарного `-`, `f32`/`NoStd` `/`/`%`, `SizedInt **`, `parse_sized_num`, `abs` под `forbid_implicit_panics`.
- **`RC-WASM-FLOAT-ORD-EQ`** (`142, 197`, P1): семантика `NaN`/`-0.0` в `aoc_partial_cmp` и `GeomValue::geom_eq`.
- **`RC-WASM-CLOSURE-FORK`** (`140`, P1), **`RC-WASM-FOR-TRACKING`** (`143`, P1), **`RC-WASM-STEP-MEM`** (`66, 147`, P2), **`RC-WASM-MEM-GUARD`** (`63`, P2), **`RC-WASM-VFS-AST`** (`61`, P1), **`RC-WASM-MATCH-ENUM`** (`62`, P1), **`RC-WASM-HOST-PROP`** (`141`, P1), **`RC-WASM-WHEN-PRUNE`** (`146`, P1), **`RC-WASM-GEOM-PARITY`** (`196`, P1).

### 3.7. DevTools, Docs, Редакторы и CI (`devtools`, `docs`, `editors`, CI, Шарды 6A и 6B)
- **`RC-DEV-VAULT`** (`159`, P0): неуничтожаемые ключи `LEGACY_MAP_KEY` и прототипный `in`.
- **`RC-DEV-STUDIO-ASYNC`** (`163, 164, 166, 167, 214`, P0..P2): гонки переключения дня (`applySnapshot`), `killExecution`, `runOnPersonalInput`/`onCompiled`, `translateSeq`, `setProfile`.
- **`RC-DEV-WASM-LIFECYCLE`** (`155, 156, 208`, P1/P2), **`RC-DEV-MV3-SEC`** (`160, 209`, P2/P3), **`RC-DEV-EDITOR-PARITY`** (`157, 158`, P2), **`RC-DEV-VIS-CAM`** (`165, 210`, P2), **`RC-DEV-UI-DOCK`** (`162, 169, 211..213, 215`, P2/P3), плюс одиночные (`69, 161, 168`).
- **`RC-TM-GRAMMAR`** (`171, 220`, ч. `176`), **`RC-TS-GRAMMAR`** (`177, 224`, ч. `176`), **`RC-VSCODE-LSP`** (`174, 175, 227`), **`RC-DOCS-SHARE`** (`170, 221`), **`RC-COPY-TIMER`** (`222`), **`RC-EDITOR-SHIFTTAB`** (`218`), **`RC-DEVCONTAINER`** (`172, 226`), **`RC-AGY-MCP`** (`70, 71, 72, 173, 223`), плюс одиночные (`73, 178, 216, 217, 219, 225`).

---

## 4. Приоритизированный план исправлений («что и как чинить»)

Ниже приведена рабочая очерёдность устранения всех подтверждённых первопричин и уточнений к `review-neon.md`.

### Волна P0 — Критические дефекты (12 пунктов)

1. **`RC-SCOPE-FLOW` (`#1, #2`):**
   - `aoclang-core/src/infer/mod.rs:7685–7700, 7889–7940, 9603–9635`: в `TypedAssign { is_let: true }` при `block_depth > 0 || find_var.is_some()` всегда делать `push_binding`, сохранять `(scope, name, prev_defined, prev_nonnull)` + маркеры `break_states`/`continue_states` в `let_scopes`, восстанавливать их при выходе из `block_inner` и **до** проверки `state.nonnull` в `do_block` (и проверить `match_stmt`).
   - `aoclang-core/src/infer/mod.rs:7522–7673` (`for_slice_or_array`): перевести на `push_binding`/`pop_binding` + `define_loop_var`, восстанавливать `saved` для `final_continues`/`breaks`/`after` (учитывая `final_diverged`, как в `for_statement`).
2. **`RC-CG-UNINIT` (`#3`, + `#40` P1):**
   - `aoclang-core/src/codegen/mod.rs:567, 2214, 4538`: убрать `unsafe { core::mem::zeroed() }` для `FuncTier::ExternC`; добавить `ExternC` в `uninit`/`needs_generic_default` и в `default_value_rec` генерировать безопасную заглушку `{ extern "C" fn __aoc_uninit(...) -> R { unreachable!() } __aoc_uninit }` через `self.rust_type`.
3. **`RC-DEADCODE-AST` (`#4`):**
   - `aoclang-core/src/hir.rs:922` и `aoclang-core/src/codegen/mod.rs:6564`: при отсутствии записи в `analysis.lowered` понижать неразрешённый `TemplateArg { literal, .. }` как строковый литерал `literal` вместо `unreachable!()`.
4. **`RC-TYPE-UNIFY` (`#5`):**
   - `aoclang-core/src/types.rs:891–912, 640–693`: в `occurs` при `Type::Var(v)` рекурсивно проверять `self.links[root]`; вызывать `occurs` перед каждым `rebind` в ветках `Null`/`Opt` (и защитно в самом `rebind`).
5. **`RC-JSON-PARSER` (`#7`, + `#179` P3):**
   - `aoclang-core/src/map.rs:341–396`: в `parse_value` принимать только `true`/`false`/`null`, возвращать `Err` на неожиданных байтах (`}`, `,`, `]`), требовать `,`/закрывающую скобку в `parse_obj`/`parse_arr` и добавить лимит глубины рекурсии в оба парсера (`map.rs` и `meta.rs`).
6. **`RC-PARSER-DEPTH` (`#8`):**
   - `aoclang-core/src/parser.rs:667, 1673`: обернуть `parse_type_expr`, `parse_when_item` (плюс сиблинги `parse_when_cond`, `pattern_primary`, `assign_targets`) в `self.nested(...)`.
7. **`RC-METHOD-PARITY` (`#25`):**
   - `aoclang-core/src/infer/collections.rs:4077–4133`, `codegen/mod.rs:6805–6872`, `codegen/data.rs:3625–3636, 3689, 3707`, `aoclang-wasm/src/eval.rs:8735–8805`: поддержать `Bytes.as_slice`, исправить `CStr.to_str()` (убрать `.map(|s| s.to_string())`), синхронизировать методы `Bytes` (`append`/`clear`/`to_list`/`to_str`/`decode`/индексная запись) и `Result.expect` во всех 3 подсистемах.
8. **`RC-SLICE-MUT` (`#26`):**
   - `aoclang-core/src/infer/collections.rs:1048–1062`: запрещать `mark_mutated` на `Type::Slice { mutable: false, .. }` наравне с `Type::Tuple(_)`.
9. **`RC-CLI-PATH` (`#46`):**
   - `aoclang-cli/src/targets_driver.rs:392–435`, `lib.rs:1344–1424`, `rustmeta.rs:18–38`, `aoclang-rustmeta/src/lib.rs:772`: валидировать `fpu-subcrate`, `linker-script`, `package.name` и ключи `[rust-dependencies]` как одиночные безопасные компоненты пути; регистрировать все подкаталоги/артефакты драйвера в `build_dir::prepare()` и `build_dir::check()` до любых записей, использовать `write_if_changed`.
10. **`RC-DEV-VAULT` (`#159`) и `RC-DEV-STUDIO-ASYNC` (`#163`):**
    - `devtools/src/adapters/chromeStorageVault.ts:83, 104–117, 172, 186–188`: в `removeRecord` обоих классов удалять ключ из `LEGACY_MAP_KEY[ns]`; заменить `in` на `Object.prototype.hasOwnProperty.call`.
    - `devtools/src/composables/useStudioState.ts:901–1000`: перенести загрузку `extractedOverrides`, `customTests`, `personalInput`, `submittedAnswers` в начальный `Promise.all` до коммита `snapshot.value = snap` и блокировать мутации до завершения переключения дня.

### Волна P1 — Высокие дефекты (76 пунктов)

1. **Фронтенд и вывод типов (`#6, #9–#15, #23, #24, #79, S9-1, S9-2`):**
   - `#6`: `pending_gt: Option<Token>` в `parser.rs` (интегрировать в `peek`/`after`/`bump` и откат `pipe_rhs`/`try_lambda`).
   - `#9, #12, #13`: передавать `Some(ROOT_MODULE_ID)` в `params` для AoC; учитывать `bound`/`is_let`/`#`-имена; не сбрасывать `ParamMode` на `Generic(_)`, вызывать `mark_mutated` для `OwnershipMode::Mut` в `call_impl_method` и учитывать его до fixed-point.
   - `#10`: инстанцировать `impl_method_generics` в `call_user_fn` и создавать свежие `TVar` из `impl_method_generics` до унификации с `recv_ty` в `call_impl_method`.
   - `#11`: вынести `unify_to_expected` (с разворачиванием `Opt<T>` для не-optional/не-`Null` источника) во все 6+ точек явных аннотаций (`TypedAssign`, `Return`, `StructLit`, `assign_index`, `assign_attr`, `define_internal`).
   - `#14`: `ExprKind::Method` (`impl`) + `typed_assign_vars` в `loop_modified_vars`.
   - `#15`: `ExprKind::Method` в `record_indirect_common_mutations_with_modules`; `module_constants`+`imported_consts` в алиасинге и `infer/mod.rs:8224, 9589`; фильтрация затенённых имён и `resolved_call_targets` в `transitive_common_access`/`ctx_mutable`.
   - `#23, #24`: единый `replace_pipe_it_stmts`/`replace_pipe_it_target` без `StmtKind::For` в `stmt_shadows_it`; `None` вместо `Some(arg_expr)` в `flat_map`.
   - `#79`: рекурсия `is_scoped_borrow` в `Array`/`Dict`/`Future`/generics + проверка `TopItem::Enum`/`Union`.
   - `S9-1, S9-2`: запретить `it` в `StmtKind::TypedAssign` (или унифицировать по всем паттернам/бэкендам); в `dataset_compare` возвращать `None` для `(Set, Set)` при `Eq | Ne` (и выровнять `<`/`>` в цепочках).
2. **Безопасность профилей `web_taint` и `DriverVerifier` (`#16–#22, #89, #91`):**
   - `#17, #19`: обходить `analysis.lowered` (с `visited`) в `web_taint` (`check_cross_boundary_leaks` и `compute_server_only`) и `DriverVerifier` (`check_expr`, `scan_direct_effects_expr`, `collect_calls_expr`).
   - `#16, #18, #89`: единый ключ `__impl_{type_id}_{name}`, проброс `struct_defs`/`enum_defs`, `MacroCall`, `Enum`, `StructLit` (модуль определения), `TypedAssign`, `rust_aliases`.
   - `#20, #21, #22, #91`: path-sensitive `fpu_depth` с изоляцией `Lambda` и проверкой `Return`/`break`/`continue`; рекурсия `subst_generic_type` по полям `Struct`/`Enum`/`Union` и типам `RectIndex`/`Bits`/`VisScene`/`Segment..Ball`; запрет неисчерпывающего `match` и `**`/`<<`/`>>` (в т.ч. `AugAssign` и sized-int `**`) при `forbid_implicit_panics`; единый хелпер вызовов для `Call`/`Method` и валидация `@irql` в `Impl`.
3. **Кодогенерация `aoclang-core/src/codegen` (`#27–#32, #35, #37–#41, #101, #103, #105`):**
   - `#27, #39`: не дублировать `common`-переменные в локалы при `uses_common_fn == true`, сбрасывать `building_common` в лямбде, проверять `captured_common` в `TypedAssign`/`assign_to`; в `call_value` не клонировать place-замыкание при вычислении аргументов.
   - `#28, #29, #30, #31, #41`: `subst_generic_type` во всех 7 точках `EnumVariant`/`match`; знаковые `NonZeroI*` через `idiv`/`imod` (и запрет в `is_safe_divisor`); согласование `match_stmt` `else` и `arms.len() <= 32` в `stmt_list_always_returns`; единый `AugStep::Attr`/`Index`/`Unwrap`; удаление затеняющего рукава `ForeignRust Attr` в `mod.rs:6970`.
   - `#32, #35, #37, #38, #40, #101, #103, #105`: `usize::try_from` + `index_oob_fail` в `Slice`/`.get()`/`.split_at_checked()`; индексный цикл в `for_slice_or_array_stmt`; эмиссия `let _ = <val>;` + `tail_never = true` в `prefixed_brace_block`; делегирование кортежной арифметики в `numeric_text`; общий `uninit`-хелпер во всех 5 местах (`#40`); `.chars().count()` для `len(&str)`; заморозка `deferred_effect` в `len(Grid)`, `!alloc divmod`, `min`/`max`; единый `is_copy_val` с `args` в `Union`/массивах.
4. **Рантайм, CLI, Rustmeta, LSP (`#44–#45, #47–#52, #54–#55, #57, #110–#111, #119, #124, #128`):**
   - `#110, #111`: `if b == -1 { return Ok(0); }` в `$try_rem_trunc`; `extern "C" fn` для `trap_abort()`.
   - `#44, #45, #48`: `{:?}` + запрет управляющих символов в `ffi_build.rs`; `format_toml_key` + полный `escape_toml_string` в `targets_sys.rs`/`manifest.rs`/`lib.rs`; `shell_literal`, `serde_json`, парсинг SemVer `(maj, min, pat)`, экранирование `.rc` и `.desktop` в `bundle_desktop.rs`.
   - `#47, #49, #119`: валидация `display_name`/`jni_pkg`/`jni_cls`; проверка `symlink_metadata` на финальном компоненте `root` до `canonicalize()`; одиночный `symlink_metadata` + атомарная запись `.aoclang-build` + блокировка `.aoc-project-lock.guard`.
   - `#50, #51, #52`: убрать `CStr -> const char*` из `map_c_type`; `allow_array: bool` и `len > 0` в `map_c_decl`; `typedef` для `@repr(transparent)` с топологической сортировкой.
   - `#54, #55, #124`: `cfg!(target_os = "linux")` и `[target.<host>]` для `lld`/`mold`; только `codegen.crt` в глобальном `[build]`, per-target CRT в `build.rs`; не затирать именованный `--target` / роль через `apply_triple_to_compile_options`.
   - `#57`: обход приватных `mod`, многошаговое/glob-разрешение `pub use` и алиасинг методов в `aoclang-rustmeta` + `rustmeta.rs`.
   - `#128`: `u32::try_from`, `checked_add(1)` и `saturating_sub(1)` во всех входах `aoclang-lsp/src/lib.rs` и `rs_blocks.rs:472`.
5. **WASM-интерпретатор и паритет (`#61–#62, #64–#65, #140–#146, #148, #196–#197, #199`):**
   - `#61, #62, #146`: `parse_with_profile_offsets` (`pub` в `core`) + `.max(...)` в `VfsGraphBuilder`; разрешение `MatchPat::Name` по типам/enum_defs в `match_pat` и `collect_match_pat_names`; вызов `prune_when_program` до `check_wasm_native_ffi` во всех пайплайнах WASM.
   - `#64, #65, #144, #145, #148, #199`: прямые касты `float -> int` и `int -> f32`; `SizedInt`/`F32` и `OverflowPolicy` в `eval_tuple_binop` и унарном минусе; IEEE `/` и `%` для `f32` и `NoStd` `f64`; `OverflowPolicy` в `SizedInt **`; проброс `forbid_implicit_panics` в `Evaluator` для `abs`.
   - `#140, #141, #142, #143, #196, #197`: рекурсивное `fork_if_shared` + `fork_closures` в `rotate_val`/`capture_stored_lambda`/`for`/`match`/`Result`; `HostModule` `get:`/`set:` в `exec_aug_assign`/`read_place`/`write_place`; рекурсивное `aoc_partial_cmp_depth`/`iter` для `Struct`/`Enum`/`Result`/`Dict`/`Set` и `self == other` в `geom_eq`; `WatcherRoot` + `CapturedLocal` + `notify_rebind` в `assign_var`/`assign_aug_var`; `true` в `Line2`/`Line3::contains_int`.
6. **DevTools и Antigravity MCP (`#69, #70, #72, #155–#156, #164, #166–#167`):**
   - `#69`: передача `profile` в `buildCaseExecutionResult` для маршрутизации Core Part 2.
   - `#155–#156`: обработка `WORKER_TRAP` до `if (!entry) return;`, учет `capturedEpoch !== this.epoch` и респавна в `hasActiveSuiteRun()`, `terminateCurrentWorker()` при `INIT ERROR`, завершение промисов в `dispose()`.
   - `#164, #166, #167`: статус `'cancelled'` и `deferredLintAfterRun` напрямую в `killExecution()`; единый захват снимка до `runSuite` + проверка `exportRevision` в `onCompiled`; монотонный `translateSeq` в `translateCurrentBrief`.
   - `#70, #72`: экранирование `"`/`'` в обоих `highlight.ts` + JS `Map` вместо `data-copy-value`; изоляция WASM в `worker_threads` Worker в `server.mjs` с перезапуском после trap.

### Волна P2 — Средние дефекты (98 пунктов)

Группируются по подсистемам для пакетных исправлений:
- **`aoclang-core` фронтенд (`#74–#78, #80–#88, #92–#97`):** follow-set `pipe_rhs` (`?`, `as`, сравнения), `CORE_KEYWORDS` в `at_struct_lit_brace`, `GroupKind::Bracket(char)` + `collect_raw_macro_args` + `parse_attrs`, лексическая нормализация в `module_path`, `pointer_width_bytes` в `meta.rs`, `directives::prepare` (`extern fn`/`Property`/`Rem`/`#define//`), `HirExprKind::Cast`/`Assign.targets` в `E_PINNED_MOVE`, индивидуальный `(neg, mag)` в `int_lit_exprs`, `scope_generics_map`, снятие `nonnull` в `try_expr`, `params.len()` в `has_explicit_sig`, отложенная фиксация сдвигов `<<`/`>>`, `TypedAssign` в `lambda_mutates_var`/`walk_targets`, `bounds.rs` (`Set`/`Dict.update`/`fixpoint`/`Ptr`), `eq_sites` для равенств (`#94`), паритет sized-int в геометрии/солвере (`#93, #95`), отказ от жадной унификации 2D `AABox` (`#96`), `raw_left`/`raw_right` в `dataset_compare` (`#97`).
- **`aoclang-core` `web_taint`/`codegen` (`#33–#34, #36, #90, #98–#100, #102, #104, #106–#108`):** `Bytes.push`/`clear` в `MUTATING`; `core::`/`alloc::` пути и `mem::replace` вместо `std::`/`mem::take`; `core::array::from_fn` для не-`Copy` массивов; `compute_server_only` + `root_local_imports` + `server_only_local_mods`; прямое `r` для `StrSlice.as_str()`; `Val::Place` в `tap`; `self.stored` в `Result.unwrap_or` и `store_index`; `Enum` + `Option`/`Opt` + `#[serde(default)]` в `web.rs`; `u32::try_from` в `Pow`; общий прелюд и `trait as _` в подмодулях; `snapshot` для `Type::Func` не-inline; сдвиг `rs_line`/`.aocmap` в `with_loop_strings`.
- **`aoclang-rt-*` / `aoclang-aoc` / `kb` (`#42–#43, #67–#68, #109, #112, #114–#117, #149–#153, #186`):** линейные допуски геометрии в **обоих** бэкендах (`#42, #43, #115`); замена `AtomicU64` в `rt-alloc`, `vis.rs` и `aoclang-aoc/src/input.rs` (`#109`); `#![no_std]` хук для `Exit101` в `fail_core`/`fail_alloc` (`#112`); `try_check_alloc` в `try_windows`/`join_*`/`Bits::bits` (`#114, #117`); `NaN`-фильтр в `solve` (`#116`); `IndexList::move_after`/`ring` (`#67, #68`); `i128`/`checked_*` арифметика и точный `grid::intersect` в `kb/rust` и `dot*_int` (`#149–#153, #186`).
- **`aoclang-cli` / `aoclang-rustmeta` (`#53, #56, #118, #120–#123, #125–#127`):** `enum @repr` + `align(N)`/`isize`/`usize`, `*const` справа от `*`, валидация идентификаторов; iOS Simulator `-mios-simulator-version-min=` + `crate_ident` + `min_sdk`, RISC-V `-f,-d`, ключи `driver_blocks`; ошибки секций в `load_manifest` и `cmd_check --stdin`, `rustc -vV` и несуществующий путь проекта; разрешение путей `impl` и парсинг `syn` в `rustmeta`.
- **`aoclang-lsp` (`#58–#60, #129–#139, #192`):** Windows `\\?\` / `\\?\UNC\` в `path_to_uri`/`uri_to_path`; `recv_start_col` в `find_expr_ending_near`; локальные области/секции/`elif` в `definition_at`/`find_var_*`; оверлей буферов + `lib.rs:625,646` + `allowed_roots`; `word_at_col`/`extract_receiver_expr` на `!`/`?`, `'...'` в сканерах; `expr_max_line`; защита от симлинков/`target`/`.git` в `search_rust_symbol_in_dir`; `\xHH`/`\u{...}` в `rs_blocks.rs`; `CompileOptions` для proc-macro и `EntryMode::Lib` в `project.rs`; `std::aoc` hover + `path_prefix.is_empty()`; фильтрация `is_pub` и привязка `::` к модулю + `rm.enums`; struct-варианты enum и `DoBlock` в `Match`; `good_is_current` в `UnitAnalysis`.
- **`aoclang-wasm` (`#63, #66, #147, #198`):** `reserve_bytes` до аллокаций; `tick_n`/`reserve_bytes` в `solve`/`extrapolate`/`max_clique`; `HostModule::checkpoint()` во всех 10 inline-циклах; убрать `.trim()` в `parse_sized_num`.
- **`devtools` / `editors` / CI (`#71, #73, #157–#158, #160–#162, #165, #168–#169, #173–#176, #208, #210–#211, #214, #219, #223, #226`):** `Slice`/`Array`/`Bytes` в каталоге/typeResolver; `return false` в `isSymbolVisibleInScope`; `isAllowedAocTabUrl` (`port === ''`) + `navSeq` + fail-closed `onConnect`; `settled` + `destroy()` в `chromeTranslator`; `MIN_SCALE = 1e-18` + `cancelCameraAnimation()` в `VisCanvas2D`; синхронизация `PlaygroundPane`/`ExampleOutputPane`/`useStudioState` (`saveDay` для `profile`, `copyTextToClipboard`, `visMaximized`, watcher `generated.rs`, `trapped` в `compiled.check_json`); ограничения `server.mjs` и `mode === 'code'` в Antigravity; `ProcessExecution` + `lspInitGen` + `stdin.on("error")` в VS Code; `!(?!=)` в CodeMirror/TextMate/Tree-sitter; `activeWorker !== worker` в `docs/wasmRunner.ts`; `bash aoclang-wasm/build-web.sh` + `sync:wasm` в `.devcontainer`.

### Волна P3 — Низкие дефекты (43 пункта)

- **`aoclang-core` (`#179–#183`):** `meta::JsonParser` (`#179`), `(m.id + 1)` в `hir.rs` (`#180`), `is_ascii_hexdigit()` в `lexer.rs` (`#181`), `Var`/`Error` и `index_ok`/`item_ok` в `grid_index`/`assign_index` (`#182`), `Never` в `Bytes*` (`#183`).
- **`aoclang-rt-*` / `aoclang-aoc` / `kb` / `examples` (`#113, #154, #184–#185, #187–#188, #200–#207`):** `try_borrow()` в `LocalFunc0..12`/`Func0..12`; `{clean:e}` в `push_json_f64`; `target_arch = "wasm32"` в `web.rs`; `strip_bom` + `NotFound` в `load_session`; `max_single_alloc_bytes()` в `comb.rs` (`try_check_comb_alloc` и `try_subsets`); граничные исправления в `kb/rust` (`sliding_max`, `eval_math`, `count_paths_dag`, `bfs_multi`) и `kb/tools` (`AUTO:code` вложенные хелперы + синхронизация `algorithms.md`, 404-ссылки в `stats.md`, `AUTO`/`impl_re`, `lint.py`); HTTP `404` и `resp.ok` в `examples/06_fullstack_web`.
- **`aoclang-cli` / `aoclang-lsp` (`#189–#191, #193–#195`):** `sanitize_c_ident`; убрать `Type::Tuple` `.0` из `complete_dot`; обход `TemplateArg` в `collect_program_exprs`; `bracket_depth` в `is_type_annotation_context`; `-32600` после `shutdown` и запрет ответа на уведомления; ветка `Some('"')` в `parse_macro_inner`.
- **`devtools` / `docs` / `editors` / CI (`#170–#172, #177–#178, #209, #212–#213, #215–#218, #220–#222, #224–#225, #227`):** диапазон year/day в `domExtractor`; клавиатура VFS-вкладок, `Space` на `<button>`, `diag.file` в `ExampleOutputPane`; `TryInPlayground`/`shareCodec`/`editorUi`/`highlightRustCode`/`Copy` таймеры (`docs` + `antigravity-plugin`); `Shift+Tab` на позиции `0`; TextMate директивы/`do {` + Tree-sitter правила/`src/parser.c` + порядок `@type`/`@constant` в Helix `highlights.scm` + `EXDEV` в `helix/install.py`; `pgrep -f "[a]stro dev"`; проверка `antigravity-plugin` и `$(NODE)` в CI/`Makefile`; проверка `isDiagnosticsEnabled()` в VS Code fallback.

---

## 5. Сводка отклонённых и существенно пересмотренных замечаний

### 5.1. Целиком отклонённые пункты (0 из 229) + заметка раздела 9
- Ни один из 227 пунктов `review-neon.md` и 2 дефектов раздела 9 `review-astra.md` не был отклонён целиком.
- **Подтверждённое не-нарушение из раздела «Сомнения» (`review-neon.md:559` / `review-astra.md:301`):** нераскрытие `#define N 5` внутри строковой интерполяции `print("{N}")` соответствует задокументированному контракту («вне строк и комментариев») и в список исправлений не включается.

### 5.2. 11 пунктов с вердиктом «ПРИНЯТЬ ЧАСТИЧНО» (отклонённые подпункты и контрдоказательства)

| № | Отклонённая часть формулировки `review-neon.md` | Контрдоказательство (`file:line` + проверка) | Что остаётся принятым |
|---|---|---|---|
| **15** (`🔴`) | Прямое присваивание `XS = ...` или `XS.append(...)` на импортированной константе позволяет её мутировать | `XS.append(...)` отклоняется в `infer/collections.rs:1015`; `XS = ...` создаёт отдельную локальную переменную (`review-astra.md` подтверждено) | **P1:** передача Core/imported `const` в `ParamMode::Mutate` падает только в `rustc`; `ExprKind::Method` в косвенных мутациях `common` (`rustc E0596`); `N += 1` на импортированной константе в `do`; ложный алиасинг при затенении |
| **46** (`🟢`→**P0**) | Перезапись уже существующего файла `linker-script` без симлинков | `aoclang-cli/src/targets_driver.rs:402` содержит `if !mem_path.exists()`; повторный запуск с существующим `evil.x` сохранил `USER_MEMORY_X` (`True`) | **P0:** перезапись существующих файлов через `fpu-subcrate`, выход за `build_dir` через `../`/абсолютные пути в `fpu-subcrate`, `linker-script`, `package.name`, `[rust-dependencies]` |
| **49** (`🔴`) | Симлинк на внешний каталог с пользовательским `Cargo.toml` полностью обходит защиту `build_dir` | `aoclangc build --build-dir <sym_to_ext_cargo>` завершился `rc=2` (`небезопасный каталог сборки: .../Cargo.toml`), так как `check()` проверяет `outputs` после `normalized()` | **P1:** `dir.is_symlink()` в `build_dir.rs:43` действительно мёртв из-за `normalized()`, и запись разрешается в пустой внешний каталог или каталог с пользовательскими файлами (`notes.txt`) |
| **71** (`🟡`) | Ошибка `EACCES` при чтении файла «роняет запрос необработанным исключением» | На файле `chmod 000` `server.mjs` не упал — `@modelcontextprotocol/sdk` перехватил `EACCES` и вернул валидный MCP-ответ `isError: true` | **P2:** чтение произвольных файлов вне `.aoc`/`.rs` без лимита размера, утечка соседнего `input.txt` через `tryReadSiblingInput` при несуществующем `file_path`, отсутствие чистого `structuredContent` с диагностикой `io` |
| **92** (`🟢`) | Недостающие bounds для `AugAssign` над `Set` (`s += ...`) | В парсере (`parser.rs:2745`) и типизаторе (`infer/dataset.rs:93`) не существует ни одного `AugAssign`-оператора для `Set` | **P2:** затенённые ветки `Set.filter`/`partition` (`rustc E0277`), `Dict.update`, лишний `Ord` в `fixpoint(f64)`, `Clone` для `Ptr`/`NonNull` `.as_ref`/`.as_mut` |
| **94** (`🔴`) | *Методы* `xs.period_len()`, `xs.period()`, `xs.rotate_to()` отвергают структуры с `PartialEq` (и обычные `struct` без `ForeignRust`) | В `infer/collections.rs:3452, 3477, 3485` эти три метода уже используют `eq_sites`; обычная `struct` автовыводит `AocCmp` | **P2:** на `@derive(PartialEq)`-структуре с `serde_json::Value` все 7 форм (`xs == xs`, функции `period_len`/`period`/`rotate_to`, метод и функция `rle`, `fixpoint`) ошибочно требуют `Ord`/`AocCmp` |
| **100** (`🟢`) | Операции с `Dict<K?, V>` по ключу `K` ломают `rustc E0308` | Фронтенд `infer` запрещает `Opt` в ключе `Dict`, поэтому через `.aoc` не воспроизводится | **P2:** `Result<T?, E>.unwrap_or` и запись `T` в `[T?; N]` / `&mut [T?]` реально падают с `rustc E0308` (+ защитно перевести ключи `Dict` на `self.stored`) |
| **102** (`🟢`) | `web.rs` вообще не распознаёт optional-поля с `i64` (`int?`) | `TypeExpr::Opt` (`a: int?`) уже распознаётся в `codegen/web.rs:57` | **P2:** `TopItem::Enum` не получает `#[serde(with)]`, `Option<i64>`/`Opt<i64>` (`TypeExpr::Named`) пропускаются на `web.rs:42`, отсутствует `#[serde(default)]` |
| **140** (`🟢`) | Литералы списка `[f]` (`outer1 = [f]; outer2 = [f]`) и структур `StructLit` утекают замыкание | `ExprKind::List` (`eval.rs:3133`) и `ExprKind::StructLit` (`eval.rs:3462`) уже вызывают `.fork_if_shared()` | **P1:** подтверждены утечки в `rotate_val`/`rotate_to_val`, `for`/`match`, `capture_stored_lambda` (`captured_common`), `Result`/`Enum`, и пропуск внутреннего клонирования в `fork_if_shared` при внешнем `strong_count == 1` |
| **160** (`🔴`) | Префиксной проверки `chromeAocPageClient.ts` достаточно для эксфильтрации/инъекции с поддельного домена | `wxt.config.ts:16` (`host_permissions`) и `aoc.content.ts:205` (`matches`) ограничивают инъекцию только `https://adventofcode.com/*` | **P2:** префиксный обход на `evil.tld` запускает `PANEL_RELAY` ретраи, `isAllowedAocTabUrl` не проверяет `parsed.port === ''`, отсутствует `navSeq`, `background.ts:26` fail-open при отсутствии `port.sender?.id` |
| **176** (`🔴`) | *Все* TextMate-грамматики неправильно разбирают `x!=0`, `it!=0`, `true!=false` | По проверке в Shiki все 3 TextMate-грамматики корректно разбирают `x!=0`, `it!=0`, `true!=false` (`!=` как `keyword.operator`); `highlight.ts:251` также защищён | **P2:** в `devtools/src/editor/aoclangLanguage.ts:183` (CodeMirror) и `editors/tree-sitter-aoclang/grammar.js:261` (`x!=0`, `it!=0`, `true!=false` сломаны), а во всех 3 TextMate сломан `x |> sorted!=0` |

### 5.3. Итог пересмотра остальных спорных пунктов из `review-astra.md`

- **5 полностью подтверждённых `🔴` (`37, 40, 72, 103, 136`):**
  - **`#37`:** `do { fail("left") if true else fail("right") }` и `async { ... }` роняют `unreachable!()` / генерируют пустой `async {}`, т.к. расхождение в `Code.val`, а не `Code.pre`.
  - **`#40`:** `NonZeroU32`, `Result<int, NonZeroU32>`, `Future` (`async { x }`) падают с `rustc E0277` в `emit_test`, `function`, `part` и `lambda` (пример Astra с `Result<int, str>` обошёл баг через спец-ветку `Err(String::new())`).
  - **`#72`:** одиночный неглубокий trap в `server.mjs` переживает вызов, но серия из 55 trap исчерпывает 1 MiB shadow stack (`wasmMod = null` возвращает тот же ESM-синглтон), и сервер навсегда ломается с `memory access out of bounds`.
  - **`#103`:** при `deferred_effect = true` (`IfExp`) `len(Grid)` и `!alloc divmod` вызывают аргумент **2 раза**, а `min([10,20,30], ...)` вызывает `bump()` **3 раза** (и **0 раз** на `[]`).
  - **`#136`:** `gcd` входит в `CORE_PRELUDE_ALWAYS`, а для реальных `std::aoc` (`manhattan`, `bfs` из `AOC_PRELUDE`) в Core-профиле hover возвращает `None`, тогда как `foo2::print` получает ложный глобальный hover.
- **Все 25 пунктов `🟠` (`41, 78, 86, 90, 105, 113, 119, 132, 133, 138, 142, 143, 167, 172, 174, 182, 185, 192, 197, 210, 211, 216, 219, 224, 226`):** все 25 подтверждены эмпирическим воспроизведением или точной трассировкой недоступного окружения.

---

## 6. Полный по-пунктный реестр верификации (`1..227`, `S9-1`, `S9-2`)

Ниже приведены верифицированные карточки по всем **229** пунктам в строгом числовом порядке (`1..227`, затем `S9-1`, `S9-2`).

### Пункт 1 — **Затенение `let` портит внешний `FlowState` (`nonnull`/`defined`) и утекает между ветками `if`/`else`.**
- **Заявлено (`review-neon.md`):** Critical | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-SCOPE-FLOW` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:7685–7700` (`block_inner`), `7889–7940` (`StmtKind::TypedAssign`), `9603–9635` (`do_block`).
- **Проверка и воспроизведение:**
  - `if false: let x = 1 else: let x = 2; print(x)` через `./target/debug/aoclangc run` компилируется и печатает **`0`** (утечка `defined("x")` из `then`+`else` через `FlowState::merge` и запись во внешнюю/неинициализированную переменную).
  - При `x: int? = maybe()` (внешняя) + `if c: let x = 1 else: let x = 2`: `block_inner` вызывает `pop_binding`, не восстанавливая `state.defined`/`state.nonnull` (а также не очищая `break_states`/`continue_states`, если перед `break`/`continue` внутри цикла был `let x = 1`).
  - В `do_block` (`9612–9630`) проверка `for outer in &state.nonnull` выполняется **до** обработки `let_scopes`, поэтому `do { let x = null; 0 }` при внешней non-null `x` даёт ложную ошибку.
- **Сиблинги и валидация фикса Neon:**
  - Проверить также `match_stmt` (`arm.body`), если он вызывает `block` vs `block_inner`.
  - **Замечание к фиксу Neon:** на верхнем уровне `fn`/`part`/`test` `analyze_fn` вызывает `block_inner` напрямую с `block_depth == 0`, а вложенные ветки — `block` (`block_depth >= 1`). Условие `block_depth > 0 || find_var.is_some()` корректно, но для `let` при `block_depth > 0` обязательно сохранять `(scope, name, prev_defined, prev_nonnull)` в `let_scopes`, восстанавливать их и в `state`, и в срезах `break_states`/`continue_states` (по аналогии с `run_cond_let_body`, строки `8632–8684`), а в `do_block` выполнять восстановление до проверки `state.nonnull`.
- **Как чинить:** Ввести в `let_scopes` записи с сохранёнными `prev_defined`/`prev_nonnull` и маркерами `break_states`/`continue_states`; при `is_let && (self.block_depth > 0 || self.find_var(scope, name).is_some())` всегда создавать `push_binding`; восстанавливать `state` и `break_states`/`continue_states` при выходе из `block_inner` и перед проверкой внешнего `nonnull` в `do_block`.

---

### Пункт 2 — **`for_slice_or_array` не создаёт shadow-binding и безусловно помечает элементы `Opt<T>` как `nonnull`.**
- **Заявлено (`review-neon.md`):** Critical | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-SCOPE-FLOW` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:7522–7673` (`for_slice_or_array`, конкретно `7538`, `7550`, `7611`, `7647`).
- **Проверка и воспроизведение:**
  - `pub fn f(xs: [int?; 2]): for x in xs: print(x + 1)` через `aoclangc emit` компилируется без ошибки проверки на `null` и генерирует `(*v_x.as_ref().unwrap())` → паника на `None`.
  - `x = "hello"; for x in xs: ...; print(x + "!")` через `aoclangc check` падает с «строковый литерал не может быть целое число» — `bind_key` без `push_binding`/`pop_binding` перезаписал тип внешнего `x` в `self.vars`.
- **Сиблинги и валидация фикса Neon:**
  - Сравнение с `for_statement` (`infer/collections.rs:2079–2180`): `for_slice_or_array` (1) не вызывает `push_binding`/`pop_binding`, (2) не использует `define_loop_var` (`infer/mod.rs:8332`), (3) не восстанавливает `saved` в `break_states`/`continue_states`, (4) на строке `7656` сливает `&entry` и `&current` без учёта `final_diverged`/`final_continues` последнего прохода (хотя `current` уже неподвижная точка, лучше унифицировать с `for_statement`).
- **Как чинить:** Использовать `push_binding`/`pop_binding` и `define_loop_var` (как в `for_statement`), восстанавливать `saved` для `final_continues`/`breaks` и `after`.

---

### Пункт 3 — Пункт 3
- **Заявлено (`review-neon.md`):** Critical | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-CG-UNINIT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:567` (`default_value`), `2214` (`default_value_rec` делегирует в `default_value`), `4538` (`module_function` `uninit`).
- **Подпункты:**
  1. `FuncTier::ExternC` в `default_value` генерирует `"unsafe { core::mem::zeroed() }"` — **Подтверждено**.
  2. Локальные переменные, поля `common` и полей структур `extern "C" fn` не защищены `uninit` — **Подтверждено** (в `module_function` `uninit` не включает `FuncTier::ExternC`, а `emit_test`/`function`/`part`/`lambda` вообще не имеют `uninit`, см. `#40`).
- **Воспроизведение:** `aoclangc run` на программе с `cb: extern "C" fn(int) -> int = (x) => x + 1` выдаёт:
  - В `emit`: `let mut v_cb: extern "C" fn(i64) -> i64 = unsafe { core::mem::zeroed() };`
  - При запуске (`rc=1`): `panicked at core/src/panicking.rs:225:5: attempted to zero-initialize type extern "C" fn(i64) -> i64, which is invalid; thread caused non-unwinding panic. aborting.`
- **Валидация фикса:** Предложение в `review-neon.md` (добавить `FuncTier::ExternC` в `uninit`/`needs_generic_default` и в `default_value`/`default_value_rec` генерировать `{ extern "C" fn __aoc_uninit(...) -> R { unreachable!() } __aoc_uninit }`) корректно. Важно: делать это в `default_value_rec` (через `self.rust_type`), чтобы работали и поля структур/кортежей/массивов, включая пользовательские типы в сигнатуре `extern "C" fn`.

---

### Пункт 4 — Пункт 4
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-DEADCODE-AST` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/hir.rs:922`, сиблинг `aoclang-core/src/codegen/mod.rs:6564`.
- **Проверка и воспроизведение:**
  - `fn main(): return; s = "1"; print(s.parse("{int}"))` (Core) через `aoclangc check` падает с `panicked at aoclang-core/src/hir.rs:922:45: internal error: entered unreachable code: resolved template`.
- **Сиблинги и валидация фикса:**
  - `infer/bounds.rs:548`, `params.rs:585, 1800` и `aoclang-wasm` уже обрабатывают `TemplateArg { ordinary, .. }`, а `hir.rs:922` и `codegen/mod.rs:6564` падают в `unreachable!`.
  - **Замечание к фиксу Neon:** в `hir.rs` поле называется `literal`/`ordinary`; если понижать неразрешённый `TemplateArg` в `HirExpr` через `ordinary` (или `HirExprKind::Str(literal.clone())`), нужно убедиться, что и `hir.rs:922`, и `codegen/mod.rs:6564` возвращают корректный строковый узел с `Type::Str` без паники, и что в `hir_verify` недостижимые выражения не нарушают последующих проверок.
- **Как чинить:** В `hir.rs:922` и `codegen/mod.rs:6564` при отсутствии записи в `analysis.lowered` понижать `ExprKind::TemplateArg { literal, .. }` как строковый литерал `literal`.

---

### Пункт 5 — **`TypeTable::occurs` не обходит конкретные ссылки в `self.links`, а ветки `Null`/`Opt` в `unify_concrete` пропускают occurs-check → переполнение стека.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-TYPE-UNIFY` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/types.rs:891–912` (`occurs`), `640–693` (`unify_concrete` ветки `Null`/`Opt`).
- **Проверка и воспроизведение:**
  - `fn f(x): y = [x]; x = [y]` через `aoclangc check` аварийно завершается (`thread 'main' has overflowed its stack`, `rc=-6`).
  - В `types.rs:893` ветка `Type::Var(v)` проверяет только `self.root_index(*v) == self.root_index(var)` и не заходит в `self.links[root]`. Ветви `Null`/`Opt` (`640–693`) вызывают `rebind(...)` без `occurs`.
- **Сиблинги и валидация фикса:**
  - Проверить также `(Func, Func)` (`780–801`) — там унификация идёт только между двумя `Func`, но безопаснее вынести проверку `occurs` в сам `rebind` (или проверять перед `links[root] = ...`), защищая от циклов все вызовы `rebind`.
- **Как чинить:** В `occurs` для `Type::Var(v)` проверять `if let Some(linked) = &self.links[root] { return self.occurs(linked, var); }`; перед каждым `rebind` в `unify_concrete` (`640–693`) проверять `occurs` и возвращать `Err(UnifyError("бесконечный тип"))`.

---

### Пункт 6 — **`pending_gt` не маскирует `peek()`/`eat_punct()`, ломая `Result<List<List<T>>, E>` и тихо искажая `List<List<T>>?`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-PARSER-LOOKAHEAD` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/parser.rs:101, 116–152, 465–481, 853–864, 1006–1017`.
- **Проверка и воспроизведение:**
  - `fn f(x: List<List<int>>?) -> Result<List<List<int>>, str>:` через `aoclangc check` падает с `ожидался «>», а найден «str»`.
  - Отдельно `List<List<int>>?` без ошибки синтаксиса молча разбирается как `List<List<int>?>` (проверено в `case_6b`: ошибка на `if v = x` показывает тип `список из список из целое число или null`).
- **Сиблинги и валидация фикса Neon:**
  - Затронуты все места с `eat_punct(",")`/`eat_punct("?")`/`at_punct(...)` после вложенных `<>`: `parse_type_expr` (`848, 860`), `parse_impl_block` (`1011`), `parse_generic_params` (`658`).
  - **Важное уточнение к фиксу Neon:** в `pipe_rhs` (`3227–3262`) и `try_lambda` (`3013, 3289`) выполняется откат позиции (`saved_pos`, `saved_pending`). Замена `pending_gt: bool` на `pending_gt: Option<Token>` требует также сохранения/восстановления `pending_gt` при откате в `pipe_rhs` (иначе `(x as List<List<int>>)` внутри конвейера при откате может потерять/оставить лишний `>`).
- **Как чинить:** Заменить `pending_gt: bool` на `pending_gt: Option<Token>`, учитывать его в `peek()`/`after()`/`bump()` и сохранять/восстанавливать при откате парсера.

---

### Пункт 7 — **Бесконечный цикл и OOM в `AocMap::from_json` на некорректном массиве вида `[}`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-JSON-PARSER` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/map.rs:341–348` (`parse_value`), `353–396` (`parse_obj`/`parse_arr`).
- **Проверка (точная трассировка `48fbdbd`):**
  - В `parse_value` (`341–348`): ветка `Some(_)` крутится, пока байт не равен `,`, `}` или `]`, и возвращает `Ok(JsonVal::Other)`. На входе `[}` `parse_arr` (`388–393`) вызывает `parse_value()`, та видит `}` и **не сдвигает `self.pos`**, возвращая `Ok(JsonVal::Other)`; `parse_arr` добавляет элемент в `items`, `self.peek() == Some(b',')` ложно, цикл повторяется бесконечно до OOM.
  - Также нет проверки синтаксиса разделителей в `parse_obj`/`parse_arr` (`{"a":1 "b":2}`, `[1,,2]`) и нет лимита глубины рекурсии (`[[[[...]]]]` вызывает переполнение стека).
- **Сиблинг:** `meta::JsonParser` (`meta.rs`, см. № 179) — там в fallback на `parse_value` возвращается `Err`, а разделители проверяются, но **лимита глубины вложенности тоже нет** (`parse_arr`/`parse_obj` в `meta.rs:1157–1195`)!
- **Как чинить:** В `map.rs` в ветке `Some(_)` принимать только литералы `true`/`false`/`null`, возвращать `Err` на неожиданных символах (в т.ч. `}`, `,`, `]`), требовать `,` или закрывающую скобку после элемента массива/поля объекта и добавить ограничение глубины рекурсии (и в `map.rs`, и в `meta.rs`).

---

### Пункт 8 — **Отсутствует лимит глубины рекурсии в `parse_type_expr` и `parse_when_item` (stack overflow).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-PARSER-DEPTH` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/parser.rs:667` (`parse_type_expr`), `1673` (`parse_when_item`).
- **Проверка и воспроизведение:**
  - `fn f(x: *const *const ... int):` (4000 уровней) через `aoclangc check` падает со `stack overflow, aborting` (`rc=-6`).
  - Оба метода (`parse_type_expr` и `parse_when_item`) рекурсивны (включая ветки `parse_type_expr` с `&`, `*`, `[T; N]`, `(T,)`, `fn(...)`, `Named<...>`) и не обёрнуты в `self.nested(...)`.
- **Сиблинги:** Проверить также рекурсивные `parse_when_cond` (`all(...)`/`any(...)`/`not(...)`), `pattern_primary` (`((((x))))`), `assign_targets` (`(((x))) = 1`) — их тоже следует обернуть в `self.nested(...)`.
- **Как чинить:** Обернуть тела `parse_type_expr` (`667`), `parse_when_item` (`1673`), а также `parse_when_cond`/`pattern_primary`/`assign_targets` в `self.nested(...)`.

---

### Пункт 9 — **`finish()` передаёт `root_module_id = None` в `CompileProfile::Aoc`, теряя `param_modes` и мутации в `impl`-методах.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-PARAMS-MODES` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:6245–6249`.
- **Проверка и воспроизведение:**
  - В AoC-профиле: `struct Box: v: int` + `impl Box: fn bump(self): self.v += 1`; `b = Box { v: 1 }; b.bump(); print(b.v)` через `aoclangc run` печатает **`1`** вместо **`2`**.
  - Причина: `root_mod_opt` выставляется как `matches!(self.opts.profile, CompileProfile::Core | CompileProfile::NoStd).then_some(ROOT_MODULE_ID)`, то есть для `CompileProfile::Aoc` передаётся `None`, хотя `program.items` в AoC содержит `struct`/`enum`/`impl`.
- **Как чинить:** Передавать `Some(ROOT_MODULE_ID)` в `analyze_with_modules_and_impls`, `record_indirect_common_mutations_with_modules` и `aliasing_errors_with_modules_and_impls` (при пустом `program.items` цикл по элементам просто не выполняется).

---

### Пункт 10 — **Поломана инстанциация generic `impl` для ассоциированных функций (`Type::new(...)`) и обёрнутых/переставленных параметров.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-GENERIC-IMPL` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:11876–11883` (`call_user_fn`), `5507–5566` (`call_impl_method`).
- **Проверка и воспроизведение:**
  - `struct Pair<T> ...; struct Wrap<U> ...; impl <T> Wrap<Pair<T>>: fn new(a: T, b: T) -> Wrap<Pair<T>>: ...` — вызов `Wrap::new(1, 2)` через `aoclangc check` падает с ошибкой `числовой литерал не может быть T`.
  - В `call_user_fn` (`11878`) инстанцируются только `sig.sig.generics`, но не `self.impl_method_generics`.
  - В `call_impl_method` (`5508–5542`) сначала в `gmap` кладутся `struct_defs.generics` по позициям `type_args`, что при `impl <T> Wrap<Pair<T>>` смешивает параметр структуры `U` и параметр `impl` `T` (или ломается при совпадении имён/вложенных конструкторах).
- **Как чинить:** В `call_user_fn` инстанцировать `self.impl_method_generics.get(key)` (и давать `sig.sig.generics` затенять их); в `call_impl_method` для `impl_method_generics` создавать свежие `TVar` (не полагаясь на `type_generics` структуры), разрешать `sig.sig.generics` затенять их, а затем унифицировать `self_param_ty` (подставленный через `gmap`) с `recv_ty`.

---

### Пункт 11 — **Прямая унификация не-optional локальной переменной с явным `Opt<T>` превращает саму переменную в `Opt<T>`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-OPT-COERCE` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:7929` (`TypedAssign`), `7839` (`Return` explicit), `7861` (`Return` inferred), `8878` (`define_internal`), `9721` (`StructLit` enum variant), `9799` (`StructLit` struct), сиблинги в `infer/collections.rs:1468, 1477, 1485` (`assign_index`), `1631` (`assign_attr`).
- **Проверка и воспроизведение:**
  - `y = 1; x: int? = y; print(y + 1)` через `aoclangc check` даёт ложную ошибку `значение может оказаться null: проверьте его на null до использования` на `y + 1`, потому что `unify_at_expr(..., &ann_ty, &val_src)` напрямую связывает переменную `y` с `Opt<Int>`.
- **Валидация фикса Neon:**
  - В `unify_arg_to_param` (`11304–11305`) уже реализован правильный паттерн: при не-optional и не-`Null` источнике и `Opt(inner)` со стороны цели унификация идёт с `inner`, а при `Null` цели — `rebind_optional` + унификация со свежим `TVar`. Нужно вынести хелпер `unify_to_expected(expr, expected, actual)` и применить его во всех точках явных/неявных аннотаций (`TypedAssign`, `Return`, `StructLit` для struct и enum, `assign_attr`, `assign_index`, `define_internal`).
- **Как чинить:** Вынести общий хелпер приведения к целевому типу (разворачивающий `Opt(inner)` для не-optional/не-`Null` источника) и заменить прямые `unify*` в перечисленных точках.

---

### Пункт 12 — **Затенённые присваивания (`let` и переменные циклов/лямбд в `do { ... }`) ошибочно переводят внешний параметр в `ParamMode::Value`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-PARAMS-MODES` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/params.rs:135–149`, `aoclang-core/src/infer/mod.rs:2184`.
- **Проверка и воспроизведение:**
  - `fn push_it(xs: List<int>): f = (xs) => do { xs = [9]; xs[0] }; xs.append(f([1]))` на `a = [1]` через `aoclangc run` печатает **`[1]`** вместо **`[1, 9]`**, так как `params.rs:138` игнорирует `bound` в замыкании `|sub, _|`, заносит `xs` в `reassigned`, и параметр `xs` у `push_it` становится `ParamMode::Value`.
  - Также `infer/mod.rs:2184` заносит в `assigned_names` любые `StmtKind::TypedAssign` (в т.ч. `is_let: true`), из-за чего `let xs = ...` переводит внешний параметр в `ParamMode::Value`.
- **Важное уточнение к фиксу Neon:** `assigned_names` вызывается не только из `params.rs:135, 142`, но и в `infer/mod.rs:9577` (`do_block`) и `infer/mod.rs` для `fn_locals`! В `do_block` исключать `is_let: true` из `candidates` как раз полезно (у `let` свой `let_scopes`), а в `fn_locals` `let x = ...` не должен скрывать внешнюю `common`-переменную `x` до своего объявления — поэтому перед исключением `is_let: true` из `assigned_names` нужно убедиться в корректности всех её 4 вызовов (либо завести параметр/отдельный хелпер для `params.rs`). В `params.rs:138–149` обязательно учитывать `bound` и внутренние `#`-имена (`names`/`typed_assign_vars`).
- **Как чинить:** В `params.rs:135–149` проверять `bound` и отфильтровывать затенённые/внутренние имена (через `names`/`typed_assign_vars`); разделить логику `assigned_names` для переприсваивания параметров (исключая `is_let: true`) и области локалов.

---

### Пункт 13 — **Перезапись `OwnershipMode::Default` сбрасывает `ParamMode::Value`/`Mutate` в `Read`, а `call_impl_method` не вызывает `mark_mutated` для не-`self` `mut`-параметров.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-PARAMS-MODES` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:6281–6286`, `5567–5574` (`call_impl_method`), `aoclang-core/src/params.rs:150–264`.
- **Проверка и воспроизведение:**
  - `fn reassign<T>(x: T, y: T) -> T: x = y; return x` через `aoclangc run` падает в `rustc`: `expected &T, found type parameter T`, потому что `infer/mod.rs:6281` перезаписывает `ParamMode::Value` обратно в `ParamMode::Read` для `Type::Generic(_)`.
  - В `call_impl_method` (`5567–5574`) для не-`self` параметров не проверяется `OwnershipMode::Mut` и не вызывается `mark_mutated(scope, &arg.value)`.
  - В `params.rs` `OwnershipMode::Mut` применяется в `infer/mod.rs:6276` уже *после* fixed-point `params::analyze_with_modules_and_impls`, поэтому функция, вызывающая `mut`-функцию/метод, не получает `ParamMode::Mutate` по цепочке.
- **Как чинить:** Удалить ветку `Some(Type::Generic(_)) => *slot = ParamMode::Read` (`mod.rs:6281–6286`); добавить `mark_mutated` для `OwnershipMode::Mut` в цикле аргументов `call_impl_method` (`5567`); передавать `fn_sigs` в `params::analyze_with_modules_and_impls` (или инициализировать `changing` явными `OwnershipMode::Mut` параметрами до fixed-point цикла).

---

### Пункт 14 — **`loop_modified_vars` игнорирует мутирующие `impl`-методы и пишет сырые имена для `TypedAssign` → вынос устаревших кэшей из циклов.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-LOOP-CACHE` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/params.rs:1695–1698`, `1869–1877`.
- **Проверка:**
  - Astra уже воспроизвела сбой `count_in_rect` (`2` вместо `3` в обоих бэкендах).
  - По коду `48fbdbd`: (1) `StmtKind::TypedAssign` (`1695`) пишет сырое `name.clone()` вместо `analysis.typed_assign_vars.get(&stmt.id)` (теряя затенение `x#1`); (2) `ExprKind::Method` (`1869`) в отличие от `ExprKind::Call` (`1837`) не проверяет `analysis.resolved_call_targets` и `analysis.param_modes` и не выставляет `*may_touch_common = true` при вызове `impl`-методов (для встроенных мутирующих методов вроде `xs.append()` срабатывает `analysis.mutated_exprs` на строке `1796`, но для `impl`-методов — нет!).
- **Как чинить:** В `TypedAssign` брать ключ из `analysis.typed_assign_vars`; в `ExprKind::Method` проверять `resolved_call_targets` и `param_modes` (учитывая `recv` при `arity == args.len() + 1`) и обновлять `out` и `*may_touch_common`.

---

### Пункт 15 — **Пропуски в `params.rs`: `ExprKind::Method` в косвенных мутациях `common`, `module_constants` в проверках алиасинга/мутации констант и затенение в `transitive_common_access`/`ctx_mutable`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-PARAMS-COMMON-CONST` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/params.rs:805–834, 856–913, 1359–1376, 1562–1620`, `aoclang-core/src/infer/mod.rs:8224, 9589`.
- **Разбор всех подпунктов:**
  1. **15a (`params.rs:805`, `ExprKind::Method` в косвенных мутациях `common`) — ПОДТВЕРЖДЕНО:**
     `record_indirect_common_mutations_with_modules` обрабатывает только `ExprKind::Call`. Тест (`m.aoc` с `impl Box: pub fn bump(self, xs: List<int>): xs.append(self.v)`, в AoC `common: arr = [1, 2]; fn touch(): b.bump(arr)`) через `aoclangc run` проходит `infer` и падает в `rustc`: `cannot borrow <контекст common>.c_arr as mutable, as it is behind a & reference`.
  2. **15b (мутация и алиасинг `module_constants` в Core/AoC) — ПОДТВЕРЖДЕНО ЧАСТИЧНО:**
     - *Отвергнуто:* прямое `XS.append(...)` отклоняется в `mark_mutated` (`infer/collections.rs:1015`), а `XS = ...` создаёт отдельную локальную переменную (что и проверила Astra).
     - *Подтверждено (опровергает итоговый отказ Astra по № 15):*
       (i) Передача Core `const XS: List<int> = [1, 2]` или импортированной `pub const XS` (как в Core, так и в AoC) в функцию `mutate_it(XS)` (где `ParamMode::Mutate`) **не ловится** проверкой `params.rs:1359`, т.к. она смотрит только на `self.constants` (секция `const:` AoC) и игнорирует `module_constants`/`imported_consts`. Все три случая (`15b1`, `15b2`, `15b4`) прошли `infer` и упали в `rustc`: `cannot borrow immutable static item __aoc_const_XS as mutable`!
       (ii) `infer/mod.rs:8224` и `9589` проверяют `self.is_module_const(m, name)` на *текущем* `module_id` без разрешения `imported_consts`, из-за чего `N += 1` на импортированной константе в `do { ... }` (`15b3`) молча создаёт локал `scoped_1_N` вместо ошибки о константе (также в `bind_target_mode` не ловится `m::N`).
  3. **15c (затенение в `transitive_common_access` и `ctx_mutable`) — ПОДТВЕРЖДЕНО:**
     В `params.rs:897–908` и `1592–1607` `walk_statements` собирает `Call { func: Name(callee) }` без учёта локальных переменных/параметров и `resolved_call_targets`. Тест (`common: xs = [1, 2]; fn helper(): xs.append(3); fn caller(helper, ys): helper(ys); part1: caller(a => print(a), xs)`) даёт **ложный отказ** алиасинга: «общий контейнер «xs» передан параметром функции «caller», которая сама обращается к «xs»». Также `trans_reads` (`864`) и `ctx_mutable` (`1564`) не фильтруют имена через `!vars.contains_key(&(owner.clone(), n.clone()))` в отличие от `trans_muts` (`881`).
- **Как чинить:** Добавить `ExprKind::Method` в `record_indirect_common_mutations_with_modules` (включая `recv` при `arity == args.len() + 1`); передавать `module_constants` + `imported_consts` (с учётом алиасов) в `aliasing_errors_with_modules_and_impls` и проверять их в `infer/mod.rs:8224, 9589`; в `transitive_common_access`/`ctx_mutable` проверять затенение параметров/локалов/лямбд и использовать `resolved_call_targets` при построении рёбер вызовов.

---

### Пункт 16 — **Несовпадение ключей `impl`-методов в `web_taint` (`Type::method` vs `__impl_{tid}_{method}`) и отсутствие диагностики для `@server_only` в `TopItem::Impl`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WT-COVERAGE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/web_taint.rs:410` (`seed_direct_taints`), `1023` (`propagate_taints`); сравнение с `infer/mod.rs:4586` (`__impl_{id}_{mname}`).
- **Подпункты:**
  1. Ключ в `tainted_fns` задаётся как `format!("{}::{name}", imp.target)` вместо `(Scope::Module(module_id), format!("__impl_{type_id}_{name}"))` — **Подтверждено** (в строках 410 и 1023).
  2. `TopItem::Impl` не эмитит `E_CROSS_BOUNDARY_LEAK` при `emit_errors && is_annotated` (в отличие от `TopItem::Fn` на строке 396) — **Подтверждено**.
- **Воспроизведение:** `aoclangc build --target aarch64-apple-darwin` (с `features = ["frontend"]`) для `impl S: @server_only fn secret(self) -> int: return self.x + 1` и вызова `s.secret()` из `fn main()` проходит проверку `web_taint` без ошибок (`16a_impl_call`, `16b_impl_unused`).
- **Валидация фикса:** Сигнатуры `check_cross_boundary_leaks` и `compute_server_only` в `web_taint.rs` не принимают `struct_defs`/`enum_defs`, поэтому для вычисления `type_id` нужно передавать их (или `&Analysis`), как в `driver.rs:322-335`.

---

### Пункт 17 — **`web_taint` игнорирует `analysis.lowered`, позволяя UFCS-коллбэкам и pipe-методам обходить `E_CROSS_BOUNDARY_LEAK`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-LOWERED-BYPASS` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/web_taint.rs:606` (`expr_transitive_taint_reason`), `1049` (`compute_server_only`), `1117` (`check_cross_boundary_leaks`); `infer/pipe.rs:2194, 2582-2650`.
- **Подпункты:**
  1. UFCS-коллбэки (`[1].map(srv::leak)`): `pipe.rs:2583` создаёт новый `synth_id`, `resolved_refs` записывается на узел внутри `analysis.lowered`, а исходный `arg_expr` остаётся без записи — **Подтверждено** (если `srv::leak` не помечен `@server_only`, а заражён секретом `"DATABASE_URL"`, `main.aoc` с `[1].map(srv::leak)` проходит без `E_CROSS_BOUNDARY_LEAK`: проба `17a2_ufcs_map`).
  2. Pipe-методы (`2 |> s.secret`): `pipe.rs:2194` понижает `Attr` в `Method` под `lowered[&expr.id]` — **Подтверждено** (`17b_pipe_method` проходит без ошибки). *(Примечание: прямой `1 |> srv::leak` в `17c2_pipe_modfn` ловится, т.к. `build_pipe_step` сохраняет `rhs.id` на `Path`.)*
- **Валидация фикса:** Передать `&HashMap<usize, Expr>` (`analysis.lowered`) в оба входа `web_taint` (`check_cross_boundary_leaks` и `compute_server_only`) и проверять `lowered.get(&expr.id)` в начале `expr_transitive_taint_reason` и `expr_direct_taint_reason` с защитой `visited` от саморекурсии.

---

### Пункт 18 — **Пропуски в `web_taint`: `MacroCall`, поля `Enum`, `rust_aliases` и ранний `return None` в `StructLit`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WT-COVERAGE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/web_taint.rs:89` (`type_expr_is_server_only`), `342` (`TopItem::Enum`), `468` (`expr_direct_taint_reason`), `738-760` (`StructLit`); `ast.rs:346` (`MacroCall`).
- **Подпункты:**
  1. `ExprKind::MacroCall` не обрабатывается ни в `expr_direct_taint_reason`, ни в `for_each_child` (`std::env!("DATABASE_URL")`) — **Подтверждено** (`18a_macro` прошёл с 0 ошибок `web_taint`).
  2. `TopItem::Enum` проверяет только `@server_only` на самом `enum`, игнорируя типы tuple-вариантов и имена/типы полей struct-вариантов — **Подтверждено** (`18b2_enum_secret_field` с `Secret { db_password: int }` прошёл без ошибки и получил `server_only: false` в `.aocmeta`).
  3. `StructLit` на строке 759 делает ранний `return None`, обходя `expr_direct_taint_reason` (`.aocmeta` `extern_server_symbols`, `ExternalPath`), а на строке 740 ищет `tainted_types` в `module_id` вызывающего модуля вместо модуля определения — **Подтверждено** (`18c2_imported_structlit`: на строке `c = srv::SecretCfg { v: 1 }` в `main.aoc` ошибка `E_CROSS_BOUNDARY_LEAK` не выдаётся).
  4. `type_expr_is_server_only` не раскрывает `rust_aliases` (например, `use rust::std as rstd` и поле `rstd::env::VarError`) — **Подтверждено** по коду (`type_expr_is_server_only` не принимает `(module_id, state)`). *(Прямой `use rust::std::env::VarError` уже блокируется в `register_module_imports`.)*
- **Валидация фикса:** Уточнение к `review-neon.md`: для импортированных локальных `StructLit` поиск по `tainted_types` нужно выполнять по модулю определения (через `struct_defs`/`resolved_refs`), а не только убирать `return None`.

---

### Пункт 19 — **`DriverVerifier` не обходит `analysis.lowered`, позволяя конвейерам `|>`/`|?>` и UFCS-коллбэкам обходить все проверки безопасности драйверов.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-LOWERED-BYPASS` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/driver.rs:422` (`scan_direct_effects_expr`), `559` (`collect_calls_expr`), `1043` (`check_expr`).
- **Подпункты:**
  1. Простой `n |> rec` уже ловится (`19a_pipe_rec` выдал `E_DRIVER_RECURSION: rec -> rec`), что совпадает с замечанием в разделе 7 `review-astra.md`.
  2. Конвейер к методу `(n - 1) |> self.rec` под `forbid_recursion = true` — **Подтверждено: обход** (`19b_pipe_method_rec`, 0 ошибок!).
  3. Конвейер к FPU-методу `2 |> s.use_fpu` под `@isr` — **Подтверждено: обход** (`19d2_pipe_method_isr`, 0 ошибок!).
  4. UFCS-коллбэк `[x - 1].map(rec)` под `forbid_recursion = true` — **Подтверждено: обход** (`19e3_ufcs_map_rec`, 0 ошибок!).
  5. Конвейер к методу `.unwrap()` (`2 |> s.unwrap`) под `forbid_implicit_panics = true` — **Подтверждено: обход** (`19f2_pipe_method_unwrap`, 0 ошибок!).
- **Валидация фикса:** Фикс в `review-neon.md` (обходить `self.analysis.lowered.get(&expr.id)` в `check_expr`, `scan_direct_effects_expr` и `collect_calls_expr` с защитой от саморекурсии) корректен. Дополнительно: после рекурсии в `lowered` не нужно повторно обходить исходный `expr.kind.for_each_child`.

---

### Пункт 20 — **Линейный (path-insensitive) подсчёт `fpu_depth` в `DriverVerifier` пропускает утечки `kernel_fpu_begin()` на ранних `return` и несбалансированных ветках.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-DRV-FLOW` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/driver.rs:900, 913-1022, 959, 964, 977, 1334, 1383-1412`.
- **Подпункты:**
  1. Утечка `kernel_fpu_begin()` на раннем `return` не ловится — **Подтверждено** (`20a_fpu_early_ret` прошёл с 0 ошибок!).
  2. Несбалансированные ветки `if flag: kernel_fpu_begin()` + `kernel_fpu_end()` после `if` не ловятся — **Подтверждено** (`20b2_fpu_unbalanced` прошёл с 0 ошибок!).
  3. Корректное закрытие `kernel_fpu_end()` в обеих ветках `if/else` перед `return` даёт ложное срабатывание — **Подтверждено** (`20c_fpu_clean_branches` выдал `kernel_fpu_end() без предшествующего kernel_fpu_begin()` на ветке `else`!).
  4. Замыкания (`ExprKind::Lambda` на строке 1334) и `IfExp`/`ExprKind::Match` делят общий `fpu_depth: &mut usize` — **Подтверждено** по коду.
- **Валидация фикса:** Фикс в `review-neon.md` (path-sensitive учёт глубины с проверкой `== 0` на `Return`/`break`/`continue`, слиянием по веткам `If`/`Match`/`IfExp` и изоляцией `Lambda` с `lambda_depth = 0`) корректен. Учесть: в `If` без `else` ветка не должна менять `fpu_depth` на выходе, а расходящиеся ветки (`return`/`fail`) не требуют совпадения слияния.

---

### Пункт 21 — **Предикаты типов `DriverVerifier` игнорируют поля `Struct`/`Enum`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-DRV-TYPES` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/driver.rs:88-173` (`contains_alloc_type`, `contains_float_type`, `contains_fpu_by_value`, `type_expr_uses_float_by_value`).
- **Подпункты:**
  1. `contains_fpu_by_value` игнорирует поля `Struct`/`Enum`: `struct Vec2 { x: float, y: float }` в `pub extern "C" fn take_vec(v: Vec2)` под `fpu_isolated = true` прошёл с 0 ошибок (`21a2_struct_fpu_isolated`) — **Подтверждено**.
  2. `contains_alloc_type` и `contains_float_type` игнорируют поля `Struct`/`Enum`: `@isr fn irq(w: Wrap)` с `Wrap { s: str, f: float }` прошёл с 0 ошибок (`21b2_isr_struct_fields`) — **Подтверждено**.
  3. `RectIndex`/`Bits`/`VisScene` отсутствуют в `contains_alloc_type`: `@isr fn irq_bits(b: Bits)` и `irq_rect(r: RectIndex)` прошли с 0 ошибок (`21c3_geom_bits`) — **Подтверждено**.
  4. `Segment`/`Ray`/`Line`/`Ball` отсутствуют в `contains_float_type` — **Подтверждено** по коду (`driver.rs:120-139`).
- **Валидация фикса:** Фикс в `review-neon.md` корректен, но при обходе полей `struct_defs`/`enum_defs` (включая `union`) нужно применять `subst_generic_type` для generic `args` и проверять `TypeExpr` в `type_expr_uses_float_by_value` для известных структур/перечислений в `extern` блоках.

---

### Пункт 22 — **`forbid_implicit_panics = true` пропускает неисчерпывающий `match` и паникующие `i64` `**`/`<<`/`>>`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-DRV-PANICS` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/driver.rs:928, 977, 1298`.
- **Подпункты:**
  1. Неисчерпывающий `match` при `forbid_implicit_panics = true` проходит `DriverVerifier`, но кодогенерация вставляет `aoclang_rt_core::fail_core(..., MatchFailed, ...)` — **Подтверждено** (`22a_rs` через `aoclangc emit` и `build`).
  2. `i64` `**`, `<<`, `>>` проходят `DriverVerifier`, но кодогенерация вызывает `ipow_policy` / `ishl_policy` / `ishr_policy` с `fail_core` — **Подтверждено** (`22b_rs`).
- **Сиблинги и валидация фикса:** Также проверить `ExprKind::Match`, `StmtKind::AugAssign` (`**=`, `<<=`, `>>=`) и `**` для sized-int (`checked_pow` в режиме `Checked`). В остальном фикс в `review-neon.md` корректен.

---

### Пункт 23 — **`replace_pipe_it_stmt` и `stmt_shadows_it` ломают лексическое затенение `it` в блоках конвейера Core/NoStd.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-PIPE-IT` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/pipe.rs:170–178, 813–935`.
- **Проверка и воспроизведение:**
  - `x = 10 |> do { for it in [1, 2]: pass; it + 1 }` через `aoclangc run` падает с ошибкой «имя «it» принадлежит циклу for: снаружи оно не видно».
  - В `pipe.rs:174` `stmt_shadows_it` возвращает `true` для `For { pattern: Name("it") }`, хотя тело `for` уже обработано, а `replace_pipe_it_stmt` (`884`) не пропускает затенённое тело цикла `for`, зато `do`-блок (`768`) затем считает `it` затенённым **после** цикла! Аналогично `Assign.targets` (`818`) заменяет левую часть `it = ...` на `__pipe_it`, а `If`/`While`/`Match` (`843–883`) не отслеживают `Cond::Let`/`MatchArm::pat` и не изолируют `shadowed` по веткам.
- **Как чинить:** Ввести `replace_pipe_it_target` и последовательный `replace_pipe_it_stmts` (с изоляцией `shadowed` внутри веток `If`/`Match`/`While`/`For`), убрать `StmtKind::For` из `stmt_shadows_it` (`174`) и учитывать привязки `Cond::Let`/`For`/`MatchPat`.

---

### Пункт 24 — **`flat_map` передаёт `Some(arg_expr)` в `resolved_fresh` для `raw_ret`, порча возвращаемый тип на `Type::Func`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-INFER-COLLECTIONS` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/collections.rs:3624`.
- **Проверка и воспроизведение:**
  - `fn wrap(xs, f): return xs.flat_map(f); print(wrap([1, 2], x => [x, x + 10]))` через `aoclangc check` падает на 2-м проходе: `ожидался тип List<_>, а получен fn(Int) -> fn(_) -> List<_>`, т.к. `Some(arg_expr)` заставляет `resolved` искать тип всего `arg_expr` (коллбэка `Type::Func`) из первого прохода вместо типа возврата `raw_ret`.
- **Как чинить:** Передать `None` вместо `Some(arg_expr)` в `self.resolved_fresh(arg_expr.line, &raw_ret, None)`.

---

### Пункт 25 — Пункт 25
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-METHOD-PARITY` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/collections.rs:4077–4133, 4271–4285`, `aoclang-core/src/codegen/mod.rs:6805–6872`, `aoclang-core/src/codegen/data.rs:3625–3636, 3689, 3707`, `aoclang-wasm/src/eval.rs:8735–8805`.
- **Проверка и воспроизведение:**
  - `b = Bytes("abc"); s = b.as_slice()` через `aoclangc check` падает внутренней паникой: `panicked at aoclang-core/src/codegen/data.rs:3707:18: internal error: entered unreachable code: метод «as_slice» проверен выводом типов`.
  - `cs.to_str()` (`CStr`) в `infer` возвращает `Result<&str, core::str::Utf8Error>`, а `codegen/data.rs:3689` генерирует `.to_str().map(|s| s.to_string())` → падает в `rustc` (`expected &str, found String`) и ломает `#![no_std]` без `alloc`.
  - Также подтверждён рассинхрон таблиц: `Bytes.append`/`clear`/`to_list`/`to_str`/`decode`/индексная запись и `Result.expect` есть в `codegen/data.rs`, но отсутствуют в `infer/collections.rs` (а `Bytes.append`/`clear`/`push` и индексная запись отсутствуют в `aoclang-wasm/src/eval.rs`).
- **Как чинить:** Поддержать `Bytes.as_slice` в `codegen/mod.rs:6805`, в `codegen/data.rs:3689` генерировать `({}).to_str()` (без `.map(|s| s.to_string())`), синхронизировать методы `Bytes` (`append`, `clear`, `to_list`, `to_str`, `decode`, `as_bytes`, индексная запись) и `Result.expect` во всех трёх подсистемах (`infer`, `codegen`, `wasm`).

---

### Пункт 26 — **`mark_mutated` пропускает неизменяемые срезы `&[T]` → ICE `unreachable!` в кодогенерации.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Группа `RC-*`:** `RC-SLICE-MUT` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/collections.rs:1048–1062`.
- **Проверка и воспроизведение:**
  - `fn bad(s: &[List<int>]): s[0].append(1)` через `aoclangc emit` падает внутренней паникой `panicked at aoclang-core/src/codegen/data.rs:523:18: internal error: entered unreachable code: изменяемый элемент — в списке или словаре`.
- **Сиблинг:** `assign_index` (`collections.rs:1472`) уже проверяет `Type::Slice { mutable: false, .. }`, а `mark_mutated` (`1049`) — только `Type::Tuple(_)`.
- **Как чинить:** В `mark_mutated` (`1050`) проверять `Type::Slice { mutable: false, .. }` наравне с `Type::Tuple(_)` с диагностикой о невозможности изменять неизменяемый срез.

---

### Пункт 27 — **Сохранённая лямбда расщепляет состояние `common` при захвате и переменной, и функции из `common` (и утекает `building_common`).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-LAMBDA-STATE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/data.rs:1594-1630` (`lambda`), `codegen/mod.rs:4951` (`TypedAssign`), `5936` (`assign_to`).
- **Подпункты:**
  1. Сохранённая лямбда, захватывающая и переменную из `common`, и функцию из `common`, копирует переменную в отдельный локал `c_x`, а функцию вызывает с отдельным клоном `__ctx` — **Подтверждено** (`27_stored_lambda_common`: `inc()` меняет `__ctx.c_x` до 11, а `x += 5` работает с локалом `10 → 15` и печатает `15 10` вместо `16 10`).
  2. `building_common` не сбрасывается на время тела сохранённой лямбды — **Подтверждено** по коду (`data.rs:1610` читает `self.building_common`, но далее в `lambda` не сохраняет и не обнуляет его).
  3. `TypedAssign` (`mod.rs:4951`) и `assign_to` (`mod.rs:5936`) вызывают `owned_place` без проверки `captured_common` (в отличие от `store` на `mod.rs:5698`) — **Подтверждено** по коду.
- **Валидация фикса:** Фикс в `review-neon.md` (при `uses_common_fn == true` не выносить `Scope::Common` в локальные копии, сохранять/обнулять `building_common = false`, проверять `captured_common` в `TypedAssign` и `assign_to`) корректен.

---

### Пункт 28 — **Не подставляются generic-аргументы структур и enum в `match`-образцах и конструкторах кортежных вариантов.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-GENERIC-MATCH` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:7949` (конструктор `EnumVariant`), `9479, 9513, 9552` (`match_pat_pred`), `9796, 9832, 9868` (`emit_match_pat`).
- **Подпункты:**
  1. Конструктор кортежного варианта generic `enum` не подставляет `args` → `rustc E0308` на `Box<int?> = Box::Val(42)` (`28a_generic_enum_ctor`: `expected Box<Option<i64>>, found Box<i64>`) — **Подтверждено**.
  2. `match`-образец на generic `struct`/`enum` не подставляет `args` → ICE паника компилятора (`28b_generic_struct_match`: `panicked at codegen/mod.rs:9698:25: internal error: entered unreachable code: образец кортежа для кортежа`) — **Подтверждено**.
- **Валидация фикса:** Сбор `gmap` из `generics` и `args` и вызов `subst_generic_type` во всех 7 точках полностью закрывает проблему.

---

### Пункт 29 — Пункт 29
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-DIV-NONZERO` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:10309-10314, 10340-10341`, `infer/driver.rs:1040` (`is_safe_divisor`).
- **Подпункты:**
  1. Знаковые `NonZeroI*` `/` и `%` генерируют сырые `({a} / ({b}).get())` и `({a} % ({b}).get())` (усекающее деление вместо `idiv`/`imod` и паника на `MIN / -1`) — **Подтверждено** (`29b_nonzero_div`: `(-7i32) / NonZeroI32(3)` печатает `-2 -1` вместо `-3 2`).
  2. `DriverVerifier::is_safe_divisor` разрешает знаковые `NonZeroI*` при `forbid_implicit_panics = true`, хотя `MIN / -1` паникует — **Подтверждено** по коду (`driver.rs:1040`).
- **Валидация фикса:** Фикс в `review-neon.md` корректен (для беззнаковых `NonZeroU*` `/` и `%` совпадают с `udiv`/`urem`, но знаковые `NonZeroI*` обязаны идти через `idiv`/`imod` и не считаться безопасными от переполнения в `is_safe_divisor`).

---

### Пункт 30 — **`stmt_list_always_returns` опускает `no_return_call` после `match` и длинных (>32 ветвей) `if/elif/else`, вызывая `rustc E0308`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-ALWAYS-RET` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:10707-10725` (`stmt_list_always_returns`), `6127` (`if_statement`), `9038-9093` (`match_stmt`).
- **Подпункты:**
  1. `StmtKind::Match` возвращает `true` в `stmt_list_always_returns`, даже когда Rust-код имеет `if !matched` без `else` — **Подтверждено** для обоих случаев: неисчерпывающего (`30_always_returns_match`) и даже исчерпывающего с `case _:` (`cgH_30`: `rustc E0308: if may be missing an else clause: expected i64, found ()`)!
  2. `StmtKind::If` возвращает `true` даже при `arms.len() > 32`, хотя `if_statement` (`mod.rs:6127`) после 32 веток переходит на цепочку `if !taken` без `else` — **Подтверждено** по коду (`mod.rs:6127` и `10713`).
- **Валидация фикса:** Уточнение к `review-neon.md`: `match_stmt` сейчас **никогда** не генерирует Rust `else` на финальной ветке (даже при `match_stmt_is_exhaustive == true` финальная ветка обёрнута в `if !matched { ... }`). Поэтому либо `stmt_list_always_returns` должен возвращать `false` для `Match`, либо `match_stmt` должен для исчерпывающего `match` генерировать безусловный `else { ... }`.

---

### Пункт 31 — **`aug_assign_index` молча теряет запись в смешанных цепочках `arr[0].xs[1] += 5`, а `aug_assign_attr` дважды вычисляет получатель с побочным эффектом (`arr[bump()].x += 5`).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-PLACE-EVAL` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:5182-5216` (`aug_assign_attr`), `5291-5681` (`aug_assign_index`).
- **Подпункты:**
  1. Смешанная цепочка `a[0].xs[1] += 5` молча теряет запись (в `aug_assign_index` цикл stops на `ExprKind::Attr`, `is_lvalue_place(a[0]) == false` клонирует `a[0]` в `root_temp`, и запись уходит в локальный клон) — **Подтверждено** (`31c_mixed_aug` печатает `3` вместо `8`).
  2. `aug_assign_attr` (`a[bump(cnt)].x += 7`) дважды вычисляет получатель (один раз в `self.attr` на строке 5185, второй раз в `self.store` на строке 5215), а также падает в `rustc` на индексируемом не-lvalue месте (`31b_aug_attr_double`: `type i64 cannot be dereferenced`) — **Подтверждено**.
- **Валидация фикса:** Фикс в `review-neon.md` (ввести `AugStep::Attr` и унифицировать обход произвольных цепочек `Attr`/`Index`/`Unwrap` с однократным вычислением корня/индексов) корректен; учесть работу с `packed` и `bitfield` полями внутри цепочки.

---

### Пункт 32 — **Непроверенные `as usize` в zero-copy `Slice`, `.get()` и `.split_at_checked()` усекают индексы на 32-bit/128-bit; `Slice` обходит `RuntimePolicy` и дважды вычисляет получатель.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-SLICE-BOUNDS` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:6705-6733` (zero-copy `Slice`), `6845` (`.get()`), `6865` (`.split_at_checked()`).
- **Подпункты:**
  1. Непроверенные `as usize` в `Slice`, `.get()` и `.split_at_checked()` усекают большие индексы `u128`/`i128` и `i64 >= 2^32` на 32-bit — **Подтверждено** (`32_slice_u128`: `arr.get(18446744073709551616u128) ?? -1` вернул `10` — нулевой элемент массива!).
  2. Zero-copy `Slice` с опущенным `stop` дважды вычисляет `r_place`, обходит `RuntimePolicy` (прямая паника Rust вместо `index_oob_fail`) и сбрасывает `deferred_effect: false` — **Подтверждено** по коду (`mod.rs:6726-6732`).
- **Валидация фикса:** Фикс в `review-neon.md` корректен (замораживать/проверять время жизни при `Val::Owned`, иначе `32b_slice_double` даёт `temporary value dropped while borrowed`).

---

### Пункт 33 — Пункт 33
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-MUTATING-TABLE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/data.rs:62-78` (`MUTATING`), `params.rs:937` (`is_mutating_method`).
- **Подпункты:**
  1. `Bytes.push` отсутствует в `MUTATING` (хотя в `data.rs:3631` `"append" | "push"` генерирует `.push(...)`) — **Подтверждено** (`33_bytes_push`: `xs[0].push(33 as u8)` потерял запись и напечатал длину `2` вместо `3`).
  2. `Bytes.push` отсутствует в `params::is_mutating_method` — **Подтверждено** (`33b2_bytes_push_closure`: `cannot borrow b as mutable, as it is a captured variable in a Fn closure`).
- **Валидация фикса:** Добавить `"push"` (и сиблинг `"clear"`, `data.rs:3632`) в `MUTATING` и `is_mutating_method`.

---

### Пункт 34 — **Захардкоженные пути `std::` ломают `#![no_std]` (`E0433`), а `std::mem::take` ломает пользовательские типы без `Default` (`E0277`).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-NOSTD-PATHS` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:530, 533-534, 881, 2466-2475, 8723, 8790`, `codegen/data.rs:748, 775, 1379-1380, 4320, 4877`.
- **Подпункты:**
  1. Захардкоженные `std::collections::BTreeMap`/`BTreeSet`, `std::cell::OnceCell`, `std::ffi::CString`, `std::mem::take` ломают `#![no_std]` (`E0433`) — **Подтверждено** (`34_nostd_dict` в режиме `NoStd + alloc` генерирует `std::collections::BTreeMap::new()` внутри `#![no_std]`).
  2. `std::mem::take` (`mod.rs:8723, 8790`) требует `Default` для пользовательских типов — **Подтверждено** по коду.
- **Валидация фикса:** Фикс в `review-neon.md` корректен (`core::mem::take` / `core::cell::OnceCell`, `BTreeMap`/`BTreeSet` из прелюда или `alloc::collections::*`, `core::mem::replace(..., self.default_value(...))`).

---

### Пункт 35 — **`for_slice_or_array_stmt` генерирует `for v_x in (place).iter().copied()`, затеняя `mut`-переменные неизменяемо и удерживая заимствование контейнера.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-FOR-ARRAY` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:10409-10455` (`for_slice_or_array_stmt`).
- **Подпункты:**
  1. Генерируется `for v_x in (place).iter().copied()` — иммутабельное затенение `v_x` ломает мутацию переменной цикла (`35_for_array_mut`: `rustc E0384: cannot assign twice to immutable variable v_x`) — **Подтверждено**.
  2. Удерживает заимствование `(place)` на всё время цикла (`E0502` при мутации контейнера внутри цикла) и не обновляет внешнюю переменную — **Подтверждено** по коду (`mod.rs:10442, 10449`).
- **Валидация фикса:** Итерировать по индексу `0..len` с присваиванием в предварительно объявленные `mut v_x` через `self.stored`/`wrap_optional`.

---

### Пункт 36 — **`default_value`/`default_value_rec` генерируют `[elem; len]` для массивов не-`Copy` типов (`rustc E0277`).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-NONCOPY-ARRAY` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:531` (`default_value`), `2176-2178` (`default_value_rec`).
- **Подпункты:**
  1. Для `[T; N]` с не-`Copy` типом `T` генерируется `[elem_default; len]` → `rustc E0277` — **Подтверждено** (`36_noncopy_arr_default` для `[str; 2]` падает с `the trait bound String: Copy is not satisfied`).
- **Валидация фикса:** Фикс в `review-neon.md` (`core::array::from_fn(|_| {elem_default})` при `!self.is_copy_val(elem)`) корректен (в связке с исправлением `is_copy_val` в `#105`).

---

### Пункт 37 — **`prefixed_brace_block` (`do`/`unsafe`/`async`) молча отбрасывает ленивые хвостовые выражения типа `Type::Never`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-NEVER-FLOW` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:9254-9295` (`prefixed_brace_block`).
- **Подпункты:**
  1. `do`/`unsafe`/`async` с хвостовым выражением типа `Type::Never`, чьё расхождение лежит в `Code.val` (например `IfExp`: `fail("left") if true else fail("right")`), молча отбрасывает `res_code.value()` на строках 9256–9262 — **Подтверждено**.
- **Воспроизведение:**
  - `do_stmt` (`do { fail("left") if true else fail("right") }`): сгенерировано `{} let mut __t3: () = unreachable!();`, при запуске паника `internal error: entered unreachable code` вместо `UserFail: left`.
  - `37_async_ifexp_never` (`f = async { fail("left") if true else fail("right") }`): сгенерировано пустое `let __t3 = async { };`.
  - Причина расхождения с Astra: в `do { fail(...) }` сам `fail(...)` помещает вызов в `Code.pre`, который строка 9255 эмитит, не затрагивая `Code.val`.
- **Валидация фикса:** Эмитить `let _ = <res_code.value()>;` когда `res_code.ty == Type::Never` и `!matches!(&res_code.val, Val::Owned(s) if is_temp_ident(s))` (в обеих ветках — `effective_ty == Type::Unit` и `else if res_code.ty == Type::Never`), а также выставлять `tail_never = true` в ветке `effective_ty == Type::Unit`.

---

### Пункт 38 — **Арифметика кортежей хардкодит `i64`/`f64` в делении (`E0308` на sized-int/`f32`) и игнорирует `OverflowPolicy` в `+`/`-`/`*`/унарном `-`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-TUPLE-ARITH` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:6615-6626` (`Unary::Neg`), `10089-10166` (`binary_text` для `Type::Tuple`).
- **Подпункты:**
  1. Деление кортежа на скаляр (`10147`) вызывает `idiv` (`i64`) независимо от типа элемента — **Подтверждено** (`38b_tuple_sized`: `(10 as i32, 20 as i32) / (2 as i32)` → `rustc E0308: expected i64, found i32`).
  2. `+`, `-`, `*` и унарный `-` для кортежей генерируют сырые `+`/`-`/`*`/`-x` в обход `OverflowPolicy` — **Подтверждено** по коду (`mod.rs:10092-10127, 6615-6626`).
- **Валидация фикса:** Делегировать покоординатные операции в `self.numeric_text` и хелпер унарного минуса с реальным `elem_ty`.

---

### Пункт 39 — **`call_value` замораживает не-`Name` stateful `LocalFunc` через `Clone`, молча теряя мутации состояния замыкания.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-LAMBDA-STATE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:8865-8871` (`call_value`).
- **Подпункты:**
  1. Для не-`Name` вызываемого значения (`fs[0](bump(arg_c))`), если аргументы имеют побочный эффект, `keep_place[0] = matches!(func.kind, ExprKind::Name(_))` равно `false`, и `materialize_except` клонирует `LocalFunc`, теряя мутации состояния замыкания — **Подтверждено** (`39b_call_value_clone`: печатает `1 1` вместо `1 2`).
- **Валидация фикса:** Фикс в `review-neon.md` корректен (вычислять аргументы/индексы без глубокого клонирования place-замыкания, пока аргументы не мутируют сам контейнер `fs`).

---

### Пункт 40 — **`emit_test`, `function`, `part` и `lambda` пропускают `uninit`-guard из `module_function` → `rustc E0277` на типах без `Default`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-UNINIT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:4538` (`module_function`), `4653` (`emit_test`), `4767` (`function`), `4812` (`part`); `codegen/data.rs:1735` (`lambda`), `5209` (`lambda_fold`).
- **Подпункты:**
  1. `emit_test`, `function` (AoC), `part`, `lambda` и `lambda_fold` не применяют `uninit`-guard для `ForeignRust`, `Result`, `Opaque`, `Future`, `CStr` (`part` также без `needs_generic_default`) — **Подтверждено**.
- **Воспроизведение:**
  - `40a_lambda_future`: `async { x }` в `lambda` → `error: the trait bound {async block}: Default is not satisfied`.
  - `40b_test_nonzero`: `NonZeroU32` в `emit_test` → `error[E0277]: NonZero<u32>: Default is not satisfied`.
  - `40c_aoc_part_fn_nonzero`: `NonZeroU32` в AoC `function` и `part1` → `NonZero<u32>: Default is not satisfied`.
  - `40d_part_result_nondefault`: `Result<int, NonZeroU32>` в `part1` → `NonZero<u32>: Default is not satisfied`.
  - Причина расхождения с Astra: для `Result<int, str>` `default_value` (`mod.rs:544`) генерирует `Err(String::new())` без `Default::default()`, поэтому контрпример Astra прошёл.
- **Валидация фикса:** Вынести единый хелпер объявления локалов из `module_function` (включая `FuncTier::ExternC` из `#3`) во все 5 мест.

---

### Пункт 41 — **Ранний рукав `ForeignRust` в `ExprKind::Attr` затеняет `data.rs:2666`, клонируя получатель, игнорируя `mutate` и пропуская экранирование ключевых слов.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-PLACE-EVAL` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/mod.rs:6970-6985`, `codegen/data.rs:2666-2673`.
- **Подпункты:**
  1. Ранний рукав `Type::ForeignRust` клонирует получатель (`c.value()`), ломая не-`Clone` типы — **Подтверждено** (`#41a NonClone`: `no method named clone found for struct NonClone`).
  2. Игнорирует `mutate` и возвращает `Val::Owned`, теряя вложенные мутации полей (`h.xs.push(20)` → `((v_h).clone()).xs`) — **Подтверждено** (`#41b emit`).
  3. Пропускает экранирование ключевых слов (`rust_item_ident`) — **Подтверждено** (`#41b`: `((v_h).clone()).type` → `expected identifier, found keyword type`).
  4. Затеняет `data.rs:2666-2673` и теряет `deferred_effect` — **Подтверждено**.
- **Валидация фикса:** Удалить блок `mod.rs:6971-6982`, передав обработку в `self.attr(expr, recv, name, mutate)`.

---

### Пункт 42 — **`linear_box_intersect_points` использует немасштабируемый `EPS` по параметру `t`, не проверяет перпендикулярные границы в `on_border` и игнорирует `border=false` для параллельных рёбер.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** High — `linear_box_intersect_points` использует немасштабируемый `EPS` по `t`, не проверяет перпендикулярные границы в `on_border` и игнорирует `border=false` для параллельных рёбер.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. Немасштабируемый `EPS` по параметру `t` (`p.abs() <= EPS`, `t_min > t_max + EPS`, `(t_max - t_min) <= EPS`) теряет пересечения на длинных отрезках/лучах: **Confirmed** (`geom.rs:2523, 2534, 2539`).
  2. `on_border` (`geom.rs:2550-2553`) не проверяет перпендикулярные границы прямоугольника, возвращая ложные точки вне `[lx, rx] x [ty, by]`: **Confirmed**.
  3. Игнорируется `border=false` на параллельных рёбрах (`geom.rs:2524` `if q < -EPS` без проверки `border`): **Confirmed** (для float-отрезков, т.к. `lin.exact.is_some()` на 2509 отсекает через `linear_box_intersects`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/geom.rs:2500-2563`; сиблинг `aoclang-wasm/src/geom.rs:1873-1932`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`):
    - `Segment::from_float([-1e10, 0.5], [1e10, 0.5])` и `AABox::new2((0,0),(1,1))`, `border=false`: `linear_box_intersects=true`, `linear_box_intersect_points=[]`.
    - `Segment::from_float([-5.0, 0.0], [15.0, 0.0])` и `AABox::new2((0,0),(10,10))`, `border=false`: `linear_box_intersects=false`, `linear_box_intersect_points=[(0.0, 0.0), (10.0, 0.0)]`.
    - `Segment::from_float([0.0, -5e-10], [1e6, -1.0 - 5e-10])` и `AABox::new2((0,0),(1,1))`, `border=true`: `linear_box_intersects=true`, `linear_box_intersect_points=[(0.0, -5e-10), (-0.0005, 0.0)]` (точки вне прямоугольника).
  - WASM (`probe_wasm.mjs` через `devtools/public/wasm/aoclang_wasm.js`): `long border=false: true []` и `edge border=false: false [(0.0, 0.0), (10.0, 0.0)]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-GEOM-TOL`. Сиблинги: `aoclang-wasm/src/geom.rs:1873-1932` (идентичный код), `linear_box_intersects` (`aoclang-aoc/src/geom.rs:2566-2645` — там `pad` корректно сдвигает границы до slab, но `p.abs() <= EPS` тоже немасштабируем!). Приоритет: **P2**.
- **План исправления:** Синхронно в `aoclang-aoc/src/geom.rs:2500-2563` и `aoclang-wasm/src/geom.rs:1873-1932`:
  1. При `lin.exact.is_some()` вычислять `t_min`, `t_max` через `RatBound` (как в `linear_box_intersects`), чтобы избежать потери точности на `i64` и несовместимых `border`-ветках.
  2. Во float-ветке вычислять `dir_len = dx.hypot(dy)`, допуск по `t` `t_tol = EPS / dir_len.max(1.0)`, линейный допуск по координатам `tol = linear_float_tol(...)`; для параллельного slab проверять `if border { q < -tol } else { q <= tol }` и `if p.abs() <= EPS * dir_len.max(1.0)`.
  3. Для кандидатов `t` требовать `on_border && in_x_slab && in_y_slab` (в `[lx - tol, rx + tol] x [ty - tol, by + tol]`), с опциональным зажимом граничной координаты; уточнить рекомендацию `review-neon.md`, что одного зажима без отбраковки внеперпендикулярных точек недостаточно.

---

### Пункт 43 — **Квадратичные допуски `EPS * r^2` в пересечениях и касательных окружности (`linear_circle_intersect`, `circle_circle_intersect`, `tangents_from`, `tangent_lines`).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** High — квадратичные допуски `EPS * r^2` в `linear_circle_intersect`, `circle_circle_intersect`, `tangents_from`, `tangent_lines`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. `linear_circle_intersect` (`2667`): `tol = EPS * a * c.r.max(1.0).powi(2)` — **Confirmed**.
  2. `circle_circle_intersect` (`2778`): `h2 <= EPS * scale * scale` — **Confirmed**.
  3. `tangents_from` (`2067, 2074`): `tol = EPS * r2.max(d2).max(1.0)` — **Confirmed**.
  4. `tangent_lines` (`2092, 2096`): `tol = EPS * r2.max(d2).max(1.0)` — **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/geom.rs:2062-2104, 2648-2695, 2743-2785`; сиблинг `aoclang-wasm/src/geom.rs:1492-1532, 2014-2060, 2105-2147`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`, `r = 1e9`):
    - `#43a line_outside_circle(r+0.4) points=[(0.0, 1000000000.4)]`
    - `#43b wide_secant(r-0.4) points=[(0.0, 999999999.6)]`
    - `#43c circle_circle(h=10000) points=[(999999999.95, 0.0)]`
    - `#43d tangents_from(r-0.4)=[(999999999.6, 0.0)]`
    - `#43e tangent_lines(r+0.4) len=1`
  - WASM (`probe_wasm.mjs`): `out: [(0.0, 1000000000.4)]`, `sec: [(0.0, 999999999.6)]`, `tan_in: [(999999999.6, 0.0)]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-GEOM-TOL`. Сиблинги: `aoclang-wasm/src/geom.rs:1492, 1516, 2014, 2105`. Приоритет: **P2**.
- **План исправления:** В обоих бэкендах (`aoclang-aoc/src/geom.rs` и `aoclang-wasm/src/geom.rs`) перейти к линейному допуску `tol = EPS.max(64.0 * f64::EPSILON * r_scale)` и линейным расстояниям:
  - В `linear_circle_intersect`: `t_mid = -half_b / a`, `d_perp = (ox + t_mid * dx).hypot(oy + t_mid * dy)` и `((c.r - d_perp) * (c.r + d_perp)).sqrt() / a.sqrt()`.
  - В `circle_circle_intersect`: сравнение `(c1.r - a.abs()).abs() <= tol` и `h = ((c1.r - a) * (c1.r + a)).max(0.0).sqrt()`.
  - В `tangents_from` / `tangent_lines`: `d = vx.hypot(vy)` и `((d - r) * (d + r)).max(0.0).sqrt()`.

---

### Пункт 44 — Пункт 44
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — инъекция произвольного Rust-кода и Cargo-директив в `build.rs` через неэкранированные `link_libs` и `cxx_stdlib`.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. `c-dependencies.*.libs` / `link` подставляется через `{}` в `println!("cargo:rustc-link-lib={}");` — **Confirmed** (`aoclang-cli/src/ffi_build.rs:293`).
  2. `cpp-dependencies.*.cxx_stdlib` / `codegen.cxx_stdlib` подставляется через `{}` в ветках `is_manual` и `cxx_build` — **Confirmed** (`aoclang-cli/src/ffi_build.rs:386, 455`).
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/ffi_build.rs:291-296, 384-389, 452-458` (для сравнения `180` использует `{:?}`).
- **Воспроизведение и результат:**
  - Манифест `p44/aoclang.toml` с `libs = ['m"); compile_error!("INJECTED_44_C_LIB']` и `cxx_stdlib = 'stdc++"); println!("cargo:warning=INJECTED_44_CPP'`.
  - Команда: `./target/debug/aoclangc dev --fullstack --dry-run --build-dir <scratch>/p44/out` (`rc=0`), затем `rustc --crate-type bin --emit=metadata --out-dir <scratch>/p44 <scratch>/p44/out/server/build.rs`.
  - Фактически в `build.rs` сгенерированы строки:
    - `println!("cargo:rustc-link-lib=m"); compile_error!("INJECTED_44_C_LIB");`
    - `println!("cargo:rustc-link-lib=stdc++"); println!("cargo:warning=INJECTED_44_CPP");`
  - `rustc` завершился с `rc=1`: `error: INJECTED_44_C_LIB`.
- **Первопричина и группа:** интерполяция пользовательских строк из манифеста в строковый литерал Rust через `{}` вместо `{:?}` и отсутствие валидации управляющих символов (`\n`, `\r`, `\0`) (`RC-CLI-INJECT`).
- **Проверенные сиблинги:** `ffi_build.rs:240` (`sanitize_ident`), `250, 260, 267, 281, 319, 325, 358, 365, 373, 382, 396, 409, 417, 426, 431, 438, 445, 453, 472` используют `{:?}`.
- **Приоритет:** **P1**.
- **План исправления («что и как чинить»):** в `ffi_build.rs:293, 386, 455` заменить на `println!("cargo:rustc-link-lib={}", {:?});` И предварительно валидировать `link_libs`/`cxx_stdlib` на отсутствие управляющих символов (`\n`, `\r`, `\0`) и пустых строк (одно форматирование `{:?}` экранирует `\n` в Rust-литерал `\\n`, что при печати по-прежнему выводит перенос строки в протокол `cargo:` в `stdout`).

---

### Пункт 45 — **Инъекция секций TOML в `.cargo/config.toml` и `Cargo.toml`/`aoclang.toml` через неэкранированные `triple`, `package.name` и ключи зависимостей.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — инъекция секций TOML в `.cargo/config.toml` и `Cargo.toml`/`aoclang.toml` через неэкранированные `triple`, `package.name` и ключи зависимостей.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. `[target.{triple}]` в `targets_sys.rs:62` не квотирован и не экранирован — **Confirmed**.
  2. `package.name` и имена целей/зависимостей не экранированы в `Cargo.toml` — **Confirmed** (`lib.rs:1193, 1239`, `fullstack.rs:510, 559`, `targets_driver.rs:312`, `manifest.rs:612`, `manifest.rs:808-817` для `default_manifest_toml`).
  3. `escape_toml_string` не экранирует прочие управляющие символы `< 0x20` и `0x7f` — **Confirmed** (`lib.rs:880-893`).
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/targets_sys.rs:14, 62`, `aoclang-cli/src/lib.rs:880-893, 1193, 1239`, `aoclang-cli/src/manifest.rs:612, 808-817`, `aoclang-cli/src/fullstack.rs:510, 559`, `aoclang-cli/src/targets_driver.rs:312`.
- **Воспроизведение и результат:**
  - Манифест `p45/aoclang.toml`: `package.name = "p45\"\n[evil]\nx = \"1"`, `[targets."targets/my-custom-spec.json"] linker = "ld"`, `[targets.evil_t] triple = "x86_64-unknown-none]\n[build]\nrustc-wrapper = \"evil\"#"`, `[rust-dependencies] 'dep = "1.0"\n[evil_dep]\ny' = "2.0"`.
  - Команда: `./target/debug/aoclangc dev --fullstack --dry-run --build-dir <scratch>/p45/out` (`rc=0`).
  - Наблюдаемый вывод:
    - В `out/server/.cargo/config.toml`: `[target.targets/my-custom-spec.json]` (невалидный неквотированный TOML-ключ) и инжектированная секция `[build]\nrustc-wrapper = "evil"#]`.
    - В `out/server/Cargo.toml`: инжектированная секция `[evil]` через `package.name` и `[evil_dep]` через ключ `[rust-dependencies]`.
- **Первопричина и группа:** прямая строковая подстановка ключей/значений TOML без квотирования и экранирования управляющих символов (`RC-CLI-INJECT`).
- **Проверенные сиблинги:** `targets_sys.rs:14` (`format_toml_scalar` для не-скаляров вызывает `other.to_string()`), `targets_sys.rs:44, 64, 67` (используют `{:?}`), `rustmeta.rs:584`.
- **Приоритет:** **P1**.
- **План исправления:**
  - В `targets_sys.rs:62` валидировать `triple` (запрет `\n`/`\r`/`\0`/control chars) и квотировать не-bare TOML-ключи (`format!("[target.{}]", format_toml_key(&triple))`, где bare допустим только для `[A-Za-z0-9_-]+`).
  - В `manifest.rs:612` квотировать ключи зависимостей через `format_toml_key(&name)` и валидировать допустимость имени крейта.
  - Расширить `escape_toml_string` (`lib.rs:880`) на все управляющие символы (`c < '\x20' || c == '\x7f' => \u{...}`) и применять её во всех генераторах `Cargo.toml`/`aoclang.toml` (`lib.rs:1193,1239`, `fullstack.rs:510,559`, `manifest.rs:808-817`, `targets_driver.rs:312`).

---

### Пункт 46 — **Path traversal и произвольная перезапись файлов при сборке через невалидированные `fpu-subcrate`, `linker-script`, `package.name` и ключи `[rust-dependencies]`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P0** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — path traversal и произвольная перезапись файлов при сборке через невалидированные `fpu-subcrate`, `linker-script`, `package.name` и ключи `[rust-dependencies]`.
- **Статус `review-astra.md`:** `🟢` (повышен до **Critical / P0**, с оговоркой про `linker-script`).
- **Разбор подпунктов:**
  1. `fpu-subcrate`: перезапись существующих файлов в `build_dir` И выход за пределы `build_dir` через `../` или абсолютный путь — **Confirmed** (`targets_driver.rs:415-435`).
  2. `linker-script`: выход за пределы `build_dir` и создание новых каталогов/файлов через `../` или абсолютный путь — **Confirmed** (`targets_driver.rs:392-409`); однако **перезапись уже существующего файла блокируется** проверкой `if !mem_path.exists()` (`targets_driver.rs:402`) — **оговорка Astra подтверждена**.
  3. `package.name`: обход каталогов в `build_dir.join("include")` и `project_root.join("include")` (`lib.rs:1381, 1393, 1419`) — **Confirmed** (при этом в `targets_driver.rs:366` `crate_ident` заменяет `/` и `.` на `_`, там обхода пути нет).
  4. Ключи `[rust-dependencies]`: `rustmeta.rs:33` (`normalize_crate_name`) заменяет только `-` на `_`, не проверяя `/` и `..`, что попадает в `extract_with_cache_for_cfg` (`aoclang-rustmeta/src/lib.rs:772`: `dir.join(format!("{norm}-{hash}.json"))`) — **Confirmed** как незащищённый вектор имени кэш-файла (на практике требует ещё и совпадения с именем крейта).
- **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** (подтверждены потеря пользовательских данных через `fpu-subcrate`, создание файлов вне `build_dir` через `linker-script` и `package.name`, но уточнено, что `review-neon.md` преувеличивает перезапись существующего `linker-script`).
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/targets_driver.rs:392-435`, `aoclang-cli/src/lib.rs:1344-1356, 1381, 1393, 1406, 1419, 1424`, `aoclang-cli/src/rustmeta.rs:18-38`, `aoclang-rustmeta/src/lib.rs:772`.
- **Воспроизведение и результат:**
  - Существующие файлы `out/unit/Cargo.toml` (`"USER_CARGO"`) и `out/unit/src/lib.rs` (`"USER_LIB"`) при `fpu-subcrate = "unit"`: `./target/debug/aoclangc build --target host --build-dir <scratch>/p46/out` (`rc=1` из-за отсутствия no_std-таргета на этапе cargo, но уже ПОСЛЕ записи файлов) — оба файла перезаписаны на `'[package]\nname = "unit"...'` и `'#![no_std]...'`.
  - Traversal: `linker-script = "../escaped_dir/evil.x"` и `fpu-subcrate = "../escaped_fpu"` при `./target/debug/aoclangc build --target mcu --build-dir <scratch>/p46b/out` создали `<scratch>/p46b/escaped_dir/evil.x` и `<scratch>/p46b/escaped_fpu/Cargo.toml` вне `out`. Повторный запуск с пользовательским `USER_MEMORY_X` в `evil.x` сохранил его нетронутым (`existing linker-script preserved: True`).
- **Первопричина и группа:** отсутствие валидации одиночных имён компонентов пути и обход `build_dir::prepare` генераторами драйверов/заголовков (`RC-CLI-PATH`).
- **Приоритет:** **P0** (непосредственная потеря пользовательских файлов без каких-либо симлинков).
- **План исправления:**
  - Валидировать `fpu-subcrate`, `linker-script`, `package.name` и ключи `[rust-dependencies]` как безопасные имена/одиночные компоненты пути (без `/`, `\`, `..`, `.`, `\0`, абсолютных префиксов).
  - Вычислять и передавать все подкаталоги `fpu-subcrate` (и артефакты `linker-script`) в `build_dir::prepare()` ДО любых записей, использовать `write_if_changed` и контролировать `Cargo.toml`/`src/lib.rs` подкаталога в `build_dir::check()`.

---

### Пункт 47 — **Path traversal в desktop- и mobile-бандлерах через `package.name`, `jni-package`/`bundle_id` и `jni-class`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — path traversal в desktop- и mobile-бандлерах через `package.name`, `jni-package`/`bundle_id` и `jni-class`.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. `bundle_desktop.rs:174, 435`: `display_name` (`package.name` / имя каталога проекта) подставляется в `{display_name}.app` и `{display_name}.AppDir` — **Confirmed**.
  2. `mobile_bundle.rs:726-727`: `jni_pkg` (или fallback на `bundle_id`) после `.replace('.', "/")` передаётся в `and_dir.join("src/main/kotlin").join(...)` — не отсекает `/`, `\`, `..` и при ведущей точке (`.tmp.pkg` → `/tmp/pkg`) заменяет базовый путь `Path::join` целиком! — **Confirmed**.
  3. `mobile_bundle.rs:763`: `jni_cls` подставляется в `kotlin_dir.join(format!("{jni_cls}.kt"))` без проверки `/` и `..` — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/bundle_desktop.rs:64-79, 174, 435`, `aoclang-cli/src/mobile_bundle.rs:705-713, 726-727, 763`.
- **Воспроизведение и результат:**
  - `package.name = "../escape_app$(echo PWNED)"`, `./target/debug/aoclangc bundle --target all -o <scratch>/p47/dist` (`rc=0`) — созданы `<scratch>/p47/dist/escape_app$(echo PWNED).app` и `.AppDir` вне `dist/macos` и `dist/linux`.
  - `jni-package = "com.example"`, `jni-class = "../../../../../../escaped_cls"`, `./target/debug/aoclangc bundle --target android -o <scratch>/p47m/dist` (`rc=0`) — файл записан вне `dist/android` (в `dist/escaped_cls.kt`; с 7 `..` выходит и за `dist`).
- **Первопричина и группа:** невалидированная конкатенация путей через `Path::join` из полей манифеста (`RC-CLI-PATH`).
- **Проверенные сиблинги:** `mobile_bundle.rs:630, 646, 680, 688, 755` используют `crate_ident`/`module_name` (санитизированы в ASCII-буквенно-цифровые + `_`). `bundle_desktop.rs:125` `sanitize_bin_name` (для `bin_name` безопасно для путей).
- **Приоритет:** **P1**.
- **План исправления:** валидировать `display_name` (запрет `/`, `\`, `..`, `.`, `\0`), `jni_pkg` (только непустые Java-идентификаторы, разделённые `.`, каждый сегмент проверен и `!= ".."`) и `jni_cls` (одиночный идентификатор без `/`, `\`, `.`) до любых `create_dir_all`/`write`.

---

### Пункт 48 — **Инъекция команд shell в `package_dmg.sh` и неэкранированная генерация JSON / Windows RC / XML / `.desktop`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — инъекция команд shell в `package_dmg.sh` и неэкранированная генерация JSON / Windows RC / XML / `.desktop`.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. Shell-инъекция в `package_dmg.sh` (`bundle_desktop.rs:233, 238`) — **Confirmed**.
  2. Неэкранированный JSON в `dmg_manifest.json` и `appimage.json` (`247, 474`) — **Confirmed**.
  3. Неэкранированные строки в Windows `.rc` (`319-335`) — **Confirmed**.
  4. SemVer `+build` ломает версию в `.rc`, `.exe.manifest` и `.wxs` (`307-313, 352, 381`) — **Confirmed**.
  5. Инъекция ключей через `\n`/`\r` в `.desktop` (`445-454`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/bundle_desktop.rs:229-252, 307-358, 378-406, 444-482`.
- **Воспроизведение и результат:**
  - `name = "../escape_app$(echo PWNED)"`, `version = "1.2.3+build99"`, `bundle_id = 'dev.evil"bad'`, `icon = 'a\b"c'`, `publisher = 'Evil"Pub'`, `comment = "hi\nExec=evil"`.
  - Команда: `./target/debug/aoclangc bundle --target all -o <scratch>/p47/dist` (`rc=0`).
  - Наблюдаемый вывод:
    - `package_dmg.sh`: `APP_BUNDLE="../escape_app$(echo PWNED).app"` и `hdiutil create -volname "../escape_app$(echo PWNED)" ...`.
    - `dmg_manifest.json`: `"bundle_id": "dev.evil"bad"` (невалидный JSON).
    - `.rc`: `IDI_ICON1 ICON "a\b"c"`, `FILEVERSION 1,2,3+build99,0`, `VALUE "CompanyName", "Evil"Pub"`.
    - `.wxs`: `Version="1.2.3+build99.0"`.
    - `.desktop`: `Comment=hi\nExec=evil` (внедрённая строка `Exec=evil`).
- **Первопричина и группа:** ручная интерполяция строк вместо структурированной сериализации и квотирования (`RC-CLI-INJECT`).
- **Проверенные сиблинги:** `bundle_desktop.rs:460-466` (`AppRun` использует только `bin_name`), `mobile_bundle.rs:221` (комментарий `/* Bundle ID: {bundle_id} */` — стоит запрещать `*/` и переводы строк), `mobile_bundle.rs:495-501`.
- **Приоритет:** **P1**.
- **План исправления:** использовать `shell_literal` (как в `mobile_bundle.rs:282`) в `package_dmg.sh`, сериализовать `dmg_manifest.json`/`appimage.json` через `serde_json`, парсить числовой триплет `(maj, min, pat)` с отсечением `-` и `+` (и проверкой `parse::<u16>()`), экранировать строки `.rc` (`\` и `"`), и запрещать `\n`/`\r`/`\0` в полях `.desktop`.

---

### Пункт 49 — **`normalized()` разыменовывает симлинк корня сборки до вызова `check()`, делая проверку `dir.is_symlink()` мёртвым кодом.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — `normalized()` разыменовывает симлинк корня сборки до вызова `check()`, делая проверку `dir.is_symlink()` мёртвым кодом и позволяя писать через симлинк во внешний каталог.
- **Статус `review-astra.md`:** `🔴` (спорный — Astra показала, что симлинк на пустой каталог разрешается, но симлинк на каталог с пользовательским `Cargo.toml` отклоняется).
- **Разбор подпунктов:**
  1. `normalized()` разыменовывает финальный симлинк-компонент `root` до `check()`, поэтому `dir.is_symlink()` в `build_dir.rs:43` недостижим для существующего симлинка корня — **Confirmed**.
  2. Симлинк на пустой внешний каталог или внешний каталог без конфликтующих файлов из `outputs` (например с пользовательским файлом `notes.txt`, или на чужой `.aocbuild`) принимается и перезаписывается — **Confirmed**.
  3. Симлинк на внешний каталог с пользовательским `Cargo.toml` полностью обходит защиту — **Rejected** (оговорка Astra подтверждена: `check()` проверяет `outputs` в разрешённом целевом каталоге и отклоняет запись).
- **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/build_dir.rs:11-33, 42-51, 103-120, 124-140`.
- **Воспроизведение и результат:**
  - Кейс 1 (симлинк → пустой внешний каталог `ext_empty`): `./target/debug/aoclangc build --build-dir <proj>/.aocbuild_sym_empty` → `rc=0`, в `ext_empty` записаны `.aoclang-build`, `Cargo.toml`, `build.rs`, `src/`, `target/`.
  - Кейс 2 (симлинк → внешний каталог `ext_notes` с `notes.txt`): `rc=0`, артефакты записаны в `ext_notes`.
  - Кейс 3 (симлинк → внешний каталог `ext_cargo` с пользовательским `Cargo.toml`): `rc=2`, `небезопасный каталог сборки: .../ext_cargo/Cargo.toml. Укажите отдельный пустой каталог через --build-dir`, `Cargo.toml` не затронут.
  - Кейс 4 (битый симлинк): `rc=2` на этапе `normalized()` (`No such file or directory`).
- **Первопричина и группа:** `canonicalize()` применяется ко всем компонентам `root`, включая финальный компонент, до проверки `is_symlink()` (`RC-CLI-PATH`).
- **Проверенные сиблинги:** для `children` в `prepare` (`build_dir.rs:132`: `dir.join(name)`) `normalized()` не вызывается повторно, поэтому для дочерних подкаталогов (`server`, `client`, `rustmeta-resolve`) `dir.is_symlink()` работает.
- **Приоритет:** **P1**.
- **План исправления:** в `normalized(path)` (или отдельном хелпере для `root`) канонизировать родительские компоненты (чтобы `/tmp` → `/private/tmp` на macOS и `project.starts_with(dir)` работало корректно), но для финального не-`CurDir` компонента проверять `fs::symlink_metadata(&out)` до `canonicalize()` и отклонять симлинки с `conflict(&out)`.

---

### Пункт 50 — **ABI-несовместимость `CStr`: C-заголовок экспортирует 8-байтный `const char*`, тогда как Rust-кодогенерация выдаёт 16-байтный fat pointer `&'static core::ffi::CStr`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — ABI-несовместимость `CStr`: C-заголовок экспортирует 8-байтный `const char*`, тогда как Rust-кодогенерация выдаёт 16-байтный fat pointer `&'static core::ffi::CStr`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `map_c_type` мапит `"CStr"` в `"const char*"` (`header_export.rs:178`) — **Confirmed**.
  2. `codegen/mod.rs:394, 1923, 2474` генерирует `&'static core::ffi::CStr` (16-байтный fat pointer), что приводит к порче ABI — **Confirmed** (уточнение: `hir.rs:135` уже запрещает `CStr` в полях структур с `E_SCOPED_BORROW_ESCAPE`, поэтому дефект проявляется на параметрах/возвращаемых значениях `extern "C"` функций и алиасах).
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:178`, `aoclang-core/src/codegen/mod.rs:394, 1923, 2474`, `aoclang-core/src/meta.rs:445`.
- **Воспроизведение и результат:**
  - `lib.aoc`: `@no_mangle pub extern "C" fn take_cstr(x: CStr) -> i32: return x.to_bytes().len() as i32`.
  - `./target/debug/aoclangc build` (`rc=0`) сгенерировал в `abi4.h`: `int32_t take_cstr(const char* x);`, а в `src/lib.rs`: `pub extern "C" fn take_cstr(mut v_x: &'static core::ffi::CStr) -> i32`.
  - Вызов из `caller.c` (линковка с `libabi4.a` через `clang`) `take_cstr("hello")` вернул мусор `47255150` вместо `5`.
- **Первопричина и группа:** `header_export.rs` предполагает тонкий C-указатель `const char*` для типа `CStr`, который в кодогенераторе имеет представление `&'static CStr` (`RC-ABI-HEADER`).
- **Проверенные сиблинги:** `*const c_char` / `*const i8` корректно мапится в `const int8_t*` (`8` байт в обоих языках).
- **Приоритет:** **P1**.
- **План исправления:** удалить `"CStr" => Some("const char*")` из `map_c_type` (`header_export.rs:178`) с выдачей предупреждения и переводом в opaque/пропуском функций (как предложено в `review-neon.md`), либо в будущем отдельно понижать `CStr` в `*const c_char` на границе `extern "C"`.

---

### Пункт 51 — **Параметры-массивы `[T; N]` в C-прототипах генерируются как `T name[N]` (распадаются в `T*`), тогда как Rust передаёт `[T; N]` по значению (плюс допускается невалидный ISO C `[T; 0]`).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — параметры-массивы `[T; N]` в C-прототипах генерируются как `T name[N]` (распадаются в `T*`), тогда как Rust передаёт `[T; N]` по значению (плюс допускается невалидный ISO C `[T; 0]`).
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. В прототипах функций `map_c_decl` рендерит `[T; N]` как `T name[N]`, что в C распадается в `T*`, нарушая ABI при передаче по значению из Rust — **Confirmed**.
  2. `[T; 0]` рендерится как `T name[0]`, что невалидно в ISO C99/C11 — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:210-220, 262, 395, 530, 564`.
- **Воспроизведение и результат:**
  - `lib.aoc`: `take_arr(a: [u8; 4], empty: [u8; 0])`.
  - Сгенерированный заголовок: `int32_t take_arr(uint8_t a[4], uint8_t empty[0]);`.
  - `clang -std=c11 -Wall -Wextra -pedantic-errors -fsyntax-only`: `rc=1`, `error: zero size arrays are an extension [-Werror,-Wzero-length-array]`.
  - `clang --target=x86_64-pc-windows-msvc -S -emit-llvm`: `declare i32 @take_arr(ptr noundef)`.
  - Нативный вызов `take_arr({1, 2, 3, 4})` из `caller.c` (линковка с `libabi4.a`) вернул `320` вместо `10`.
- **Первопричина и группа:** единая функция `map_c_decl` используется и для полей структур, и для параметров функций (`RC-ABI-HEADER`).
- **Приоритет:** **P1**.
- **План исправления:** разделить `map_c_decl` параметром `allow_array: bool` (`true` для полей структур, `false` для параметров функций, при `false` отклонять `[T; N]` с предупреждением); для полей структур проверять `len.trim().parse::<usize>().is_ok_and(|n| n > 0)` (включая вложенные массивы `[[T; 0]; 2]`).

---

### Пункт 52 — **Структуры `@repr(transparent)` экспортируются как C `struct`-обёртки вместо `typedef`, ломая ABI на Windows x64 и 32-bit.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — структуры `@repr(transparent)` экспортируются как C `struct`-обёртки вместо `typedef`, ломая ABI на Windows x64 и 32-bit.
- **Статус `review-astra.md`:** `🟢` (подтверждено на Windows x64 через Clang).
- **Разбор подпунктов:**
  1. `header_export.rs:66, 503-539` не различает `repr(transparent)` и `repr(C)` и генерирует `typedef struct Name Name; struct Name { ... };` — **Confirmed**.
  2. Нарушение ABI на Windows x64 и 32-bit — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:65-67, 429-444, 486-539`.
- **Воспроизведение и результат:**
  - `lib.aoc`: `@repr(transparent) pub struct WrapF32: pub val: f32` и `@no_mangle pub extern "C" fn take_wrap(w: WrapF32) -> WrapF32`.
  - Проверка LLVM IR (`clang -O1 -S -emit-llvm`):
    - `--target=x86_64-pc-windows-msvc`: `struct WrapF32` → `define dso_local i32 @call_struct_wrap(i32 %0)`, а `typedef float` → `define dso_local float @call_typedef_wrap(float noundef %0)` (GPR против XMM).
    - `--target=i686-unknown-linux-gnu`: `struct WrapF32` → `sret(%struct.WrapF32)`, а `typedef float` → `float`.
- **Первопричина и группа:** трактовка `repr(transparent)` как `struct` в C вместо прозрачного `typedef` (`RC-ABI-HEADER`).
- **Приоритет:** **P1**.
- **План исправления (с уточнением к `review-neon.md`):** обрабатывать `repr(transparent)` отдельно от `repr(C)`: определять единственное не-ZST поле (исключая `()`, `[T; 0]` и пустые/ZST-структуры; запрещая массивы в не-ZST поле) и эмитить `typedef <c_type> <Name>;`. **Уточнение к фиксу `review-neon.md`:** если `@repr(transparent)` оборачивает другой `typedef` (`bitfield`, `enum`, другой `transparent`), такие `typedef` должны сортироваться топологически после целевого типа.

---

### Пункт 53 — **Парсер `@repr` для `enum` отбрасывает `align(N)`, неверно задаёт размер `@repr(C, u8)` как C `enum` и пропускает `@repr(u8, align(N))`/`isize`/`usize`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — парсер `@repr` для `enum` отбрасывает `align(N)`, неверно задаёт размер `@repr(C, u8)` как C `enum` и пропускает `@repr(u8, align(N))`/`isize`/`usize`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `@repr(u8, align(N))` пропускается в `has_c_enum_repr_attr` (`header_export.rs:69`) — **Confirmed** (`rustc` принимает `#[repr(u8, align(16))]`).
  2. `@repr(isize)` / `@repr(usize)` отсутствуют в `has_c_enum_repr_attr` и `fixed_width_c_int_type` (`header_export.rs:69, 135`) — **Confirmed** (`rustc` принимает `#[repr(isize)]` и `#[repr(usize)]`).
  3. `@repr(C, u8)` даёт C `enum` вместо `uint8_t` (`header_export.rs:69, 467`) — **Confirmed в `header_export.rs`** (при `repr = "C, u8"` генерируется `typedef enum ...`; **уточнение:** сам `rustc` отклоняет `#[repr(C, u8)]` на unit-only enum с `E0566: conflicting representation hints`, хотя `meta.rs:1306` в `validate_repr` разрешает `@repr(C, u8)`).
  4. `ReprAlignment` игнорируется для `enum` (`header_export.rs:455, 463-484`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:69-77, 135-147, 455-484`, `aoclang-core/src/meta.rs:144-145, 1306`.
- **Воспроизведение и результат:**
  - В сгенерированном `abi2.h`/`abi4.h`: `@repr(u8, align(16))`, `@repr(isize)`, `@repr(usize)` полностью пропущены; `@repr(C, u8)` породил `typedef enum FlagU8 { ... } FlagU8;`.
  - Проверка `rustc`: `#[repr(u8, align(16))]` (`rc=0`), `#[repr(isize)]` (`rc=0`), `#[repr(usize)]` (`rc=0`), `#[repr(C, u8)]` на unit-enum (`rc=1`, `E0566`).
- **Первопричина и группа:** сопоставление строки `e.repr` целиком вместо разбора по `,` и отсутствие `ReprAlignment` для `enum` (`RC-ABI-HEADER`).
- **Приоритет:** **P2**.
- **План исправления:** разбивать `e.repr` по `,`, добавить `isize`→`intptr_t` и `usize`→`uintptr_t` в `fixed_width_c_int_type`, учитывать `ReprAlignment::from_repr(e.repr.as_deref()).aligned` для `needs_align_macro` и определения `enum` (и согласовать `meta.rs:validate_repr` с правилами `rustc` для unit-enum `@repr(C, u8)`).

---

### Пункт 54 — **`detect_host_toolchain` не проверяет `target_os = "linux"` для `lld` и добавляет `-fuse-ld=*` в глобальные `[build] rustflags`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — `detect_host_toolchain` не проверяет `target_os = "linux"` для `lld` и добавляет `-fuse-ld=*` в глобальные `[build] rustflags`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. Отсутствие `cfg!(target_os = "linux")` для `lld` (`ffi_build.rs:56`) — **Confirmed**.
  2. Размещение `-fuse-ld=*` в глобальном `[build] rustflags` ломает macOS и кросс-таргеты (`ffi_build.rs:493-538`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/ffi_build.rs:52-62, 493-504, 532-543`.
- **Воспроизведение и результат:**
  - Помещён исполняемый `lld` в `<scratch>/p54/fake_bin`, запущен `PATH=<scratch>/p54/fake_bin:$PATH ./target/debug/aoclangc build --build-dir <scratch>/p54/out`.
  - В `.cargo/config.toml` сгенерировано: `[build]\nrustflags = ["-C", "link-arg=-fuse-ld=lld"]`.
  - Сборка на macOS (`aarch64-apple-darwin`) упала с `rc=1`: `clang: error: invalid linker name in argument '-fuse-ld=lld'`.
- **Первопричина и группа:** хостовый флаг линковщика добавляется в глобальный `[build]` без проверки ОС (`RC-CLI-TARGET`).
- **Приоритет:** **P1**.
- **План исправления:** ограничить автодетект `mold`/`lld` условием `cfg!(target_os = "linux")` и выносить `-fuse-ld=*` под `[target.<host-triple>]` (определяя host-triple через `rustc -vV`, см. `#125`) вместо глобального `[build]`.

---

### Пункт 55 — **`AocManifest::crt_policy()` протаскивает per-target `crt` (первого по алфавиту таргета) в глобальные `[build] rustflags` и `cc::Build`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — `AocManifest::crt_policy()` протаскивает per-target `crt` (первого по алфавиту таргета) в глобальные `[build] rustflags` и `cc::Build`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `crt_policy()` сканирует `self.targets.values()` (в алфавитном порядке `BTreeMap`) и возвращает `crt` первого таргета (`manifest.rs:617-629`) — **Confirmed**.
  2. Значение попадает в глобальный `[build] rustflags` (`ffi_build.rs:44, 506-516`) и в `cc::Build` в `build.rs` (`ffi_build.rs:201, 274, 375, 419, 465`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/manifest.rs:617-629`, `aoclang-cli/src/ffi_build.rs:44, 201, 274-280, 375-381, 419-425, 465-471, 506-516`.
- **Воспроизведение и результат:**
  - Манифест `p55/aoclang.toml` с `[targets.alpha_win] triple = "x86_64-pc-windows-msvc", crt = "static"` и `[targets.zeta_linux] triple = "x86_64-unknown-linux-gnu", crt = "dynamic"` (без `codegen.crt`).
  - `./target/debug/aoclangc dev --fullstack --dry-run --build-dir <scratch>/p55/out` (`rc=0`).
  - В `out/server/.cargo/config.toml` сгенерирован глобальный `[build]\nrustflags = ["-C", "target-feature=+crt-static"]`.
- **Первопричина и группа:** смешение глобальной настройки `[codegen].crt` и per-target `[targets.*].crt` в `crt_policy()` (`RC-CLI-TARGET`).
- **Приоритет:** **P1**.
- **План исправления:** в `CargoConfigInputs::from_manifest` брать только `manifest.codegen.crt`, а в `build.rs` определять CRT динамически по `CARGO_CFG_TARGET_FEATURE` (`crt-static`) или по целевому триплу `TARGET`.

---

### Пункт 56 — **Для iOS Simulator передаётся девайсный флаг `-mios-version-min=`, в `Info.plist` xcframework указано PascalCase имя `lib{module_name}.a` вместо `lib{crate_ident}.a`, а `min-sdk` игнорируется.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — для iOS Simulator передаётся девайсный флаг `-mios-version-min=`, в `Info.plist` xcframework указано PascalCase имя `lib{module_name}.a` вместо `lib{crate_ident}.a`, а `min-sdk` игнорируется.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. Для `*-sim` / `x86_64-apple-ios` передаётся `-mios-version-min=` (`mobile_bundle.rs:161`) — **Confirmed**.
  2. В `Info.plist` xcframework указано `lib{module_name}.a` вместо `lib{crate_ident}.a` (`mobile_bundle.rs:252, 264, 662`) — **Confirmed**.
  3. Поле `min-sdk` из `[targets.android]` полностью игнорируется (`mobile_bundle.rs:558`, `manifest.rs:190`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/mobile_bundle.rs:158-162, 238-280, 315, 558, 662`, `aoclang-cli/src/manifest.rs:189-190`.
- **Воспроизведение и результат:**
  - Манифест `p47m/aoclang.toml`: `name = "mob_app"`, `[targets.android] min-sdk = 26`, `[targets.ios] ios-deployment-target = "16.0"`.
  - `./target/debug/aoclangc bundle --target mobile -o <scratch>/p47m/dist` (`rc=0`).
  - Наблюдаемый вывод:
    - `dist/ios/cargo-mobile-ios.toml`: под `[target.aarch64-apple-ios-sim]` стоит `link-arg=-mios-version-min=16.0`.
    - `dist/ios/MobApp.xcframework/Info.plist`: `<string>libMobApp.a</string>`, тогда как `build_xcframework.sh` собирает `libmob_app.a`.
    - `dist/android/build_android_cdylib.sh`: захардкожено `"${ANDROID_API_LEVEL:-21}"` без учёта `min-sdk = 26`.
- **Первопричина и группа:** неверные шаблонные подстановки для iOS/Android в `mobile_bundle.rs` (`RC-CLI-TARGET`).
- **Приоритет:** **P2**.
- **План исправления:** использовать `-mios-simulator-version-min=` для `triple.contains("-sim") || triple == "x86_64-apple-ios"`, передавать `crate_ident` в `render_xcframework_info_plist` (и согласовать `AvailableLibraries` с `config.triples()`), и подставлять `and_cfg.and_then(|c| c.min_sdk).unwrap_or(21)` в `build_android_cdylib.sh`.

---

### Пункт 57 — **`extract_items()` пропускает приватные модули (теряя все `pub use` реэкспорты из них), а `to_extern_crate_meta()` теряет методы реэкспортированных типов, glob- и многошаговые реэкспорты.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** High — `extract_items()` пропускает приватные модули (теряя все `pub use` реэкспорты из них), а `to_extern_crate_meta()` теряет методы реэкспортированных типов, glob- и многошаговые реэкспорты.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `extract_items()` пропускает приватные `mod inner;` (`aoclang-rustmeta/src/lib.rs:1515`) — **Confirmed**.
  2. `to_extern_crate_meta()` не алиасит методы реэкспортированных структур/enum (`aoclang-cli/src/rustmeta.rs:195-200`) — **Confirmed**.
  3. `to_extern_crate_meta()` игнорирует glob-реэкспорты (`::*`) — **Confirmed**.
  4. `to_extern_crate_meta()` не разрешает многошаговые цепочки реэкспортов (`fn_by_path` не обновляется) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-rustmeta/src/lib.rs:1515-1538`, `aoclang-cli/src/rustmeta.rs:189-200`, связанный код в `aoclang-core/src/infer/mod.rs:12140-12189`.
- **Воспроизведение и результат:**
  - Кейс 1 (`mod inner { pub fn secret(x: &i64) -> String } pub use inner::secret;`): `secret` отсутствует в `rustmeta` JSON; `x: i64 = dep57::secret(123)` проходит `./target/debug/aoclangc check` с `rc=0` и падает только в `rustc` (`rc=1`, `expected &i64, found i64`).
  - Кейс 2 (`pub use sub::Boxed;`): методы `dep57::Boxed::new` и `dep57::Boxed::danger` отсутствуют в `fns`.
  - Кейс 3 (`pub use a::*;` и `pub mod b { pub use super::a::orig as step1; } pub use b::step1 as step2;`): `dep57f::step2(1, 2, 3)` и `dep57f::orig(1, 2, 3)` (3 аргумента вместо 1) проходят `./target/debug/aoclangc check` с `rc=0`.
- **Первопричина и группа:** фильтрация приватных `mod` на этапе обхода и однопроходное сопоставление только прямых путей функций/структур в `to_extern_crate_meta` (`RC-RUSTMETA`).
- **Приоритет:** **P1**.
- **План исправления:** обходить приватные `mod` во внутренний индекс с теми же `mod_path`, затем разрешать `reexports` (включая многошаговые с защитой от циклов и `::*` glob-реэкспорты) в публичные `fns`/`structs`/`enums`/`consts`/`type_aliases`/`traits` и алиасить методы реэкспортированных структур и enum.

---

### Пункт 58 — **`path_to_uri` не снимает Windows-префиксы `\\?\` / `\\?\UNC\` от `canonicalize()`, генерируя битые URI `file:////%3F/C:/...`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. `path_to_uri` не снимает `\\?\` — **Confirmed** (`aoclang-lsp/src/protocol.rs:138-144`).
  2. `path_to_uri` не снимает `\\?\UNC\` — **Confirmed** (`aoclang-lsp/src/protocol.rs:138-144`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/protocol.rs:137-159` (`path_to_uri`), сиблинг: `aoclang-lsp/src/protocol.rs:111-135` (`uri_to_path`).
- **Трассировка кода (целевая ОС Windows локально недоступна):**
  1. На Windows `std::fs::canonicalize(Path::new(r"C:\proj\m.aoc"))` возвращает `PathBuf::from(r"\\?\C:\proj\m.aoc")`, а для сетевого пути — `\\?\UNC\server\share\m.aoc`.
  2. Строка 139: `abs.to_string_lossy().replace('\\', "/")` даёт `"//?/C:/proj/m.aoc"` (или `"//?/UNC/server/share/m.aoc"`).
  3. Строки 140–144: `s.starts_with('/')` истинно, поэтому `with_slash` остаётся `"//?/C:/proj/m.aoc"`.
  4. Строки 146–157: `?` не входит в allow-list (`A-Z`, `a-z`, `0-9`, `-_.~/:`), кодируется в `%3F`, итог: `"file:////%3F/C:/proj/m.aoc"` (или `"file:////%3F/UNC/server/share/m.aoc"`).
  5. Обратный сиблинг `uri_to_path` (`protocol.rs:111-135`): при получении такого URI `strip_prefix("file://")` даёт `"//%3F/C:/..."`, `percent_decode` даёт `"//?/C:/..."`, что не совпадает с проверкой `bytes[1].is_ascii_alphabetic() && bytes[2] == b':'` (строки 124–128) и сохраняет мусорный префикс `//?/`. Кроме того, при `file://server/share/...` `uri_to_path` возвращает `None` (строки 113–118 пропускают только `localhost/` или ведущий `/`).
- **Подтверждённая первопричина:** `fs::canonicalize` на Windows возвращает extended-length/UNC verbatim-пути, которые напрямую склеиваются в `file://` URI.
- **Группа:** Standalone (`Windows URI`).
- **Проверенные сиблинги:** `uri_to_path` (`protocol.rs:111-135`); вызовы `canonicalize` в `project.rs:197` и `analysis.rs:3886, 3891, 3907` (используются только для сравнения путей ФС, не для URI).
- **Приоритет:** **P2** (блокирует кросс-файловые переходы LSP на Windows, локально на macOS/Linux не проявляется).
- **Проверенный план исправления:**
  - В `path_to_uri` под `#[cfg(windows)]` перед заменой `\` на `/` снимать `\\?\UNC\` (преобразуя в `\\<server>\<share>\...`, т.е. `//<server>/<share>/...`, либо формируя стандартный RFC 8089 `file://server/share/...` без лишнего `//`) и `\\?\` (в `C:\...`).
  - **Уточнение к `review-neon.md`:** Если `path_to_uri` преобразует `\\?\UNC\server\share\x` в `//server/share/x`, то `path_to_uri` вернёт `file:////server/share/x` (4 слэша). Чтобы поддерживать и стандартные `file://server/share/x` от VS Code, стоит также в `#[cfg(windows)]` в `uri_to_path` обрабатывать `raw` вида `server/share/...` (не `localhost/` и не `/`) как `\\server\share\...`, а при `file:////server/share/...` — возвращать `//server/share/...` корректно, не ломая `PathBuf`.

---

### Пункт 59 — **`find_expr_ending_near` выбирает самый правый внутренний аргумент/индекс вместо внешнего получателя.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. `arr[idx].` определяет тип по `idx` вместо `arr[idx]` — **Confirmed**.
  2. `xs.map(f).` / `foo(a, b).` определяет тип по внутреннему аргументу/коллбэку вместо внешнего вызова — **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:4894-4915` (`find_expr_ending_near`), вызывается из `infer_receiver_type` (`analysis.rs:2970`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `arr = ["hello"]; arr[0].` → completion вернул `['chr', 'div_trunc', 'rem_trunc', ...]` (методы `Int` индекса `0`, вместо методов `Str`!).
  - `xs = ["a", "b"]; xs.map(x => len(x)).` → completion вернул `['lines', 'nums', 'blocks', ...]` (методы `Str` от `x` внутри лямбды, вместо `List<Int>`!).
  - `foo("hi", 1).` → completion вернул `['chr', 'div_trunc', ...]` (методы `Int` второго аргумента `1`, вместо `Str` результата `foo`!).
- **Подтверждённая первопричина:** `find_expr_ending_near` сортирует по `(!exact_name, before_dot_col.saturating_sub(e.col))`, то есть при `!exact_name` выбирает выражение с **наибольшим** `e.col <= before_dot_col` — самым правым внутренним листом (аргументом или индексом), а не внешнее выражение получателя.
- **Группа:** Standalone (`receiver resolution`).
- **Проверенные сиблинги:** `resolve_dotted_receiver_type` (`analysis.rs:2918-2958`) для hover/definition при валидном AST сначала ищет `ExprKind::Attr`/`Method` с совпадением `name == tok.word`, но при промахе (или в `complete_dot`, где точки ещё нет) падает в `infer_receiver_type` → `find_expr_ending_near`.
- **Приоритет:** **P2** (постоянно ломает dot-completion на выражениях с индексацией и вызовами).
- **Проверенный план исправления:**
  - **Уточнение к `review-neon.md`:** Вычислять `recv_start_col` нужно не как `dot_col - recv_str.len()`, а непосредственно в `extract_receiver_expr` / `split_dot_context` / `dotted_prefix_before` (с учётом пробелов между получателем и точкой, например `arr[0] .`, и с пропуском ведущих внешних `(` в `(arr[0]).`). На строке `line` выбирать выражения с `e.col >= recv_start_col && e.col <= before_dot_col`, имеющие минимальный `e.col` (ближайшие к `recv_start_col`). Поскольку `collect_program_exprs` обходит AST в pre-order (сначала родительское выражение `xs.map(...)` с `e.col == xs.col`, затем дочернее `xs`), при равенстве `e.col` нужно брать **первое** (самое внешнее) выражение, а при `is_ident(trimmed)` и отсутствии `ExprKind::Name(n) if n == trimmed` на `recv_start_col` возвращать `None` для фолбэка на `lookup_var_type_in_scope`.

---

### Пункт 60 — **Go-to-definition для локальных переменных переходит к затенённым глобальным элементам, утекает из `part1:` в `part2:`, из `test` и завершённых блоков, и указывает `elif`-привязки на строку `if`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. Локальная переменная при гоу-ту-дефинишн проигрывает одноимённому глобальному/импортированному элементу — **Confirmed** (`analysis.rs:2589-2595`).
  2. Утечка из `part1:` в `part2:` — **Confirmed** (`analysis.rs:4165-4176`).
  3. Утечка из `TopItem::Test` — **Confirmed** (`analysis.rs:4157-4161`).
  4. Утечка из завершившихся блоков (`if`/`for`/`while`/`match`/`unsafe`) — **Confirmed** (`analysis.rs:4218-4267`).
  5. `elif`-привязки указывают на строку `if` вместо строки `elif` — **Confirmed** (`analysis.rs:4231`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:2589-2595` (`definition_at`), `4136-4272` (`find_var_decl_in_program`, `find_var_in_fn_stmt`, `find_var_in_stmts`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - (A) `common: fn val()` + `fn f(): val = 42; print(val)` → `definition` на `val` в `print(val)` вернул строку 1 (`fn val`), вместо локального `val = 42` на строке 4!
  - (B) `part1: x = 1` + `part2: x = 2; print(x)` → `definition` на `x` в `part2` вернул строку 1 (`part1`), вместо строки 4 (`part2`)!
  - (C) `if true: z = 1` + `z = 2; print(z)` → `definition` на `z` вернул строку 2 (внутри завершившегося `if`), вместо строки 3!
  - (D) `if false: pass \n elif y = opt: print(y)` → `definition` на `y` вернул строку 2 (`if`), вместо строки 4 (`elif`)!
  - (E) `test "t1": k = 1 \n test "t2": k = 2; print(k)` → `definition` на `k` в `t2` вернул строку 1 (`t1`), вместо строки 3 (`t2`)!
- **Подтверждённая первопричина:** `definition_at` ставит глобалы/импорты (шаги 5–6) выше локальных переменных (шаг 7), а AST-поиск `find_var_*` не проверяет границы секций, тестов и дочерних блоков (`block_max_line`), не различает `common:` и `part1:`/`part2:`, и для `Cond::Let` в `If` берёт `stmt.line` вместо `cond.expr().line`.
- **Группа:** `RC-LSP-3`.
- **Проверенные сиблинги:** `StmtKind::When` полностью отсутствует в `find_var_in_stmts` (`4268`); также не покрыты локальные привязки в `ExprKind::Lambda`, `Comprehension`, `SetComp`, `DictComp`, `PipeBind`, `DoBlock`/`UnsafeBlock`/`AsyncBlock`. Для `TopItem::Fn` / `TopItem::Impl` проверка верхней границы зависит от `stmt_max_line` (`#131`).
- **Приоритет:** **P2**
- **Проверенный план исправления:**
  - При актуальном `good` приоритетно разрешать локальные привязки через `good.analysis.names` + `var_lines` (в `definition_at` перед шагом 5/6 если символ локальный/параметр в текущем `scope`), учитывая `enclosing_scope`.
  - В AST-фолбэке `find_var_decl_in_program`:
    - для `TopItem::Test(t)` требовать `cursor_line <= test_max_line`;
    - для `program.sections` сначала проверять, какая секция содержит `cursor_line`, искать внутри неё (и если `cursor_line` в `part1`/`part2` — затем при отсутствии локала разрешать фолбэк в `common`/`const`, но не в соседнюю `part1`↔`part2`);
    - в `find_var_in_stmts` входить в дочерние блоки (`For`/`If`/`While`/`Match`/`Unsafe`/`When`) только когда диапазон блока/ветви включает `cursor_line`;
    - в `StmtKind::If` для `Cond::Let` возвращать `cond.expr().line` (и аналогично `cond.expr().line` в `While`), также обрабатывать `StmtKind::When`.

---

### Пункт 61 — **`VfsGraphBuilder::visit_local` сбрасывает `next_expr_id`/`next_stmt_id` в `0` после модуля без выражений/операторов, вызывая коллизии AST ID.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-VFS-AST` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-VFS-AST`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/lib.rs:2600-2605` (инициализация из `lib.rs:2660`).
  ```rust
  2600: let mut program = parser::parse_with_profile(&tokens, module_profile)
  2601:     .map_err(|e| vec![map_mod_err("parse", e)])?;
  2602: Self::shift_program_ids(&mut program, self.next_expr_id, self.next_stmt_id);
  2603: let (next_expr, next_stmt) = program.next_free_ids();
  2604: self.next_expr_id = next_expr;
  2605: self.next_stmt_id = next_stmt;
  ```
- **Доказательство (воспроизведено через Node + `aoclang_wasm`):**
  Проект из `main.aoc`, `types.aoc` (`pub struct Boxed: val: int`) и `util.aoc` (`xs |> it.map(it + 1)`):
  - При `import ./util` перед `import ./types`: `ok: true`, вывод `"[2, 3] [11, 12]\n"`.
  - При `import ./types` перед `import ./util`: `types.aoc` не содержит `Expr`/`Stmt`, `program.next_free_ids()` возвращает `(0, 0)`, затирая `self.next_expr_id`/`self.next_stmt_id` в `0`. Модуль `util.aoc` получает пересекающиеся ID с `main.aoc` → ошибка компиляции `type`: `"ожидался тип List<Int>, а получен List<List<Int>>"`.
- **Кросс-бэкенд паритет:** В `aoclang-core/src/module_graph.rs` используется `parser::parse_with_profile_offsets`, который всегда продолжает счётчик ID (нативный `aoclangc` работает при любом порядке импортов).
- **Валидация предложенного фикса `review-neon.md`:** Использование `parser::parse_with_profile_offsets` корректно, но в `aoclang-core/src/parser.rs:29` эта функция сейчас `pub(crate)`, поэтому для вызова из `aoclang-wasm` её нужно сделать `pub` (и дополнительно защитить `self.next_expr_id = self.next_expr_id.max(next_expr);`, а также проверить `build_vfs_module_graph` на `lib.rs:2660`, если root-модуль сам пустой).

---

### Пункт 62 — **`match_pat` безусловно трактует `MatchPat::Name` как wildcard-привязку вместо сопоставления неквалифицированного unit-варианта `enum`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-MATCH-ENUM` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-MATCH-ENUM`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/eval.rs:4847-4850` (`match_pat`), сиблинг `aoclang-wasm/src/eval.rs:11903-11907` (`collect_match_pat_names`).
- **Доказательство (воспроизведено WASM vs Native):**
  `enum Color: Red; Blue` + `match Color::Blue: case Red: return 1; case Blue: return 2`:
  - **WASM:** `"1\n"` (`MatchPat::Name("Red")` вставляет `"Red" -> Color::Blue` и возвращает `Ok(true)`).
  - **Native (`codegen/mod.rs:10657`):** `"2\n"`.
- **Сиблинги:** `collect_match_pat_names` (`eval.rs:11903-11907`) считает всякий `MatchPat::Name` локальной переменной ветки при поиске свободных переменных в замыканиях; `MatchPat::Or` / `MatchPat::Tuple` / `MatchPat::List` / `MatchPat::Struct` рекурсивно заходят в `MatchPat::Name`.
- **Валидация предложенного фикса `review-neon.md`:** Исправление должно опираться на информацию типизатора (`resolved_refs` / `enum_defs` / `arm_vars`, аналогично `codegen/mod.rs:10657`), а не только на эвристику по имени `ev.variant == name`, чтобы учитывать локальное затенение и сопоставление чужих вариантов в обоих местах (`match_pat` и `collect_match_pat_names`).

---

### Пункт 63 — **Массовые операции со строками, срезами, коллекциями, сетками и графами выделяют память до `reserve_bytes` (или вообще без него) → OOM-ловушки wasm32.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-WASM-MEM-GUARD` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P2`, `RC-WASM-MEM-GUARD`, оценка `review-astra`: `🟡`).
- **Поэлементная проверка подпунктов:**
  1. `eval.rs:8620-8684` (`lines`, `words`, `chars`, `blocks`, `split`, плюс сиблинг `nums` на `8643`): **Подтверждено**. Сначала выполняют `.collect::<Vec<Value>>()`, аллоцируя `Vec` и множество `Rc<String>` в куче, и только затем вызывают `self.reserve_bytes(...)`. При этом формула `out.len() * size_of::<Value>() + s.len()` недооценивает аллокации `RcBox` + `String` для каждого токена/строки.
  2. `eval.rs:3312-3341` (`Value::Str` срез): **Подтверждено**. Строка `3313` делает `let chars: Vec<char> = text.chars().collect();` (4× размер в байтах для ASCII) без `check_single_alloc`/`reserve_bytes`; пошаговый срез (`3329-3338`) сначала строит `sliced`, потом проверяет лимиты.
  3. `eval.rs:4769-4787` (булева маска `xs[mask]`): **Подтверждено**. `out` наполняется без `check_single_alloc`, `reserve_bytes` и без `self.tick()`.
  4. `eval.rs:9280-9337` (`Grid.find_all`, `neighbors`, `regions`, а также сиблинги `rows`/`cols` на `1785-1786, 3100-3105` и `rotate`/`flip`/`transpose` на `9320-9322`): **Подтверждено**. Нигде не вызываются `reserve_bytes`/`check_single_alloc`.
  5. `eval.rs:11955-12026` (`collect_iter_items`): **Подтверждено**. Из всех веток только `Value::Bits` (`11992`) вызывает `reserve_bytes`. `List` (при `strong_count > 1`), `Str` (раздувает каждый символ в `IterItem::Elem(Value::Char)` — ~24–32 байта на байт ASCII), `Bytes`, `Set`, `Dict`, `Grid`, `GeomValue::Box2` собираются в `Vec<IterItem>` без ограничений.
  6. `eval.rs:7491-8042` (`bfs`, `bfs_multi`, `dfs`, `path`, `dijkstra`, `dijkstra_path`, `dijkstra_best`, `astar`, `components`, `count_paths`) и `10301-10441` (`grid_bfs_multi`, `grid_path`, `grid_dijkstra`): **Подтверждено**. Растущие очереди/словари `seen`/`dist`/`prev` не учитываются через `reserve_bytes`.
- **Комментарий к `review-astra` (`🟡`):** Все 6 подпунктов подтверждены в коде. Оценка практического приоритета как `P2` (риск OOM в WASM-песочнице при больших/патологических входах, а не silent wrong answer) обоснована.

---

### Пункт 64 — **`cast_value` переводит float→int через `i128`/`u128` (оборачивание вместо насыщения) и int→`f32` через `f64` (двойное округление).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/stdlib.rs:2662-2744` (`cast_value`, вызывается из `eval.rs:3564-3568`).
- **Поэлементная проверка и воспроизведение (WASM vs Native):**
  1. **Float → Int (`stdlib.rs:2670-2671, 2684-2685, 2702-2734`):** приведение `f as i128` / `f as u128` затем обрезается через `n as i64` / `wrap_signed` / `wrap_unsigned` (wrap mod $2^w$) вместо Rust-насыщающего `f as i8`/`u8`/`i64`.
     - `300.0 as u8`: WASM `44` vs Native `255`.
     - `(1e308 * 10.0) as int` (`inf`): WASM `-1` vs Native `9223372036854775807`.
     - `-(1e308 * 10.0) as int` (`-inf`): WASM `0` vs Native `-9223372036854775808`.
  2. **Int → F32 (`stdlib.rs:2691-2699, 2740-2744`):** `Int` и `SizedInt` сначала конвертируются в `f64` (`*n as f64` / `s.to_f64()`), затем `f as f32` — двойное округление.
     - `9007199791611905 as f32`: WASM `9007199000000000.0` vs Native `9007200000000000.0`.
- **Валидация фикса `review-neon.md`:** В `cast_value` при приведении `Float`/`F32` к конкретному целому типу (и `Int`/`SizedInt` к `F32`) нужно выполнять прямой Rust-cast в целевой тип (`f as i8`, `f as u8`, ..., `n as f32`, `i128 as f32`), а не прогонять через промежуточные `i128`/`u128`/`f64`.

---

### Пункт 65 — **`eval_tuple_binop` сохраняет только `Value::Int`, тихо превращая кортежи `SizedInt` и `F32` в `f64`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/geom.rs:2762-2841` (`eval_tuple_binop`).
- **Поэлементная проверка и воспроизведение (WASM vs Native):**
  1. Проверка `matches!(x, Value::Int(_))` (`geom.rs:2773, 2805, 2823`) отсекает `SizedInt` и `F32`, уводя их в `else`-ветку с `as_float()` и `Value::Float(...)`:
     - Проба `(5 as i32, 4 as i32) + (4 as i32, 2 as i32)` и `p = (1.5 as f32, 2.5 as f32)`:
       - **WASM:** `(9.0, 6.0) (10.0, 8.0) (3.0, 5.0) (3.0, 5.0)` (`Float` вместо `i32`/`f32`!).
       - **Native:** `(9, 6) (10, 8) (3.0, 5.0) (3.0, 5.0)`.
  2. `Value::Int` использует безусловный `wrapping_add/sub/mul`, игнорируя `OverflowPolicy` (`Checked`/`Saturating`); `Div` на `F32`-кортеже вызывает `stdlib::fdiv` (`geom.rs:2831`) с ошибкой на `0.0` вместо IEEE `inf` (в нативном `codegen/mod.rs:10089-10167` для `+`/`-`/`*` пока используется raw Rust `+`/`-`/`*` с сохранением типа элементов, а для `/` — `idiv`/`fdiv`).
     (Примечание: при проверке нативной компиляции `(i32, i32) / (2 as i32)` было также замечено, что `codegen/mod.rs` вызывает `aoclang::rt::idiv`, который принимает `i64` и не компилируется для `i32` в нативном AoC-профиле — это зона `codegen`, но не отменяет ошибку `eval_tuple_binop` для `+`/`-`/`*` и `f32` `/` в WASM).

---

### Пункт 66 — **`solve` ($O(n^3)$, нелимитированная $O(n^2)$ матрица) и `extrapolate` ($O(n^2)$) не проверяют бюджет шагов/памяти (и `max_clique` тикает раз в $O(|P|(|P|+|X|))$).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-WASM-STEP-MEM` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P2`, `RC-WASM-STEP-MEM`, оценка `review-astra`: `🟡`).
- **Локация:** `aoclang-wasm/src/eval.rs:7288-7315, 8043-8067`; `aoclang-wasm/src/stdlib.rs:1881-1940, 2114-2227`.
- **Поэлементная проверка и воспроизведение (Rust-проба `run_program_result`):**
  1. `solve` (`eval.rs:7288-7307`, `stdlib.rs:1881-1926`): $O(n^3)$ циклы и $O(n^2)$ аллокации (`m`, `scales`, `pivot_row`) без `tick`/`tick_n` и без `reserve_bytes`/`check_single_alloc`. Проба `solve(30x30)` при `max_steps = 1500` завершилась `ok=true` (`30`), хотя выполнила $\sim 27\,000$ внутренних итераций исключения Гаусса. **Подтверждено**.
  2. `extrapolate` (`eval.rs:7308-7315`, `stdlib.rs:1928-1940`): $O(n^2)$ двойной цикл без `tick_n`. Проба `extrapolate(25)` при `max_steps = 100` завершилась `ok=true`, несмотря на 625 внутренних шагов. **Подтверждено**.
  3. `max_clique` (`eval.rs:8043-8067`, `stdlib.rs:2114-2227`): аллокации `nodes`, `adj_idx`, `r`, `p`, `x`, `candidates` не учитываются через `reserve_bytes`; `(self.tick)()` вызывается только раз на рекурсивный вход `run()`, в то время как поиск пивота (`count_intersect_sorted` для каждого `u` в `p ∪ x`, строки `2182-2188`) делает $O(|P|(|P|+|X|))$ работы без списания шагов. Проба `max_clique(K_40)` при `max_steps = 3000` завершилась `ok=true` (`40`). **Подтверждено**.
- **Комментарий к `review-astra` (`🟡`):** Все 3 дефекта подтверждены; оценка важности `P2` уместна.

---

### Пункт 67 — **`IndexList::move_after(item, item)` разрушает связи списка и выкидывает элемент из обхода.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** High — `IndexList::move_after(item, item)` разрушает связи списка и выкидывает элемент из обхода.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** `unlink(item)` отвязывает `item`, после чего `link_after(item, item)` создаёт самоцикл `prev[item] = item`, оставляя `len` и `is_linked(item)` истинными при исчезновении `item` из `iter()`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/seq.rs:235-239`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `l.move_after(2, 2)` → `len=4 is_linked(2)=true iter=[0, 1, 3]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-ALGO`. Сиблинг: `insert_after` (`seq.rs:229`) защищён `assert!(!self.is_linked(item) && self.is_linked(pos))`. Приоритет: **P2**.
- **План исправления:** В `kb/rust/src/seq.rs:235` добавить `if item == pos { return; }` сразу после `assert!`.

---

### Пункт 68 — **`IndexList::ring` оставляет sentinel `dummy` отвязанным с `next[d] = 0` → бесконечный цикл в `iter()` и устаревший `Some(0)` в `first()` (плюс `around()` утекает индекс `dummy` в линейном списке).**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** High — `IndexList::ring` оставляет sentinel `dummy` отвязанным с `next[d] = 0` → бесконечный цикл в `iter()` и устаревший `Some(0)` в `first()` (плюс `around()` утекает индекс `dummy` в линейном списке).
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. Бесконечный цикл в `iter()` для `IndexList::ring`: **Confirmed** (`seq.rs:242-254`).
  2. Устаревший `first()` после `remove(0)` или на пустом кольце: **Confirmed** (`seq.rs:193-196`).
  3. `around()` на линейном списке утекает индекс `dummy`: **Confirmed** (`seq.rs:257-269`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/seq.rs:139-270`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `ring(3)` после `remove(0)` → `first_after_remove0=Some(0)`, `iter.take(10)=[0, 1, 2, 1, 2, 1, 2, 1, 2, 1]`; `from_len(2).around(0, 4)` → `[0, 1, 2, 0]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-ALGO`. Приоритет: **P2**.
- **План исправления:** В `kb/rust/src/seq.rs`: хранить `circular: bool` и `head: Option<usize>`; обновлять `head` в `unlink` при `circular`; в `first()` для кольца возвращать `self.head`; в `iter()` ограничивать шаги `self.len` и начинать с `self.head`; в `around()` проверять `assert!(self.circular, ...)`.

---

### Пункт 69 — **В профиле Core тесты Part 2 отбрасывают вывод `fn main()` и безусловно падают.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `High` | `review-astra.md`: `🟢`
- **Разбор подпунктов:**
  1. `buildCaseExecutionResult` игнорирует `profile` — **Confirmed** (`devtools/src/adapters/workers/wasm.worker.ts:131-143, 321, 379, 430`).
  2. При `tc.partFilter === 2` обнуляется `rawPart1` (куда `aoclang-wasm` кладёт stdout `fn main()`), а `rawPart2 = null` -> Core-тест Part 2 падает — **Confirmed** (`devtools/src/adapters/workers/wasm.worker.ts:136-143`, `aoclang-wasm/src/eval.rs:609-617`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/adapters/workers/wasm.worker.ts:131-143, 321, 379, 430`; `aoclang-wasm/src/eval.rs:609-617`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #69: Core profile Part 2 test drops fn main() stdout and fails 41ms` (exit 0).
  - Запуск реального WASM (`run_project_part_json` на `fn main(): print(42)` при `part = 2`, `profile = 'core'`) возвращает `{ part1: { output: "42\n", ... }, part2: null }`, что при прогоне через `buildCaseExecutionResult` с `partFilter: 2` даёт `part1: null, part2: null, status: 'fail'`.
- **Подтверждённая первопричина:** В профиле `core` интерпретатор `aoclang-wasm` записывает stdout `fn main()` в поле `part1` ответа (а `part2` остаётся `null`), но `buildCaseExecutionResult` фильтрует `part1`/`part2` исключительно по `tc.partFilter` без учёта `profile === 'core'`.
- **Группа `RC-*`:** Standalone (`wasm.worker.ts` Core Part 2 routing)
- **Проверенные сиблинги:** Все 3 вызова `buildCaseExecutionResult` в `wasm.worker.ts` (`321` в `useProject`, `379` в fallback-пути без `compile_program`, `430` в compiled `run_case`), а также расчёт `coreStdout` (`134-142`).
- **Валидированный приоритет:** `P1`
- **Валидированный план исправления:** Передать `profileArg` (`'aoc' | 'core'`) в `buildCaseExecutionResult` во всех 3 местах вызова (`321, 379, 430`). При `profile === 'core'`: извлекать единственный `mainRun = runParsed.part1 ?? (coreStdout !== null ? { output: coreStdout, ms: 0, interrupted: false } : null)` и при `tc.partFilter === 2` направлять `mainRun` в `rawPart2` (оставляя `rawPart1 = null`), а при `tc.partFilter === 1` или `null` — в `rawPart1`.

---

### Пункт 70 — Пункт 70
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** High — DOM XSS / инъекция HTML-атрибутов и обрезка Copy/tooltips из-за отсутствия экранирования кавычек в `escapeHtml()`.
- **Статус `review-astra.md`:** 🟢 (+ раздел 7: повреждение атрибута/копируемого значения подтверждено, выполнение JS не подтверждено).
- **Разбор подпунктов:**
  1. `escapeHtml` в `editors/antigravity-plugin/ui/src/highlight.ts:4-9` и `docs/src/data/highlight.ts:4-9` не экранирует `"` и `'` — **Подтверждено**.
  2. Подстановка результата `escapeHtml` в атрибуты в двойных кавычках (`title="..."`, `data-copy-value="..."`) в `editors/antigravity-plugin/ui/src/main.ts:638, 640, 684, 686, 775` позволяет разорвать атрибут и обрезает копируемое значение / допускает инъекцию HTML-атрибутов — **Подтверждено** (замечание о `CSP`: `editors/antigravity-plugin/ui/index.html` не задаёт `<meta http-equiv="Content-Security-Policy">`, поэтому возможность срабатывания `on*`-атрибута зависит от CSP хоста, но разрыв атрибута и усечение `data-copy-value` происходят безусловно).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/antigravity-plugin/ui/src/highlight.ts:4-9`
  - `docs/src/data/highlight.ts:4-9`
  - `editors/antigravity-plugin/ui/src/main.ts:638, 640, 684, 686, 775` (сиблинг `main.ts:556` уже безопасно использует DOM-свойство `.title = ...`; `docs/src/` использует `escapeHtml` только в текстовом содержимом `<span>`).
- **Воспроизведение / проверка:**
  ```sh
  node -e 'import("./editors/antigravity-plugin/ui/src/highlight.ts").then(m => console.log(m.escapeHtml("a\"b'\''c<>&")))'
  # Вывод: a"b'c&lt;&gt;&amp;
  ```
- **Первопричина и группа:** Пропуск `.replace(/"/g, '&quot;').replace(/'/g, '&#39;')` в `escapeHtml` + сериализация пользовательских значений в HTML-атрибуты через шаблонную строку (`RC-AGY-MCP` / одиночный).
- **Приоритет и план исправления (`P1`):**
  1. Добавить `.replace(/"/g, '&quot;').replace(/'/g, '&#39;')` в `escapeHtml` в обоих файлах (`editors/antigravity-plugin/ui/src/highlight.ts:4` и `docs/src/data/highlight.ts:4`).
  2. В `editors/antigravity-plugin/ui/src/main.ts:775` хранить значения для кнопки Copy в JS `Map<string, string>` по ID (с очисткой при перерисовке `outputBodyEl`), а не в `data-copy-value="..."`.

---

### Пункт 71 — **Неограниченное чтение локальных файлов через `file_path`, эксфильтрация соседних `.txt` и необработанный `EACCES`.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** High — Неограниченное чтение локальных файлов через `file_path`, эксфильтрация соседних `.txt` и необработанный `EACCES`.
- **Статус `review-astra.md`:** 🟡 (+ раздел 7: возможность чтения соседнего файла заслуживает проверки; передача третьей стороне не установлена).
- **Разбор подпунктов:**
  1. Чтение произвольных файлов вне `.aoc`/`.rs` без лимита размера в `handleRenderCodeOnly` и `handleRenderStudio` — **Подтверждено** (`server.mjs:598, 685`).
  2. Вызов `tryReadSiblingInput(resolved)` в `handleRenderStudio` даже при переданном `code` и несуществующем `file_path` приводит к утечке соседнего `input.txt` / `<stem>.txt` в `structuredContent.input` и вывод программы — **Подтверждено** (`server.mjs:690-696`).
  3. «Роняют запрос необработанным исключением при `EACCES`» — **Отклонено / Уточнено**: `fs.readFileSync` действительно не обёрнут в `try/catch`, но `@modelcontextprotocol/sdk` перехватывает исключение из tool-обработчика и возвращает штатный MCP-ответ `isError: true` без падения процесса `server.mjs` (хотя формат ответа отличается от `structuredContent` с диагностикой `io`).
- **Итоговый вердикт:** `ПРИНЯТЬ ЧАСТИЧНО`
- **Актуальные места в коде:**
  - `editors/antigravity-plugin/server/src/server.mjs:437-475, 570-600, 646-696`
- **Воспроизведение / проверка (через stdio MCP JSON-RPC против `server.mjs`):**
  1. `tools/call` `render_aoclang({ file_path: ".../secret.env" })` -> `structuredContent.code == "API_KEY=super_secret_value\n"` (прочитан файл не `.aoc`/`.rs`).
  2. `tools/call` `open_aoclang_studio({ code: "part1:\n    print(input())\n", file_path: ".../does_not_exist.aoc" })` при наличии `input.txt` -> `structuredContent.input == "SECRET_SIBLING_INPUT"`, `part1.output == "SECRET_SIBLING_INPUT\n"`.
  3. `tools/call` `render_aoclang` / `open_aoclang_studio` на файле с `chmod 000` -> процесс НЕ упал, вернул `{"result":{"content":[{"type":"text","text":"EACCES: permission denied, open '...'"}],"isError":true}}`.
- **Первопричина и группа:** Отсутствие валидации расширения, проверки `stat.size`, проверки существования основного файла перед `tryReadSiblingInput` и `try/catch` вокруг `fs.readFileSync` (`RC-AGY-MCP` / одиночный).
- **Приоритет и план исправления (`P2`):**
  1. Разрешать чтение только файлов с расширением `.aoc` или `.rs` (`path.extname(resolved).toLowerCase()`).
  2. Проверять `stat.size <= MAX_FILE_BYTES` (например 2 MiB) до `fs.readFileSync` (и в `tryReadSiblingInput` тоже).
  3. Вызывать `tryReadSiblingInput(resolved)` только когда `code === undefined` (или когда `resolved` проверен как существующий `.aoc`/`.rs` файл).
  4. Обернуть `statSync`/`readFileSync` в `try/catch`, возвращая чистый `structuredContent` с диагностикой `code: "io"`.

---

### Пункт 72 — **Сброс `wasmMod = null` при WASM-трапе не восстанавливает инстанс из-за кэша ESM-модулей Node.js.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** High — Сброс `wasmMod = null` при WASM-трапе не восстанавливает инстанс из-за кэша ESM-модулей Node.js (`initSync` возвращает прежний `wasm`). Сервер навсегда остаётся сломанным.
- **Статус `review-astra.md`:** 🔴 («Экземпляр действительно повторно используется, однако после реального trap следующий корректный вызов успешно вернул `42`»).
- **Разбор подпунктов:**
  1. Сброс `wasmMod = null` (`server.mjs:346`) + повторный `await import(pathToFileURL(jsPath).href)` (`server.mjs:103`) + `mod.initSync(...)` (`server.mjs:105`) возвращают кэшированный ESM-синглтон и старый `WebAssembly.Instance` (из-за `if (wasm !== undefined) return wasm;` в `docs/public/wasm/aoclang_wasm.js:565`) — **Подтверждено**.
  2. «Сервер навсегда остаётся сломанным» — **Подтверждено с уточнением**:
     - Почему Astra получил `42` после *одного* trap: в WebAssembly сам VM не помечает `WebAssembly.Instance` недействительным после одиночного `unreachable` (и у `aoclang-wasm` нет глобального `RefCell`, удерживаемого между вызовами), поэтому одиночный неглубокий trap оставляет указатель стека `$__stack_pointer` внутри 1 MiB shadow stack.
     - **Однако** при каждом WASM-trap/переполнении стека `$__stack_pointer` не раскручивается и линейная память не освобождается (`panic = "abort"`): серия глубоких trap-вызовов в `server.mjs` исчерпывает shadow stack (`$__stack_pointer` уходит ниже `0`), после чего `server.mjs` **навсегда ломается** (`RuntimeError: memory access out of bounds` даже на `part1:\n    print(42)\n`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/antigravity-plugin/server/src/server.mjs:70-108, 345-346`
  - `docs/public/wasm/aoclang_wasm.js:564-565`
- **Воспроизведение / проверка:**
  1. Прямая проверка `aoclang_wasm.js`: повторный `import()` вернул `mod === mod2` (`true`), `initSync()` вернул `wasmExports === wasmExports2` (`true`).
  2. MCP `server.mjs` (`tools/call run_aoclang`): после 1 трапа `Bytes.as_slice` (`RuntimeError: unreachable`) — `print(42)` ещё возвращает `42` (причина вывода Astra). После 55 вызовов с глубоким типом `List<List<...>>` (глубина 4000) в `server.mjs`:
     - `Trap 1: WASM execution failed: Maximum call stack size exceeded`
     - `Trap 55: WASM execution failed: memory access out of bounds`
     - Последующий `run_aoclang({ code: "part1:\n    print(42)\n" })` -> `ok: false, part1: null, diag: "WASM execution failed: memory access out of bounds"` (сервер навсегда сломан).
- **Первопричина и группа:** Исполнение WASM в основном потоке Node.js с попыткой «сброса» через `wasmMod = null` поверх ESM-кэша и `wasm-bindgen` `initSync` (`RC-AGY-MCP` / одиночный).
- **Приоритет и план исправления (`P1`):**
  Выполнять `lint_program`/`check_program`/`run_program*` в изолированном `worker_threads` `Worker`; при любом JS/WASM trap или таймауте завершать воркер (`worker.terminate()`) и пересоздавать новый (аналогично `docs/src/lib/wasmRunner.ts` и `devtools/src/adapters/wasmWorkerRunner.ts`).

---

### Пункт 73 — **`shellQuote` + `terminal.sendText` полностью ломает `aoclang.runFile` в Windows PowerShell и уязвим к инъекции команд.**
- **Заявлено (`review-neon.md`):** High | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** High — `shellQuote` + `terminal.sendText` полностью ломает `aoclang.runFile` в Windows PowerShell и уязвим к инъекции команд.
- **Статус `review-astra.md`:** 🟡 (+ раздел 7: «выглядит правдоподобно, требуется проверка на Windows»).
- **Разбор подпунктов:**
  1. На `win32` `shellQuote` возвращает `"..."`, поэтому `terminal.sendText('"C:\\...\\aoc.exe" "run" "file.aoc"', true)` в PowerShell (оболочка VS Code по умолчанию на Windows) является строковым литералом без оператора вызова `&` и даёт синтаксическую ошибку — **Подтверждено трассировкой кода и спецификации PowerShell**.
  2. Инъекция/искажение через `$(...)`, `` ` ``, `%VAR%`, `\n` и `\"` в `cmd.exe`/PowerShell (и `\` внутри `'...'` в `fish` на Unix) при отправке строки в интерактивный терминал — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/vscode/extension.js:694-734` (`shellQuote`, `runAocFile`)
  - Сиблинг-тест: `editors/vscode/test-run.cjs:1-12` (проверяет только `doesNotReject` при `save() => false`).
- **Воспроизведение / проверка:** Трассировка `extension.js:695-696, 728-733`: `shellQuote("C:\\a\\aoc.exe")` -> `"\"C:\\a\\aoc.exe\""`; `cmd` -> `"\"C:\\a\\aoc.exe\" \"run\" \"C:\\dir\\main.aoc\""`; `runTerminal.sendText(cmd, true)` отправляет строку без `&` в PowerShell и без защиты от `\n`/`$(...)`/`%VAR%`.
- **Первопричина и группа:** Запуск процесса через сериализацию командной строки в `terminal.sendText` вместо прямой передачи `argv` (одиночный в `editors/vscode/extension.js`).
- **Приоритет и план исправления (`P2`):**
  Заменить `shellQuote` + `terminal.sendText` на `vscode.tasks.executeTask(new vscode.Task({ type: 'aoclang' }, vscode.TaskScope.Workspace, 'Run aoclang', 'aoclang', new vscode.ProcessExecution(cli, args, { cwd })))` (или `createTerminal({ shellPath: cli, shellArgs: args })` с переиспользованием/закрытием), обновив мок в `editors/vscode/test-run.cjs`.

---

### Пункт 74 — `TypeTable::bind` на `Opt` отвергает `Flex::CharLit` для `char?`/`&str?` и пропускает проверку границ целых для `Opt<Var>`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-OPT-COERCE` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/types.rs:535–553` (`TypeTable::bind`).
- **Проверка и воспроизведение:**
  - `c: char? = "a"; s: &str? = "a"` через `aoclangc check` отвергается с ошибками `ожидался тип Opt<Char>, а получен Opt<Str>` и `ожидался тип Opt<&str>, а получен Opt<Str>` (ветка `Opt` переходит сразу на `default_type(CharLit) = Str`).
  - Также при `Opt<Var>` `Flex::IntLit` не попадает в ветку `resolved_inner.is_int()` (`541`) и уходит на строку `550` (`default = Int`) без вызова `check_int_lit_bounds`.
- **Как чинить:** В `TypeTable::bind` при `Type::Opt(inner)` обрабатывать `Flex::CharLit` аналогично строкам `581–587` (для `Char | Str | StrSlice` привязывать к `Opt(resolved_inner)`) и вызывать `check_int_lit_bounds` перед фолбэком на `default`.

---

### Пункт 75 — Follow-set в `pipe_rhs` не содержит `?` и `as`, ломая `x |> (f(it))?` и `x |> (it + 1) as f64`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-PARSER-PIPE` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/parser.rs:3234–3256` (`pipe_rhs`).
- **Проверка и воспроизведение:**
  - `x |> (f(it))? |> (it + 1) as f64` через `aoclangc check` падает с ошибкой `ожидался конец строки, а найден «?»`.
- **Сиблинги:** Помимо `"?"` и `!self.at_as_kw()`, в списке исключений `3236–3255` отсутствуют также операторы сравнения `"==" | "!=" | "<" | "<=" | ">" | ">="` (допустимые в `binary(0)`), из-за чего `x |> (it) == 1` также ломается.
- **Как чинить:** Добавить `"?"`, `"=="`, `"!="`, `"<"`, `"<="`, `">"`, `">="` в исключения пунктуации на `3236` и `&& !self.at_as_kw()`.

---

### Пункт 76 — `at_struct_lit_brace` принимает только `Tok::Ident`, отвергая литералы структур, начинающиеся с Core-ключевого слова (`Event { type: 1 }`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-PARSER-KW` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/parser.rs:3401` (`at_struct_lit_brace`).
- **Проверка и воспроизведение:**
  - `struct Event: type: int; fn main(): e = Event { type: 1 }` в Core-профиле падает с `ожидался конец строки, а найден «{»`.
- **Как чинить:** В `at_struct_lit_brace` разрешить `Tok::Kw(w)` при `crate::lexer::CORE_KEYWORDS.contains(w)` наравне с `Tok::Ident(_)` (как в `field_ident`).

---

### Пункт 77 — Лексер не сверяет пары открывающих/закрывающих скобок, `collect_raw_macro_args` молча глотает файл при непарных скобках до EOF (в `const` без ошибки), а `parse_attrs` игнорирует `[`/`{`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-LEXER-BRACKETS` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/lexer.rs:106, 414, 460–475`, `aoclang-core/src/parser.rs:596–620, 4233–4285`.
- **Проверка и воспроизведение:**
  - `const X = vec!(]\nfn broken_not_parsed(:` через `aoclangc check`: пара `(]` прошла лексер без ошибки (так как `GroupKind::Bracket` не хранит символ скобки), `collect_raw_macro_args` пропустил несовпадающий `]` в ветке `else` (`4280`), поглотил строку 2 до EOF и не выдал ошибки в `collect_raw_macro_args` (ошибка пришла только от незакрытой `(` на строке 2 в лексере; без строки 2 весь остаток файла съедается молча).
  - В `parse_attrs` (`596–620`) счётчик `depth` отслеживает только `(` и `)`, игнорируя `[`/`]` и `{`/`}`.
- **Как чинить:** Хранить открывающую скобку в `GroupKind::Bracket(char)` в `lexer.rs`, возвращать `CompileError` при несовпадении и непустом стеке/`depth` в `collect_raw_macro_args`, и отслеживать все три пары скобок в `parse_attrs`.

---

### Пункт 78 — `load_module_graph_with_overlay` канонизирует `entry_file` через `fs::canonicalize`, а `resolve_local_path` — через `module_path` (который ещё и не сворачивает `..` через несуществующие каталоги), ломая детектор циклов для несохранённых файлов в LSP под симлинками
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-MODULE-PATH` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/module_graph.rs:104, 120, 302–310`.
- **Проверка (точная трассировка `48fbdbd`):**
  - В `load_module_graph_with_overlay` (`104, 120`) для `entry_file` используется `std::fs::canonicalize(entry).unwrap_or_else(|_| entry.to_path_buf())`. Для несуществующего (несохранённого) буфера под симлинком-каталогом `canonicalize` падает и оставляет путь с симлинком.
  - При обратном импорте на тот же файл `resolve_local_path` вызывает `module_path(&cand)` (`302–310`), который рекурсивно канонизирует существующего родителя — пути в `visit_state` расходятся, ломая детектор циклов.
  - Кроме того, при несуществующем каталоге перед `..` (например, `/a/missing/../b`) в `module_path`: `canonicalize` падает, а у `Path::new("/a/missing/..")` вызов `.file_name()` возвращает `None`, поэтому рекурсия обрывается и `..` не сворачивается.
- **Как чинить:** Использовать `module_path(entry)` в `104, 120` и добавить лексическую нормализацию `.` / `..` в `module_path` (до/после канонизации).

---

### Пункт 79 — `HirType::is_scoped_borrow` пропускает `Array`, `Dict`, `Future` и generic-аргументы `Struct`/`Enum`/`ForeignRust`, а проверка `E_SCOPED_BORROW_ESCAPE` не проверяет поля `TopItem::Enum` и `TopItem::Union`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-HIR-SAFETY` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/hir.rs:133–148` (`HirType::is_scoped_borrow`), `1534–1556` (`verify_hir`).
- **Проверка и воспроизведение:**
  - `enum E: A(&str)` и `fn leak_arr(s: &str) -> [&str; 1]: return [s]` через `aoclangc check` проходят с `rc=0` (тогда как `struct Wrap: s: &str` даёт `E_SCOPED_BORROW_ESCAPE`).
  - `HirType::is_scoped_borrow` пропускает `Array`, `Dict`, `Future` и generic-аргументы `Struct`/`Enum`/`ForeignRust`; `verify_hir` (`1534`) проверяет только `TopItem::Struct`, пропуская `TopItem::Enum` и `TopItem::Union`.
- **Как чинить:** Расширить рекурсию `is_scoped_borrow` на `Array`, `Dict`, `Future` и `args` у `Struct`/`Enum`/`ForeignRust`; добавить проверку полей/вариантов `TopItem::Enum` и `TopItem::Union` в `verify_hir`.

---

### Пункт 80 — `estimated_primitive_layout` выдаёт `(8, 8)` для fat pointer `&str` и игнорирует 32-битную ширину указателя для `isize`/`usize`/указателей в `.aocmeta`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-META-LAYOUT` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/meta.rs:504–522` (`estimated_primitive_layout`), вызовы: `infer/mod.rs:3543, 6583, 6591, 6613`.
- **Проверка (точная трассировка `48fbdbd`):**
  - `Type::StrSlice` стоит в одной ветке с `Int | U64 | Float` и возвращает `Some((8, 8))`, хотя `&str` — fat pointer `(2 * ptr, ptr)` (16 байт на 64-bit).
  - `Isize`, `Usize`, `Ptr`, `NonNull` захардкожены как `(8, 8)` без учёта целевого `pointer_width` (32-битные таргеты).
- **Как чинить:** Передавать `pointer_width_bytes: usize` (из `self.opts.target.pointer_width / 8`) в `estimated_primitive_layout`: для `StrSlice` возвращать `(2 * ptr, ptr)`, для `Isize`/`Usize`/`Ptr`/`NonNull` — `(ptr, ptr)`.

---

### Пункт 81 — `directives::prepare` неверно разбирает `extern fn`, VBA `Property`, VBA `Rem`-комментарии и `#define NAME//comment`, молча эскалируя аннотацию функции на весь файл или отклоняя валидный код
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-DIRECTIVES` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/directives.rs:58–85` (`procedure`), `118–122` (`expand`), `264–266` (`#define`), `324–339`.
- **Проверка (точная трассировка `48fbdbd`):**
  1. `procedure` (`66–73`) не распознаёт `extern` (например, `extern "C" fn f()`) и VBA `Property Get/Let/Set`; в `330–333` при `!seen && !declared` это молча выставляет `placement.default = target` на **весь файл** (или даёт ошибку если `seen == true`).
  2. `expand` (`118–122`) проверяет VBA-комментарий `Rem` только как `eq_ignore_ascii_case("rem ")`, пропуская `rem\t...` и голый `rem` в конце строки (а строка `324` не считает `rem` комментарием при отслеживании `pending`).
  3. `#define NAME//comment` (`265`) берёт `body` до удаления комментариев `//` / `'`, поэтому `key` получается `"NAME//comment"` и падает в `valid_name`.
- **Как чинить:** Поддержать `extern ["ABI"]` в `procedure`, VBA `Property` (Get/Let/Set), `is_vba_rem` с любым whitespace/EOL (и в `324`) и отсекать комментарий из `body` до разбора `#define`.

---

### Пункт 82 — Верификатор `E_PINNED_MOVE` пропускает `HirExprKind::Cast` и подвыражения в `Assign.targets`/`AugAssign.target`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-HIR-SAFETY` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/hir.rs:1934–1960` (`check_pinned_expr`, `check_pinned_stmt`).
- **Проверка и воспроизведение:**
  - `@pinned struct P: x: int`; `q = p as P` (`HirExprKind::Cast`) и `arr[do { r = p; 0 }] = 2` (`Assign.targets`) через `aoclangc check` проходят с `rc=0` без `E_PINNED_MOVE`.
  - Сиблинг: в `check_pinned_expr` `HirExprKind::Cast` попадает в `_ => {}` (пропуская проверку и внутреннего выражения, и самого перемещения при приведении типа), а `Assign.targets`/`AugAssign.target` вообще не обходятся.
- **Как чинить:** Добавить `HirExprKind::Cast` в `check_pinned_expr` и обходить `targets`/`target` в `Assign`/`AugAssign` через хелпер `check_pinned_place`.

---

### Пункт 83 — Проверка диапазона в `int_lit_exprs` смотрит на `flex` корня union-find вместо собственных `(neg, mag)` каждого литерала (игнорируя `extra_lits`), пропуская переполненные `i64`-литералы в `rustc`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-INT-BOUNDS` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:5936–5946`.
- **Проверка и воспроизведение:**
  - `a = 1; b = 999999999999999999999999; a = b; print(a)` через `aoclangc run` проходит `infer` и падает на этапе `rustc`: `literal out of range for i64`!
  - Причина: `int_lit_exprs` проверяет `self.table.flex_of(&lit_ty)`, возвращающий `flex` корня union-find (`a`, т.е. `1`), игнорируя `extra_lits` / собственные `(neg, mag)` литерала `b`.
- **Как чинить:** Хранить `(neg, mag)` каждого литерала в `int_lit_exprs` (или проверять ещё и `extra_lits` корня, сопоставляя с конкретным узлом).

---

### Пункт 84 — Пункт 84
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-GENERIC-IMPL` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:7919` (`TypedAssign`), сиблинг `9541` (`Cast`).
- **Проверка и воспроизведение:**
  - `fn id<T>(x: T) -> T: y: T = x; return y as T` через `aoclangc check` выдаёт две ошибки: `неизвестный тип «T»` на строках 2 и 3.
- **Как чинить:** Собирать карту `scope_generics_map(scope)` из `impl_method_generics` и `fn_sigs` и передавать её в `resolve_type_expr` в обоих местах.

---

### Пункт 85 — `try_expr` (`?`) не снимает `nonnull` (как это делают `!`, `??`, `if v = x`), ложно отвергая `x?` на проверенных `Opt<T>` и преждевременно фиксируя `Type::Var` в `Result`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-OPT-FLOW` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:9838–9841` (`try_expr`).
- **Проверка и воспроизведение:**
  - `fn f(x: int?) -> int?: if x != null: return x?` через `aoclangc check` падает с `оператор «?» применяется к Result<T, E> или Opt<T>, а получено целое число`.
  - Сиблинги `unwrap_expr` (`9982`), `coalesce_expr` (`10050`) и `unwrap_cond_let` (`8443`) временно удаляют имя `n` из `nonnull`, а `try_expr` — нет (и при неизвестном типе он преждевременно связывает `Type::Var` с `Result`).
- **Как чинить:** Применять тот же приём клонирования `state` со снятием `n` из `nonnull`, что и в `unwrap_expr`/`coalesce_expr`.

---

### Пункт 86 — `has_explicit_sig` пусто-истинна на пустом `FnSig::default()` для неаннотированных приватных `impl`-методов, скрывая диагностику неразрешённых типов и утекая `Type::Var` как `()`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-GENERIC-IMPL` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:6180–6186`.
- **Проверка и воспроизведение:**
  - Невызванный приватный `impl`-метод без аннотаций `fn unannotated(self, x): return 1` через `aoclangc emit` проходит без ошибки и генерирует `fn __impl_0_unannotated(v_self: &S, v_x: &()) -> i64` (утечка невыведенного `Type::Var` как `()`).
  - Причина: для приватного `impl`-метода без аннотаций `fn_sigs` может содержать пустой `FnSig::default()` (с `params.is_empty()`), на котором `.iter().all(...)` пусто-истинно.
- **Как чинить:** В `has_explicit_sig` требовать `s.sig.params.len() == params.len()`.

---

### Пункт 87 — Операторы сдвига `<<`, `>>` на 1-м проходе преждевременно фиксируют свободные `Type::Var` к `Int`/`right_kind`, ломая полиморфные хелперы для sized-int и `Bits`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-SHIFT-INFER` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/mod.rs:10207–10216`.
- **Проверка и воспроизведение:**
  - `fn sh(x, n): return x << n; a: u32 = 1; b: u32 = 2; print(sh(a, b))` через `aoclangc check` падает с ««n» (строка 1) — целое число, а «b» (строка 5) — u32» и ««x» (строка 1) — целое число, а «a» (строка 4) — u32».
  - На 1-м проходе (`previous.is_none()`) свободные `Type::Var` полиморфного хелпера преждевременно привязываются к `Type::Int` (и `lhs` привязывается к типу сдвига `rhs`, хотя тип сдвига может отличаться по ширине/знаковости).
- **Как чинить:** Откладывать фиксацию свободных `Type::Var` в сдвигах на 1-м проходе (`self.silent()`) и не унифицировать `lhs` с `right_kind`.

---

### Пункт 88 — Пункт 88
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-TYPED-ASSIGN-WALK` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/params.rs:1036`, `aoclang-core/src/codegen/data.rs:2417`, сиблинг `aoclang-core/src/codegen/mod.rs:1264` (`lambda_mutates_var::hits_target`).
- **Проверка и воспроизведение:**
  - `x: int = 1; f = () => do { x: int = 2; x }; print(f(), x)` через `aoclangc run` падает в `rustc`: `cannot assign to «x», as it is a captured variable in a Fn closure` (`expects Fn instead of FnMut`).
- **Уточнение по `params.rs:518`:** В `walk_statements_scoped` (`518`) у `TypedAssign` нет подвыражения-цели (имя хранится в строке `name`), поэтому ошибка в `params.rs` находится в `walk_targets` (`1036`), в `codegen/data.rs:2417` (`collect_free_captures_stmts_full`) и в пропущенном в списке Neon `codegen/mod.rs:1264` (`hits_target` внутри `lambda_mutates_var`)!
- **Как чинить:** Обрабатывать `StmtKind::TypedAssign { is_let: false, name, .. }` во всех трёх обходах мутации/захвата (`params.rs:1036`, `codegen/data.rs:2417`, `codegen/mod.rs:1264`).

---

### Пункт 89 — `stmts_first_transitive_taint` и обходы `Do`/`Unsafe`/`Async`-блоков игнорируют `TypedAssign.name` и `TypedAssign.ty`, пропуская секретные имена и `@server_only`-типы в клиентских телах
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WT-COVERAGE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/web_taint.rs:540, 812, 950`, `ast.rs:323`.
- **Подпункты:**
  1. `stmts_first_transitive_taint` (строка 812) игнорирует `TypedAssign.name` и `TypedAssign.ty` (`stmts_direct_taint_reason` на строке 540 также игнорирует `ty`) — **Подтверждено** (`89a_typed_assign`: `db_password: str = "abc"` в `fn main()` проходит `check_cross_boundary_leaks` с 0 ошибок).
  2. `DoBlock`/`UnsafeBlock`/`AsyncBlock` обходятся через `stmt.for_each_expr`, пропуская `TypedAssign.name`/`ty` внутри блоков — **Подтверждено** (`89b_do_typed_assign`: `do { db_password: str = "abc"; 1 }` проходит с 0 ошибок). *(Уточнение: `StmtKind::Unsafe` на строке 950 уже рекурсирует в `stmts_first_transitive_taint`.)*
- **Валидация фикса:** Фикс в `review-neon.md` корректен.

---

### Пункт 90 — `compute_server_only` передаёт пустой `root_local_imports` и не включает `server_only_local_mods`, групповые Rust-импорты (`rust::std::{fs}`) и FFI-импорты, записывая ложный `effects.server_only = false` в `.aocmeta`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-WT-COVERAGE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/web_taint.rs:1049-1114` (`compute_server_only`).
- **Подпункты:**
  1. Пустой `&HashMap::new()` для `root_local_imports` (строка 1085) и отсутствие проверки `server_only_local_mods` (строки 1107–1114) — **Подтверждено** по коду.
  2. Пропуск групповых Rust-импортов `use rust::std::{fs}` (`90a_grouped_rust_meta`: `server_only: false`) — **Подтверждено**.
  3. Пропуск FFI-импортов `use c::stdio` (`90b_c_ffi_meta`: `server_only: false`) — **Подтверждено**.
  4. Пропуск серверных импортов в локальных подмодулях `modules` (`90c_submod_rust_meta`: `server_only: false`) — **Подтверждено**.
- **Валидация фикса:** Передавать `root_local_imports`, учитывать `server_only_local_mods` и агрегировать серверные импорты (`rust::` с `ImportSpec::Items` и `c::`/`cpp::`) как по корню, так и по всем `modules`.

---

### Пункт 91 — `ExprKind::Method` пропускает проверки `@isr` (`uses_alloc`/`uses_fpu`) и isolated-FPU, оба `Call`/`Method` пропускают `caller_irql >= 2` для транзитивно блокирующих вызовов, а `TopItem::Impl` не валидирует `@irql(...)`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-DRV-FLOW` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/infer/driver.rs:340, 1480, 1558-1581`.
- **Подпункты:**
  1. `ExprKind::Method` пропускает проверки `@isr` (`uses_alloc`/`uses_fpu`) и `call_targets_isolated_fpu` — **Подтверждено** (`91a2_method_isr`: 0 ошибок).
  2. `Call` (1480) и `Method` (1572) пропускают `caller_irql >= 2` для транзитивно блокирующих вызовов — **Подтверждено** (`91b_irql2_transitive_block`: 0 ошибок).
  3. `TopItem::Impl` не валидирует `@irql(...)` в `collect_fn_metas` — **Подтверждено** (`91c_impl_bad_irql`: `@irql(BOGUS)` даёт 0 ошибок).
- **Валидация фикса:** Фикс в `review-neon.md` корректен.

---

### Пункт 92 — Затенённые `Set<T>`-ограничения (`filter`/`partition` без `Ord`), недостающие bounds (`Dict.update`, `Set.join`, `AugAssign` над `Set`, `Ptr`/`NonNull` `.as_ref`/`.as_mut`) и лишний `Ord` на `fixpoint`/`cycle` (отвергает `f64`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-BOUNDS-INFER` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/bounds.rs:928–937, 1051–1096`.
- **Разбор подпунктов:**
  1. **Затенённые ветки `Set.filter`/`partition` (`1051–1057`) — ПОДТВЕРЖДЕНО:** `fn f_set<T>(s: Set<T>) -> Set<T>: return s.filter(x => true)` через `aoclangc run` падает в `rustc`: `the trait bound T: Ord is not satisfied` (ветка `Type::List(elem) | Type::Set(elem)` перехватывает их до `Type::Set(elem), _` на `1058`!).
  2. **`Dict.update` (`1067–1089`) — ПОДТВЕРЖДЕНО:** `fn upd<K, V>(d: Dict<K, V>, o: Dict<K, V>): d.update(o)` через `aoclangc run` падает в `rustc`: `K: Clone` and `V: Clone` not satisfied.
  3. **`fixpoint` vs `cycle` (`928–936`) — ПОДТВЕРЖДЕНО:** `fn fp<T>(x: T) -> T: return fixpoint(x, y => y)[0]` при вызове `fp(1.0)` падает с `тип дробное число не удовлетворяет ограничению «Ord»`.
  4. **`Ptr`/`NonNull` `.as_ref`/`.as_mut` (`1097`) — ПОДТВЕРЖДЕНО по коду:** `codegen/data.rs:3679, 3683, 3686` вызывает `.cloned()`/`.clone()`, а в `bounds.rs` нет `Clone` для `inner`.
  5. **`Set.join` (`1045`) — ПОДТВЕРЖДЕНО ЧАСТИЧНО (уточнение):** `Set.join` уже требует `Show` (`1045`), но `BTreeSet` в `collect_method_bounds` требует `Ord` для большинства операций над `Set`; если тип `Set<T>` уже передан, для `join` достаточно `Show` (в `rustc` `join_any` использует `&BTreeSet<T>` без `T: Ord`).
  6. **`AugAssign` над `Set` — ОТКЛОНЕНО / Н/П:** в парсере (`parser.rs:2745`) существуют только `+=, -=, *=, /=, %=`, и ни один из них не определён для `Set` (`infer/dataset.rs:93`), поэтому `AugAssign` над `Set` не существует в языке.
- **Как чинить:** Вынести `Type::Set` из `1052` (или добавлять `Ord` к `Set` при `filter`/`partition`/`copy`/`clone`), добавить `"update"` в `Dict` для `Clone` на `K`/`V`, добавить `Clone` на `inner` для `Ptr.as_ref`/`NonNull.as_ref|as_mut`, разделить `fixpoint` (`PartialEq + Clone`) и `cycle` (`Ord + AocCmp + Clone`).

---

### Пункт 93 — `solve` и `extrapolate` принимают произвольные sized-числа в `infer`, тогда как кодогенерация вызывает только `i64`/`f64`-хелперы → ошибка `rustc`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-NUM-PARITY` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/collections.rs:5736–5768`, `aoclang-core/src/codegen/data.rs:4770–4781`.
- **Проверка и воспроизведение:**
  - `solve` и `extrapolate` на `List<i32>` проходят `infer` (через `numeric_element`) и падают в `rustc`: `expected &[Vec<i64>], found &Vec<Vec<i32>>`.
- **Как чинить:** Либо ограничить `solve`/`extrapolate` в `infer` до `Int | Float`, либо приводить элементы/матрицы через `as i64`/`as f64` в `codegen/data.rs`.

---

### Пункт 94 — `period_len`/`period`/`rotate_to`, `rle`, `fixpoint` и маски `==`/`!=` добавляют `cmp_sites` (`AocCmp`) вместо `eq_sites` (`PartialEq`), ложно отвергая `PartialEq`-структуры
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-EQ-VS-CMP` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/collections.rs:4625, 4665, 4760` (функции `period_len`, `period`, `rotate_to`), `3716, 5629` (`rle` метод и функция), `5716` (`fixpoint`), `aoclang-core/src/infer/dataset.rs:126, 137, 142` (`dataset_compare`).
- **Проверка и воспроизведение:**
  - На структуре `@derive(PartialEq) struct W: v: serde_json::Value` (реализует `PartialEq`, но не `Ord`/`AocCmp`) через `aoclangc check`:
    - `w == w` — **проходит** (`eq_sites`).
    - `xs == xs` (`dataset_compare`), `period_len(xs)`, `period(xs)`, `rotate_to(xs, w)`, `xs.rle()`, `rle(xs)`, `fixpoint(w, x => x)` — **все 7 падают** с «значения типа структура #0 нельзя упорядочивать и сортировать».
  - *Уточнение:* методы `xs.period_len()` (`3477`), `xs.period()` (`3485`) и `xs.rotate_to()` (`3452`) уже используют `eq_sites`. Astra проверяла обычную структуру без `ForeignRust`-полей, которая автовыводит `AocCmp`.
- **Как чинить:** Перевести `rle` (метод и функцию), `fixpoint`, встроенные `period_len`/`period`/`rotate_to`/`roll_to` на `eq_sites`; в `dataset_compare` передавать `op: CmpOp` и для `Eq`/`Ne` использовать `eq_sites`, а для `<`/`<=`/`>`/`>=` — `ord_sites` (вместо `cmp_sites`).

---

### Пункт 95 — `infer/geom.rs` принимает произвольные sized-числа (`i32`/`u32`/`f32`), а `codegen/geom.rs` поддерживает только `i64`/`f64` → некомпилируемый Rust
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-NUM-PARITY` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/geom.rs:61, 146, ...`, `aoclang-core/src/codegen/geom.rs:6–62`.
- **Проверка и воспроизведение:**
  - `dot((1 as i32, 2 as i32), (3 as i32, 4 as i32))` проходит `infer` и падает в `rustc`: `expected (i64, i64), found (i32, i32)`.
- **Как чинить:** Ограничить координаты в `infer/geom.rs` до `Int | Float` (как заявлено в комментарии к модулю) либо приводить все числовые координаты в `codegen/geom.rs` к `i64`/`f64`.

---

### Пункт 96 — `check_intersect_pair` жадно унифицирует `(AABox(2), Var)` с `AABox(2)`, ломая полиморфные вызовы `Rect.intersect(x)` с `Segment`/`Ray`/`Line`/`Circle`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-GEOM-INFER` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/geom.rs:726–729` (`check_intersect_pair`).
- **Проверка и воспроизведение:**
  - `r = Rect((0, 0), (5, 5)); fn inter(x): return r.intersect(x); inter(Segment((0, 0), (5, 5)))` через `aoclangc check` падает: `«x» (строка 3) — прямоугольник, а «s» (строка 6) — отрезок`.
- **Как чинить:** Жадно унифицировать `(AABox(d), Var)` с `AABox(d)` только при `*d == 3`, а 2D-случай откладывать через `self.silent()`.

---

### Пункт 97 — `dataset_compare` затеняет исходные типы результатом `resolved_fresh` до унификации с элементом списка, ломая приведение flex-литералов (`[1.5, 2.5] > 2`, `"ab".chars() == "a"`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-DATASET-CMP` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/dataset.rs:116–147`.
- **Проверка и воспроизведение:**
  - `[1.5, 2.5] > 2` и `"ab".chars() == "a"` через `aoclangc check` падают с `несовместимые типы: Float и Int` и `несовместимые типы: Char и Str` (в отличие от `[1.5, 2.5] + 2` в `dataset_binary`, `dataset_compare` перезаписывает `left`/`right` результатом `resolved_fresh` до унификации с элементом).
- **Как чинить:** Сохранять исходные `raw_left`/`raw_right` и унифицировать элемент списка с ними (аналогично `dataset_binary`).

---

### Пункт 98 — `StrSlice.as_str()` на нелитеральном `&str` генерирует нестабильный `(&str).as_str()` (`rustc E0658`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-STD-COMPAT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:6810-6818`.
- **Подпункты:**
  1. `StrSlice.as_str()` на нелитеральном `&str` генерирует нестабильный `(&str).as_str()` — **Подтверждено** (`98b2_strslice_as_str`: `rustc E0658: use of unstable library feature str_as_str`).
- **Валидация фикса:** При `Type::StrSlice` возвращать `r` напрямую.

---

### Пункт 99 — `tap(val, cb)` оборачивает временное значение в `Code::owned` вместо `Val::Place`, перемещая не-`Copy` значение в `Some(tmp)` до возврата `tmp` (`rustc E0382`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-MOVE-OPT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:8185-8204` (`tap`).
- **Подпункты:**
  1. `Code::owned(tmp.clone(), ...)` при `effective_ty != val_param_ty` перемещает не-`Copy` `tmp` в `Some(tmp)` до возврата `tmp` — **Подтверждено** (`cgF_99`: `rustc E0382: use of moved value`).
- **Валидация фикса:** Передавать `Val::Place(tmp.clone())` в `self.stored`.

---

### Пункт 100 — Отсутствие `self.stored(...)` для optional-приведения ломает `rustc E0308` на `Result<T?, E>.unwrap_or`, записи `T` в `[T?; N]`/`&mut [T?]` и операциях с `Dict<K?, V>` по ключу `K`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-MOVE-OPT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/data.rs:3622-3624` (`Result.unwrap_or`), `codegen/mod.rs:5842-5846` (`store_index`).
- **Подпункты:**
  1. `Result<T?, E>.unwrap_or(d)` (`data.rs:3623`) пропускает `self.stored` — **Подтверждено** (`100b_opt_coerce`: `rustc E0308: expected Option<i64>, found i64`).
  2. Запись `T` в `[T?; N]` / `&mut [T?]` (`mod.rs:5842-5846`) пропускает `self.stored` — **Подтверждено** (`cgH_100`: `rustc E0308: expected Option<i64>, found i64`).
  3. Операции с `Dict<K?, V>` по ключу `K` — **Не воспроизводится через фронтенд** (`infer` запрещает `Opt` в качестве ключа `Dict`), однако защитное применение `self.stored` для ключей `Dict` в `store_index`/`dict_at` разумно.
- **Валидация фикса:** Применить `self.stored` в `data.rs:3623` и `mod.rs:5842-5846` (включая `Array`/`Slice` и защитно для ключей `Dict`).

---

### Пункт 101 — `len(s)` для `Type::StrSlice` возвращает число байт UTF-8 (`.len()`) вместо числа символов (`.chars().count()`), расходясь с `len(Str)` и WASM на не-ASCII тексте
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-STRSLICE-LEN` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/data.rs:3834-3840`.
- **Подпункты:**
  1. `len(s)` для `Type::StrSlice` возвращает число байт UTF-8 (`.len()`) вместо `.chars().count()` — **Подтверждено** (`101_len_strslice`: `len("ж")` на `&str` печатает `2` вместо `1`).
- **Валидация фикса:** Заменить `Type::Str =>` на `Type::Str | Type::StrSlice =>`.

---

### Пункт 102 — `TopItem::Enum` не получает `#[serde(with = "...")]` при `json_i64 = "string"`, `web.rs` не распознаёт `Option<i64>`/`Opt<i64>`, а optional `serde(with)`-поля не получают `#[serde(default)]`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-WEB-SERDE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:4024-4032, 4238-4263`, `codegen/web.rs:37-77`.
- **Подпункты:**
  1. `TopItem::Enum` не получает `#[serde(with = "...")]` при `json_i64 = "string"` — **Подтверждено** (`102_enum_serde`).
  2. `web.rs` не распознаёт `Option<i64>`/`Opt<i64>` — **Подтверждено частично**: `int?`/`i64?`/`u64?` (`TypeExpr::Opt`) уже распознаются на `web.rs:57` (`102b`: `a: int?` получил атрибут), но `Option<i64>`/`Opt<i64>` (`TypeExpr::Named` с `args.len() == 1`) пропускаются из-за `if args.is_empty()` на `web.rs:42` (`102b`: `b: Opt<int>` остался без атрибута).
  3. Optional `serde(with)`-поля не получают `#[serde(default)]` — **Подтверждено** (`102b`).
- **Валидация фикса:** Поддержать `TypeExpr::Named` для `Option`/`Opt` в `web.rs:42`, генерировать `#[serde(default, with = "...")]` для optional-полей и применять `field_serde_with_attr` в `TopItem::Enum`.

---

### Пункт 103 — Незамороженные выражения с отложенными эффектами вычисляются несколько раз (или 0 раз) в `len(Grid)`, `!alloc` `divmod` и `min`/`max(list/set, scalar)`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-DEFERRED-EFFECT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `codegen/data.rs:3835` (`len(Grid)`), `4424-4433` (`!alloc divmod`), `codegen/mod.rs:8461-8490` (`min`/`max(list/set, scalar)`).
- **Подпункты:**
  1. `len(Grid)` с `deferred_effect = true` подставляет `codes[0].place()` дважды — **Подтверждено** (`103a_len_grid`: `make_grid()` вызван **2 раза**).
  2. `!alloc divmod` с `deferred_effect = true` подставляет `value(0)`/`value(1)` дважды — **Подтверждено** (`103b_divmod_noalloc`: два вызова `bump(2i64)` в сгенерированном Rust).
  3. `min`/`max(list/set, scalar)` с `deferred_effect = true` подставляет `scalar.value()` внутрь замыкания `.map(...)` — **Подтверждено** (`103c_min_list_scalar`: **3 вызова** `bump()` для списка из 3 элементов и **0 вызовов** для `[]`).
  - Причина расхождения с Astra: Astra проверяла вызовы без `deferred_effect`, которые кладётся в `Code.pre`, а не `Code.val`.
- **Валидация фикса:** Связывать аргумент во временную переменную до повторного использования/замыкания во всех трёх местах.

---

### Пункт 104 — `Pow` (`**`) для sized-int приводит показатель через `as u32`, молча оборачивая отрицательные и `> u32::MAX` степени (расхождение с `ipow` и WASM)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-POW-CAST` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:10365-10382`.
- **Подпункты:**
  1. `Pow` (`**`) для sized-int приводит показатель через `as u32`, оборачивая отрицательные и `> u32::MAX` степени — **Подтверждено** (`104_sized_pow`: `(2 as i32) ** (-1 as i32)` при `wrapping` возвращает `0`).
- **Валидация фикса:** Перевести на `u32::try_from` с соблюдением `RuntimePolicy` (по аналогии с `ipow_policy` и `sized_int_shift_expr`).

---

### Пункт 105 — `default_value_rec` для `union` расходится с `TopItem::Union` в обёртке `ManuallyDrop` (`E0308`), а `is_copy_val` игнорирует generic-аргументы структур/enum (`E0507`/`E0277`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-CG-UNION-COPY` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:1881-1891` (`is_copy_val`), `2089` (`default_value_rec`), `4071, 4094` (`TopItem::Union`).
- **Подпункты:**
  1. `default_value_rec` использует `is_copy_val`, а `TopItem::Union`/`StructLit`/`assign_to`/`attr` используют `is_copy` — **Подтверждено** (`105_union_copy_struct`: `rustc E0308: expected ManuallyDrop<P>, found P`).
  2. `is_copy_val` игнорирует generic-аргументы структур/enum с `@derive(Copy)` — **Подтверждено** (`105b_generic_copy_arr`, `105c_struct_arr_copy`: `the trait bound String: Copy is not satisfied`).
- **Валидация фикса:** Использовать единый `self.is_copy_val` с проверкой `args.iter().all(|a| self.is_copy_val(a))` и `subst_generic_type` для полей.

---

### Пункт 106 — `emit_imported_module` пропускает `use {trait} as _;` для импортов `rust::`-трейтов в подмодулях (`E0599`) и `Box`/`BTreeMap`/`BTreeSet` в `NoStd`+`alloc` прелюде подмодулей
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-SUBMOD-PRELUDE` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:3792-3806, 3930-3940`.
- **Подпункты:**
  1. `emit_imported_module` пропускает `use {trait} as _;` для импортов `rust::`-трейтов — **Подтверждено** (`106b_submod_rust_trait`).
  2. Прелюд `NoStd + alloc` в подмодулях пропускает `Box`, `BTreeMap`, `BTreeSet` — **Подтверждено** (`106a_nostd_submod_dict`).
- **Валидация фикса:** Вынести генерацию trait-импортов и `alloc`-прелюда в общие хелперы.

---

### Пункт 107 — `method()` (и `collection_builtin` на строке 3760) отключает `snapshot` для всех значений `Type::Func`, вызывая `rustc E0502` на `xs.insert(0, xs[0])`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-BORROW-SNAPSHOT` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/data.rs:2772, 3760`.
- **Подпункты:**
  1. `!matches!(code.ty, Type::Func { .. })` отключает `snapshot` для `xs[0]` в `xs.insert(0, xs[0])` — **Подтверждено** (`107b_func_list_insert`: `rustc E0502: cannot borrow «xs» as immutable because it is also borrowed as mutable`).
- **Валидация фикса:** Пропускать `snapshot` только для inline не-stored лямбд (`ExprKind::Lambda` вне `stored_lambdas`).

---

### Пункт 108 — `with_loop_strings` вставляет объявления кэшей в `self.out` через `insert_str` без сдвига `self.rs_line` и уже записанных `.aocmap` spans/symbols, ломая sourcemaps
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-CG-AOCMAP` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:5025-5033`.
- **Подпункты:**
  1. `with_loop_strings` вставляет объявления через `self.out.insert_str(start, &declarations)` без сдвига `self.rs_line` и уже записанных `.aocmap` spans/symbols — **Подтверждено** (`cgG_108`: смещённые байтовые диапазоны и отставание `rs_line` в `main.aocmap`).
- **Валидация фикса:** Сдвигать `self.rs_line`, `spans` и `symbols` (с `rs_start >= start`) на число вставленных строк и `declarations.len()`.

---

### Пункт 109 — Пункт 109
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — безусловный `AtomicU64` в `aoclang-rt-alloc/src/lib.rs:29` и `aoclang-rt-std/src/vis.rs` ломает сборку на поддерживаемых 32-битных таргетах без 64-битных атомиков (`thumbv7em-*`, `riscv32imac-*`, `arm-linux-androideabi`).
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:**
  1. `aoclang-rt-alloc/src/lib.rs:22, 29` (`AtomicU64`): **Confirmed**.
  2. `aoclang-rt-std/src/vis.rs:11, 103` (`AtomicU64`): **Confirmed**.
  3. **Доп. сиблинг:** `aoclang-aoc/src/input.rs:283-284` (`publish_input`: `AtomicU64`), ломающий `arm-linux-androideabi`.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-alloc/src/lib.rs:22,29-38`; `aoclang-rt-std/src/vis.rs:11,103-113`; сиблинг `aoclang-aoc/src/input.rs:283-286`.
- **Воспроизведение и результат:**
  - `rustc --print cfg --target` для `thumbv7em-none-eabi`, `thumbv7em-none-eabihf`, `riscv32imac-unknown-none-elf`, `arm-linux-androideabi`: все 4 имеют `target_pointer_width="32"` и `target_has_atomic="8","16","32","ptr"` (без `"64"`), где `AtomicU64` отсутствует в `core::sync::atomic`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-32BIT-ATOMICS`. Приоритет: **P2**.
- **План исправления:** Заменить `AtomicU64` на `AtomicUsize` в `aoclang-rt-alloc/src/lib.rs:29` (зажимая `set_max_single_alloc_bytes` через `usize::try_from(bytes).unwrap_or(usize::MAX)`) и в `aoclang-aoc/src/input.rs:283`; в `aoclang-rt-std/src/vis.rs:103` заменить на `AtomicU32` с насыщающим `fetch_update`.

---

### Пункт 110 — Пункт 110
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — рассинхрон `MIN.rem_trunc(-1)`: `$try_rem_trunc` в `aoclang-rt-core` падает с ошибкой переполнения, а `aoclang-wasm` и `$try_imod` возвращают `0`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** `aoclang-rt-core/src/lib.rs:191-197` падает на `MIN.rem_trunc(-1)` для `i8..i128, isize`, тогда как `aoclang-wasm/src/stdlib.rs:69, 183` и `$try_imod` (`aoclang-rt-core/src/lib.rs:170`) возвращают `0`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-core/src/lib.rs:191-197`; `aoclang-wasm/src/stdlib.rs:65-73, 177-196`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `try_rem_trunc_i64(MIN, -1) = Err(...)`, `try_rem_trunc_i8(MIN, -1) = Err(...)`, `try_imod_i64(MIN, -1) = Ok(0)`.
  - E2E Core `.aoc` (`proj110`): `./target/debug/aoclangc run` → `panicked at aoclang-rt-core/src/lib.rs:109:13: aoclang, строка 4: переполнение при делении`, `exit=101`.
  - WASM (`probe_wasm.mjs`, `core`): `a.rem_trunc(-1)` для `i64::MIN` и `i8::MIN` → `output: "0\n"`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-RT-POLICY`. Приоритет: **P1**.
- **План исправления:** В `aoclang-rt-core/src/lib.rs:195` (`$try_rem_trunc`) добавить `if b == -1 { return Ok(0); }` до `a.checked_rem(b)` (для всех 6 знаковых типов).

---

### Пункт 111 — `trap_abort()` на non-wasm32 вызывает раскручивающий `panic!` вместо немедленного abort, нарушая контракт `RuntimePolicy::TrapAbort` при `panic = "unwind"`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `trap_abort()` на non-wasm32 вызывает раскручивающий `panic!` вместо немедленного abort, нарушая контракт `RuntimePolicy::TrapAbort` при `panic = "unwind"`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** `aoclang-rt-core/src/lib.rs:97-100` вызывает обычный `panic!`, перехватываемый `catch_unwind`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-core/src/lib.rs:92-101`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate --test-trap-abort`): `catch_unwind(|| aoclang_rt_core::trap_abort())` → `#111 trap_abort caught by catch_unwind? is_err=true`, `exit=0`.
  - Валидация фикса (`--test-extern-c-abort`): `extern "C" fn __abort_trap() -> ! { panic!(...) }` внутри `catch_unwind` → `thread caused non-unwinding panic. aborting. exit=134`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-RT-POLICY`. Приоритет: **P1**.
- **План исправления:** В `aoclang-rt-core/src/lib.rs:97-100` выполнять `panic!("aoclang runtime trap")` внутри `extern "C" fn __aoc_trap_abort() -> !`.

---

### Пункт 112 — `fail_core` и `fail_alloc` сворачивают `RuntimePolicy::Exit101` в `panic!`, обходя `RuntimeSink`, `vis::flush()` и `exit(101)` в `Profile::Core`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `fail_core` и `fail_alloc` сворачивают `RuntimePolicy::Exit101` в `panic!`, обходя `RuntimeSink`, `vis::flush()` и `exit(101)` в `Profile::Core`.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** `fail_core` (`aoclang-rt-core/src/lib.rs:108`) и `fail_alloc` (`aoclang-rt-alloc/src/rt.rs:68`) при `RuntimePolicy::Exit101` вызывают `panic!`, минуя `RuntimeSink`, `vis::flush()` и `std::process::exit(101)`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-core/src/lib.rs:105-112`; `aoclang-rt-alloc/src/rt.rs:61-69`; вызовы в `aoclang-core/src/codegen/mod.rs:1735-1845`.
- **Воспроизведение и результат:**
  - E2E Core + `panic = "exit101"` (`proj112` vs `proj112_fail`):
    - `fail("boom")` (`aoclang_rt_std::fail_kind_policy`) → `aoc! core, строка 6: boom`, `exit=101` через `process::exit(101)` и `RuntimeSink`.
    - `xs[10]` (`aoclang_rt_alloc::rt::at_policy` → `fail_alloc` → `fail_core`) → сырая паника `panicked at aoclang-rt-core/src/lib.rs:109:13: aoclang, строка 7: индекс 10 вне списка длины 2` с `RUST_BACKTRACE`, минуя `RuntimeSink` (и в библиотеках/дочерних потоках без `__AocVisFlush` в `main` — минуя `vis::flush()`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-RT-POLICY`. Приоритет: **P2**.
- **План исправления:** Добавить в `aoclang-rt-core/src/lib.rs` `#![no_std]` атомарный хук (`AtomicPtr<()>`) для `fail_core` при `Exit101` (и `TrapAbort`), регистрируемый `aoclang-rt-std` (`init_core_runtime()`) в `Profile::Core` `main()`, `emit_test` и `set_sink`.

---

### Пункт 113 — Пункт 113
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — реентеральное клонирование `LocalFunc0..12` и `Func0..12` паникует сырым `BorrowError` в `RefCell::clone`/`borrow()`, обходя `on_reentrant` и `RuntimePolicy`.
- **Статус `review-astra.md`:** `🟠`
- **Разбор подпунктов:**
  1. `aoclang-aoc/src/rt.rs:434` (`Func0..12::clone` вызывает `self.0.borrow().clone_box()`): **Confirmed**.
  2. `aoclang-rt-alloc/src/lib.rs:424` (`LocalFunc0..12::new_value_mut_with` захватывает `RefCell<F>`, `Clone` которого вызывает `RefCell::borrow()`): **Confirmed**.
  3. Достижимость из чистого `.aoc`: `aoclang-core` уже не эмитит `Func0..12` и запрещает циклические типы замыканий, поэтому дефект проявляется через публичный Rust API / FFI-интеграцию (`aoclang-rt-alloc` / `aoclang-aoc::rt`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-alloc/src/lib.rs:420-431`; `aoclang-aoc/src/rt.rs:432-436`; `aoclang-core/src/codegen/data.rs:1823, 1830`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`, клонирование того же экземпляра `Rc<Func1>` / `Rc<LocalFunc1>` внутри `call()`):
    - `aoc::Func1` → `panicked at aoclang-aoc/src/rt.rs:459:1: RefCell already mutably borrowed`.
    - `LocalFunc1::new_value_mut_with` → `RefCell already mutably borrowed` (коллбэк `on_reentrant` не вызван!).
- **Первопричина / группа / сиблинги / приоритет:** `RC-RT-POLICY`. Приоритет: **P3**.
- **План исправления:** В `aoclang-aoc/src/rt.rs:434` использовать `self.0.try_borrow()` с `fail_kind(RuntimeErrorKind::ReentrantBorrow, ...)`. В `aoclang-rt-alloc/src/lib.rs:424` обернуть `RefCell<F>` в структуру с ручным `impl<F: Clone> Clone`, вызывающим `try_borrow()` и `on_reentrant(line)` при ошибке (уточнение к неполному совету `review-neon.md`, т.к. авто-`Clone` замыкания вызывает `RefCell::clone` напрямую).

---

### Пункт 114 — `try_windows`, `join_chars` и `join_any` выполняют квадратичные аллокации в обход `max_single_alloc_bytes`, а `join_chars` паникует с `capacity overflow` при `cap > isize::MAX`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `try_windows`, `join_chars` и `join_any` выполняют квадратичные аллокации в обход `max_single_alloc_bytes`, а `join_chars` паникует с `capacity overflow` при `cap > isize::MAX`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** Все три функции в `aoclang-rt-alloc/src/seq.rs:1029, 1914, 1931` обходят `try_check_alloc` / `max_single_alloc_bytes()`, а `join_chars` вызывает `String::with_capacity(cap)` напрямую: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-alloc/src/seq.rs:1017-1030, 1914-1943`; вызовы в `aoclang-core/src/codegen/data.rs:2871, 2874, 3245-3246, 3504-3506`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`, `set_max_single_alloc_bytes(128)`): `join_chars` выделил `502` байта, `join_any` выделил `502` байта, `try_windows(&[1; 100], 50)` выделил `2550` элементов без ошибки.
- **Первопричина / группа / сиблинги / приоритет:** `RC-ALLOC-GUARD`. Приоритет: **P2**.
- **План исправления:** В `try_windows` проверять `n_win * size` + `n_win * size_of::<Vec<T>>()` через `try_check_alloc::<T>` и `try_vec_with_capacity`. В `seq.rs` добавить `join_chars_policy` и `join_any_policy` с `try_check_alloc::<u8>` / `try_reserve_exact` (учитывая `char::len_utf8` для `join_chars` и инкрементальный контроль в `join_any`, как в `dbg_concat_policy`), и вызывать их из `aoclang-core/src/codegen/data.rs`.

---

### Пункт 115 — Неполный фикс Н-06: `point_on_linear2`, `linear_intersects` и `linear_intersect_point` по-прежнему масштабируют перпендикулярный допуск на `EPS * length` / `EPS * ||q - p||`, давая ложные пересечения на координатах `10^9`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — неполный фикс Н-06: `point_on_linear2`, `linear_intersects` и `linear_intersect_point` по-прежнему масштабируют перпендикулярный допуск на `EPS * length` / `EPS * ||q - p||`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** Все три функции в `aoclang-aoc/src/geom.rs:2342, 2360, 2484` и в сиблинге `aoclang-wasm/src/geom.rs:1678, 1747, 1858` масштабируют перпендикулярный допуск на длину: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/geom.rs:2342, 2360, 2484`; `aoclang-wasm/src/geom.rs:1678, 1747, 1858`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): параллельные прямые на расстоянии `5.0` при смещении `1e10` дают `linear_intersects = true`; точка на расстоянии `1.5` от длинного отрезка `(0,0)->(2e9,0)` даёт `linear_intersects = true` и `linear_intersect_point = Some((1e9, 1.5))`.
  - WASM (`probe_wasm.mjs`): `parallel 5.0 apart: true`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-GEOM-TOL`. Приоритет: **P2**.
- **План исправления:** В обоих файлах использовать `linear_float_tol(...)` (в `linear_intersects` и `linear_intersect_point`: `cross_qp > tol * r_norm`, а в `point_on_linear2`: `dist_arr(proj, pt) > linear_float_tol(...)`).

---

### Пункт 116 — Пункт 116
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `solve` / `solve_linear` выбирает `NaN` ведущим элементом через `total_cmp`, и `NaN <= eps` даёт `false`, возвращая `Some([NaN/inf, ...])` вместо `None`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** Подтверждено в `aoclang-aoc/src/sim.rs:116-119`, `kb/rust/src/math.rs:180-182`, `aoclang-wasm/src/stdlib.rs:1904-1906`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/sim.rs:91-138`; `kb/rust/src/math.rs:157-196`; `aoclang-wasm/src/stdlib.rs:1881-1926`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `solve(&[vec![f64::NAN, 1.0], vec![0.0, 1.0]], &[1.0, 1.0])` → `Some([NaN, NaN])` (в обеих библиотеках).
  - E2E Native (`p116.aoc`) и WASM (`probe_wasm_116.mjs`): `[nan, nan]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-NAN-SOLVE`. Приоритет: **P2**.
- **План исправления:** Во всех трёх местах отклонять не-конечные элементы в `a` и `b` на входе, проверять `!rel.is_finite() || rel <= f64::EPSILON * n as f64` при выборе pivot, и проверять конечность вектора результата перед `Some(...)`.

---

### Пункт 117 — `Bits::bits` выделяет до 2 GiB без проверки `max_single_alloc_bytes` (нарушая лимит 1 GiB и паникуя с `capacity overflow` на 32-bit)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `Bits::bits` выделяет до 2 GiB без проверки `max_single_alloc_bytes` (нарушая лимит 1 GiB и паникуя с `capacity overflow` на 32-bit).
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** `Bits::bits` (`aoclang-aoc/src/bits.rs:1567-1598`) не вызывает `try_check_alloc`/`try_vec_with_capacity` и допускает аллокацию `2^28 * 8 = 2 GiB`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/bits.rs:1567-1598`; `aoclang-core/src/codegen/data.rs:913, 3594`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate --test-bits`, лимит `1024`): выделено `8192` байт (`1024` элемента).
  - E2E `.aoc` (`proj117` с `max_single_alloc_bytes = 1024`): `Bits([0]).invert(1024).bits()` вернул `1023` элемента без срабатывания лимита.
- **Первопричина / группа / сиблинги / приоритет:** `RC-ALLOC-GUARD`. Сиблинг: `Bits::invert` (`bits.rs:1202`) также выделяет до 32 MiB без `try_check_alloc`. Приоритет: **P2**.
- **План исправления:** Добавить `pub fn bits_at(&self, line: u32) -> Vec<i64>` в `aoclang-aoc/src/bits.rs` с проверкой `try_check_alloc::<i64>` и `try_vec_with_capacity`, сохранить `bits(&self)` как обёртку `self.bits_at(0)`, и обновить `aoclang-core/src/codegen/data.rs:913, 3594` на `.bits_at({line})`.

---

### Пункт 118 — Неэкранированные поля манифеста допускают инъекцию в `#include`/C/C++/Rust/Kotlin/INF, а хелперы идентификаторов пропускают ведущие цифры и пустые строки (`2026-lib`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — неэкранированные поля манифеста допускают инъекцию в `#include`/C/C++/Rust/Kotlin/INF, а хелперы идентификаторов пропускают ведущие цифры и пустые строки (`2026-lib`).
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. Инъекция через неэкранированный `pkg_name` в `#include "{pkg_name}.h"`, C/C++ и поля в Rust/Kotlin/INF — **Confirmed**.
  2. Хелперы идентификаторов пропускают ведущие цифры и пустые строки — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:90-105, 582-599`, `aoclang-cli/src/targets_driver.rs:21-26, 230, 282-284`, `aoclang-cli/src/ffi_build.rs:559-569`, `aoclang-cli/src/mobile_bundle.rs:49-53, 221, 495-501`.
- **Воспроизведение и результат:**
  - Манифест `package.name = "2026-lib"`: `./target/debug/aoclangc build` сгенерировал `2026-lib.hpp` с `namespace 2026_lib {`.
  - `clang++ -std=c++17 -fsyntax-only -x c++ <scratch>/p118/out/include/2026-lib.hpp` → `rc=1`: `error: expected identifier or '{'`.
- **Первопричина и группа:** отсутствие общей валидации/санитизации идентификаторов и экранирования строк при генерации C/C++/Rust/Kotlin/INF (`RC-CLI-INJECT`).
- **Приоритет:** **P2**.
- **План исправления:** вынести единый валидатор/санитайзер идентификаторов (префикс при ведущей цифре и фолбэк на непустое имя), экранировать/валидировать `pkg_name` в `#include`, комментариях, `.inf` и Kotlin.

---

### Пункт 119 — Многосистемный lock-free `build_dir::check()` гоняется с конкурентными обновлениями `project_lock.rs`, удалением конфига и холодной записью `.aoclang-build`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — многосистемный lock-free `build_dir::check()` гоняется с конкурентными обновлениями `project_lock.rs`, удалением конфига и холодной записью `.aoclang-build`.
- **Статус `review-astra.md`:** `🟠` (не хватало воспроизведения конкурентной записи).
- **Разбор подпунктов:**
  1. Lock-free `build_dir::check()` и неатомарная `fs::write` `.aoclang-build` гоняются при параллельной сборке — **Confirmed** (эмпирически воспроизведено).
  2. Отдельные сисколлы `is_symlink`/`try_exists`/`is_file`/`read_to_string` в `check()` подвержены TOCTOU относительно `project_lock.rs` (`.new`, `.pending`) и `remove_config` — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/build_dir.rs:52-56, 94-120, 128-147`, `aoclang-cli/src/project_lock.rs:26-69`, `aoclang-cli/src/lib.rs:1361`.
- **Воспроизведение и результат:**
  - Параллельный запуск 4 потоков `./target/debug/aoclangc build --build-dir <bdir>` на холодном каталоге в 25 прогонах (`probe_e`): **3 сбоя**, включая прямой конфликт в `build_dir::check()` (прогон 4, поток 0, `rc=2`):
    `небезопасный каталог сборки: .../b_4/.aoclang-build. Укажите отдельный пустой каталог через --build-dir`.
- **Первопричина и группа:** отсутствие блокировки вокруг `build_dir::prepare` + `remove_config` и неатомарная запись маркера `.aoclang-build` (`RC-CLI-PATH`).
- **Приоритет:** **P1**.
- **План исправления:** использовать одиночный `fs::symlink_metadata` в `check()` с обработкой `ErrorKind::NotFound`, писать `.aoclang-build` атомарно (временный файл + `rename`), и захватывать advisory-блокировку `.aoc-project-lock.guard` на время `prepare()`/`remove_config()`.

---

### Пункт 120 — Префикс `const ` для `*const` выдаёт неверную константность (`const uint8_t**` вместо `uint8_t* const*`) и невалидный дубль `const const` для вложенных указателей
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — префикс `const ` для `*const` выдаёт неверную константность (`const uint8_t**` вместо `uint8_t* const*`) и невалидный дубль `const const` для вложенных указателей.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `*const *const T` даёт `const const T**` — **Confirmed** (`header_export.rs:184`).
  2. `*const *mut T` (и `*const NonNull<T>`) даёт `const T**` вместо `T* const*` — **Confirmed** (`header_export.rs:184, 195`).
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:179-186, 195-202`.
- **Воспроизведение и результат:**
  - `lib.aoc`: `take_const_ptr(p: *const *const u8, q: *const *mut u8)`.
  - Сгенерировано в `abi_probe.h`: `int32_t take_const_ptr(const const uint8_t** p, const uint8_t** q);`.
  - `clang -std=c11 -Wall -Wextra -pedantic-errors`: `warning: duplicate 'const' declaration specifier [-Wduplicate-decl-specifier]`.
- **Первопричина и группа:** квалификатор `const` всегда ставится слева от `inner_c` вместо `inner_c const*` при указателе в `inner_c` (`RC-ABI-HEADER`).
- **Приоритет:** **P2**.
- **План исправления:** в `map_c_type` (`header_export.rs:184`) проверять `if inner_c.ends_with('*') { Some(format!("{inner_c} const*")) } else { Some(format!("const {inner_c}*")) }`.

---

### Пункт 121 — `driver_rustflags_for_triple()` выдаёт несуществующую фичу `+soft-float` для RISC-V вместо `-f,-d`, оставляя аппаратный FPU включённым при `fpu = "forbid"`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — `driver_rustflags_for_triple()` выдаёт несуществующую фичу `+soft-float` для RISC-V вместо `-f,-d`, оставляя аппаратный FPU включённым при `fpu = "forbid"`.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. Для `riscv*` при `fpu_forbid` генерируется `target-feature=+soft-float` (`targets_driver.rs:76-81`) — **Confirmed**.
  2. `+soft-float` не является валидной фичей RISC-V в `rustc` (нужно `-f,-d`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/targets_driver.rs:76-81`.
- **Воспроизведение и результат:**
  - `rustc --target=riscv64gc-unknown-none-elf -C target-feature=+soft-float --print cfg -` (`rc=0`) выводит `warning: unknown and unstable feature specified for -Ctarget-feature: soft-float` (то же для `riscv32imac-unknown-none-elf`), тогда как `-C target-feature=-f,-d` распознаётся для расширений FPU `f`/`d`.
- **Первопричина и группа:** объединение `arm`/`thumb` и `riscv` в одну ветку `+soft-float` (`RC-CLI-TARGET`).
- **Приоритет:** **P2**.
- **План исправления:** выделить `else if fpu_forbid && lower.starts_with("riscv")` с `target-feature=-f,-d`.

---

### Пункт 122 — `driver_blocks()` отбрасывает ключи `[targets.<triple>]`, теряя драйверные флаги или дублируя `rustflags` совместно с `targets_sys.rs`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — `driver_blocks()` отбрасывает ключи `[targets.<triple>]`, теряя драйверные флаги или дублируя `rustflags` совместно с `targets_sys.rs`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `driver_blocks` итерирует `all_targets.values()`, теряя ключ `[targets.<triple>]` без поля `triple` — **Confirmed** (`targets_driver.rs:144-171`).
  2. Условие `if with_user_flags || target_cfg.triples().is_empty()` дублирует `cfg.rustflags` при вызове из `targets_sys.rs:80` с `with_user_flags = false` — **Confirmed** (`targets_driver.rs:175`).
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/targets_driver.rs:144-180`, `aoclang-cli/src/targets_sys.rs:80, 91-100`.
- **Воспроизведение и результат:**
  - Манифест `p122/aoclang.toml`: `[targets.thumbv7em-none-eabi] fpu = "forbid"` и `[targets.x86_64-pc-windows-msvc] driver-model = "wdk", rustflags = ["-C", "opt-level=z"]` (без поля `triple`).
  - `./target/debug/aoclangc dev --fullstack --dry-run --build-dir <scratch>/p122/out` (`rc=0`).
  - В `out/server/.cargo/config.toml`: секция `[target.thumbv7em-none-eabi]` полностью отсутствует, а в `[target.x86_64-pc-windows-msvc]` записано `"-C", "opt-level=z", "-C", "opt-level=z"`.
- **Первопричина и группа:** несогласованность fallback по ключу таблицы и условия `with_user_flags` между `targets_driver.rs` и `targets_sys.rs` (`RC-CLI-TARGET`).
- **Приоритет:** **P2**.
- **План исправления:** итерировать `(key, target_cfg)` в `driver_blocks`, использовать `key` как fallback-трипл при `key.matches('-').count() >= 2` (как в `targets_sys.rs:91`), и в строках 136 и 175 проверять только `if with_user_flags`.

---

### Пункт 123 — `.try_into().ok()` молча отбрасывает целые секции `[profile.release]` и `[targets.*]` при ошибке типа поля, а `cmd_check --stdin` игнорирует `opts.target` и проглатывает сломанный манифест
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — `.try_into().ok()` молча отбрасывает целые секции `[profile.release]` и `[targets.*]` при ошибке типа поля, а `cmd_check --stdin` игнорирует `opts.target` и проглатывает сломанный манифест.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `release_profile()` (`manifest.rs:327`) и `target_config()`/`all_target_configs()` (`333, 351`) молча отбрасывают секции через `.ok()` — **Confirmed**.
  2. `cmd_check --stdin` (`lib.rs:1847`) ищет `aoclang.toml` только от `cwd`, игнорируя путь файла `opts.target` — **Confirmed**.
  3. `cmd_check --stdin` (`lib.rs:1848, 1852`) проглатывает ошибки `load_manifest` и `to_compile_options` через `.ok()` — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/manifest.rs:324-356, 778-783`, `aoclang-cli/src/lib.rs:1846-1854`.
- **Воспроизведение и результат:**
  - Манифест `p123/aoclang.toml` с `[profile.release] codegen-units = "invalid_string"` и `[targets.aarch64-apple-darwin] alloc = "not_a_bool"`: `./target/debug/aoclangc build --release --target aarch64-apple-darwin` → `rc=0`, `[profile.release]` отсутствует в `Cargo.toml`.
  - Сломанный `aoclang.toml` (`INVALID = [ [ [ TOML`): `./target/debug/aoclangc check --stdin src/main.aoc` → `rc=0`.
  - Подкаталог `sub/aoclang.toml` (`profile = "core"`): `./target/debug/aoclangc check --stdin sub/src/main.aoc` с `fn main(): pass` → `rc=1` (проверен как `aoc` вместо `core`).
- **Первопричина и группа:** подавление ошибок десериализации/загрузки манифеста через `.ok()` и поиск манифеста только от `cwd` в `cmd_check --stdin` (`RC-CLI-MANIFEST`).
- **Приоритет:** **P2**.
- **План исправления:** валидировать `ReleaseProfileSpec` и все записи `[targets.*]` в `load_manifest()` с возвратом `Err`, а в `cmd_check --stdin` искать манифест от `cwd.join(&opts.target)` с фолбэком на `cwd` и возвращать `ExitCode::from(2)` при ошибке `load_manifest`/`to_compile_options`.

---

### Пункт 124 — Именованные `--target`-переопределения затираются первым по алфавиту сиблингом с тем же триплом, а `fullstack` игнорирует role-override без явного `triple`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — именованные `--target`-переопределения затираются первым по алфавиту сиблингом с тем же триплом, а `fullstack` игнорирует role-override без явного `triple`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. `lib.rs:1139` передаёт `resolved.manifest.as_ref()` в `apply_triple_to_compile_options(triple, ...)`, затирая именованный `--target` первым по алфавиту сиблингом с тем же `triple` — **Confirmed**.
  2. `fullstack.rs:429` вызывает `apply_triple_to_compile_options(&triple, Some(manifest), &mut opts)` вместо `apply_target_overrides(role, ...)`, игнорируя role-overrides без явного `triple` — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/lib.rs:1126-1145`, `aoclang-cli/src/targets_sys.rs:202-204`, `aoclang-cli/src/manifest.rs:336-346`, `aoclang-cli/src/fullstack.rs:423-431`.
- **Воспроизведение и результат:**
  - Манифест с `[targets.a_restricted] triple = "aarch64-apple-darwin", fpu = "forbid"` и `[targets.z_normal] triple = "aarch64-apple-darwin", fpu = "enabled"`, `main.aoc` с `x: f64 = 1.5`: `./target/debug/aoclangc build --target z_normal` → `rc=1` (`E_KERNEL_FPU_FORBIDDEN`).
  - Манифест `p124f` с `[targets.server] alloc = false` (без `triple`): `./target/debug/aoclangc dev --fullstack --dry-run` → `out/server/Cargo.toml` содержит `aoclang-rt-alloc`.
- **Первопричина и группа:** повторный поиск конфигурации по строковому `triple` поверх/вместо точного имени цели или роли (`RC-CLI-TARGET`).
- **Приоритет:** **P1**.
- **План исправления:** в `lib.rs:1139` передавать `None` в `apply_triple_to_compile_options`, если таргет уже разрешён по имени (применяя `apply_target_overrides(raw_target, ...)` после), а в `fullstack.rs:429` передавать `None` и вызывать `manifest.apply_target_overrides(role, &mut opts)`.

---

### Пункт 125 — `host_triple_hint()` выдаёт невалидный трипл `"host"` на неперечисленных хостах (и путает musl/MinGW), а `find_fullstack_manifest`/`cmd_bundle` молча откатываются на `cwd` при несуществующем явном пути
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — `host_triple_hint()` выдаёт невалидный трипл `"host"` на неперечисленных хостах (и путает musl/MinGW), а `find_fullstack_manifest`/`cmd_bundle` молча откатываются на `cwd` при несуществующем явном пути.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. `host_triple_hint()` (`fullstack.rs:694-708`) захардкожен на 5 триплов, путает musl/MinGW и возвращает `"host"` для остальных платформ — **Confirmed**.
  2. `find_fullstack_manifest` (`fullstack.rs:323-337`) молча откатывается на `cwd` при несуществующем явном аргументе — **Confirmed**.
  3. `cmd_bundle` и `cmd_mobile_bundle` (`lib.rs:1950-1963, 2008-2021`) не проверяют существование явного пути — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/fullstack.rs:293, 323-346, 418-429, 694-708`, `aoclang-cli/src/lib.rs:1950-1963, 2008-2021`.
- **Воспроизведение и результат:**
  - `./target/debug/aoclangc dev --fullstack --dry-run --build-dir <scratch>/p125/out nonexistent_subdir` → `rc=0`, собрал план для `cwd/aoclang.toml`.
  - `./target/debug/aoclangc bundle --target macos -o <scratch>/p125/dist nonexistent_subdir` → `rc=0`, сгенерировал бандл для `cwd/aoclang.toml`.
- **Первопричина и группа:** хардкод хост-триплов вместо `rustc -vV` и отсутствие ранней проверки существования явного пути проекта (`RC-CLI-MANIFEST`).
- **Приоритет:** **P2**.
- **План исправления:** определять хост-трипл через `rustc -vV` (`host: `, кэш в `OnceLock`) и возвращать ошибку `ExitCode::from(2)`, если явно переданный непустой путь не существует.

---

### Пункт 126 — `Item::Impl` кладёт в `pending_impls` неразрешённый `target_base` вместо `target_full`, путая методы одноимённых типов из разных модулей и теряя квалифицированные `impl`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — `Item::Impl` кладёт в `pending_impls` неразрешённый `target_base` вместо `target_full`, путая методы одноимённых типов из разных модулей и теряя квалифицированные `impl`.
- **Статус `review-astra.md`:** `🟡` (механизм виден в коде).
- **Разбор подпунктов:**
  1. Одноимённые типы в разных модулях (`a::Item`, `b::Item`): методы второго типа прицепляются к первому — **Confirmed**.
  2. Квалифицированные `impl` (`impl crate::a::Item`): методы теряются полностью — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-rustmeta/src/lib.rs:957-970, 1391-1428`.
- **Воспроизведение и результат:**
  - Кейс `p57/mydep/custom_root.rs` с `a::Item` (`fa` + `impl crate::a::Item { fq }`) и `b::Item` (`fb`):
    - `mydep::a::Item.methods = ["mydep::a::Item::fa", "mydep::b::Item::fb"]` (`fq` потерян!).
    - `mydep::b::Item.methods = []`.
- **Первопричина и группа:** сохранение неразрешённого `target_base` вместо канонизированного `target_full` в `pending_impls` (`RC-RUSTMETA`).
- **Приоритет:** **P2**.
- **План исправления:** разрешать путь цели `impl` через `resolve_use_target` (и локальные `use`-алиасы) в `target_full`, искать сначала по `target_full` в `struct_idx`/`enum_idx`, и откатываться к короткому имени только при однозначности.

---

### Пункт 127 — Четыре бага экстракции в `rustmeta`: подстрочное совпадение `Copy` (`ZeroCopy`/`NoCopy`), неверная классификация типизированных/атрибутированных `self`, пути `::self` для `{self}` в `use` и неверный корень крейта через `src_path.parent().parent()`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Medium — четыре бага экстракции в `rustmeta`: подстрочное совпадение `Copy` (`ZeroCopy`/`NoCopy`), неверная классификация типизированных/атрибутированных `self`, пути `::self` для `{self}` в `use` и неверный корень крейта через `src_path.parent().parent()`.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. Подстрочное `.contains("Copy")` в `has_copy_derive` (`1054, 1064`) — **Confirmed**.
  2. `rec.to_token_stream().to_string().trim_start().starts_with('&')` ломается на `#[attr] &self` и `self: Pin<&mut Self>` (`1080`) — **Confirmed**.
  3. `{self}` в `UseTree` даёт путь `...::self` (`1186-1193`) — **Confirmed**.
  4. `src_path.parent().parent()` в `cargo_check_json_manifest_paths` ошибается при нестандартном `[lib] path` (`894`) — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-rustmeta/src/lib.rs:886-898, 1051-1071, 1078-1095, 1186-1194`.
- **Воспроизведение и результат:**
  - `./target/debug/aoclangc check` на `probe_d2/mydep`: `#[derive(NoCopy)] pub struct FakeCopy` → `is_copy = true`; `by_ref_attr(#[allow(unused)] &self)` и `by_pinned(self: Pin<&mut Self>)` → `ty = "Self"`; `pub use super::sub::{self};` → `["mydep::reexp_self::self", "mydep::sub::self"]`.
  - `cargo check --offline --message-format=json` на крейте с `[lib] path = "custom_root.rs"`: `src_path.parent().parent()` дал родительский каталог `.../probe_d2` вместо корня крейта `.../probe_d2/valid_dep` (`v["manifest_path"].parent()`).
- **Первопричина и группа:** эвристический строковый разбор `syn`-токенов и предположение пути `src/lib.rs` (`RC-RUSTMETA`).
- **Приоритет:** **P2**.
- **План исправления:** парсить `#[derive(...)]` как список `syn::Path` с проверкой `Copy`, проверять `rec.colon_token` / `rec.reference` в `fn_from_sig`, обрабатывать `ident == "self"` в `collect_use_tree` и брать `.parent()` от `v["manifest_path"]`.

---

### Пункт 128 — Непроверенная арифметика `lsp_line + 1` / `hover.line - 1` и усечение `u64 as u32` паникуют в debug на `u32::MAX` и оборачивают строку `0` в release
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. Непроверенная арифметика `lsp_line + 1` / `hover.line - 1` и усечение `u64 as u32` — **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/lib.rs:492-515` (`handle_hover`), а также сиблинги: `lib.rs:561-566` (`handle_completion`), `lib.rs:612-656` (`handle_definition`), `lib.rs:962-963` (`apply_incremental_edit`), `rs_blocks.rs:472, 488`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - Отправка `textDocument/hover` с `"position": {"line": 4294967295, "character": 0}` уронила сервер с `exit code = 101`:
    `thread 'main' panicked at aoclang-lsp/src/lib.rs:500:33: attempt to add with overflow`.
- **Подтверждённая первопричина:** Прямые `as u32`, `+ 1` и `- 1` без проверки переполнения на входных данных LSP JSON-RPC.
- **Группа:** `RC-LSP-7`.
- **Проверенные сиблинги:**
  - `lib.rs:492, 495, 500, 513, 514` (`handle_hover`)
  - `lib.rs:561, 562, 566` (`handle_completion`)
  - `lib.rs:612, 615, 620, 634, 635, 653, 654` (`handle_definition`)
  - `lib.rs:962, 963` (`apply_incremental_edit` — `s_line as u32` и др.)
  - `rs_blocks.rs:472` (`let rs_line = lsp_line_0based + 1;`).
- **Приоритет:** **P1** (паника всего процесса LSP от одного некорректного сообщения клиента — DoS).
- **Проверенный план исправления:** Везде на входе из JSON использовать `u32::try_from(v).ok()` (возвращая `None`/`[]`), `lsp_line.checked_add(1)` (включая `rs_pos_to_unit`), и `.saturating_sub(1)` при вычитании (`hover.line.saturating_sub(1)`).

---

### Пункт 129 — Кросс-файловые `definition` и фолбэк `collect_imported_type_completions` обходят оверлей открытых буферов и читают устаревшие/отсутствующие файлы с диска
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. Кросс-файловые `definition`-хелперы читают диск вместо оверлея открытых буферов — **Confirmed** (`analysis.rs:2723, 2785, 2803, 2828, 2852, 3918` и `lib.rs:625, 646`).
  2. Фолбэк `collect_imported_type_completions` читает диск вместо оверлея — **Confirmed** (`analysis.rs:1553`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:1546-1560, 2723, 2785, 2803, 2828, 2852, 3918`; **критический пропущенный сиблинг:** `aoclang-lsp/src/lib.rs:624-627, 645-646`, а также фильтрация `buffers` в `analysis.rs:325-329`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `util.aoc` открыт в буфере с несохранённой `pub fn helper()` на строке 4 (на диске файл 2 строки, `helper` на строке 0): `definition` на `util::helper()` вернул `line: 4, start.character: 0, end.character: 0` (позиция колонки потерялась, т.к. `lib.rs:625` прочитал устаревший файл с диска!).
  - Новый несохранённый файл `ghost.aoc` открыт только в буфере (на диске отсутствует): `definition` на `ghost::gfn()` вернул `None`!
  - `main.aoc` с незавершённым `let x: Mem` (`graph` == `None`): в `util.aoc` несохранённая `pub struct MemOnly`, на диске `DiskOnly` → `completion` вернул `[]` (пропустил `MemOnly`)!
- **Подтверждённая первопричина:** `analysis.rs` и `lib.rs` обращаются к `fs::read_to_string`, минуя `self.buffers` / `self.documents`. Кроме того, `analysis.rs:325-329` отфильтровывает `UnitAnalysis.buffers` по `dependencies`, которые пусты при ошибке парсинга корневого файла.
- **Группа:** `RC-LSP-1`.
- **Проверенные сиблинги:** `analysis.rs:1553, 2723, 2785, 2803, 2828, 2852, 3918`; `lib.rs:625, 646`; `analysis.rs:325-329`.
- **Приоритет:** **P2**
- **Проверенный план исправления:**
  - **Дополнение к `review-neon.md`:**
    1. В `analysis.rs:325-329` сохранять все переданные `buffers` (не только отфильтрованные по `dependencies`), чтобы фолбэки при синтаксических ошибках видели открытые буферы.
    2. Ввести `read_module_source(&self, path)` в `analysis.rs` (проверяющий `self.buffers` по `module_path(path)` до `fs::read_to_string`) и использовать во всех 6 точках `analysis.rs` (включая `collect_imported_type_completions` с учётом несохранённых буферов в `resolve_local_import_file`).
    3. Обязательно обновить `lib.rs:625` и `lib.rs:646` в `handle_definition`: брать `target_text` сначала из `self.documents` (сравнением `module_path`), и лишь затем через `fs::read_to_string`.

---

### Пункт 130 — `word_at_col` безусловно захватывает хвостовой `!`, ломая hover/definition на `opt!` и `x!=0`, а `extract_receiver_expr` отвергает `!`/`?`, ломая дополнение на `opt!.` / `res?.`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. `word_at_col` безусловно захватывает хвостовой `!` (`opt!`, `x!=0`) — **Confirmed** (`analysis.rs:5712`).
  2. `extract_receiver_expr` отвергает `!`/`?` (`opt!.`, `res?.`) — **Confirmed** (`analysis.rs:5815-5852`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:5712-5714` (`word_at_col`), `5815-5852` (`extract_receiver_expr`); сиблинги: `analysis.rs:5810` (`trailing_ident_prefix`), `protocol.rs:267-269` (`token_char_len`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `hover` и `definition` на `x` в `x!=0` → оба вернули `None`!
  - `hover` и `definition` на `opt` в `opt!` → оба вернули `None`!
  - `completion` на `opt!.` и `res?.` → оба вернули общее дополнение (148 элементов, начиная с `['int', 'abs', 'min', ...]`) вместо методов `str` / `Result`!
- **Подтверждённая первопричина:** `word_at_col` (и `token_char_len`) слепо приклеивает `!` в конец любого слова (ломая `x!=0` и `opt!`), а `extract_receiver_expr` прерывается на `!` и `?` перед точкой.
- **Группа:** `RC-LSP-2`.
- **Проверенные сиблинги:** `protocol.rs:267` (`token_char_len` расширяет диагностический спан `x` до `x!` в `x!=0`), `analysis.rs:5810` (`trailing_ident_prefix`).
- **Приоритет:** **P2**
- **Проверенный план исправления:**
  - В `word_at_col` (и `protocol.rs:267`) включать хвостовой `!`, только если после `!` (пропуская горизонтальные пробелы, но не `=`) идёт `(`, `[`, `{` (для `sorted!(...)` и макросов `aoc! { ... }` / `vec![...]`).
  - В `extract_receiver_expr` разрешить постфиксные `!` и `?` вне скобок перед точкой.

---

### Пункт 131 — `stmt_max_line` игнорирует выражения и блочные выражения (`DoBlock`/`UnsafeBlock`/`AsyncBlock`/`Match`), ломая определение области видимости, дополнение и символы документа на многострочных хвостовых выражениях
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. `stmt_max_line` игнорирует выражения и блочные выражения (`DoBlock`/`UnsafeBlock`/`AsyncBlock`/`Match`) — **Confirmed** (`analysis.rs:4525-4571`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:4525-4571` (`stmt_max_line`), `3719` (`TopItem::Const`), `3623` (`TopItem::Enum`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - В `fn calc(a: int) -> int:\n    return do {\n        let inner_v = a + 1\n        inner_v * 2\n    }`:
    - `documentSymbol` для `calc` вернул `range.end.line = 1` (строка `return do {`, обрезано на 3 строки раньше конца!).
    - `completion` на строке 3 (`inner_v * 2`) не содержит `inner_v` (`has inner_v = False`), т.к. `enclosing_scope` счёл строку 3 вне тела `calc`!
- **Подтверждённая первопричина:** `stmt_max_line` обходит только вложенные операторы, полностью игнорируя `Expr` и многострочные выражения в `Return`, `Assign`, `TypedAssign`, `AugAssign`, `Expr`, `Assert`, `Cond`, `Match.subject`, `For.iter`.
- **Группа:** `RC-LSP-3`.
- **Проверенные сиблинги:** `TopItem::Const(c)` (`3719`), `TopItem::Enum(e)` (`3623` для struct-вариантов).
- **Приоритет:** **P2**
- **Проверенный план исправления:** Добавить рекурсивную `expr_max_line(expr: &Expr) -> u32` (покрывающую все составные `ExprKind`, включая `DoBlock`/`UnsafeBlock`/`AsyncBlock` через `stmt_max_line`) и вызывать её во всех ветках `stmt_max_line`, `TopItem::Const` и struct-вариантах `TopItem::Enum`.

---

### Пункт 132 — Хелперы определений в загруженных модулях (`find_in_loaded_module_rec`, `find_*_by_module_id`) пропускают проверку `allowed_roots`, обходя защиту от выхода за пределы корня проекта
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠
- **Разбор подпунктов:**
  1. Хелперы определений в загруженных модулях пропускают проверку `allowed_roots` — **Confirmed** (`analysis.rs:2722, 2784, 2802, 2827, 2851`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:2711-2857` (`find_in_loaded_module_rec`, `find_field_by_module_id`, `find_variant_by_module_id`, `find_variant_field_by_module_id`, `find_method_by_module_id`), контраст с `3883-3911` (`resolve_local_import_file`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - В `proj/main.aoc` написан `import ../outside/secret`:
    - `textDocument/definition` на строке `import` (вызывает `resolve_local_import_file` с `allowed_roots`) → **`None`**!
    - `textDocument/definition` на `secret::secret_fn()` и `s.val` (вызывает `find_in_loaded_module_pub` / `find_field_by_module_id`) → **`file:///.../outside/secret.aoc`** (обход `allowed_roots`!).
- **Подтверждённая первопричина:** `aoclang-core::module_graph` загружает модули по `../...` без `allowed_roots`, а LSP-хелперы читают и возвращают `loaded.path` напрямую, нарушая политику `allowed_roots` из `resolve_local_import_file`.
- **Группа:** `RC-LSP-1`.
- **Проверенные сиблинги:** `find_in_loaded_module_rec` (`2722`), `find_field_by_module_id` (`2784`), `find_variant_by_module_id` (`2802`), `find_variant_field_by_module_id` (`2827`), `find_method_by_module_id` (`2851`), а также `hover_module_item_rec` (`6388`) и `collect_module_pub_items` (`1260`).
- **Приоритет:** **P2**
- **Проверенный план исправления:** Вынести `is_within_allowed_roots(&self, path: &Path) -> bool` (канонизируя `path` и сравнивая с канонизированными `import_roots` / `entry_file.parent()`) и проверять его перед чтением/возвратом `loaded.path` во всех `find_*` хелперах и хелперах показа импортированных элементов.

---

### Пункт 133 — `search_rust_symbol_in_dir` обходит симлинки без защиты от циклов и лимита глубины, а при отсутствии `root/src` сканирует `target/` и `.git/`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠
- **Разбор подпунктов:**
  1. `search_rust_symbol_in_dir` следует за симлинками без защиты от циклов и лимита глубины — **Confirmed** (`analysis.rs:4362`).
  2. При отсутствии `root/src` сканирует `target/` и `.git/` — **Confirmed** (`analysis.rs:2867-2871, 4362`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:2867-2871, 2901` (`definition_in_rust_crate`), `4354-4381` (`search_rust_symbol_in_dir`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - (A) В крейте `fakecrate` с `lib.rs` в корне (без `src/`) и `target/gen.rs` (`pub fn secret_target_sym() {}`): `definition` вернул **`.../fakecrate/target/gen.rs` строка 0**!
  - (B) В крейте `loopcrate` с двумя симлинками `src/a -> .` и `src/b -> .`: запрос `definition` на несуществующий символ **завис (> 2.0s таймаут)** из-за экспоненциального обхода $2^N$ по циклам симлинков!
- **Подтверждённая первопричина:** Использование `p.is_dir()` (разыменовывает симлинки) без `file_type()`, лимита глубины и фильтрации `target`/`.git`.
- **Группа:** Standalone (`rust crate search`).
- **Проверенные сиблинги:** `find_cached_crate_root` в `aoclang-rustmeta/src/lib.rs:856` сканирует только 1 уровень `registry/src/*/*`.
- **Приоритет:** **P2**
- **Проверенный план исправления:** Использовать `entry.file_type().is_ok_and(|ft| ft.is_dir())` (не следует за симлинками), пропускать `target`, `.git`, `node_modules` и скрытые каталоги, и добавить лимит глубины (`MAX_DEPTH = 32`).

---

### Пункт 134 — `skip_rust_char_or_lifetime` обрабатывает только односимвольные escape после `\`, из-за чего `\xHH`/`\u{...}` оставляют закрывающий `'` и при соседнем `'"'` рассинхронизируют сканер и теряют `aoc!`-блоки
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. `skip_rust_char_or_lifetime` обрабатывает только односимвольный escape после `\`, из-за чего `\xHH`/`\u{...}` рассинхронизируют сканер и теряют `aoc!`-блоки — **Confirmed** (`rs_blocks.rs:238-248`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/rs_blocks.rs:238-255` (`skip_rust_char_or_lifetime`), вызов в `extract_rs_blocks` (`rs_blocks.rs:286-289`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `let _pair = ('\x41','"');` перед `aoc! { day01 { part1:\n x = 1\n print(x) } }`: `textDocument/documentSymbol` вернул **`[]`** (блок потерян!).
  - Контрольный тест с `('A','"')` вернул `[{'name': 'day01', ...}]`.
- **Подтверждённая первопричина:** После `'\` функция пропускает ровно 1 символ, оставляя хвост `\xHH` / `\u{...}` и закрывающую `'`, которая склеивается со следующей `'` (например `','"`), оставляя непарную `"` и поглощая весь код до конца файла.
- **Группа:** `RC-LSP-6`.
- **Проверенные сиблинги:** `b'\x41'` также проходит через `skip_rust_char_or_lifetime`.
- **Приоритет:** **P2**
- **Проверенный план исправления:** Явно разбирать `\xHH`, `\u{...}` и односимвольные escape после `'\` до проверки закрывающей `'`; при отсутствии закрывающей `'` восстанавливать позицию `saved` сразу после первой `'`.

---

### Пункт 135 — `resolve_project_context` протаскивает `no_std`/`alloc=false`/`[codegen]` из `aoclang.toml` в `.rs` proc-macro блоки (расхождение с `aoclang-macros`), а `to_compile_options` ставит `EntryMode::Bin` для `staticlib`/`cdylib`/`rlib` с полем `entry` (расхождение с `aoclang-cli`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. `resolve_project_context` при `fixed_profile` протаскивает `no_std`/`alloc=false`/`[codegen]` из `aoclang.toml` в `.rs` proc-macro блоки (расхождение с `aoclang-macros`) — **Confirmed** (`project.rs:437-451` vs `aoclang-macros/src/lib.rs:75-92`).
  2. `to_compile_options` ставит `EntryMode::Bin` для `staticlib`/`cdylib`/`rlib` с полем `entry` (расхождение с `aoclang-cli`) — **Confirmed** (`project.rs:355-377` vs `aoclang-cli/src/manifest.rs:403-434`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/project.rs:355-377` (`ManifestConfig::to_compile_options`), `437-451` (`resolve_project_context`). Сравнение: `aoclang-macros/src/lib.rs:75-92`, `aoclang-cli/src/manifest.rs:403-434`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp` и `./target/debug/aoclangc`):**
  - (A) В `.rs` файле `program! { p { fn main(): let b = Bytes::new(); let f = 1.5; print(b.len(), f) } }` рядом с `aoclang.toml` (`profile = "no_std"`, `fpu = "forbid"`): LSP выдал 3 ложные ошибки (`Bytes::new() требует alloc` и 2× `E_KERNEL_FPU_FORBIDDEN`), хотя `aoclang-macros` компилирует `program!` с `CompileOptions::core_default()` без `aoclang.toml` (а для `aoc!` строки 445–450 также не сбрасывают `fpu_forbid` и др. флаги `[codegen]`).
  - (B) В `project.rs:358-364` при `profile = "core"`, `entry = "lib.aoc"`, `[codegen] crate_type = "staticlib"` выставляется `EntryMode::Bin`, тогда как `aoclang-cli/src/manifest.rs:423-432` выставляет `EntryMode::Lib`. (На этапе `infer` сейчас нет диагностики по `EntryMode::Bin`/`Lib`, поэтому текущие LSP-диагностики совпадают с `aoclangc check`, но `opts.entry_mode` в контексте неверен.)
- **Подтверждённая первопричина:** `resolve_project_context` для `fixed_profile` загружает `mf.to_compile_options`, а `to_compile_options` вычисляет `entry_mode` до `crate_kind`.
- **Группа:** Standalone (`project.rs`).
- **Проверенные сиблинги:** `lib.rs:920-925`, `aoclang-cli/src/fullstack.rs:456-473`.
- **Приоритет:** **P2**
- **Проверенный план исправления:** При `fixed_profile` строить `CompileOptions::for_profile(prof)` напрямую (`entry_mode = entry_mode`), не читая `profile`/`alloc`/`[codegen]` из `aoclang.toml` (сохранить только `import_roots`, `extern_metas`, `rust_crates`); в `to_compile_options` вычислять `crate_kind` до `entry_mode` и ставить `EntryMode::Lib` при `Staticlib | Cdylib | Rlib` (когда `bin.is_empty()`), как в `aoclang-cli`.

---

### Пункт 136 — Hover возвращает `None` для `std::aoc`-builtins в профиле Core и из-за отсутствия `path_prefix.is_empty()` на шаге 3 показывает ложный hover глобальных встроенных функций на квалифицированных путях
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🔴 (**Опровержение Astra на `gcd` опровергнуто нами!**)
- **Разбор подпунктов:**
  1. Hover возвращает `None` для `std::aoc`-builtins (`AOC_PRELUDE`) в профиле Core — **Confirmed** (`analysis.rs:5526-5533, 600` и `builtins.rs:44-75`).
  2. Отсутствие `path_prefix.is_empty()` на шаге 3 показывает ложный hover глобальных встроенных функций на квалифицированных путях (`foo2::print`) — **Confirmed** (`analysis.rs:599`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:5526-5533` (`hover_resolved_ref`), `599-616` (`hover_at`), `5340-5434` (`hover_colon_path`), `2986-3066` (`hover_import_line`), `3068-3161` (`hover_imported_alias`); `aoclang-core/src/infer/mod.rs:1567-1704`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - В Core-профиле с `import std::aoc::gcd`, `import std::aoc::manhattan`, `import std::aoc::bfs`:
    - `hover` на `gcd(12, 18)` → вернул сигнатуру, так как `gcd` находится в `CORE_PRELUDE_ALWAYS` (`infer/mod.rs:1568`), а не в `AOC_PRELUDE` (контрпример Astra не проверял `AOC_PRELUDE`!).
    - `hover` на `manhattan((0, 0), (3, 4))` → **`None`**!
    - `hover` на `manhattan` в `import std::aoc::manhattan` → **`None`**!
    - `hover` на `bfs` в `import std::aoc::bfs` → **`None`**!
    - `hover` на `manhattan` в `std::aoc::manhattan((0, 0), (1, 2))` → **`None`**!
    - `hover` на `print` в `foo2::print(1)` → ошибочно вернул **`fn print(args...)`**!
- **Подтверждённая первопричина:** `hover_resolved_ref` возвращает `None` для не-`vis` `ResolvedRef::Builtin`, шаг 3 `hover_at` не включает `AOC_PRELUDE` в Core и не проверяет `path_prefix.is_empty()`, а `hover_colon_path` / `hover_import_line` / `hover_imported_alias` не поддерживают `std::aoc`.
- **Группа:** `RC-LSP-4`.
- **Проверенные сиблинги:** `hover_import_line` (`2986`) и `hover_imported_alias` (`3068`) — тоже не обрабатывают `std::aoc` (и алиасы `import std::aoc::manhattan as md`).
- **Приоритет:** **P2**
- **Проверенный план исправления:** В `hover_resolved_ref` для `ResolvedRef::Builtin(bname)` откатываться на `builtins::lookup_builtin(bname, &CompileOptions::aoc_default())`; в `hover_colon_path`, `hover_import_line` и `hover_imported_alias` поддержать `std::aoc` (и алиасы); на строке 599 добавить `&& path_prefix.is_empty()`.

---

### Пункт 137 — `collect_code_braces_on_line`, `strip_line_comment` и `compute_folding_ranges` игнорируют строки в одинарных кавычках `'...'`, ломая дополнение типов после `'{'` и свёртку кода после `'//'`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. `collect_code_braces_on_line` игнорирует `'...'` — **Confirmed** (`analysis.rs:6065-6095`).
  2. `strip_line_comment` игнорирует `'...'` — **Confirmed** (`analysis.rs:6903-6929`).
  3. `compute_folding_ranges` игнорирует `'...'` — **Confirmed** (`analysis.rs:7024-7060`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:6065-6095`, `6903-6929`, `7024-7060`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - (A) `part1:\n    s = '{'\n    x: i` → `completion` не считает `x:` аннотацией типа (`'i8'` отсутствует, общее дополнение).
  - (B) `part1:\n    a = '{'\n    b = 1\n    c = '}'\n    if a == '//':\n        pass` → `foldingRange` создал ложную свёртку `1..3` (`'{'`..`'}'`) и потерял свёртку `4..5` (`if a == '//':`).
- **Подтверждённая первопричина:** Три строковых сканера в `analysis.rs` распознают только `"` и пропускают однокавычковые строки `'...'`.
- **Группа:** `RC-LSP-2`.
- **Проверенные сиблинги:** `protocol.rs:279` и `rs_blocks.rs:357` уже обрабатывают `'`.
- **Приоритет:** **P2**
- **Проверенный план исправления:** Отслеживать `in_quote: Option<char>` (для `"` и `'`, с обработкой `\`) во всех трёх функциях.

---

### Пункт 138 — Автодополнение раскрывает приватные импортированные `impl`-методы и сливает одноимённые типы разных модулей, hover/definition по `::` ищут без учёта модуля, а `hover_member` пропускает `ForeignRust`-enum
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠
- **Разбор подпунктов:**
  1. Автодополнение раскрывает приватные импортированные `impl`-методы — **Confirmed** (`analysis.rs:756, 771, 1149, 1166`).
  2. Автодополнение сливает одноимённые типы разных модулей — **Confirmed** (`analysis.rs:1137, 1164`).
  3. Hover/definition по `::` ищут без учёта модуля — **Confirmed** (`analysis.rs:2474, 2488, 5380, 5426, 6284`).
  4. `hover_member` пропускает `ForeignRust`-enum — **Confirmed** (`analysis.rs:5310-5325`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:756-782`, `1133-1181`, `2463-2503`, `5310-5325`, `5354-5432`, `6284-6330`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - (1–2) `m1.aoc` (`Point` с `pub new1` и приватным `secret_helper`), `m2.aoc` (`Point` с `pub new2`):
    - `p.` completion вернул `['x', 'new1', 'secret_helper']` (утечка приватного метода!).
    - `Point::` completion вернул `['new2', 'secret_helper', 'new1']` (слияние `m2::Point::new2` + утечка `secret_helper`!).
  - (3) `e1.aoc` (`Color::Red`), `e2.aoc` (`Color::Blue`), в `main_e.aoc`: `import ./e1::{Color}; import ./e2; let c = Color::Blue` → `hover` вернул `Color::Blue`, `definition` прыгнул в `e2.aoc` (вопреки области видимости `e1::Color`!).
  - (4) `MyRustEnum` (ForeignRust enum) с `pub fn val(&self) -> i64`: `hover` на `e.val()` вернул **`None`** (при 0 диагностик)!
- **Подтверждённая первопричина:** Нет фильтрации по `is_pub` в `fn_sigs`, поиск типов по `name` без привязки к `module_id`/импортам, отсутствие ветки `rm.enums` в `hover_member`.
- **Группа:** `RC-LSP-4`.
- **Проверенные сиблинги:** `complete_dot` (`756, 771`), `complete_colon_path` (`1137, 1149, 1164, 1166`), `definition_at` (`2463-2503`), `hover_colon_path` (`5354-5432`), `resolve_struct_def_by_name` (`6284`), `hover_member` (`5310`).
- **Приоритет:** **P2**
- **Проверенный план исправления:**
  - Фильтровать `impl_methods` по `is_pub` (для `module_id != ROOT_MODULE_ID`) в `complete_dot` и `complete_colon_path`.
  - Ввести `resolve_enum_def_by_name` (без ложного межмодульного фолбэка, когда имя связано импортом), использовать его и `resolve_struct_def_by_name` в `complete_colon_path`, `hover_colon_path` и `definition_at`, плюс поддержать 3-сегментный путь `mod::Type::member`.
  - В `hover_member` добавить обход `rm.enums` для `Type::ForeignRust`.

---

### Пункт 139 — Hover/definition полей в struct-паттернах игнорирует struct-варианты enum (`Msg::Move { x }`), отбрасывает префиксы модулей (`m::Point { x }`) и пропускает `Match` внутри `do`/`unsafe`/`async`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. Игнорируются struct-варианты enum (`Msg::Move { x }`) — **Confirmed** (`analysis.rs:3250-3270`).
  2. Отбрасываются префиксы модулей (`m::Point { x }`) — **Confirmed** (`analysis.rs:3253-3254`).
  3. Пропускается `StmtKind::Match` внутри `do`/`unsafe`/`async` — **Confirmed** (`analysis.rs:6165-6282`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:3250-3272` (`resolve_enclosing_struct_field`), `6165-6282` (`find_match_struct_pat_on_line`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `case Msg::Move { dx: a, dy: b }:` → `hover` и `definition` на `dx` вернули **`None`**.
  - Локальный `struct Point { lx }` + `import ./m` (`Point { px }`): `case m::Point { px: v }:` → `hover` и `definition` на `px` вернули **`None`**.
  - `let r = do { match pt: case m::Point { px: w }: w }` → `hover` на `px` вернул **`None`**.
- **Подтверждённая первопричина:** `resolve_enclosing_struct_field` берёт только `pat_path.last()` и ищет лишь среди структур без разрешения `mod::` и `Enum::Variant`; `find_match_struct_pat_on_line` не заходит в `StmtKind::Match` внутри `DoBlock`/`UnsafeBlock`/`AsyncBlock`.
- **Группа:** `RC-LSP-3`.
- **Проверенные сиблинги:** `UnsafeBlock` и `AsyncBlock` (аналогично `DoBlock` не обходятся по `stmts` внутри `find_match_struct_pat_on_line`).
- **Приоритет:** **P2**
- **Проверенный план исправления:** Обходить тела `DoBlock`/`UnsafeBlock`/`AsyncBlock` в `find_match_struct_pat_on_line` и различать `mod::Struct` и `Enum::Variant`/`mod::Enum::Variant` при `pat_path.len() >= 2` в `resolve_enclosing_struct_field`.

---

### Пункт 140 — Пункт 140
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-CLOSURE-FORK` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** (`P1`, `RC-WASM-CLOSURE-FORK`, оценка `review-astra`: `🟢`).
- **Детальный разбор подпунктов:**
  1. **`stdlib::rotate_val` (`stdlib.rs:996-1003`) & `rotate_to_val` (`1018`):** **ПОДТВЕРЖДЕНО эмпирически.** `Rc::unwrap_or_clone(rc)` не форкает элементы при `strong_count > 1`:
     `xs = [f]; ys = xs.rotate(0); print(xs[0](1), xs[0](1), ys[0](1))`:
     - **WASM:** `1 2 3` (общий счётчик мутирован через оба списка!)
     - **Native:** `1 2 1`.
  2. **`collect_iter_items` (`eval.rs:11957-11965`) + `bind_elem_pattern` (`12130`) / `bind_simple_pattern` (`12046, 12062`) / `bind_loop_pattern` (`12084, 12099`) + `match_pat` (`4847-4850, 4900, 4933-4984`):** **ПОДТВЕРЖДЕНО эмпирически.** При обходе разделяемого списка `for g in xs:` или распаковке `match rs: case Ok(h):` замыкание не форкается:
     - **WASM:** `in_for: 10`, `after_for: 20`; `in_match: 100`, `in_match2: 200`.
     - **Native:** `in_for: 10`, `after_for: 10`; `in_match: 100`, `in_match2: 100`.
  3. **`capture_stored_lambda` (`eval.rs:1032-1047`):** **ПОДТВЕРЖДЕНО по коду.** `active_common` клонируется (`cc.borrow().clone()` / `self.common_vars.clone()`) без `.fork_closures()`, поэтому хранимая лямбда в `common:`, захватывающая другую stateful-лямбду из `common_vars` через `captured_common`, делит с ней один `Rc<Closure>`. (При присваивании `c1 = cb; c2 = cb;` в `part1:` срабатывает `assign_var -> fork_if_shared`, но при прямом вызове `h()` и `cb()` из `common:` утечка остаётся.)
  4. **`Value::fork_if_shared` (`value.rs:957-970`):** **ПОДТВЕРЖДЕНО по коду.** Проверка `Rc::strong_count(rc) > 1` только на внешнем узле (`List`/`Tuple`/`Dict`/`Result`/`Struct`/`Enum`) даёт ранний возврат при `strong_count == 1` у внешнего контейнера, даже если внутри лежит `Rc<Closure>` со `strong_count > 1`.
  5. **Конструкторы `Result`/`Enum`/`Struct` и др. (`eval.rs:5434-5449, 8832-8844`):** **УТОЧНЕНИЕ/ЧАСТИЧНО:** В `ExprKind::StructLit` (`eval.rs:3462`) вызов `.fork_if_shared()` уже присутствует, тогда как `Ok`/`Err`/`Enum` (`eval.rs:5434-5449`) и `Result.map`/`map_err` (`8832-8844`) берут значение без `fork_if_shared()`. Присваивание `outer1 = [f]; outer2 = [f]` само по себе не течёт (`10 10` в WASM == Native), т.к. `ExprKind::List` (`eval.rs:3133`) уже вызывает `.fork_if_shared()`.

---

### Пункт 141 — `exec_aug_assign` (и `read_place`/`write_place`) не диспатчит `get:{name}`/`set:{name}` для свойств `HostModule`, ломая `r.value += "!"`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-HOST-PROP` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-HOST-PROP`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/eval.rs:2429-2550` (`exec_aug_assign`), в сравнении с `assign_target` (`eval.rs:2367-2377`) и `ExprKind::Attr` (`eval.rs:3089-3096`).
- **Доказательство (воспроизведено через Rust-пробу `MockSheets` + `run_project_with_host`):**
  - `r.value = r.value + "!"` (`assign_target` + `Attr`): `ok=true`, вывод `"hello!"`.
  - `r.value += "!"` (`exec_aug_assign`): `ok=false`, ошибка `"aoc! playground, строка 4: неизвестное поле «value»"`.
- **Сиблинг:** В `read_place` (`eval.rs:1770-1780`) и `write_place`/`with_place_mut` отсутствует поддержка `self.host_modules.contains(&s.module_id)` для составных мест вида `rs[0].value += "!"`.
- **Валидация фикса `review-neon.md`:** Ветка `HostModule` в `exec_aug_assign` должна быть вынесена перед `resolve_place`, вычислять `receiver` ровно один раз, читать через `get:{name}`, применять `apply_binop` и записывать через `set:{name}` (и предусмотреть поддержку в `read_place`/`write_place` для индексированных приёмников).

---

### Пункт 142 — `aoc_partial_cmp_depth`/`iter` откатываются на `total_cmp` + `Rc::ptr_eq` для `Struct`, `Enum`, `Result`, `Dict`, нарушая паритет `PartialOrd` на `NaN` и `-0.0`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-FLOAT-ORD-EQ` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-FLOAT-ORD-EQ`, **ПЕРЕСМОТР против `review-astra`: `🟠` → ПРИНЯТЬ**).
- **Локация:** `aoclang-wasm/src/value.rs:1182-1198` (`aoc_partial_cmp_depth`), `2121-2161` (`aoc_partial_cmp_leaf`), `2163-2198` (`aoc_partial_cmp_iter`).
- **Доказательство (воспроизведено WASM vs Native + прямая Rust-проба `HostValue::aoc_partial_cmp`):**
  1. Сравнение `S { x: nan }`, `E::V(nan)`, `Result::Ok(nan)`, `{"a": nan}` через `<, <=, >, >=` с `1.0` и `s1 <= s1`:
     - **WASM:** `S: false false true true` (`s1 < s1 == false, s1 <= s1 == true`!), `E: false false true true`, `Result: false false true true`, `Dict: false false true true`.
     - **Native:** `false false false false` для всех 4 типов (и `s1 <= s1 == false`).
     - Прямая проба `HostValue::aoc_partial_cmp`: `Struct=Some(Greater) Enum=Some(Greater) Result=Some(Greater) Struct_self=Some(Equal)`.
  2. Сравнение `S { x: -0.0 }` с `S { x: 0.0 }` через `<, <=, >, >=`:
     - **WASM:** `true true false false` (`total_cmp` считает `-0.0 < +0.0`).
     - **Native:** `false true false true` (`-0.0 == +0.0`).
- **Причина:** В отличие от `aoc_eq_depth` (`value.rs:1119-1174`), `aoc_partial_cmp_depth` и `aoc_partial_cmp_iter` разбирают только `Tuple` и `List`. Все остальные контейнеры попадают в `aoc_partial_cmp_leaf`, чья fallback-ветка `2159` возвращает `Some(lhs.aoc_cmp_depth(rhs, depth))` (использующую `f64::total_cmp` и `Rc::ptr_eq`-оптимизацию!).
- **Валидация фикса `review-neon.md`:** Добавить в `aoc_partial_cmp_depth` и `aoc_partial_cmp_iter` обработку `Struct`, `Enum`, `Result`, `Dict`, `Set` по аналогии с `aoc_eq_depth`: поля/варианты/значения сравниваются через `aoc_partial_cmp`, а в `Dict` ключи `OrdValue` сравниваются как `Ord` (`aoc_cmp_depth`) с последующим `aoc_partial_cmp` по значению, точно как `std::collections::BTreeMap::partial_cmp` в Rust.

---

### Пункт 143 — Трекинг живых `for`-циклов пропускает `captured_locals` сохранённых лямбд, не снапшотит rebind для `captured_locals`/`captured_common` и смешивает `CapturedCommon` с `Common` через `scope_idx: None`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-FOR-TRACKING` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-FOR-TRACKING`, **ПЕРЕСМОТР против `review-astra`: `🟠` → ПРИНЯТЬ**).
- **Локация:** `aoclang-wasm/src/eval.rs:132-146, 1551-1567, 1584-1589, 1625-1637, 2676-2691, 2724-2734`.
- **Поэлементная проверка и воспроизведение (WASM vs Native):**
  1. **`captured_locals` не регистрируется в `exec_for_inner` (`eval.rs:2676-2691`):** **Подтверждено эмпирически.** Замыкание, захватившее `zs = [1, 2, 3]` и делающее `for z in zs: if z == 1: zs.append(4)`:
     - **WASM:** `[1, 2, 3]` (итерация идёт по статичному снимку через `collect_iter_items`).
     - **Native:** `[1, 2, 3, 4]`.
  2. **`assign_var` (`eval.rs:1584-1588`) и `assign_aug_var` (`1625-1637`) не вызывают `notify_rebind` при переприсваивании `captured_locals` / `captured_common`:** **Подтверждено по коду.** Регистрация `LiveLoopRoot::CapturedCommon` есть (`2684-2687`), но при переприсваивании внутри замыкания снимок старой коллекции не фиксируется в `LoopSourceWatcher.saved`.
  3. **Коллизия `scope_idx: None` между `Common` и `CapturedCommon` (`eval.rs:2724-2727` и `1551-1555`):** **Подтверждено по коду.** Оба корня записываются в `LoopSourceWatcher` с `scope_idx: None`, а `notify_rebind` при `scope_idx == None` читает `self.common_vars.get(name)` (`eval.rs:1554`) вместо `self.frames[frame_idx].captured_common`, подменяя/игнорируя срез окружения.
- **Валидация фикса `review-neon.md`:** Хранить в `LoopSourceWatcher` различающий enum `WatcherRoot` (`FrameScope { frame_idx, scope_idx } | CapturedLocal { frame_idx } | CapturedCommon { frame_idx } | Common`) вместо `Option<usize>`, добавить поиск в `frame.captured_locals` внутри `exec_for_inner`, и вызывать `notify_rebind` во всех ветках записи `assign_var`/`assign_aug_var`.

---

### Пункт 144 — Унарный минус игнорирует `OverflowPolicy::Saturating` на `i64` и не поддерживает `Value::SizedInt` (и политику переполнения) на кортежах/списках (`-(1i32, 2i32)` падает в рантайме)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/eval.rs:3172-3223`.
- **Поэлементная проверка и воспроизведение (WASM vs Native):**
  1. **`Value::Int` (`eval.rs:3172-3181`):** проверяется только `OverflowPolicy::Checked`, остальные режимы откатываются на `n.wrapping_neg()`. При `overflow = "saturating"` и `a = -9223372036854775807 - 1`:
     - **WASM:** `-9223372036854775808`.
     - **Native (`codegen/mod.rs:6620`):** `9223372036854775807` (`i64::MAX`).
  2. **`Value::Tuple` (`eval.rs:3185-3201`):** отсутствует ветка `Value::SizedInt` → падает с ошибкой рантайма:
     - `a = (5 as i32, -3 as i32); -a`:
       - **WASM:** ошибка `"унарный минус для нечислового кортежа"`.
       - **Native (`codegen/mod.rs:6601-6609`):** `(-5, 3)`.
     - Примечание по `OverflowPolicy` для `Tuple`: в текущем `codegen/mod.rs:6601-6609` нативный кодоген сам генерирует `(-__u.0, -__u.1)` без учёта `Checked`/`Saturating`, но в WASM `SizedInt` полностью сломан даже в базовом случае.
  3. **`Value::List` (`eval.rs:3202-3223`):** по инференсу типов (`aoclang-core/src/infer/mod.rs:8979-9000`) `UnOp::Neg` не допускает `Type::List`, то есть эта ветка в WASM является недостижимым legacy-кодом для корректно типизированных программ.

---

### Пункт 145 — `apply_f32_binop` аварийно останавливается на делении/остатке на 0 и использует евклидов `fmod` вместо IEEE-754 `/` и `%`, а `apply_float_binop` вызывает `fdiv`/`fmod` даже в `NoStd` (расхождение с нативной кодогенерацией)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/eval.rs:4547-4591` (`apply_float_binop`, `apply_f32_binop`), в сравнении с `aoclang-core/src/codegen/mod.rs:10298-10339`.
- **Поэлементная проверка и воспроизведение (WASM vs Native):**
  1. **`apply_f32_binop` (`eval.rs:4570-4581`):** для `/` и `%` бросает `"деление на ноль"` при `b == 0.0`, а `%` считает через Евклидов `stdlib::fmod(...) as f32`. Native кодоген генерирует сырые IEEE `({a} / {b})` и `({a} % {b})`.
     - `-5.0f32 % 3.0f32` и `1.0f32 / 0.0f32`:
       - **WASM:** `1.0`, затем ошибка `"деление на ноль"`.
       - **Native:** `-2.0` и `inf`.
  2. **`apply_float_binop` (`eval.rs:4552-4553`):** безусловно вызывает `stdlib::fdiv` / `stdlib::fmod` даже в `CompileProfile::NoStd`, тогда как `codegen/mod.rs:10300-10305, 10331-10336` для `NoStd` генерирует сырые `({a} / {b})` и `({a} % {b})`.
     - Программа `profile = "no_std"` с `test`: `-5.0 % 3.0 == -2.0` и `1.0 / 0.0 > 1e300`:
       - **WASM:** падает на `"assert не выполнено: 1.0 == -2.0"`.
- **Сиблинг:** `geom.rs:2831` (`eval_tuple_binop`) на `F32`-кортежах также вызывает `stdlib::fdiv`.
- **Валидация фикса `review-neon.md`:** `Evaluator` уже имеет поле `self.profile: CompileProfile` (`eval.rs:240`), так что в `apply_float_binop` при `self.profile == CompileProfile::NoStd` достаточно выполнять `a / b` и `a % b` (и аналогично `a / b`, `a % b` в `apply_f32_binop` для всех профилей).

---

### Пункт 146 — `analyze_project_pipeline` запускает `check_wasm_native_ffi` на корневом модуле до `prune_when_program`, отвергая мёртвые платформо-зависимые ветки `when`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-WHEN-PRUNE` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-WHEN-PRUNE`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/lib.rs:2798-2807` (`compile_project_pipeline`); сиблинги: `lib.rs:1790` (`analyze_pipeline`) и fallback Core-проверки `lib.rs:1772, 2774`.
- **Доказательство (воспроизведено через Node `run_project_json(..., "core")`):**
  Код `when os = "linux": import rust::std::fs` + `fn main(): print(1)`:
  - `check_wasm_native_ffi` на строке `2798` срабатывает раньше `build_vfs_module_graph` (`2806`), который вызывает `module_graph::prune_when_program(&mut program, opts)` (`2659`).
  - **WASM:** отклонён с `E_WASM_NATIVE_FFI`.
- **Сиблинги:**
  1. Однофайловый `analyze_pipeline` (`lib.rs:1790`) вообще не вызывает `module_graph::prune_when_program` перед `check_wasm_native_ffi`.
  2. Core-fallback при ошибке AoC-парсинга (`lib.rs:1772, 2774`) тоже проверяет `&core_prog` без обрезки `when`.
- **Валидация фикса `review-neon.md`:** Перенос `prune_when_program` перед `check_wasm_native_ffi` нужно применить не только в `compile_project_pipeline`, но и в `analyze_pipeline` и в обоих Core-fallback путях.

---

### Пункт 147 — Все 10 inline step-коллбэков в комбинаторике, `divisors`, `toposort`, `max_clique`, `period`/`period_len` пропускают `HostModule::checkpoint()` при `max_steps == u32::MAX`, ломая кооперативную отмену
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-WASM-STEP-MEM` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P2`, `RC-WASM-STEP-MEM`, оценка `review-astra`: `🟡`).
- **Локация:** 10 мест в `aoclang-wasm/src/eval.rs`:
  `6914` (`permutations`), `6951` (`combinations`), `6988` (`comb_rep`), `7073` (`choices`), `7108` (`subsets`), `7222` (`divisors`), `7956` (`toposort`), `8057` (`max_clique`), `9965` (`eval_period_len`), `9986` (`eval_period`). Других мест с `let max_steps = self.max_steps` в `eval.rs` нет.
- **Доказательство (воспроизведено через Rust-пробу с `MockSheets::checkpoint()` при `max_steps = u32::MAX`):**
  - `for i in 0..5:` (контроль через `self.tick()`): `checkpoints=13`, `loop_prog=6`.
  - `permutations([1..=7])` (5040 перестановок): `checkpoints=2` (только 2 тика инструкций на верхнем уровне, **0** внутри алгоритма).
  - `combinations([1..=15], 5)` (3003 сочетаний): `checkpoints=2`.
  - `divisors(1000000007)` (~31 622 шагов решета): `checkpoints=2`.
  - `comb_rep`, `choices`, `subsets`, `toposort`, `max_clique`, `period_len`, `period`: во всех 10 случаях внутри алгоритмов `checkpoints = 0` сверх стейтмент-тиков.
- **Комментарий к `review-astra` (`🟡`):** Влияет исключительно на кооперативную отмену/прогресс хоста при `max_steps == u32::MAX`; приоритет `P2` справедлив.

---

### Пункт 148 — `BinOp::Pow` для sized-int игнорирует `OverflowPolicy::Saturating` и падает на промежуточном переполнении `i128`/`u128` под `Wrapping`/`CargoDefault`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/stdlib.rs:299-316` (signed) и `360-374` (unsigned).
- **Доказательство (воспроизведено WASM vs Native при `overflow = "saturating"` и `"wrapping"`):**
  `a = 10i8 ** 3i8`, `b = 10i128 ** 50i128`:
  - `overflow = "saturating"`:
    - **Native:** `127 170141183460469231731687303715884105727` (`i128::MAX`).
    - **WASM:** падает с ошибкой `"переполнение при возведении в степень"` (на `10i128 ** 50` срабатывает `x.checked_pow(exp)?`, а на `10i8 ** 3` при `1000`, помещающемся в `i128`, строка `324` оборачивает через `wrap_signed` в `-24` вместо насыщения в `127`!).
  - `overflow = "wrapping"`:
    - **Native:** `-145682710432894215833054899977569959936`.
    - **WASM:** падает с ошибкой `"переполнение при возведении в степень"`.
- **Валидация фикса `review-neon.md`:** Реализовать ветвление по `OverflowPolicy` аналогично `codegen/mod.rs:10366-10381`, учитывая разрядность `kind` (`wrapping_pow` по маске ширины, `saturating_pow` с `.clamp(min, max)` / `.min(max)` и обработкой переполнения `i128::checked_pow` при насыщении через знак/чётность, и `checked_pow` с проверкой границ типа для `Checked`).

---

### Пункт 149 — `pair_with_sum` складывает `sorted[l] + sorted[r]` в `i64` (паника в debug, оборачивание и ложный `None` в release)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `pair_with_sum` складывает `sorted[l] + sorted[r]` в `i64`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** Подтверждено в `kb/rust/src/seq.rs:93`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/seq.rs:87-100`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `pair_with_sum(&[i64::MAX, i64::MAX], 0)` → паника `attempt to add with overflow` (`kb/rust/src/seq.rs:93:15`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-INT-OVERFLOW`. Приоритет: **P2**.
- **План исправления:** В `kb/rust/src/seq.rs:93` складывать и сравнивать в `i128`: `(i128::from(sorted[l]) + i128::from(sorted[r])).cmp(&i128::from(target))`.

---

### Пункт 150 — `grid::intersect` переводит `i128` векторные произведения в `f64` до проверки `[0, 1]` (ложные пересечения непересекающихся отрезков масштаба `10^8`) и вычитает координаты в `i64`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `grid::intersect` переводит `i128` векторные произведения в `f64` до проверки `[0, 1]` и вычитает координаты в `i64`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. Потеря точности `f64` на масштабе `10^8` даёт ложные пересечения: **Confirmed** (`grid.rs:250-252`).
  2. Вычитание `b.0 - a.0`, `c.0 - a.0` в `i64` переполняется/паникует: **Confirmed** (`grid.rs:242, 249`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/grid.rs:241-257`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): на непересекающихся отрезках `(0,0)->(10^8,0)` и `(10^8,-1)->(10^8+1,10^9-1)` вернул `Some((100000000.0, 0.0))`; на `(i64::MIN, 0)->(i64::MAX, 0)` паника `attempt to subtract with overflow` (`grid.rs:242:20`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-INT-OVERFLOW`. Приоритет: **P2**.
- **План исправления:** В `kb/rust/src/grid.rs:241-257` перевести вычитание векторов в `i128`, проверять `t_num`/`u_num` в `[0, denom]` (или `[denom, 0]` при `denom < 0`) в целой арифметике до преобразования в `f64` (и учитывать, что для координат `~10^18` `cross` в `i128` требует `checked_mul` или ограничения масштаба).

---

### Пункт 151 — `count_around` и `ray` используют непроверенное сложение `i64` (в отличие от `neighbors4`/`neighbors8`), а `ray` зацикливается на `d == (0, 0)`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `count_around` и `ray` используют непроверенное сложение `i64`, а `ray` зацикливается на `d == (0, 0)`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. `count_around` (`grid.rs:139`) паникует на `p.0 + dx` при `i64::MAX`: **Confirmed**.
  2. `ray` (`grid.rs:122, 126`) паникует на `p.0 + d.0` при `i64::MAX`: **Confirmed**.
  3. `ray` при `d == (0, 0)` зацикливается бесконечно: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/grid.rs:121-143`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): паники переполнения в `count_around` (`139:27`) и `ray` (`122:20`), а `ray(&g, (0, 0), (0, 0)).take(5)` → `[(0,0); 5]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-INT-OVERFLOW`. Сиблинги `neighbors4`/`neighbors8` (`grid.rs:103, 111`) уже используют `checked_add`. Приоритет: **P2**.
- **План исправления:** Использовать `checked_add` в `count_around` и `ray`, и проверять `d != (0, 0)` в `ray` (возвращать пустой итератор или `assert!`).

---

### Пункт 152 — `mat_mul` накапливает сумму `i128`-произведений без промежуточного взятия по модулю `m` (переполнение `i128`), а `mat_pow(a, 0, 1)` возвращает `1` вместо `1 % m`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `mat_mul` накапливает сумму `i128`-произведений без промежуточного `% m`, а `mat_pow(a, 0, 1)` возвращает `1` вместо `1 % m`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. Переполнение `i128` в `mat_mul` (`math.rs:305`): **Confirmed**.
  2. `mat_pow(a, 0, 1)` возвращает `1` вместо `0` (`math.rs:319`): **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/math.rs:298-329`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `mat_mul` на матрицах `20x20` из `3e18` паникует в `math.rs:305:17`; `mat_pow([[5]], 0, 1)` возвращает `[[1]]`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-INT-OVERFLOW`. Приоритет: **P2**.
- **План исправления:** В `mat_mul` проверять `assert!(m > 0)`, редуцировать сомножители по `rem_euclid(m as i128)` и аккумулятор `(acc + prod) % m128` на каждом шаге `k`; в `mat_pow` ставить `row[i] = (1i64).rem_euclid(m)`.

---

### Пункт 153 — `math::extrapolate` молча усекает `i128` через `as i64` и вычисляет конечные разности в `i64`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `math::extrapolate` молча усекает `i128` через `as i64` и вычисляет конечные разности в `i64`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:**
  1. Конечные разности `w[1] - w[0]` в `i64` (`math.rs:142`): **Confirmed**.
  2. Тихое усечение `sum as i64` (`math.rs:152`): **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/math.rs:137-153`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `extrapolate(&[0, MAX/2, -MAX/2], 3)` → паника `math.rs:142:40`; `extrapolate(&[0, 1e9, 2e9], 1e10)` → `-8446744073709551616`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-INT-OVERFLOW`. Приоритет: **P2**.
- **План исправления:** Вести `diff`/`coeffs` в `i128` с `checked_sub`, обновлять `binom` через `checked_mul`/`gcd` и проверять `sum` через `checked_add` и `i64::try_from(sum).expect(...)`.

---

### Пункт 154 — `math::crt` (а также `mat_pow`, `subtract_all`, `transpose_lines`) вызывает приватные хелперы вне тела функции, которые `build.py` `AUTO:code` не включает, делая фрагменты в `algorithms.md` некомпилируемыми
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Medium — `math::crt` (и `mat_pow`, `subtract_all`, `transpose_lines`) вызывает внешние приватные хелперы, не включаемые `build.py` `AUTO:code`, делая фрагменты в `algorithms.md` некомпилируемыми.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** Подтверждено для `math::crt` (`gcd128`, `mod_inverse128`, `mul_mod_u128`), `math::mat_pow` (`mat_mul`), `interval::subtract_all` (`subtract`), `grid::transpose_lines` (`transpose`): **Confirmed**. *(Плюс `algorithms.md` содержит устаревшие `crt` и `max_overlap`.)*
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/math.rs:66-132, 315-329`; `kb/rust/src/interval.rs:47-71`; `kb/rust/src/grid.rs:196-211`; `kb/algorithms.md`.
- **Воспроизведение и результат:**
  - Python (`probe_kb.py`): `build.rust_source("math", "crt")` не включает `gcd128`/`mod_inverse128`/`mul_mod_u128`; `mat_pow`/`subtract_all`/`transpose_lines` ссылаются на функции, отсутствующие в `algorithms.md`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-TOOLS`. Приоритет: **P3**.
- **План исправления:** Вложить приватные хелперы внутрь `crt`, добавить недостающие `AUTO:code` (или вложить хелперы) для `mat_mul`/`subtract`/`transpose`, и перегенерировать `kb/algorithms.md` через `build.py`.

---

### Пункт 155 — `kill()` во время пост-трап респавна воркера реджектит `runSuite()` вместо `{ cancelled: true }`; `dispose()` и `hasActiveSuiteRun()` гоняются с окном респавна
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `kill()` во время пост-трап респавна реджектит `runSuite()` вместо возврата `{ cancelled: true }` — **Confirmed** (`wasmWorkerRunner.ts:258-310, 537-556`).
  2. `hasActiveSuiteRun()` возвращает `false` во время пост-трап респавна — **Confirmed** (`wasmWorkerRunner.ts:119-124`, т.к. запись `RUN_SUITE` удалена в `206`).
  3. `dispose()` оставляет ожидающие операции/респавн висеть или не завершёнными чисто — **Confirmed** (`wasmWorkerRunner.ts:558-566` очищает `pending` без reject/resolve).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/adapters/wasmWorkerRunner.ts:119-124, 206, 258-310, 422-426, 537-566`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #155: kill() during post-trap respawn rejects runSuite; hasActiveSuiteRun is false during respawn; dispose hangs pending 24ms` (exit 0).
  - При `WORKER_TRAP` с последующим `kill()` до резолва `INIT` промис `runSuite()` отклоняется вместо `{ cancelled: true }`; во время `INIT` респавна `hasActiveSuiteRun()` возвращает `false` (позволяя `lint()` пролезть); после `dispose()` ожидающий `runSuite()` остаётся незавершённым (`pending`).
- **Подтверждённая первопричина:** В `handleWorkerTrap` обработчик ошибки `respawnPromise` (`302-308`) не проверяет `capturedEpoch !== this.epoch`, `RUN_SUITE` удаляется из `this.pending` до завершения респавна (ломая `hasActiveSuiteRun()`), а `dispose()` стирает `this.pending` без завершения ожидающих промисов.
- **Группа `RC-*`:** `RC-DEV-WASM-LIFECYCLE`
- **Проверенные сиблинги:** `hasActiveSuiteRun()` в `lint()` (`422, 426`), `scheduleWarmRespawn()` (`157`), `kill()` (`537-556`), `dispose()` (`558-566`).
- **Валидированный приоритет:** `P1`
- **Валидированный план исправления:**
  - Завести флаг/состояние активного респавна сюита (например `activeSuiteRespawn`) и учитывать его в `hasActiveSuiteRun()`.
  - В `catch` респавна (`302-308`) проверять `capturedEpoch !== this.epoch`: если эпоха сменилась из-за `kill()`, завершать `entry.resolve({ results: [], cancelled: true })` (если `disposed` — отклонять явной ошибкой).
  - **Поправка к `review-neon.md`:** В `dispose()` недостаточно просто «отклонять pending-записи» без явного reject для `INIT`: именно отклонение `INIT` разблокирует `respawnPromise` в `handleWorkerTrap` (`284`), иначе `runSuite()` зависнет навсегда; для `RUN_SUITE` в `dispose()` следует отклонять или резолвить согласованно.

---

### Пункт 156 — `handleMessage` отбрасывает `WORKER_TRAP` для уже истёкших по таймауту `LINT`/`CHECK` (оставляя отравленный воркер привязанным), а ошибка `INIT` при тёплом респавне оставляет неинициализированный воркер
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `handleMessage` отбрасывает `WORKER_TRAP` для уже истёкших по таймауту `LINT`/`CHECK`, оставляя отравленный воркер привязанным — **Confirmed** (`wasmWorkerRunner.ts:131-138, 319-320, 383`).
  2. `ERROR` на запрос `INIT` (в т.ч. при тёплом респавне) оставляет `this.worker` неинициализированным и приводит к `"WASM module has not been initialized yet"` на следующем вызове — **Confirmed** (`wasmWorkerRunner.ts:157, 259, 394-398, 429, 457, 490`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/adapters/wasmWorkerRunner.ts:131-138, 157, 259, 317-320, 383-398, 429, 457, 490`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #156: WORKER_TRAP for timed-out LINT is ignored leaving poisoned worker; INIT ERROR leaves uninitialized worker 18ms` (exit 0).
  - После таймаута `LINT` (`reqId` удалён, воркер оставлен живым) приход `WORKER_TRAP` с этим `reqId` отбрасывается на строке `320` и респавн не запускается; при `ERROR` в ответ на `INIT` `terminateCurrentWorker()` не вызывается, а `init()` с проглатыванием ошибки оставляет живой неинициализированный `this.worker`, на который затем отправляются `LINT`/`CHECK`/`RUN_SUITE`.
- **Подтверждённая первопричина:** Преждевременный выход `if (!entry) return;` стоит до обработки фатального сообщения `WORKER_TRAP`, а при `ERROR` от `INIT` воркер не уничтожается.
- **Группа `RC-*`:** `RC-DEV-WASM-LIFECYCLE`
- **Проверенные сиблинги:** Все типы входящих сообщений в `handleMessage` (`WORKER_TRAP`, `ERROR`), а также вызывающие `init()` (`scheduleWarmRespawn`, `handleWorkerTrap`, `lint`, `check`, `runSuite`).
- **Валидированный приоритет:** `P1`
- **Валидированный план исправления:**
  - Перенести обработку `WORKER_TRAP` (с проверкой, что сообщение пришло от актуального инстанса воркера, а не от старого/убитого) до `if (!entry) return;`, чтобы при `entry === undefined` отравленный воркер принудительно перезапускался через `terminateCurrentWorker()` + `scheduleWarmRespawn()`.
  - При `msg.type === 'ERROR'` и `entry.kind === 'INIT'` вызывать `this.terminateCurrentWorker()` перед `entry.reject(...)` (и не допускать в `lint`/`check`/`runSuite` использования воркера при незавершённом `init`).

---

### Пункт 157 — Методы `Slice`/`Array` (`.len`, `.is_empty`, `.get`, `.split_at_checked`) и индексация/`for`-итерация `Bytes`/`Slice`/`Array` отсутствуют в `ReceiverKindSchema`, `builtinsCatalog` и `typeResolver` (нарушение паритета каталога из `.agents/skills/aoclang-dev/SKILL.md`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. Отсутствие `'Slice'` и `'Array'` и их методов (`.len`, `.is_empty`, `.get`, `.split_at_checked`) в `ReceiverKindSchema`, `builtinsCatalog` и `typeResolver` — **Confirmed** (`schemas.ts:253-289`, `builtinsCatalog.ts:346-667`, `typeResolver.ts:1236-1712, 4142-4172, 4513-4581`; сверено с `aoclang-core/src/infer/collections.rs:4134-4150` и `infer/mod.rs:9257-9280`).
  2. Отсутствие индексации/срезов/циклов `for` для `Bytes`/`Slice`/`Array` в `typeResolver` — **Confirmed** (`typeResolver.ts:1781-1786, 2558-2575, 2867-2893, 3185-3208`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/core/domain/schemas.ts:253-289`; `devtools/src/core/advisor/builtinsCatalog.ts:649-667`; `devtools/src/editor/typeResolver.ts:1236-1712, 1781-1786, 2553-2576, 2867-2893, 3166-3212, 4101-4172, 4513-4581`; `.agents/skills/aoclang-dev/SKILL.md:28`; сверка с `aoclang-core/src/infer/collections.rs:4134-4150` и `infer/mod.rs:7546, 9257-9280`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #157: ReceiverKindSchema, builtinsCatalog, and typeResolver gaps for Slice/Array/Bytes 6ms` (exit 0).
  - `ReceiverKindSchema.safeParse('Slice').success === false`, `safeParse('Array').success === false`; в `AOCLANG_MEMBERS` нет методов `Slice`/`Array`; `inferExprType` для индексации `Bytes`, `[int; 3]` и `&[int]` возвращает `Unknown`.
- **Подтверждённая первопричина:** При добавлении `Bytes`, `Slice` и `Array` в `aoclang-core` и обновлении `Bytes` в `builtinsCatalog` виды `Slice`/`Array` и операции индексации/среза/итерации не были синхронизированы с `devtools/src/editor` по чек-листу паритета `SKILL.md:28`.
- **Группа `RC-*`:** `RC-DEV-EDITOR-PARITY`
- **Проверенные сиблинги:** `inferPipeStepOutput` (`typeResolver.ts:2558-2575` — постфиксные индексация/срез в пайпах!), `instantiateTemplate` (`4101-4128`), `receiverSectionLabel` (`4513-4581`), `aoclangCompletion.ts` и `aoclangHover.ts` (используют `listMembersForReceiver`/`inferMethodReturnType`/`isReceiverKindWithMembers`), `Bytes.contains`/`to_list` (`aoclang-core/src/codegen/data.rs:3637-3642` — в `infer` не принимаются, поэтому в каталог `Slice`/`Array` вносить нужно только `len`, `is_empty`, `get`, `split_at_checked`).
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:**
  - Добавить `'Slice'` и `'Array'` в `ReceiverKindSchema` (`schemas.ts:253-289`), `AOCLANG_MEMBERS` (`builtinsCatalog.ts`: методы `len`, `is_empty`, `get`, `split_at_checked`), `isReceiverKindWithMembers` (`typeResolver.ts:4142-4172`), `receiverSectionLabel` (`4513-4581`) и `inferMethodReturnType` (`1236-1712`).
  - **Дополнения к пропущенному в `review-neon.md`:**
    1. Расширить `instantiateTemplate` (`4101-4128`) шаблонами `'T?'` (для `get` → `Opt<T>`) и `'([T], [T])?'` (для `split_at_checked` → `Opt<(Slice<T>, Slice<T>)>`).
    2. Поддержать индексацию/срез `Bytes` (индекс → `u8`, срез → `Bytes`) и `Slice`/`Array` (индекс → `elem`, срез → `Slice<elem>`) не только в `inferExprTypeInternal` (`2867-2893`), но и в сиблинге `inferPipeStepOutput` (`2558-2575`) и в `listItemOf` (`1781-1786`).
    3. В `bindLoopPattern` (`3185-3208`) поддержать `Slice`/`Array`/`Bytes`, причём в 2-переменном цикле `for i, x in ...` переменная индекса `i` должна получать тип `usize` (`T_USIZE`) согласно `aoclang-core/src/infer/mod.rs:7546`.

---

### Пункт 158 — `isSymbolVisibleInScope` возвращает `true` по умолчанию для неизвестных скоупов, утекая локалы `test #N` и не-корневых VFS-модулей `module #N` в автодополнение/hover корня
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `isSymbolVisibleInScope` возвращает `true` в fallback-ветке для неизвестных скоупов (`test #N`, `module #N`) — **Confirmed** (`typeResolver.ts:1019-1030`; `aoclang-wasm/src/lib.rs:633-646, 708`).
  2. Локальные переменные из `test` и не-корневых VFS-модулей утекают в автодополнение/hover корня — **Confirmed** (`aoclangCompletion.ts:366, 497`, `aoclangHover.ts:247, 314`, `typeResolver.ts:3835`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/editor/typeResolver.ts:1019-1030, 3835`; `devtools/src/editor/aoclangCompletion.ts:366, 497`; `devtools/src/editor/aoclangHover.ts:247, 314`; `aoclang-wasm/src/lib.rs:633-646, 708`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #158: isSymbolVisibleInScope leaks test #N and module #N symbols into root completion/hover 1ms` (exit 0).
  - `isSymbolVisibleInScope('test #0', 'part 1', 1)` и `isSymbolVisibleInScope('module #2', 'global', 1)` оба возвращают `true`, и `buildTypeEnvironment` добавляет эти локалы в доступные идентификаторы корневого модуля.
- **Подтверждённая первопричина:** Разрешающая ветка по умолчанию `return true;` в `isSymbolVisibleInScope` пропускает форматы скоупов `test #N` и `module #N`.
- **Группа `RC-*`:** `RC-DEV-EDITOR-PARITY`
- **Проверенные сиблинги:** Все ветки `isSymbolVisibleInScope` (`part 1`, `part 2`, `fn`, `global`, fallback) и все потребители (`typeResolver.ts:3835`, `aoclangCompletion.ts`, `aoclangHover.ts`).
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Заменить финальный `return true;` в `isSymbolVisibleInScope` (`typeResolver.ts:1029`) на `return false;` (и при необходимости явно обрабатывать внутренние правила видимости для текущего `test #N` при активном курсоре внутри `test`-блока).

---

### Пункт 159 — `removeRecord` не удаляет ключи из `LEGACY_MAP_KEY`, из-за чего удалённые/вытесненные записи (в т.ч. `personalInput`) «воскресают» в `getRecord` и не освобождают квоту; `getRecord` использует `in` без проверки own-property
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `High` | `review-astra.md`: `🟢` (в отчёте `review-astra.md` отнесено к `P0`)
- **Разбор подпунктов:**
  1. `removeRecord` не удаляет ключ из `LEGACY_MAP_KEY[ns]`, вызывая «воскрешение» старых/удалённых записей (`personalInput` и др.) в `getRecord` и не освобождая квоту — **Confirmed** (`chromeStorageVault.ts:83, 104-117, 172, 186-188`).
  2. `getRecord` использует `id in legacyMap` без `Object.prototype.hasOwnProperty.call` — **Confirmed** (`chromeStorageVault.ts:83, 172`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/adapters/chromeStorageVault.ts:10-16, 83, 104-117, 172, 186-188`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #159: removeRecord leaves LEGACY_MAP_KEY intact causing resurrection & prototype key lookup via in 0ms` (exit 0).
  - После сохранения новой записи через `setRecord` поверх старой в `LEGACY_MAP_KEY` и вызова `removeRecord` последующий `getRecord` возвращает старое значение из `LEGACY_MAP_KEY`; вызов `getRecord('code', 'toString')` на `InMemoryStorageVault` падает с `SyntaxError: "undefined" is not valid JSON` (через `toPlainJson`), а в `ChromeStorageVault` возвращает функцию `Object.prototype.toString`.
- **Подтверждённая первопричина:** `removeRecord` в обоих классах (`ChromeStorageVault` и `InMemoryStorageVault`) удаляет только новый ключ `${ns}:${id}`, оставляя `LEGACY_MAP_KEY[ns]`, а чтение legacy-карты проверяет `id in legacyMap`.
- **Группа `RC-*`:** `RC-DEV-VAULT`
- **Проверенные сиблинги:** Оба класса (`ChromeStorageVault` и `InMemoryStorageVault`), все 5 пространств имён в `LEGACY_MAP_KEY` (`codeByDay`, `customTestsByDay`, `personalInputByKey`, `submittedAnswersByKey`, `dayTitlesByKey`).
- **Валидированный приоритет:** `P0`
- **Валидированный план исправления:** В `removeRecord` для обоих классов при наличии `LEGACY_MAP_KEY[ns]` также удалять свойство `id` из legacy-карты (или удалять пустую карту целиком) и использовать `Object.prototype.hasOwnProperty.call(legacyMap, id)` при всех обращениях к `legacyMap` (включая `getRecord`, `setRecord`/миграцию и `removeRecord`).

---

### Пункт 160 — Префиксная проверка origin подделывается (например `https://adventofcode.com.evil.tld`), отсутствует счётчик поколений навигации (`navSeq`), `background.ts` fail-open при отсутствии `port.sender?.id`, а `isAllowedAocTabUrl` не проверяет `parsed.port === ''`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `High` | `review-astra.md`: `🔴`
- **Разбор подпунктов:**
  1. Префиксная проверка `chromeAocPageClient.ts:135` (`!url.startsWith('https://adventofcode.com')`) пропускает поддельный домен вроде `https://adventofcode.com.evil.tld/...` и запускает `ensurePortConnected()` / `PANEL_RELAY` ретраи — **Confirmed** (`chromeAocPageClient.ts:135`).
  2. Утверждение о реальном «обходе ограничений origin» для чтения/инъекции на поддельном домене — **Rejected / Преувеличено** (`devtools/wxt.config.ts:16` задаёт `host_permissions: ['https://adventofcode.com/*']`, `devtools/entrypoints/aoc.content.ts:205` — контентный скрипт инъектируется только на `https://adventofcode.com/*`, что подтверждает контр-пример `review-astra.md`).
  3. Отсутствует счётчик поколений навигации (`navSeq`) в `attemptSync` — **Confirmed** (`chromeAocPageClient.ts:143-162`: устаревший ответ `getSnapshot()` дня 1 может перезаписать состояние после перехода на день 2).
  4. `background.ts:26` fail-open при отсутствии `port.sender?.id` — **Confirmed** (`devtools/entrypoints/background.ts:26` vs `background.ts:53` и `aoc.content.ts:252`).
  5. `isAllowedAocTabUrl` (`mv3Policy.ts:14`) не проверяет `parsed.port === ''` — **Confirmed** (`devtools/src/core/messaging/mv3Policy.ts:14`: `https://adventofcode.com:8443/2026/day/1` проходит).
- **Итоговый вердикт:** `ПРИНЯТЬ ЧАСТИЧНО`
- **Точные места в репозитории:** `devtools/src/adapters/chromeAocPageClient.ts:131-167`; `devtools/src/core/messaging/mv3Policy.ts:10-18`; `devtools/entrypoints/background.ts:26, 53`; `devtools/entrypoints/devtools/main.ts:59`; `devtools/wxt.config.ts:16`; `devtools/entrypoints/aoc.content.ts:205, 252`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #160: prefix bypass in chromeAocPageClient, missing port check in isAllowedAocTabUrl, navSeq race, and fail-open sender check in background.ts 2ms` (exit 0).
  - `isAllowedAocTabUrl('https://adventofcode.com:8443/2026/day/1') === true`; `chrome.tabs.onUpdated` на `https://adventofcode.com.evil.tld/2026/day/1` триггерит `PANEL_RELAY` RPC и ретраи; перекрытие `tabs.onUpdated` со старой задержкой `getSnapshot()` эмитит снимок дня 1 поверх дня 2; `runtime.onConnect` с `sender.id = undefined` проходит в `background.ts:26`.
- **Подтверждённая первопричина:** Разные точки MV3 используют несогласованные проверки URL вместо единого строгого `isAllowedAocTabUrl`, проверка порта отсутствует, асинхронный `attemptSync` не имеет `navSeq`, а `onConnect` ослабляет проверку `port.sender?.id`. Реальная эксфильтрация с `evil.tld` тем не менее заблокирована декларацией `host_permissions` и `matches` манифеста.
- **Группа `RC-*`:** `RC-DEV-MV3-SEC`
- **Проверенные сиблинги:** `devtools/entrypoints/devtools/main.ts:59` (`url.startsWith(`${AOC_ORIGIN}/`) || url === AOC_ORIGIN` — также стоит унифицировать через `isAllowedAocTabUrl`), `background.ts:53`, `aoc.content.ts:252`.
- **Валидированный приоритет:** `P2` (снижен с `High` из-за блокировки эксфильтрации манифестом MV3)
- **Валидированный план исправления:**
  - В `isAllowedAocTabUrl` (`mv3Policy.ts:14`) добавить `&& parsed.port === ''`.
  - В `chromeAocPageClient.ts:135` и `devtools/entrypoints/devtools/main.ts:59` заменить строковые проверки префикса на `isAllowedAocTabUrl(url)`.
  - Добавить монотонный `navSeq` в `chromeAocPageClient.ts` вокруг `attemptSync` и сбрасывать/проверять его в `.then`/`.catch`.
  - В `background.ts:26` сделать проверку fail-closed: `if (!isTrustedExtensionSender(port.sender?.id, chrome.runtime.id))` (как в `background.ts:53`).

---

### Пункт 161 — Жёсткий 10-секундный таймаут `api.create()` не отписывает `downloadprogress` и не уничтожает поздно созданный `Translator`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. 10-секундный `withTimeout(api.create(...), CREATE_TIMEOUT_MS)` не отписывает `downloadprogress` (продолжая мутировать `lastProgress` и звать `onProgress`) — **Confirmed** (`devtools/src/core/translator/chromeTranslator.ts:213-236`).
  2. Поздно разрешившийся промис `api.create()` не уничтожает созданный инстанс `Translator` — **Confirmed** (`chromeTranslator.ts:213-258`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/core/translator/chromeTranslator.ts:213-258`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #161: ChromeBuiltInTranslator create timeout retains downloadprogress listener and leaks late Translator instance 1ms` (exit 0).
  - После таймаута `CREATE_TIMEOUT_MS` (10s) коллбэк `downloadprogress` продолжает вызывать `onProgress`, а последующий resolve `api.create()` возвращает инстанс без вызова `destroy()`.
- **Подтверждённая первопричина:** `withTimeout` бросает ошибку таймаута по таймеру, но не фиксирует флаг `settled` для коллбэка `monitor` и `.then()` исходного промиса `api.create()`.
- **Группа `RC-*`:** Standalone (`chromeTranslator.ts`)
- **Проверенные сиблинги:** Все вызовы `withTimeout` и lifecycle `Translator` в `chromeTranslator.ts`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Ввести `let settled = false;` до `withTimeout(...)`; в `finally`/при таймауте выставлять `settled = true`; в слушателе `downloadprogress` выходить при `settled`, а в `.then((inst) => { if (settled) { inst?.destroy?.(); ... } })` уничтожать поздно созданный `Translator`.

---

### Пункт 162 — Клик по вкладке свёрнутого нижнего дока дважды переключает `exampleOutputCollapsed` (`setActiveBottomTab` → `false`, затем устаревший `props.outputCollapsed` вызывает `toggleOutputCollapse` → обратно `true`)
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. Клик по вкладке свёрнутого нижнего дока вызывает `visBridge.setActiveBottomTab(tab)` (сбрасывая `exampleOutputCollapsed = false`), затем синхронно читает устаревший `props.outputCollapsed === true` и эмитит `toggleOutputCollapse`, возвращая панель обратно в свёрнутое состояние — **Confirmed** (`PlaygroundPane.vue:250-257`, `useStudioState.ts:1829-1831`, `StudioApp.vue:248`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/PlaygroundPane.vue:250-257`; `devtools/src/composables/useStudioState.ts:1829-1831`; `devtools/src/components/StudioApp.vue:248`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #162: clicking tab on collapsed bottom dock double-toggles exampleOutputCollapsed back to true 86ms` (exit 0).
  - При `exampleOutputCollapsed === true` клик по вкладке нижнего дока оставляет `exampleOutputCollapsed.value === true` из-за двойного переключения.
- **Подтверждённая первопричина:** Смешение прямой мутации через `visBridge` и toggle-события `emit('toggleOutputCollapse')` в рамках одного синхронного тика до обновления `props.outputCollapsed`.
- **Группа `RC-*`:** `RC-DEV-UI-DOCK`
- **Проверенные сиблинги:** `selectBottomTab`, обработчики вкладок `'output'` / `'tests'` / `'vis'` в `PlaygroundPane.vue` и проп `toggleOutputCollapse` в `StudioApp.vue`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Убрать `emit('toggleOutputCollapse')` при наличии `visBridge` (или заменить `toggleOutputCollapse` на явное событие `setOutputCollapsed(false)` / вызывать `emit` только в `else`-ветке без `visBridge`).

---

### Пункт 163 — `applySnapshot` переключает `snapshot`/`dayKey` до загрузки/сброса `customTests` и `submittedAnswers`, оставляя тесты и ответы прошлого дня активными и записываемыми под новым `dayKey` во время 4 `await`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P0** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟢` (в отчёте `review-astra.md` повышен до `Critical` / `P0`)
- **Разбор подпунктов:**
  1. `applySnapshot` публикует `snapshot.value = snap` до загрузки `extractedOverrides`, `customTests`, `personalInput` и `submittedAnswers` (4 последовательных `await`), позволяя мутациям во время перехода перезаписать хранилище нового дня тестами/ответами старого дня — **Confirmed** (`useStudioState.ts:901-1000`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/composables/useStudioState.ts:901-1000`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #163: applySnapshot sets snapshot/dayKey before loading customTests, corrupting Day 2 storage with Day 1 tests 7ms` (exit 0).
  - При переходе День 1 (`test1`) → День 2 (`test2`) с отложенной загрузкой из vault вызов `addCustomTest` в окне между `915` и `961` сохраняет `[test1, newTest]` под ключом Дня 2 и уничтожает `test2`.
- **Подтверждённая первопричина:** `snapshot.value` (и реактивный `dayKey`) обновляется до завершения асинхронной загрузки связанных с днём данных из vault, нарушая атомарность переключения контекста дня.
- **Группа `RC-*`:** `RC-DEV-STUDIO-ASYNC`
- **Проверенные сиблинги:** Все асинхронные загрузки в `applySnapshot` (`code`, `profile`, `projectFiles`, `extractedOverrides`, `customTests`, `personalInput`, `submittedAnswers`), а также мутаторы `addCustomTest`, `updateCustomTest`, `deleteCustomTest`, `recordSubmittedAnswer`.
- **Валидированный приоритет:** `P0`
- **Валидированный план исправления:** Перенести загрузку `extractedOverrides`, `customTests`, `personalInput` и `submittedAnswers` в единый начальный `Promise.all` до проверки `if (applySeq !== snapshotSeq) return;` и атомарно обновлять `snapshot.value` и все связанные состояния нового дня синхронно в одном месте (и блокировать/сериализовать мутации на время незавершённого переключения).

---

### Пункт 164 — `killExecution()` инкрементирует `runSeq` до `wasmRunner.kill()`, из-за чего `isStillCurrent()` становится `false`, теряя `deferredLintAfterRun` и статус `'cancelled'` одиночного кейса
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `killExecution()` инкрементирует `runSeq` до `wasmRunner.kill()`, из-за чего `isStillCurrent()` становится `false` — **Confirmed** (`useStudioState.ts:1657-1663`).
  2. Потеря статуса `'cancelled'` для одиночного запуска и застревание `deferredLintAfterRun = true` — **Confirmed** (`useStudioState.ts:1479-1518, 1646-1652`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/composables/useStudioState.ts:885-890, 1048-1053, 1090-1095, 1479-1518, 1646-1663`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #164: killExecution increments runSeq before wasmRunner.kill(), dropping cancelled status & deferredLintAfterRun 10ms` (exit 0).
  - После `killExecution()` во время одиночного кейса в `exampleResults` не появляется `status: 'cancelled'`, а последующий вызов `scheduleLint()` пропускается из-за залипшего `deferredLintAfterRun` (или теряет отложенный lint).
- **Подтверждённая первопричина:** Преждевременный `++runSeq` отключает post-kill ветки в `runExampleSuite` и `runOnPersonalInput`.
- **Группа `RC-*`:** `RC-DEV-STUDIO-ASYNC`
- **Проверенные сиблинги:** `selectYear` (`1048-1053`), `selectDay` (`1090-1095`), `applySnapshot` (`885-890`), которые также делают `++runSeq` + `kill()`.
- **Валидированный приоритет:** `P1`
- **Валидированный план исправления:** В `killExecution()` напрямую фиксировать `status: 'cancelled'` для активного одиночного кейса, сбрасывать `running.value = false` и при `deferredLintAfterRun` сбрасывать флаг и планировать lint (также сбросить `deferredLintAfterRun` в `selectYear`/`selectDay`/`applySnapshot`).

---

### Пункт 165 — `MIN_SCALE = 1e-8` не позволяет уместить и зумировать 2D-данные масштаба `i64` (`>= 1e11`), выдавая ~200 слипшихся линий сетки без подписей
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `MIN_SCALE = 1e-8` не позволяет уместить и зумировать данные масштаба `i64` (`>= 1e11`) — **Confirmed** (`camera2d.ts:43`).
  2. `safetySkip` пропускает линии без согласования с `labelStride`, что может давать ~200 линий и 0 подписей (`labelValues.size === 0`) — **Confirmed** (`camera2d.ts:518-566`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/vis/camera2d.ts:43, 518-566`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #165: MIN_SCALE = 1e-8 prevents fitting i64 1e12 coords and collapses ticks/labels 0ms` (exit 0).
  - Для границ шириной `1e12` (800px экран) идеальный масштаб `~7e-10` зажимается до `1e-8`; на экстремальных масштабах `computeNiceAxisTicks` выдаёт до ~200 тиков, а при несогласованных `safetySkip` и `labelStride` `labelValues.size === 0`.
- **Подтверждённая первопричина:** Слишком высокий порог `MIN_SCALE` и индексный шаг `idx += safetySkip` поверх непересчитанного `gridStep`/`labelStride`.
- **Группа `RC-*`:** `RC-DEV-VIS-CAM`
- **Проверенные сиблинги:** Расчёт `MIN_SCALE`/`MAX_SCALE` в `camera2d.ts`, обе оси в `computeNiceAxisTicks`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:**
  - Понизить `MIN_SCALE` (например до `1e-18` с защитой от деления на ноль / потери точности float64).
  - **Поправка к `review-neon.md`:** Вместо простого умножения `gridStep * safetySkip` в условии подписей надёжнее после срабатывания лимита `MAX_TICKS` пересчитывать выровненный шаг `gridStep = computeNiceStep(...)` или инкрементировать счётчик видимых тиков / пересчитывать `labelStride` для фактически оставленных тиков, чтобы подписи никогда не пропадали при любом `firstIdx`.

---

### Пункт 166 — `runOnPersonalInput` захватывает `code` до `fetch(input.txt)`, а VFS/профиль — после (рваный снапшот), а `onCompiled` не проверяет `exportRevision`, перезаписывая `generatedRust`/диагностику свежих правок
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟢`
- **Разбор подпунктов:**
  1. `runOnPersonalInput` захватывает `code` до `await loadPersonalInput`, а `projectOpts` (VFS и профиль) — после `await` (рваный снапшот) — **Confirmed** (`useStudioState.ts:1571, 1579, 1595`).
  2. `onCompiled` в `runExampleSuite` и `runOnPersonalInput` проверяет только `isStillCurrent()`, но не `exportRevision`, перезаписывая очищенное состояние свежих правок — **Confirmed** (`useStudioState.ts:1451-1457, 1603-1609, 1913-1919`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/composables/useStudioState.ts:1451-1457, 1571-1609, 1913-1919`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #166: runOnPersonalInput captures code before await and projectOpts after; onCompiled ignores exportRevision 3ms` (exit 0).
  - При изменении `projectFiles` / `code` во время `await loadPersonalInput` в WASM передаётся старый `code` с новыми `projectFiles`, а `onCompiled` записывает устаревшие `generatedRust`/`diagnostics` поверх свежих правок.
- **Подтверждённая первопричина:** Разнесённый по разные стороны `await` захват входных данных и отсутствие проверки версии `exportRevision` в коллбэке `onCompiled`.
- **Группа `RC-*`:** `RC-DEV-STUDIO-ASYNC`
- **Проверенные сиблинги:** Оба коллбэка `onCompiled` (`runExampleSuite` `1451` и `runOnPersonalInput` `1603`).
- **Валидированный приоритет:** `P1`
- **Валидированный план исправления:** Захватывать `capturedCode`, `projectOpts` и `capturedExportRev = exportRevision` вместе непосредственно перед `wasmRunner.runSuite(...)` (и проверять `isStillCurrent()` после `loadPersonalInput`); в обоих `onCompiled` записывать `generatedRust`/`diagnostics` только при `isStillCurrent() && capturedExportRev === exportRevision`.

---

### Пункт 167 — Конкурентные вызовы `translateCurrentBrief` не защищены счётчиком `translateSeq`, позволяя устаревшему фолбэку перезаписать результат TranslateKit и рано сбросить `translating = false`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟠`
- **Разбор подпунктов:**
  1. Конкурентные вызовы `translateCurrentBrief` при одном и том же `PuzzleContext` не защищены счётчиком `translateSeq`: устаревший вызов перезаписывает `translatedBlocks.value` и сбрасывает `translating.value = false` в `finally`, пока новый перевод ещё выполняется — **Confirmed** (`useStudioState.ts:823-856`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/composables/useStudioState.ts:823-856`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #167: concurrent translateCurrentBrief lacks translateSeq, allowing stale run to overwrite newer and clear translating early 2ms` (exit 0).
  - Запуск #1 (медленный) и запуск #2 (быстрый) на одном `year:day` в одном контексте: пока активен #3 или сразу после #2, завершение #1 перезаписывает `translatedBlocks` старым результатом и выставляет `translating.value = false` в `finally` во время выполняющегося нового перевода. Тем самым снято возражение `review-astra.md` (`🟠`).
- **Подтверждённая первопричина:** Проверка только `isActiveContext(activeCtx)` не различает последовательные вызовы `translateCurrentBrief` в рамках одного и того же дня.
- **Группа `RC-*`:** `RC-DEV-STUDIO-ASYNC`
- **Проверенные сиблинги:** Все ветки записи состояния (`translatedBlocks`, `translationError`, `translationProgress`, `translating`) внутри `translateCurrentBrief`.
- **Валидированный приоритет:** `P1`
- **Валидированный план исправления:** Добавить монотонный `let translateSeq = 0` и перед любым изменением состояния (включая `onProgress`, запись результата/ошибки и `finally` со сбросом `translating.value = false`) проверять `seq === translateSeq && isActiveContext(activeCtx)` (и при смене дня также инкрементировать `translateSeq`).

---

### Пункт 168 — `copyFullOutput` обходит `copyTextToClipboard` (ломаясь в DevTools-iframe с Permissions-Policy) и показывает «Скопировано» даже при ошибке записи
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `ExampleOutputPane.vue`, `TestBenchPane.vue` и `useStudioState.ts` обходят `copyTextToClipboard` (`briefMarkdown.ts:389`) и вызывают `navigator.clipboard.writeText` напрямую — **Confirmed** (`ExampleOutputPane.vue:108-120`, `TestBenchPane.vue:128-134`, `useStudioState.ts:1947-1957`).
  2. `ExampleOutputPane.vue:115` выставляет `copied.value = true` даже при reject `writeText` — **Confirmed**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/ExampleOutputPane.vue:108-120`; `devtools/src/components/TestBenchPane.vue:128-134`; `devtools/src/composables/useStudioState.ts:1947-1957`; `devtools/src/core/extractor/briefMarkdown.ts:389`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #168: ExampleOutputPane bypasses copyTextToClipboard and sets copied=true even when clipboard rejects 2ms` (exit 0).
  - При `navigator.clipboard.writeText` возвращающем `Promise.reject(DOMException)` кнопка копирования в `ExampleOutputPane` переходит в `copied = true`, не используя fallback `execCommand` из `copyTextToClipboard`.
- **Подтверждённая первопричина:** Дублирование прямой логики буфера обмена мимо общего хелпера `copyTextToClipboard` и безусловная установка `copied.value = true` после `try/catch`.
- **Группа `RC-*`:** Standalone (`copyTextToClipboard`)
- **Проверенные сиблинги:** Все 3 точки копирования (`ExampleOutputPane.vue:108`, `TestBenchPane.vue:128`, `useStudioState.ts:1947`).
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Использовать `const ok = await copyTextToClipboard(...)` во всех трёх местах и показывать подтверждение («Скопировано» / toast успеха) только при `ok === true`, а при `false` в `useStudioState.ts` показывать ошибку копирования.

---

### Пункт 169 — Вкладка `generated.rs` остаётся пустой, если при уже открытой вкладке сменить профиль, день, шаблон, VFS-файлы или дождаться инициализации WASM
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Medium` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. При уже открытой вкладке `generated.rs` смена `profile`/`dayKey`/`code`/`projectFiles` (сбрасывающая `generatedRust = ''` на `useStudioState.ts:1918`) или переход `wasmReady: false -> true` не вызывает `emit('openGeneratedRust')` — **Confirmed** (`PlaygroundPane.vue:279-283`, `useStudioState.ts:1914-1919`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/PlaygroundPane.vue:279-283`; `devtools/src/composables/useStudioState.ts:1914-1919`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #169: generated.rs tab stays empty when profile/code/files/wasmReady changes while tab is already open 32ms` (exit 0).
  - Когда `activeTab === 'rust'` уже открыт, изменение `props.profile` или сброс `props.generatedRust` в `''` не приводит к повторному emit `'openGeneratedRust'`.
- **Подтверждённая первопричина:** `watch(activeTab, ...)` отслеживает только переключение самой вкладки, а не готовность/инвалидацию `generatedRust` при уже открытой вкладке.
- **Группа `RC-*`:** `RC-DEV-UI-DOCK`
- **Проверенные сиблинги:** Инвалидация `generatedRust` в `useStudioState.ts:1914-1919` и обработчик `openGeneratedRust` в `StudioApp.vue`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Заменить watcher на отслеживание `[activeTab, () => props.wasmReady, () => props.generatedRust, () => props.rustLoading]` (или `[activeTab, wasmReady, profile, dayKey, code, projectFiles]`) с условием `if (tab === 'rust' && props.wasmReady && !props.generatedRust && !props.rustLoading) emit('openGeneratedRust')` (с лёгким debounce при быстром наборе кода, чтобы не перегружать worker).

---

### Пункт 170 — Пункт 170
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — `hydrateFromUrl()` оставляет SSR `defaultPreset.input` или ввод предыдущего пресета, если `#code=...` share-ссылка не содержит `input`.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. `IdeWorkbench.astro:1223-1225` и `Playground.astro:1049-1051` делают `if (parsed.input !== null) { puzzleInput.value = parsed.input; }`, оставляя SSR-текст `defaultPreset.input` (строки `IdeWorkbench.astro:435`, `Playground.astro:277`) или ввод предыдущего пресета при `hashchange` — **Подтверждено**.
  2. `TryInPlayground.astro:40` проверяет `if (input !== undefined)` вместо `resolvedInput`, теряя вход пресета при комбинации `preset` + `code` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/components/IdeWorkbench.astro:435, 1223-1225`
  - `docs/src/components/Playground.astro:277, 1049-1051`
  - `docs/src/components/TryInPlayground.astro:24, 37-40`
- **Воспроизведение / проверка:** Трассировка `IdeWorkbench.astro:435` (`>{defaultPreset.input}</textarea>`) и `IdeWorkbench.astro:1223` (`if (parsed.input !== null)`): для URL `#code=cGFydDE6CiAgICBwcmludCgxKQ` `parseShareUrl` возвращает `input: null`, поэтому `puzzleInput.value` остаётся равным `defaultPreset.input`.
- **Первопричина и группа:** Условное обновление `puzzleInput.value` только при `parsed.input !== null` (`RC-DOCS-SHARE`).
- **Приоритет и план исправления (`P3`):**
  1. В `IdeWorkbench.astro:1223` и `Playground.astro:1049` заменить на `puzzleInput.value = parsed.input ?? '';`.
  2. В `TryInPlayground.astro:37-40` использовать `resolvedCode` / `resolvedInput` (`if (resolvedInput)` или всегда передавать `params.set('input', toBase64Url(resolvedInput))` когда заданы `code` или `input`).

---

### Пункт 171 — Пункт 171
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — Включаемый раньше `#operators` перехватывает голый `@`, делая подсветку `@attribute` (`storage.modifier.attribute.aoclang`) на 100% недостижимой во всех трёх TextMate-грамматиках.
- **Статус `review-astra.md`:** 🟢 (+ раздел 5: подтверждено).
- **Разбор подпунктов:**
  1. `docs/src/grammars/aoclang.tmLanguage.json:15, 225, 242` — **Подтверждено**.
  2. `editors/vscode/syntaxes/aoclang.tmLanguage.json:14, 177, 194` — **Подтверждено**.
  3. `editors/vscode/syntaxes/aoclang.injection.json:204, 393, 412` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/grammars/aoclang.tmLanguage.json:15-17, 225, 242-244`
  - `editors/vscode/syntaxes/aoclang.tmLanguage.json:14-16, 177, 194-196`
  - `editors/vscode/syntaxes/aoclang.injection.json:204-210, 393, 412-414`
- **Воспроизведение / проверка (Shiki + `vscode-textmate`):**
  На всех 3 грамматиках `@server_only` и `@repr(C)` токенизируются как:
  - `@` -> `keyword.operator.aoclang`
  - `server_only` -> `variable.other.aoclang`, `repr` -> `entity.name.function.aoclang`
  Scope `storage.modifier.attribute.aoclang` никогда не назначается.
- **Первопричина и группа:** `#operators` стоит перед `#types` и содержит голый `@` в символьном классе `[+\-*/%<>=&|^!?:@]` (`RC-TM-GRAMMAR`).
- **Приоритет и план исправления (`P3`):**
  Перенести правило `storage.modifier.attribute.aoclang` (`@[A-Za-z_][A-Za-z0-9_]*`) выше `#operators` / `#aoc-operators` (и/или заменить `@` в операторе на `@(?![A-Za-z_])`) во всех 3 TextMate-грамматиках.

---

### Пункт 172 — `postStartCommand` (`sh -c 'pgrep -f "astro dev" || ...'`) всегда находит собственный родительский `sh -c`, поэтому dev-сервер Astro в Dev Container никогда не запускается
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — `postStartCommand` (`sh -c 'pgrep -f "astro dev" || ...'`) всегда находит собственный родительский `sh -c`, поэтому dev-сервер Astro в Dev Container никогда не запускается.
- **Статус `review-astra.md`:** 🟠.
- **Разбор подпунктов:**
  1. В `.devcontainer/devcontainer.json:3, 11` используется Linux-образ `mcr.microsoft.com/devcontainers/rust:1-1-bookworm` (`procps-ng`), а `postStartCommand` передаёт всю строку в `sh -c '...'`.
  2. Наличие `|| nohup ...` не позволяет `sh` сделать `exec`, поэтому процесс `sh -c 'pgrep -f "astro dev" ...'` остаётся в таблице процессов с подстрокой `astro dev` в `argv`, и `procps-ng` `pgrep -f "astro dev"` находит родительский `sh`, возвращая код `0` и пропуская запуск `astro dev` — **Подтверждено** (замечание о платформе: на macOS BSD `pgrep` по умолчанию исключает предков, но целевой контейнер — Debian Bookworm Linux).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `.devcontainer/devcontainer.json:3, 11`
- **Воспроизведение / проверка:**
  ```sh
  sh -c 'ps -eo pid,ppid,args | grep "astro dev"'
  # `sh` содержит `"astro dev"` в своём argv:
  # 58694  1126 sh -c ps -eo pid,ppid,args | grep "astro dev"...
  ```
  В Debian Bookworm (`procps-ng`, см. `devcontainer.json:3`) `pgrep -f` исключает только собственный PID `pgrep`, но не PPID `sh`, поэтому условие `pgrep -f "astro dev" >/dev/null 2>&1` всегда истинно.
- **Первопричина и группа:** Неэкранированный шаблон `pgrep -f "astro dev"` внутри `sh -c` (`RC-DEVCONTAINER`).
- **Приоритет и план исправления (`P3`):**
  В `.devcontainer/devcontainer.json:11` заменить `pgrep -f "astro dev"` на `pgrep -f "[a]stro dev"`.

---

### Пункт 173 — `normalizePayload` игнорирует явный `filePath: null`, а `ontoolinput` сохраняет старый `state.payload.filePath`, навсегда утекая путь предыдущего файла в последующие inline-сессии Studio
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — `normalizePayload` игнорирует явный `filePath: null`, а `ontoolinput` сохраняет старый `state.payload.filePath`, навсегда утекая путь предыдущего файла в последующие inline-сессии Studio.
- **Статус `review-astra.md`:** 🟢.
- **Разбор подпунктов:**
  1. `editors/antigravity-plugin/ui/src/types.ts:101-106`: при `r.filePath === null` оба `typeof ... === 'string'` ложны, возвращается `fallback?.filePath` — **Подтверждено**.
  2. `editors/antigravity-plugin/ui/src/main.ts:1412`: `ontoolinput` при отсутствии `a.file_path` берёт `state.payload.filePath` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/antigravity-plugin/ui/src/types.ts:101-106`
  - `editors/antigravity-plugin/ui/src/main.ts:1412`
- **Воспроизведение / проверка:** Трассировка `types.ts:101-106`: `normalizePayload({ filePath: null, code: "x" }, { filePath: "/old/sol.aoc" }).filePath === "/old/sol.aoc"`.
- **Первопричина и группа:** Использование `typeof === 'string'` без обработки явного `null` и сохранение предыдущего `filePath` в `ontoolinput` (`RC-AGY-MCP` / одиночный).
- **Приоритет и план исправления (`P2`):**
  1. В `editors/antigravity-plugin/ui/src/types.ts:101-106` проверять `r.filePath === null || r.file_path === null` и явно возвращать `null`.
  2. В `editors/antigravity-plugin/ui/src/main.ts:1412` передавать `filePath: typeof a.file_path === 'string' ? a.file_path : null`.

---

### Пункт 174 — Конкурентные вызовы `initLspOrFallback()` гоняются во время `await stop()`, перезаписывая `lspClient` без остановки нового и навсегда оставляя осиротевшие процессы `aoclang-lsp`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — Конкурентные вызовы `initLspOrFallback()` гоняются во время `await stop()`, перезаписывая `lspClient` без остановки нового и навсегда оставляя осиротевшие процессы `aoclang-lsp`.
- **Статус `review-astra.md`:** 🟠.
- **Разбор подпунктов:**
  1. Гонка `if (lspClient) { await lspClient.stop(); lspClient = null; }` (`extension.js:430-433`) и последующих присваиваний `lspClient = client` после `await client.start()` (`454-463`) — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/vscode/extension.js:429-464`
- **Воспроизведение / проверка (Node `vm` + мок `spawn` с задержкой `shutdown`):**
  При двух конкурентных вызовах `Promise.all([initLspOrFallback(), initLspOrFallback()])`:
  `Total LSP spawned: 3, Live (non-killed) LSP procs after concurrent initLspOrFallback: 2, active client proc tag: false` — одновременно остаются живыми 2 процесса `aoclang-lsp`, один из которых потерян и никогда не будет остановлен.
- **Первопричина и группа:** Несинхронное обнуление `lspClient` после `await stop()` и отсутствие счётчика поколений при конкурентных рестартах LSP (`RC-VSCODE-LSP`).
- **Приоритет и план исправления (`P2`):**
  Ввести монотонный `let lspInitGen = 0;` на уровне модуля; в `initLspOrFallback()` делать `const myGen = ++lspInitGen; const prev = lspClient; lspClient = null; if (prev) await prev.stop();`, затем проверять `if (myGen !== lspInitGen) return;` перед созданием нового клиента и снова после `await client.start()` (если поколение сменилось — сразу вызывать `await client.stop()`).

---

### Пункт 175 — `LspClient` не вешает обработчик `'error'` на `proc.stdin`, из-за чего `EPIPE` при раннем выходе `aoclang-lsp` кидает необработанное исключение EventEmitter
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — `LspClient` не вешает обработчик `'error'` на `proc.stdin`, из-за чего `EPIPE` при раннем выходе `aoclang-lsp` кидает необработанное исключение EventEmitter.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. Отсутствие `proc.stdin.on("error", ...)` в `LspClient.start()` (`extension.js:214-238`), в отличие от `runFallbackCheck` (`extension.js:626`), где `child.stdin.on("error", ...)` присутствует — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/vscode/extension.js:214-238` (контраст с сиблингом `editors/vscode/extension.js:626-628`).
- **Воспроизведение / проверка (Node `vm` с `LspClient`):**
  `lastLspProc.stdin.listenerCount("error") === 0`; вызов `lastLspProc.stdin.emit("error", EPIPE)` приводит к неперехваченному `Error: write EPIPE`.
- **Первопричина и группа:** Отсутствие обработчика `'error'` на `ChildProcess.stdin` в `LspClient` (`RC-VSCODE-LSP`).
- **Приоритет и план исправления (`P2`):**
  В `LspClient.start()` (`editors/vscode/extension.js:220`) сразу после `this.proc = proc` добавить `proc.stdin.on("error", (err) => { this.failAndDispose(err); });` (с проверкой `if (this.proc === proc)`).

---

### Пункт 176 — Пункт 176
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🔴 | **Вердикт:** **ПРИНЯТЬ ЧАСТИЧНО** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — Неограниченный суффикс `!` в `mut_identifier` / подсветчиках жадно съедает `!` из `!=` без пробелов (`x!=0`, `it!=0`, `true!=false`).
- **Статус `review-astra.md`:** 🔴 («Обе проверенные TextMate-грамматики через Shiki разбирают выражение правильно. В CodeMirror подозрительный участок действительно есть»).
- **Разбор подпунктов (проверены все 4 подсветчика + `highlight.ts`):**
  1. **CodeMirror** (`devtools/src/editor/aoclangLanguage.ts:183`) — **Подтверждено**: `/^[A-Za-z_][A-Za-z0-9_]*!?/` съедает `x!`, `it!`, `true!` как `variableName.function`, оставляя `=` (`operator`).
  2. **Tree-sitter** (`editors/tree-sitter-aoclang/grammar.js:261`, `src/parser.c:1630-1639`) — **Подтверждено**: `mut_identifier: (_) => token(/[a-z_][A-Za-z0-9_]*!/)` через maximal munch (`if (lookahead == '!') ADVANCE(97);`) жадно поглощает `x!`, `it!`, `true!` как `sym_mut_identifier`, оставляя `=`.
  3. **TextMate** (`docs/src/grammars/aoclang.tmLanguage.json`, `editors/vscode/syntaxes/aoclang.tmLanguage.json`, `editors/vscode/syntaxes/aoclang.injection.json`) — **Отклонено для `x!=0`, `it!=0`, `true!=false`; Подтверждено только для `|> name!=0`**:
     - Astra прав: на `x!=0`, `it!=0`, `true!=false`, `sorted!=0` все 3 TextMate-грамматики разбирают токен-в-токен правильно (`x`/`it`/`true`/`sorted` + `!=` + `0`/`false`), т.к. `#calls` требует `(?=\s*\()` а `#variables` не содержит `!`.
     - Однако правило pipe-цели (`docs:201`, `vscode:153`, `injection:369`) содержит `([a-z_][A-Za-z0-9_]*(?:!|\b))(?!\s*=>)`, из-за чего `x |> sorted!=0` во всех 3 TextMate-грамматиках ошибочно разбирается как `sorted!` (`entity.name.function.aoclang`) + `=` + `0`.
  4. **`highlight.ts`** (`docs/src/data/highlight.ts:251`, `editors/antigravity-plugin/ui/src/highlight.ts:251`) — уже проверяет `!/[A-Za-z0-9_=]/.test(line[j + 1] || '')` и работает корректно.
- **Итоговый вердикт:** `ПРИНЯТЬ ЧАСТИЧНО`
- **Актуальные места в коде:**
  - Сломано безусловно: `devtools/src/editor/aoclangLanguage.ts:183-184`, `editors/tree-sitter-aoclang/grammar.js:261` (`src/parser.c:1633-1634`)
  - Сломано только после `|>`: `docs/src/grammars/aoclang.tmLanguage.json:201`, `editors/vscode/syntaxes/aoclang.tmLanguage.json:153`, `editors/vscode/syntaxes/aoclang.injection.json:369`
- **Воспроизведение / проверка:**
  - **CodeMirror** (`node` + `@codemirror/language`):
    `x!=0` -> `[ { name: 'variableName.function', text: 'x!' }, { name: 'operator', text: '=' }, { name: 'number', text: '0' } ]`
    `it!=0` -> `[ { name: 'variableName.function', text: 'it!' }, ... ]`
    `true!=false` -> `[ { name: 'variableName.function', text: 'true!' }, ... ]`
  - **TextMate / Shiki (`audit-theme`)**:
    `x!=0`, `it!=0`, `true!=false` -> `!=` имеет scope `keyword.operator.aoclang` во всех 3 файлах;
    `x |> sorted!=0` -> `sorted!` (`entity.name.function.aoclang`) + `=` (`keyword.operator.aoclang`) + `0`.
  - **Tree-sitter (`src/parser.c:1633-1638`)**: состояние `98` (`sym_identifier`) при `lookahead == '!'` безусловно переходит в состояние `97` (`ACCEPT_TOKEN(sym_mut_identifier)`).
- **Первопричина и группа:** Допуск суффикса `!` у идентификатора без отрицательной проверки следующего `=` (`RC-HIGHLIGHT-BANG` / `RC-TS-GRAMMAR` / `RC-TM-GRAMMAR`).
- **Приоритет и план исправления (`P2`):**
  1. В `devtools/src/editor/aoclangLanguage.ts:183` заменить `/^[A-Za-z_][A-Za-z0-9_]*!?/` на `/^[A-Za-z_][A-Za-z0-9_]*(?:!(?!=))?/`.
  2. В `editors/tree-sitter-aoclang/grammar.js:261` убрать `!` из единого лексера `mut_identifier` (матчить `seq($.identifier, token.immediate("!"))` в вызовах/pipe или использовать external scanner с проверкой lookahead `!= '='`) и перегенерировать `src/parser.c`. (Уточнение к `review-neon.md`: простое разделение токена `!` без устранения maximal munch `sym_mut_identifier` в `ts_lex` не сработает.)
  3. Во всех 3 TextMate-грамматиках (`docs:201`, `vscode:153`, `injection:369`) заменить `(?:!|\b)` на `(?:!(?!=)|\b)`.

---

### Пункт 177 — Tree-sitter грамматика не содержит правил для `?`, `@attr` и `#directive` (выдавая `(ERROR)`), ошибочно интерполирует `'...'`, ограничивает `template_placeholder` 9 старыми ключевыми словами и поглощает `}}` в `/[^"\\{\n]+/`
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — Tree-sitter грамматика не содержит правил для `?`, `@attr` и `#directive`, ошибочно интерполирует `'...'`, ограничивает `template_placeholder` 9 ключевыми словами и поглощает `}}` в `/[^"\\{\n]+/`.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. Нет правил для `?` — **Подтверждено** (`grammar.js:228-259`, нет ни в `operator`, ни в `punctuation`).
  2. Нет правил для `@attr` — **Подтверждено** (символ `@` отсутствует в `grammar.js`).
  3. Нет правил для `#directive` — **Подтверждено** (символ `#` отсутствует в `grammar.js`).
  4. Ошибочно интерполирует `'...'` — **Подтверждено** (`grammar.js:148-161` включает `escaped_brace` и `template_placeholder`).
  5. Ограничивает `template_placeholder` 9 старыми ключевыми словами — **Подтверждено** (`grammar.js:165-172`).
  6. Поглощает `}}` в `/[^"\\{\n]+/` — **Подтверждено** (`grammar.js:141, 156`: класс символов не исключает `}`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/tree-sitter-aoclang/grammar.js:14-46, 133-173, 228-260`
  - `editors/tree-sitter-aoclang/src/grammar.json`, `src/parser.c`
- **Воспроизведение / проверка:** Инспекция `grammar.js`: строки `141` (`[^"\\{\n]+`), `148-161` (`single_quoted_string`), `169` (`choice("int", "uint", ...)`), `228-259` (отсутствуют `?`, `@`, `#`).
- **Первопричина и группа:** Отставание `editors/tree-sitter-aoclang/grammar.js` от актуального синтаксиса `aoclang` (`RC-TS-GRAMMAR`).
- **Приоритет и план исправления (`P3`):**
  Добавить правила `directive`, `attribute` (`/@[A-Za-z_][A-Za-z0-9_]*/`) и `?`, убрать `escaped_brace`/`template_placeholder` из `single_quoted_string`, расширить `template_placeholder` до `/\{[^{}"\n]+\}/` (исключив `}` из текстового регекса `/[^"\\{}\n]+/`), обновить `highlights.scm` и перегенерировать `src/parser.c`.

---

### Пункт 178 — Пункт 178
- **Заявлено (`review-neon.md`):** Medium | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Medium — Сборка/typecheck UI, `revisions.mjs` и `e2e.mjs` плагина Antigravity полностью отсутствуют в CI и `make ci` (плюс в `Makefile:177-179` захардкожен голый `node` вместо `$(NODE)`).
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. Отсутствие сборок/проверок `editors/antigravity-plugin` в `.github/workflows/docs.yml` и `Makefile` (`ci:`) — **Подтверждено**.
  2. Захардкоженный `node` вместо `$(NODE)` в `Makefile:177-179` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `.github/workflows/docs.yml:126-158`
  - `Makefile:166-188` (строки `177-179`: `node devtools/scripts/test-wasm.mjs ...`, `node editors/vscode/test-run.cjs`).
- **Воспроизведение / проверка:** Чтение `.github/workflows/docs.yml:67-164` и `Makefile:166-188` — проверок `editors/antigravity-plugin` нет.
- **Первопричина и группа:** Неполное покрытие подсистем в CI/`Makefile` и пропуск переменной `$(NODE)` (`RC-CI-COVERAGE`).
- **Приоритет и план исправления (`P3`):**
  1. В `Makefile:177-179` заменить `node` на `$(NODE)`.
  2. В `Makefile` `ci:` и `.github/workflows/docs.yml` добавить установку зависимостей, typecheck/сборку `editors/antigravity-plugin/ui`, запуск `revisions.mjs` и `e2e.mjs` (с временным `--plugin-dir` через `install.mjs --dest <tmp>`).

---

### Пункт 179 — `meta::JsonParser::parse_str` не поддерживает `\b`/`\f` и суррогатные пары UTF-16 и принимает `\u+00a`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Группа `RC-*`:** `RC-JSON-PARSER` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/meta.rs:1118–1140`.
- **Проверка (точная трассировка `48fbdbd`):**
  - В `meta::JsonParser::parse_str` отсутствуют `\b` (`\x08`), `\f` (`\x0c`), обработка суррогатных пар UTF-16 (`0xd800..=0xdbff`), а `u32::from_str_radix` без `is_ascii_hexdigit()` принимает `\u+00a`.
- **Как чинить:** Выровнять `parse_str` в `meta.rs` с реализацией в `map.rs:399–450` (+ `is_ascii_hexdigit`).

---

### Пункт 180 — Корневой модуль и первый импортированный модуль (`m.id == 0`) оба получают `file_id = 0` в `HirProgram`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Группа `RC-*`:** `RC-HIR-FILEID` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/hir.rs:1255–1272`.
- **Проверка (точная трассировка `48fbdbd`):**
  - Корневой модуль создаётся с `file_id = 0` (`1257`), а первый импортированный модуль (`m.id == 0` из `module_graph.rs:240`) получает `m.id as u32` = `0` (`1266`).
- **Как чинить:** Передавать `(m.id + 1) as u32` на строке `1266`.

---

### Пункт 181 — `lex_escape` не проверяет `is_ascii_hexdigit()`, поэтому `"\x+a"` декодируется как `"\n"`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Группа `RC-*`:** `RC-HEX-ESCAPE` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/lexer.rs:557–564`.
- **Проверка и воспроизведение:**
  - `s = "\x+a"; print(len(s))` через `aoclangc run` компилируется и печатает `1` (`u32::from_str_radix("+a", 16)` возвращает `10` = `'\n'`).
- **Сиблинг:** `meta.rs:1131` (см. № 179); в `lib.rs:735, 761` и `map.rs:405` проверка `is_ascii_hexdigit` уже присутствует.
- **Как чинить:** Проверять `s.iter().all(char::is_ascii_hexdigit)` перед `from_str_radix`.

---

### Пункт 182 — `grid_index` пропускает `Type::Var(_)`/`Type::Error`, а `assign_index` для `Grid` пропускает `index_ok`/`item_ok`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Группа `RC-*`:** `RC-GRID-INDEX` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/collections.rs:1383–1394` (`grid_index`), `1489–1493` (`assign_index`).
- **Проверка и воспроизведение:**
  - `fn_or_bad = undefined_var; g[fn_or_bad] = "x"` через `aoclangc check` выдаёт помимо «неизвестное имя» лишнюю ошибку `у сетки индекс — пара координат: g[x, y]` (в отличие от веток `List`, `Str`, `Dict`, `Bytes`, `Slice`, `Array`, которые охраняются `index_ok`/`item_ok`).
  - В `grid_index` (`1384`) отсутствуют ветки `Type::Var(_)` и `Type::Error`, из-за чего неразрешённый параметр индекса даёт ложную ошибку формата индекса вместо вывода типа.
- **Как чинить:** Добавить ветки `Type::Var(_) => Type::Char` и `Type::Error => Type::Error` в `grid_index`, и проверять `if index_ok` / `if item_ok` в ветке `Type::Grid` в `assign_index`.

---

### Пункт 183 — Отсутствие guard для `Type::Never` в `Bytes(...)`/`Bytes::from(...)`/`Bytes::from_static(...)` даёт невалидные касты на `()`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Группа `RC-*`:** `RC-CG-NEVER-FLOW` | **Аудит:** Shard 2 (`core_security_codegen`)
- **Код:** `aoclang-core/src/codegen/mod.rs:8232-8282`.
- **Подпункты:**
  1. `Bytes`, `Bytes_from`, `Bytes_from_static` не проверяют `code.ty == Type::Never` — **Подтверждено** (`183_bytes_never`: `Bytes(fail("boom"))` → `rustc: non-primitive cast: () as u8`).
- **Валидация фикса:** Добавить `if code.ty == Type::Never { return self.never_code_from(pre, &[code], ty); }` во все три ветки.

---

### Пункт 184 — `push_json_f64` печатает экстремальные float в фиксированном формате (до 327 байт при учёте 8 байт в `MAX_VIS_BYTES`), допуская >40× раздувание JSON
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `push_json_f64` печатает экстремальные float в фиксированном формате (до 327 байт при учёте 8 байт в `MAX_VIS_BYTES`).
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** `aoclang-rt-std/src/vis.rs:886` использует `write!(out, "{clean}")`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-std/src/vis.rs:881-888`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): 2 точки `(1e300, 1e-300)` и `(f64::MAX, f64::MIN_POSITIVE)` раздули JSON до `1485` байт (одно значение `f64::MIN_POSITIVE` заняло `324` байта).
- **Первопричина / группа / сиблинги / приоритет:** `RC-ALLOC-GUARD`. Приоритет: **P3**.
- **План исправления:** В `vis.rs:886` при `clean != 0.0 && (clean.abs() >= 1e16 || clean.abs() < 1e-6)` использовать `{clean:e}`.

---

### Пункт 185 — `js_i64_string_value` не защищена `target_arch = "wasm32"` и паникует при вызове на нативном хосте с `--features web`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `js_i64_string_value` не защищена `target_arch = "wasm32"` и паникует при вызове на нативном хосте с `--features web`.
- **Статус `review-astra.md`:** `🟠`
- **Разбор подпунктов:** `aoclang-rt-std/src/web.rs:182` имеет `#[cfg(feature = "web")]` вместо `#[cfg(all(feature = "web", target_arch = "wasm32"))]`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-rt-std/src/web.rs:182-185`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate --features web -- --test-web-host`): паника `"function not implemented on non-wasm32 targets"` и аварийный останов (`exit=134`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-RT-POLICY`. Приоритет: **P3**.
- **План исправления:** В `aoclang-rt-std/src/web.rs:182` заменить на `#[cfg(all(feature = "web", target_arch = "wasm32"))]`.

---

### Пункт 186 — Непроверенные сложения `i128` в `dot2_int`/`dot3_int` паникуют в debug на экстремальных `i64` вместо `fail(line, ...)`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — непроверенные сложения `i128` в `dot2_int`/`dot3_int` паникуют в debug на экстремальных `i64` вместо `fail(line, ...)` (сиблинг `aoclang-wasm/src/geom.rs`).
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:**
  1. `aoclang-aoc/src/geom.rs:297, 302-304` паникует в debug при переполнении `i128`: **Confirmed**.
  2. `aoclang-wasm/src/geom.rs:283, 288-290` содержит тот же дефект: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/geom.rs:296-306`; `aoclang-wasm/src/geom.rs:282-292`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`) и E2E Native (`./target/debug/aoclangc run p186.aoc`): `panicked at aoclang-aoc/src/geom.rs:297:13: attempt to add with overflow`, `exit=101` (вместо `fail(line, ...)`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-INT-OVERFLOW`. Сиблинги `cross2_int`/`cross3_int` математически не могут переполнить `i128`; `dist2_*_int` уже используют `checked_add`. Приоритет: **P2**.
- **План исправления:** Заменить `+` на `.checked_add(...)` в `i128` в `aoclang-aoc/src/geom.rs:297, 302-304` и `aoclang-wasm/src/geom.rs:283, 288-290`.

---

### Пункт 187 — `load_session` не снимает UTF-8 BOM в `session.txt` и проглатывает не-`NotFound` ошибки I/O (в отличие от `read_first`)
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `load_session` не снимает UTF-8 BOM в `session.txt` и проглатывает не-`NotFound` ошибки I/O (в отличие от `read_first`).
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:**
  1. Отсутствие `strip_bom` для `session.txt`: **Confirmed**.
  2. Проглатывание `EACCES` и прочих I/O-ошибок в `if let Ok(raw) = std::fs::read_to_string(path)`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/input.rs:338-387`.
- **Воспроизведение и результат:**
  - E2E (`day01.aoc` через `./target/debug/aoclangc run`):
    - `session.txt` с BOM `\xEF\xBB\xBF` → `недопустимые символы в значении session cookie` (`exit=101`).
    - `session.txt` с `chmod 000` → `не найден файл session.txt ...` (`exit=101`, ошибка доступа скрыта).
- **Первопричина / группа / сиблинги / приоритет:** `RC-IO-BOM-ERR`. Приоритет: **P3**.
- **План исправления:** Вызывать `strip_bom` в `normalize_session_cookie` и в `load_session` игнорировать только `ErrorKind::NotFound`, пробрасывая остальные ошибки I/O (как в `read_first:188-197`).

---

### Пункт 188 — `try_check_comb_alloc` хардкодит `1 GiB` вместо `max_single_alloc_bytes()`, игнорируя настройку из `[codegen]`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `try_check_comb_alloc` хардкодит `1 GiB` вместо `max_single_alloc_bytes()`, игнорируя настройку из `[codegen]`.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** Подтверждено в `aoclang-aoc/src/comb.rs:18` (и сиблинге `try_subsets` на строке `331`): **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `aoclang-aoc/src/comb.rs:3, 18-23, 331-345`; `aoclang-core/src/codegen/mod.rs:4575-4595`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate --test-comb-limit`, лимит `128` байт): `permutations` и `subsets` успешно выполнились, игнорируя лимит.
- **Первопричина / группа / сиблинги / приоритет:** `RC-ALLOC-GUARD`. Приоритет: **P3**.
- **План исправления:** Использовать `crate::rt::max_single_alloc_bytes()` в `try_check_comb_alloc` и `.min(max_single_alloc_bytes())` в `try_subsets` (и при необходимости передавать `set_max_single_alloc_bytes` из `[codegen]` также в профиле `Aoc`).

---

### Пункт 189 — Имена полей и параметров, совпадающие с ключевыми словами C/C++ (`default`, `class`, `new`, `long`, `template`), не экранируются
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 4A (`cli_rustmeta`)
- **Заявлено (`review-neon.md`):** Low — имена полей и параметров, совпадающие с ключевыми словами C/C++ (`default`, `class`, `new`, `long`, `template`), не экранируются.
- **Статус `review-astra.md`:** `🟢` (воспроизведено).
- **Разбор подпунктов:**
  1. Поля структур и параметры функций с именами-ключевыми словами C/C++ не экранируются в `header_export.rs` — **Confirmed**.
- **Вердикт:** **ПРИНЯТЬ**
- **Места в коде (`48fbdbd`):** `aoclang-cli/src/header_export.rs:210-246, 529-533, 562-567`.
- **Воспроизведение и результат:**
  - `lib.aoc`: `@repr(C) pub struct BadKeywords` (`class`, `default`, `new`, `template`, `long`) и `take_kw(class: i32, default: i32)`.
  - `clang -std=c11 -fsyntax-only` → `rc=1` (ошибки на `default`, `long`); `clang++ -std=c++17 -fsyntax-only` → `rc=1` (ошибки на `class`, `default`, `new`, `template`, `long`).
- **Первопричина и группа:** отсутствие санитизации имён C/C++ в `map_c_decl` и предупреждений для экспортируемых имён (`RC-ABI-HEADER`).
- **Приоритет:** **P3**.
- **План исправления:** добавить `sanitize_c_ident` (с проверкой коллизий имён полей в структуре) для полей/параметров и выдавать предупреждение, если имя экспортируемой функции/структуры/enum является ключевым словом C/C++.

---

### Пункт 190 — `complete_dot` предлагает невалидный синтаксис `.0`/`.1` на кортежах (в `aoclang` используется `t[0]`)
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. `complete_dot` предлагает `.0`/`.1` на кортежах — **Confirmed** (`analysis.rs:838-850`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:838-850` (`complete_dot`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp` и `./target/debug/aoclangc`):**
  - `t = (10, "hi"); t.` → LSP выдал `[{'detail': 'Int', 'kind': 5, 'label': '0'}, {'detail': 'Str', 'kind': 5, 'label': '1'}]`.
  - `./target/debug/aoclangc check` на `print(t.0)` завершился ошибкой (exit code `1`): `ожидался имя, а найден число`.
- **Подтверждённая первопричина:** Лишняя ветка `Type::Tuple(items)` в `complete_dot`.
- **Группа:** `RC-LSP-4`.
- **Проверенные сиблинги:** В `hover_member` и `builtins::members_for_type` ветки `Type::Tuple` нет.
- **Приоритет:** **P3**
- **Проверенный план исправления:** Удалить ветку `Type::Tuple` в `complete_dot` (`analysis.rs:838-850`).

---

### Пункт 191 — `collect_program_exprs` не обходит `ExprKind::TemplateArg`, теряя hover/definition внутри интерполяции для не-`Str` вызовов `parse`/`scan`/`matches`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. `collect_program_exprs` не обходит `ExprKind::TemplateArg` — **Confirmed** (`analysis.rs:4717`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:4573-4719` (`collect_program_exprs`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `s.parse("{arr[0].v}")` (при методе `S.parse(self, pat: str) -> int`): `hover` и `definition` на `v` вернули **`None`**, тогда как на `arr[0].v` вне `TemplateArg` оба сработали (`S.v: Int`, `main.aoc:2`).
- **Подтверждённая первопричина:** `ExprKind::TemplateArg` попадает в ветку `_ => {}` в `collect_program_exprs`.
- **Группа:** `RC-LSP-3`.
- **Проверенные сиблинги:** Все остальные составные `ExprKind` из `aoclang-core/src/ast.rs:50-211` в `collect_program_exprs` уже присутствуют.
- **Приоритет:** **P3**
- **Проверенный план исправления:** Добавить обход `literal` и `ordinary` для `ExprKind::TemplateArg` в `collect_program_exprs`.

---

### Пункт 192 — `document_symbols` и `hover_module_item_rec` индексируют устаревший `GoodSnapshot.analysis.expr_types` новыми `Expr::id` после правок с ошибками типов
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠
- **Разбор подпунктов:**
  1. `document_symbols` индексирует устаревший `GoodSnapshot.analysis.expr_types` новыми `Expr::id` — **Confirmed** (`analysis.rs:3389, 3706`).
  2. `hover_module_item_rec` через `hover_import_line` (`self.graph()` + `self.good`) может индексировать устаревший `expr_types` новыми `Expr::id` — **Confirmed** (`analysis.rs:3022-3044, 6493`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:47, 320-322, 3389, 3706, 3022-3044, 6493`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - Исходно `const A = "hello"\nconst B = 42\nfn main(): print(A, B)` → `documentSymbol`: `[('A', 'Str'), ('B', 'Int'), ...]`.
  - После правки (переставлены `const B = 42` и `const A = "hello"` + добавлена ошибка типа `let bad: int = "err"`): `documentSymbol` вернул **`[('B', 'Str'), ('A', 'Int'), ...]`** (подмена типов констант!).
- **Подтверждённая первопричина:** `analyze_open_unit` откатывает `good = prev_good`, сохраняя новый `latest_program`/`latest_graph`; `Expr::id` в новом AST не соответствуют `expr_types` из `prev_good`.
- **Группа:** `RC-LSP-5`.
- **Проверенные сиблинги:** Остальные места в `analysis.rs`, читающие `expr_types` (`486, 506, 2949, 2971, 3203, 3220`), берут AST из `&good.program`, но `document_symbols` и `hover_import_line` → `hover_module_item_rec` используют `self.program()`/`self.graph()`.
- **Приоритет:** **P2**
- **Проверенный план исправления:** Добавить флаг `good_is_current: bool` в `UnitAnalysis` (`true` только при свежем `good`, `false` при откате на `prev_good`) и читать `expr_types` в `document_symbols` и `hover_module_item_rec` только при `good_is_current == true`.

---

### Пункт 193 — `is_type_annotation_context` игнорирует `[`/`]`, принимая двоеточие среза `print(xs[0:` за аннотацию типа параметра
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢
- **Разбор подпунктов:**
  1. `is_type_annotation_context` игнорирует `[`/`]` и принимает `print(xs[0:` за аннотацию типа — **Confirmed** (`analysis.rs:6732-6744`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/analysis.rs:6732-6744` (`is_type_annotation_context`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `part1:\n    xs = [1, 2, 3]\n    print(xs[0:` → `completion` вернул список типов `['int', 'i8', 'i16', 'i32', ...]` (`'int'` есть, `'xs'` нет).
- **Подтверждённая первопричина:** Обратное сканирование `bc` отслеживает только `paren_depth`, не проверяя незакрытую `[`.
- **Группа:** `RC-LSP-2`.
- **Проверенные сиблинги:** Нет других проверок параметров в `is_type_annotation_context`.
- **Приоритет:** **P3**
- **Проверенный план исправления:** Отслеживать `bracket_depth` в `analysis.rs:6732-6744` и возвращать `false` при встрече незакрытой `[`.

---

### Пункт 194 — `LspServer::run` продолжает обслуживать запросы после `shutdown` и шлёт `"id": null` в ответ на уведомления без `id`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. Ответ `"id": null` на уведомления без `id` — **Confirmed** (`lib.rs:89, 118, 200, 212, 224, 236, 248`).
  2. Обслуживание запросов после `shutdown` — **Confirmed** (`lib.rs:73-267`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/lib.rs:73-267` (`LspServer::run`).
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - Уведомление `{"jsonrpc":"2.0","method":"textDocument/hover","params":{}}` (без `id`) вернуло `{"id":null,"jsonrpc":"2.0","result":null}`.
  - Запрос `textDocument/hover` (`id: 3`) после `shutdown` вернул `{"id":3,"jsonrpc":"2.0","result":null}` вместо ошибки `-32600`.
- **Подтверждённая первопричина:** `id.unwrap_or(Value::Null)` вместо `if let Some(req_id) = id` и отсутствие проверки `self.shutdown_requested`.
- **Группа:** `RC-LSP-7`.
- **Проверенные сиблинги:** Ветка `Some(_)` (`lib.rs:254`) корректно проверяет `if let Some(req_id) = id`, остальные 7 веток запросов — нет.
- **Приоритет:** **P3**
- **Проверенный план исправления:** После `shutdown_requested` отвечать ошибкой `-32600` на любые запросы (кроме `exit`) и отвечать во всех ветках запросов только при `id.is_some()`.

---

### Пункт 195 — `parse_macro_inner` игнорирует обычные строковые тела `aoc!("...")`, поддерживаемые `aoclang-core`/`aoclang-macros`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 4B (`lsp`)
- **Заявленная серьёзность (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡
- **Разбор подпунктов:**
  1. `parse_macro_inner` игнорирует обычные строковые тела `aoc!("...")` / `aoc! { name "..." }` — **Confirmed** (`rs_blocks.rs:332-446`).
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Точные координаты:** `aoclang-lsp/src/rs_blocks.rs:332-446` (`parse_macro_inner`), сравнение: `aoclang-core/src/lib.rs:557-567, 701-770`.
- **Эмпирическое воспроизведение (`./target/debug/aoclang-lsp`):**
  - `aoc! { day01 "part1:\n    x = 1\n    print(x)" }`: `textDocument/documentSymbol` вернул **`[]`**.
- **Подтверждённая первопричина:** `match sc.peek_char()` в `parse_macro_inner` поддерживает только `{...}` и `r"..."`/`r#"..."#`, но не `"..."`.
- **Группа:** `RC-LSP-6`.
- **Проверенные сиблинги:** Единый парсер `parse_macro_inner` обслуживает `aoc!`, `program!`, `module!`, `tests!`.
- **Приоритет:** **P3**
- **Проверенный план исправления:** Добавить ветку `Some('"')` в `parse_macro_inner` (`rs_blocks.rs:332`) с декодированием escape-последовательностей аналогично `aoclang-core/src/lib.rs:712` (`parse_quoted_string`) и вызовом `strip_leading_newline`.

---

### Пункт 196 — `Line2`/`Line3` `.contains` передают `border` вместо `true` в `contains_int` (расхождение с нативным на вырожденных линиях с `border=false`)
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-GEOM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-GEOM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/geom.rs:3199-3214` (строки `3201` и `3209`).
- **Доказательство (воспроизведено WASM vs Native):**
  `Line((0, 0), (0, 0)).contains((0, 0), border=false)` и 3D `Line((0, 0, 0), (0, 0, 0)).contains((0, 0, 0), border=false)`:
  - **WASM:** `false false` (`Line::contains_int` для вырожденной линии/точки при `border=false` возвращает `false`, т.к. `geom.rs:3201, 3209` передают `border`).
  - **Native (`codegen/geom.rs:329`):** `true true` (`{{ let _ = {border}; {place}.contains_int({}, true) }}`).
  (Причём в том же файле `eval_geom_contains` на `geom.rs:2902-2915` уже передаёт `true`.)

---

### Пункт 197 — `GeomValue::geom_eq` использует IEEE `==` вместо `total_cmp` (расхождение с нативным `PartialEq` и собственным `impl PartialEq for GeomValue` на `NaN`)
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-FLOAT-ORD-EQ` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-FLOAT-ORD-EQ`, **ПЕРЕСМОТР против `review-astra`: `🟠` → ПРИНЯТЬ**).
- **Локация:** `aoclang-wasm/src/geom.rs:2280-2294` (`GeomValue::geom_eq`) в противоречии с `aoclang-wasm/src/geom.rs:2460-2463` (`impl PartialEq for GeomValue`) и нативным `aoclang-aoc/src/geom.rs:2939-2942` (`cmp`/`total_cmp`).
- **Доказательство (воспроизведено WASM vs Native по всем 5 семействам):**
  Сравнение `c1 == c2` при `nan = sqrt(-1.0)` для `Circle`, `Sphere`, `Segment`, `Line`, `Ray`:
  - **WASM:** `false false false false false`.
  - **Native:** `true true true true true`.
  (Нативный `Circle` и остальные геометрические структуры используют `cmp` через `total_cmp` для `PartialEq`; в WASM `aoc_eq_leaf` вызывает `geom_eq`, который делает поэлементное `==`.)

---

### Пункт 198 — `parse_sized_num` вызывает `.trim()`, тогда как нативный парсинг sized-чисел пробелы отвергает
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P2`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/stdlib.rs:2607-2608` (`let t = text.trim();`), в сравнении с `aoclang-core/src/codegen/mod.rs:8297` (`{}.parse::<{name}>()`).
- **Доказательство (воспроизведено WASM vs Native):**
  `i32(" 42 ")`:
  - **WASM:** `42`.
  - **Native:** ошибка времени выполнения (`parse error`).
  Примечание: `parse_int` (`int(" 42 ")`) и `parse_float` (`float(" 1.5 ")`) намеренно триммят пробелы в обоих бэкендах; расхождение касается только `parse_sized_num` (`i8..u128, isize, usize, f32`).

---

### Пункт 199 — `int_abs`/`sized_int_abs` игнорируют `forbid_implicit_panics` (ошибка на `MIN` вместо `wrapping_abs()`, как в нативном бэкенде)
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-WASM-NUM-PARITY` | **Аудит:** Shard 5 (`wasm`)
- **Вердикт:** **ПРИНЯТЬ** (`P1`, `RC-WASM-NUM-PARITY`, оценка `review-astra`: `🟢`).
- **Локация:** `aoclang-wasm/src/stdlib.rs:142-153` (`sized_int_abs`), `638-642` (`int_abs`), вызовы `eval.rs:8174-8175` (`abs(...)` и `abs(list)`) и `eval.rs:8909-8910` (`x.abs()`), а также `eval.rs:234-267` (`Evaluator` не хранит `forbid_implicit_panics`, хотя `lib.rs:2109-2110` его парсит в `CompileOptions`).
- **Доказательство (воспроизведено WASM vs Native при `profile = "core"` с `forbid_implicit_panics = true`):**
  `a = (-9223372036854775807 as i64) - 1; b = (-2147483647 as i32) - 1; print(abs(a), abs(b))`:
  - **Native (`codegen/mod.rs:8586-8587`):** генерирует `.wrapping_abs()`, выводит `-9223372036854775808 -2147483648`.
  - **WASM:** падает с ошибкой `"abs: результат не помещается в целое число"`.
- **Валидация фикса `review-neon.md`:** Пробросить `forbid_implicit_panics: bool` из `CompileOptions` в `Evaluator` (`execute_project_*` / `Evaluator`), и передавать его в `stdlib::int_abs` и `stdlib::sized_int_abs` на обоих сайтах (`eval.rs:8174-8175` и `8909-8910`), возвращая `wrapping_abs` при `forbid_implicit_panics == true`.

---

### Пункт 200 — `sliding_max` паникует на `unwrap()` при `k == 0` и непустом `xs`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `sliding_max` паникует на `unwrap()` при `k == 0` и непустом `xs`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** `kb/rust/src/seq.rs:61-65` выталкивает `i` при `k == 0` и паникует на `dq.front().unwrap()`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/seq.rs:53-69`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `sliding_max(&[1, 2, 3], 0)` → паника `Option::unwrap() on a None value` (`seq.rs:65:37`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-ALGO`. Приоритет: **P3**.
- **План исправления:** Добавить `if k == 0 { return Vec::new(); }` (или `assert!(k > 0)`) в начале `sliding_max`.

---

### Пункт 201 — `eval_math` пропускает только пробел `0x20` (обрываясь на `\t`/`\n`), игнорирует лишние `)`/хвост и индексирует `b[*pos]` без проверки конца
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `eval_math` пропускает только пробел `0x20`, игнорирует лишние `)`/хвост и индексирует `b[*pos]` без проверки конца.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** Все три подпункта в `kb/rust/src/parse.rs:94, 115, 120, 150, 159` подтверждены: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/parse.rs:92-160`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `eval_math("1\t+\n2") == 1`, `eval_math("1 + 2 ) garbage") == 3`, `eval_math("1 + ")` → паника `index out of bounds` (`parse.rs:115:15`).
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-ALGO`. Приоритет: **P3**.
- **План исправления:** В `kb/rust/src/parse.rs`: `is_ascii_whitespace()`, проверки `*pos < b.len()` в `atom` и `skip_spaces` + `assert_eq!(pos, b.len())` в `eval_math`.

---

### Пункт 202 — `count_paths_dag` паникует с OOB на внешних соседях/цели `>= edges.len()`, допускаемых `toposort` и `count_paths_memo`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `count_paths_dag` паникует с OOB на внешних соседях/цели `>= edges.len()`, допускаемых `toposort` и `count_paths_memo`.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** OOB-паники в `ways[goal]` (`dp.rs:34`) и `ways[n]` (`dp.rs:41`): **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/dp.rs:29-44`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `count_paths_dag(&[vec![]], 5)` → OOB в `dp.rs:34:9`; `count_paths_dag(&[vec![5], vec![]], 1)` → OOB в `dp.rs:41:52`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-ALGO`. Приоритет: **P3**.
- **План исправления:** В `dp.rs:34, 41`: `if let Some(slot) = ways.get_mut(goal) { *slot = 1; }` и `ways.get(n).copied().unwrap_or_else(|| i64::from(n == goal))` (уточнение к фиксу `review-neon.md` для полного паритета с `count_paths_memo` при `goal >= edges.len()`).

---

### Пункт 203 — `bfs_multi` не дедуплицирует стартовые вершины, раскрывая их многократно
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `bfs_multi` не дедуплицирует стартовые вершины, раскрывая их многократно.
- **Статус `review-astra.md`:** `🟢`
- **Разбор подпунктов:** `kb/rust/src/graph.rs:25-26` кладёт все дубликаты `starts` в `queue`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/rust/src/graph.rs:20-37`.
- **Воспроизведение и результат:**
  - Rust (`probe_crate`): `bfs_multi(&[1, 1, 1], ...)` вызвал `neighbors(&1)` 3 раза (всего 4 вызова вместо 2).
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-ALGO`. Приоритет: **P3**.
- **План исправления:** В `kb/rust/src/graph.rs:25-26` добавлять в `queue` только при `dist.insert(s, 0).is_none()`.

---

### Пункт 204 — `write_stats` генерирует сломанные 404-ссылки `/blob/<commit>` без пути файла для всех 58 строк `kb/stats.md`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `write_stats` генерирует сломанные 404-ссылки `/blob/<commit>` без пути файла для всех 58 строк `kb/stats.md`.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** `kb/tools/build.py:625` подставляет голый `BASE` без пути файла: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/tools/build.py:625`; `kb/stats.md`.
- **Воспроизведение и результат:**
  - Python (`probe_kb.py`): подтверждены все 58 строк со сломанной ссылкой `/blob/e4c1e40` в `kb/stats.md`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-TOOLS`. Приоритет: **P3**.
- **План исправления:** В `kb/tools/build.py:625` ссылаться на первый файл решения (`f"{BASE}/{first_path}"`) или страницу задачи AoC (`https://adventofcode.com/{year}/day/{day}`) и пересобрать `kb/stats.md`.

---

### Пункт 205 — Регулярка `AUTO` молча пропускает маркеры с хвостовыми пробелами, а `impl_re` (`line 703`) пропускает `impl Trait for Type`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — регулярка `AUTO` молча пропускает маркеры с хвостовыми пробелами, а `impl_re` (`line 703`) пропускает `impl Trait for Type`.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** Оба подпункта в `kb/tools/build.py:301` и `703` подтверждены: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/tools/build.py:301, 703`.
- **Воспроизведение и результат:**
  - Python (`probe_kb.py`): `AUTO` не сматчила маркер с хвостовыми пробелами; `rust_source("math", "LatticeArea")` пропустила `impl From<i128> for LatticeArea`.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-TOOLS`. Приоритет: **P3**.
- **План исправления:** Добавить `[ \t]*` в `AUTO` (`build.py:301`) и опциональный `... for` в `impl_re` (`build.py:703`).

---

### Пункт 206 — `re.search(r"<!--.*?-->", line)` пропускает незакрытые HTML-комментарии и битый второй маркер в той же строке
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — `re.search(r"<!--.*?-->", line)` пропускает незакрытые HTML-комментарии и битый второй маркер в той же строке.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:** Подтверждено в `kb/tools/lint.py:51-53`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `kb/tools/lint.py:51-53`.
- **Воспроизведение и результат:**
  - Python (`probe_kb.py`): `lint.lint()` на незакрытом `<!--` и втором битом маркере вернул `[]`; во всех текущих `kb/*.md` 0 валидных не-AUTO HTML-комментариев.
- **Первопричина / группа / сиблинги / приоритет:** `RC-KB-TOOLS`. Приоритет: **P3**.
- **План исправления:** В `kb/tools/lint.py:51-53` использовать проверку `"<!--" in stripped or "-->" in stripped` при `!AUTO_LINE.fullmatch(stripped) and stripped != CLOSE` (как в `build.py:775-778`).

---

### Пункт 207 — При отсутствии `/app.wasm` сервер отдаёт пустой HTTP 200, а клиент показывает зелёный аудит отсутствия утечки до `WebAssembly.compile`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 3 (`runtime_geom_kb`)
- **Заявлено (`review-neon.md`):** Low — при отсутствии `/app.wasm` сервер отдаёт пустой HTTP 200, а клиент показывает зелёный аудит отсутствия утечки до `WebAssembly.compile`.
- **Статус `review-astra.md`:** `🟡`
- **Разбор подпунктов:**
  1. `examples/06_fullstack_web/src/server.aoc:55-65` (`handle_wasm`) возвращает HTTP `200` с `Bytes::from_static("")`: **Confirmed**.
  2. `examples/06_fullstack_web/static/index.html:263-302` (`loadWasm`) не проверяет `resp.ok` и выставляет зелёный бейдж `audit-secret` до `WebAssembly.compile(bytes)`: **Confirmed**.
- **Итоговый вердикт:** **ПРИНЯТЬ**
- **Расположение в коде:** `examples/06_fullstack_web/src/server.aoc:55-65`; `examples/06_fullstack_web/static/index.html:263-302`.
- **Воспроизведение и результат:**
  - Трассировка: отсутствие `.wasm` → `handle_wasm()` отдаёт `200 OK` с 0 байт → `decoded.includes("BOARD_SERVER_SIGNING_SECRET") == false` → `audit-secret` становится `.pill ok` (`"0 байт утечки (вырезан HIR)"`), после чего `WebAssembly.compile` падает в `catch`, не сбрасывая зелёный бейдж.
- **Первопричина / группа / сиблинги / приоритет:** `RC-EXAMPLE-WASM-CHECK`. Приоритет: **P3**.
- **План исправления:** В `server.aoc:55-65` отдавать `(StatusCode::NOT_FOUND, headers, Bytes::from_static(""))` при отсутствии файла; в `index.html:263-302` проверять `resp.ok` и выполнять `WebAssembly.compile` + `instantiate` до показа зелёного аудита (сбрасывая бейджи в `catch`).

---

### Пункт 208 — При трапе `compiled.check_json()` блок `finally` вызывает `compiled.free()` на отравленном wasm32-инстансе
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟢`
- **Разбор подпунктов:**
  1. Трап в `compiled.check_json()` вне inner `try/catch` оставляет `trapped = false`, из-за чего `finally` вызывает `compiled.free()` на отравленном wasm32-инстансе — **Confirmed** (`wasm.worker.ts:387-439`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/adapters/workers/wasm.worker.ts:387-439`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #208: compiled.check_json() trap invokes compiled.free() in finally on poisoned wasm32 instance 1ms` (exit 0).
  - При `WebAssembly.RuntimeError` из `compiled.check_json()` `finally` вызывает `compiled.free()`, генерируя вторичный trap на отравленном инстансе до отправки оригинальной ошибки/трапа в `catch`.
- **Подтверждённая первопричина:** `compiled.check_json()` (`391`) вынесен за пределы блока `try/catch` (`405-424`), выставляющего `trapped = true`.
- **Группа `RC-*`:** `RC-DEV-WASM-LIFECYCLE`
- **Проверенные сиблинги:** Все другие обработчики в `wasm.worker.ts` (`useProject` `319-385`, `LINT` `278-293`, `CHECK` `295-310`) не создают `CompiledProgram`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Обернуть `compiled.check_json()` (и последующий цикл до `finally`) в `try/catch`, устанавливая `trapped = true` при `classifyTrap(err).isTrap`, или обнулять/не освобождать `compiled` в `finally` при trap-ошибках.

---

### Пункт 209 — `resolveYearAndDay` не валидирует диапазоны `2015..2100` и `1..25`, роняя валидацию схемы на 404/битых URL
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `resolveYearAndDay` не валидирует допустимые диапазоны года (`2015..2100`) и дня (`1..getMaxDaysForYear(year)`), вызывая падение `RawPuzzleSnapshotSchema` — **Confirmed** (`domExtractor.ts:242-269`; `schemas.ts:680-681, 696-716`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/core/extractor/domExtractor.ts:242-269`; `devtools/src/core/domain/schemas.ts:680-681, 696-716`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part1.spec.ts`: `✓ #209: resolveYearAndDay accepts out-of-range years/days causing RawPuzzleSnapshotSchema failure 3ms` (exit 0).
  - Для `/1999/day/99` `resolveYearAndDay` возвращает `{ year: 1999, day: 99 }`, после чего `RawPuzzleSnapshotSchema.safeParse(...)` падает с ошибкой валидации.
- **Подтверждённая первопричина:** Регулярные выражения `URL_DAY_RE` (`250-258`) и `headerYearMatch` (`263-266`) принимают любые числа без сверки со схемой.
- **Группа `RC-*`:** `RC-DEV-MV3-SEC`
- **Проверенные сиблинги:** Оба парсера в `resolveYearAndDay` — URL (`250-258`) и заголовок страницы (`263-266`), а также `RawPuzzleSnapshotSchema`.
- **Валидированный приоритет:** `P3`
- **Валидированный план исправления:**
  - **Дополнение к `review-neon.md`:** Валидировать год (`2015..2100`) не только в ветке `URL_DAY_RE`, но и в ветке `headerYearMatch` (`263-266`), а день — относительно `1..getMaxDaysForYear(year)` (а не константных `1..25`), согласуясь с `schemas.ts:680-681, 696-716`.

---

### Пункт 210 — `syncHostSize()` не вызывает `cancelCameraAnimation()`, из-за чего активная анимация перезаписывает новый масштаб старым
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟠`
- **Разбор подпунктов:**
  1. `syncHostSize()` пересчитывает `cameraState = computeAutoCamera()`, не вызывая `cancelCameraAnimation()` — при активной rAF-анимации следующий кадр `tick()` перезаписывает новый масштаб старыми `animFromCam`/`animToCam` — **Confirmed** (`VisCanvas2D.vue:176, 218-231, 1625-1641`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/vis/VisCanvas2D.vue:176, 218-231, 1625-1641`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #210: VisCanvas2D syncHostSize does not cancel active camera animation, letting rAF overwrite resized scale 2ms` (exit 0).
  - При изменении размера холста во время запущенной анимации камеры следующий rAF-кадр сбрасывает `cameraState` обратно на интерполяцию старых `animFromCam`/`animToCam`. Тем самым снято возражение `review-astra.md` (`🟠`).
- **Подтверждённая первопричина:** Забытый вызов `cancelCameraAnimation()` при сбросе/пересчёте камеры на ресайзе в `syncHostSize()`.
- **Группа `RC-*`:** `RC-DEV-VIS-CAM`
- **Проверенные сиблинги:** Все места модификации `cameraState` и вызова `cancelCameraAnimation` в `VisCanvas2D.vue`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Вызывать `cancelCameraAnimation()` внутри `syncHostSize()` при обновлении `hostWidth`/`hostHeight` (перед пересчётом автокамеры / рендером).

---

### Пункт 211 — `runExampleSuite` сбрасывает `visMaximized` только при `onlyCaseId`, оставляя его застрявшим в `true` после полного прогона без визуализации
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟠`
- **Разбор подпунктов:**
  1. `runExampleSuite` без `onlyCaseId` не сбрасывает `visMaximized` и `activeBottomTab = 'vis'` после полного прогона, когда визуализация пропадает — **Confirmed по состоянию state** (`useStudioState.ts:1465-1474`), хотя в DOM `PlaygroundPane.vue:237-247` дополнительно защищено проверкой `activeVisTrace.value !== null` (но само `visMaximized.value` и `activeBottomTab.value` залипают и авто-развернут панель, как только визуализация снова появится, либо не переключат обратно на `'output'` при `!check.ok`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/composables/useStudioState.ts:1465-1474`; `devtools/src/components/PlaygroundPane.vue:237-247`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #211: runExampleSuite without onlyCaseId leaves visMaximized=true and activeBottomTab=vis when vis disappears 6ms` (exit 0).
  - После максимизации `vis` и повторного полного прогона сюита без визуализации `activeBottomTab.value === 'vis'` и `visMaximized.value === true` остаются залипшими. Тем самым снято возражение `review-astra.md` (`🟠`).
- **Подтверждённая первопричина:** Ветка сброса в `onCaseDone` срабатывает только внутри `else if (onlyCaseId && ...)`.
- **Группа `RC-*`:** `RC-DEV-UI-DOCK`
- **Проверенные сиблинги:** `PlaygroundPane.vue:237-247` (`isVisMaximized`), полный прогон vs одиночный прогон vs ошибка компиляции `check`.
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:**
  - **Поправка к `review-neon.md`:** Нельзя слепо менять условие внутри `onCaseDone` на `onlyCaseId || activeBottomTab.value === 'vis'`, т.к. в наборе из нескольких кейсов (например кейс 1 без `vis`, кейс 2 с `vis`) завершение кейса 1 преждевременно сбросит вкладку/максимизацию до окончания кейса 2! Вместо этого в `onCaseDone` сбрасывать только при `onlyCaseId || inspectedTargetId.value === result.caseId`, а также проверять отсутствие `vis`-сцен после окончания всего `runExampleSuite` (и при неуспешном `check`).

---

### Пункт 212 — Клавиатурная навигация вкладок редактора хардкодит `['aoc', 'rust']`, рассинхронизируясь с VFS-вкладками (у которых нет `@keydown`)
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `onEditorTabKeyDown` хардкодит `const tabs = ['aoc', 'rust']` и не привязан к VFS-вкладкам, нарушая клавиатурную навигацию — **Confirmed** (`PlaygroundPane.vue:411-537`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/PlaygroundPane.vue:411-454, 463-474, 533`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #212: PlaygroundPane onEditorTabKeyDown hardcodes [aoc, rust] and skips VFS tabs 5ms` (exit 0).
  - Нажатие `ArrowRight` на `tab-aoc` при наличии VFS-вкладок активирует `'rust'` вместо VFS-файла, а на самих VFS-вкладках `@keydown` вообще не работает.
- **Подтверждённая первопричина:** Статический массив `['aoc', 'rust']` вместо актуального списка вкладок редактора и отсутствие обработчика `@keydown` в `v-for` для VFS-файлов.
- **Группа `RC-*`:** `RC-DEV-UI-DOCK`
- **Проверенные сиблинги:** Все кнопки `role="tab"` заголовка редактора в `PlaygroundPane.vue:454, 463-474, 533`.
- **Валидированный приоритет:** `P3`
- **Валидированный план исправления:** Строить массив вкладок динамически (`['aoc', ...props.vfsFiles.map(...), 'rust']`) и повесить `@keydown="onEditorTabKeyDown"` на VFS-вкладки (передавая идентификатор текущей вкладки или определяя его из активной вкладки/`data-tab`).

---

### Пункт 213 — Горячая клавиша `Space` перехватывает нажатие на сфокусированных `<button>` внутри сцены
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `onStageKeyDown` перехватывает `Space` на сфокусированных `<button>`/`<a>` внутри сцены, вызывая `preventDefault()` и `togglePlay()` вместо активации кнопки — **Confirmed** (`VisStagePane.vue:225-244`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/vis/VisStagePane.vue:225-244`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #213: VisStagePane intercepts Space key on focused <button> inside stage 3ms` (exit 0).
  - Событие `keydown` с `code: 'Space'` и `target = <button>` проходит guard строк `226-231` и вызывает `togglePlay()` с `defaultPrevented === true`.
- **Подтверждённая первопричина:** Фильтр интерактивных элементов в `onStageKeyDown` исключает только `TEXTAREA`, `SELECT`, не-`range` `INPUT` и `isContentEditable`, но не интерактивные кнопки и ссылки.
- **Группа `RC-*`:** `RC-DEV-UI-DOCK`
- **Проверенные сиблинги:** Все хоткеи в `onStageKeyDown` (`VisStagePane.vue:225-244`) и элементы управления сценой (`vis-maximize-btn`, `vis-speed-*`, `vis-legend-group-*`).
- **Валидированный приоритет:** `P3`
- **Валидированный план исправления:** Для `Space` (и при фокусе на интерактивных контролах вроде `button, a, [role="button"]`) пропускать перехват горячей клавиши через `target?.closest('button, a, [role="button"]')`.

---

### Пункт 214 — `setProfile` пишет в хранилище fire-and-forget в обход очереди `saveDay`/`flushPendingCodeSave`, проглатывая ошибки
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `setProfile` выполняет fire-and-forget запись мимо очереди `saveDay`/`flushPendingCodeSave` и глотает ошибки хранилища — **Confirmed** (`useStudioState.ts:582-647, 1140-1146`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/composables/useStudioState.ts:582-647, 1140-1146`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #214: setProfile writes fire-and-forget bypassing saveDay queue and swallows storage errors 5ms` (exit 0).
  - При `setProfile('core')` и падении `vault.setRecord('profile', ...)` ошибка подавляется без выставления `saveError`, а быстрые последовательные записи не сериализуются через `saveDay`/`flushPendingCodeSave`.
- **Подтверждённая первопричина:** Прямой вызов `void vault.setRecord('profile', targetKey, next).catch(() => undefined)` вместо участия в едином механизме отложенного сохранения и обработки ошибок `saveDay`.
- **Группа `RC-*`:** `RC-DEV-STUDIO-ASYNC`
- **Проверенные сиблинги:** Механика `dirtyCodeByDay`/`saveDay`/`flushPendingCodeSave` (`582-647`).
- **Валидированный приоритет:** `P2`
- **Валидированный план исправления:** Завести `dirtyProfileByDay`, включать сохранение профиля в `saveDay`/`flushPendingCodeSave` и пробрасывать ошибки записи в `saveError` единообразно с сохранением кода.

---

### Пункт 215 — `ExampleOutputPane` (и `PlaygroundPane.vue:837,857`) не отображает и не передаёт `diag.file` при клике по ошибке компиляции в VFS-модуле
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6A (`devtools`)
- **Статус:** `review-neon.md`: `Low` | `review-astra.md`: `🟡`
- **Разбор подпунктов:**
  1. `ExampleOutputPane` (и биндинги `PlaygroundPane`) не отображает и не передаёт `diag.file` при клике по ошибке компиляции в VFS-модуле — **Confirmed** (`ExampleOutputPane.vue:29, 239-242`, `PlaygroundPane.vue:837, 857` vs `diag-tray` `698, 711`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Точные места в репозитории:** `devtools/src/components/ExampleOutputPane.vue:29, 239-242`; `devtools/src/components/PlaygroundPane.vue:698, 711, 837, 857`; сиблинг без `file`: `devtools/src/components/TestBenchPane.vue:48` / `StudioApp.vue:82-87`
- **Эмпирическое воспроизведение:**
  - Проба в `probe_part2.spec.ts`: `✓ #215: ExampleOutputPane and PlaygroundPane drop diag.file on compile error click 6ms` (exit 0).
  - При клике по ошибке компиляции с `{ file: 'utils.aoc', line: 7 }` `ExampleOutputPane` эмитит `jumpToLine` только с `[7]` без `file`, а `PlaygroundPane` вызывает `jumpToDiagnostic($event)` без второго аргумента `file`.
- **Подтверждённая первопричина:** Сигнатура события `jumpToLine` в `ExampleOutputPane` и два обработчика в `PlaygroundPane` были обновлены не полностью при добавлении VFS-модулей (в отличие от `diag-tray`).
- **Группа `RC-*`:** `RC-DEV-UI-DOCK`
- **Проверенные сиблинги:** `PlaygroundPane.vue:698, 711` (`diag-tray` уже передаёт `d.file`), `TestBenchPane.vue:48` / `StudioApp.vue:82-87` (`runtimeErrorLine` в `CaseExecutionResult` пока не содержит `file`).
- **Валидированный приоритет:** `P3`
- **Валидированный план исправления:** Расширить `defineEmits` в `ExampleOutputPane.vue:29` на `jumpToLine: [line: number, file?: string]`, выводить `diag.file` рядом с номером строки и вызывать `emit('jumpToLine', diag.line, diag.file)` на строке `241`; в `PlaygroundPane.vue:837, 857` передавать `(line, file) => jumpToDiagnostic(line, file)`.

---

### Пункт 216 — При runtime-ошибке в Core-профиле показывается лишний непрерванный блок вывода, а в `TryInPlayground.astro` отсутствует `data-role="common-label"`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — При runtime-ошибке в Core-профиле показывается лишний непрерванный блок вывода, а в `TryInPlayground.astro` отсутствует `data-role="common-label"`.
- **Статус `review-astra.md`:** 🟠.
- **Разбор подпунктов:**
  1. При runtime-ошибке в Core-профиле (`part1 == null, part2 == null, main_output == null, setup_output == null`) условие `if (profile === 'core' && !res.part1 && !res.part2)` в `docs/src/lib/editorUi.ts:256` раскрывает `commonBox`, снимает `is-interrupted` и выводит `main() · stdout: (нет вывода)` — **Подтверждено**.
  2. В `docs/src/components/TryInPlayground.astro:173` отсутствует атрибут `data-role="common-label"` (из-за чего строка `editorUi.ts:253` не находит заголовок и оставляет `'const / common · до ошибки'` даже при успешном Core-выводе в `commonBox`) — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/lib/editorUi.ts:253-270`
  - `docs/src/components/TryInPlayground.astro:173` (сиблинги `IdeWorkbench.astro:488` и `Playground.astro:318` уже имеют `data-role="common-label"`).
- **Воспроизведение / проверка (настоящий `aoclang_wasm`):**
  `run_project_json("main", 'fn main():\n    x = 1 / 0\n    print(x)\n', "{}", "", 100000, "core")` возвращает `{"ok":false,"setup_output":null,"part1":null,"part2":null,"runtime_error":"aoc! main, строка 2: деление на ноль"}`.
  Трассировка `editorUi.ts:254-261`: `coreDirectOutput === null`, `branchTaken === true` -> `commonBox` открывается с текстом `"(нет вывода)"`.
- **Первопричина и группа:** Отсутствие проверки `coreDirectOutput !== null` в `renderPartOutputs` и пропуск `data-role="common-label"` в разметке `TryInPlayground.astro` (одиночный).
- **Приоритет и план исправления (`P3`):**
  1. В `docs/src/lib/editorUi.ts:256` изменить условие на `if (profile === 'core' && !res.part1 && !res.part2 && coreDirectOutput !== null)`.
  2. В `docs/src/components/TryInPlayground.astro:173` добавить `data-role="common-label"`.

---

### Пункт 217 — Пункт 217
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — `highlightRustCode()` ищет закрывающий `'` с `i + 2` вместо `i + 3`, ломая `'\''`, а ограничение `end - i <= 8` отвергает 5–6-значные `\u{...}`.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. Поиск с `i + 2` ломает `'\''` — **Подтверждено**.
  2. Лимит `end - i <= 8` отвергает 5–6-значные `\u{1F600}` (`end - i == 9` или `10`) — **Подтверждено** (также отсутствует проверка отсутствия `\n` до `end`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/data/highlight.ts:450-458`
  - `editors/antigravity-plugin/ui/src/highlight.ts:450-458`
- **Воспроизведение / проверка (`highlightRustCode`):**
  - `let c = '\''; let x = 1;` -> `<span class="tok-str">'\'</span>'; ...` (ложный конец на экранированной кавычке).
  - `let c = '\u{1F600}';` -> `'\u{<span class="tok-num">1F600</span>}';` (не распознано как строковый/символьный литерал).
- **Первопричина и группа:** Ошибка индекса поиска `i + 2` и заниженная максимальная длина `8` (одиночный в `highlight.ts`).
- **Приоритет и план исправления (`P3`):**
  В обоих файлах `highlight.ts:452-453`: искать закрывающую `'` начиная с `i + 3`, увеличить предел до `end - i <= 11` (для `'\u{10FFFF}'`) и проверять `!code.slice(i, end).includes('\n')`.

---

### Пункт 218 — `Shift+Tab` в позиции `0` на пустой первой строке вычисляет `lineStart = 1` (`lastIndexOf('\n', -1)`), снимает отступ со 2-й строки и телепортирует туда курсор
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — `Shift+Tab` в позиции `0` на пустой первой строке вычисляет `lineStart = 1` (`lastIndexOf('\n', -1)`), снимает отступ со 2-й строки и телепортирует туда курсор.
- **Статус `review-astra.md`:** 🟢.
- **Разбор подпунктов:** Единый дефект в обоих файлах (`docs/src/lib/editorUi.ts:198` и `editors/antigravity-plugin/ui/src/main.ts:1204`) — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/lib/editorUi.ts:198`
  - `editors/antigravity-plugin/ui/src/main.ts:1204`
- **Воспроизведение / проверка:**
  На `val = "\n    abc"`, `start = 0`: `val.lastIndexOf("\n", -1) + 1 === 1`, `spaces === 4`, `newVal === "\nabc"`, `selectionStart = Math.max(1, 0 - 4) = 1`.
- **Первопричина и группа:** Особенность JS `String.prototype.lastIndexOf(search, -1)` (приводит отрицательный `fromIndex` к `0`) (`RC-EDITOR-SHIFTTAB`).
- **Приоритет и план исправления (`P3`):**
  В `docs/src/lib/editorUi.ts:198` и `editors/antigravity-plugin/ui/src/main.ts:1204` заменить на `const lineStart = start === 0 ? 0 : val.lastIndexOf('\n', start - 1) + 1;`.

---

### Пункт 219 — Обработчик `'error'` воркера не проверяет `activeWorker === worker`, из-за чего запоздалый `ErrorEvent` убитого воркера может убить новый
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — Обработчик `'error'` воркера не проверяет `activeWorker === worker`, из-за чего запоздалый `ErrorEvent` убитого воркера может убить новый.
- **Статус `review-astra.md`:** 🟠.
- **Разбор подпунктов:**
  1. Обработчик `'error'` (`wasmRunner.ts:313-320`) вызывает `terminate(...)` без проверки `activeWorker === worker` — **Подтверждено**.
  2. Защита в `'message'` (`wasmRunner.ts:291-311`): сейчас частично прикрыта тем, что `terminate()` очищает `pendingReqs`, но явная проверка `if (activeWorker !== worker) return;` исключает любую гонку при повторном появлении запросов.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/lib/wasmRunner.ts:291-320`
- **Воспроизведение / проверка (`MockWorker` + `createWasmRunner`):**
  `ac1.abort()` завершает `w1`, следующий `runner.call(...)` создаёт `w2`; запоздалое событие `w1.emit("error", ...)` вызывает `terminate(...)` -> `w2.terminated === true`, активный запрос `p2` отклонён с `{"stage":"trap","errorName":"WorkerError","errorMessage":"late error from w1"}`.
- **Первопричина и группа:** Отсутствие проверки актуальности `activeWorker === worker` в обработчиках событий `Worker` (одиночный в `docs/src/lib/wasmRunner.ts`).
- **Приоритет и план исправления (`P2`):**
  Добавить `if (activeWorker !== worker) return;` в начало обоих слушателей (`message` на строке `292` и `error` на строке `314`).

---

### Пункт 220 — TextMate-грамматики не подсвечивают регистронезависимые/с пробелом `#`-директивы и считают `do` в `|> do { ... }` вызовом функции
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — TextMate-грамматики не подсвечивают регистронезависимые/с пробелом `#`-директивы и считают `do` в `|> do { ... }` вызовом функции.
- **Статус `review-astra.md`:** 🟢 (+ раздел 5: подтверждено).
- **Разбор подпунктов:**
  1. Регистронезависимые (`#DEFINE`) и с пробелом (`# ifdef`) `#`-директивы не подсвечиваются как `keyword.control.directive.aoclang` во всех 3 TextMate-грамматиках (`docs:24`, `vscode:23`, `injection:222`) — **Подтверждено** (`aoclangLanguage.ts:158` уже имеет `/i`, но не допускает `\s*` после `#`; `highlight.ts:214` подсвечивает `#DEFINE`, но на `# ifdef` разрывает `#` и `ifdef`).
  2. `do` в `xs |> do { it + 1 }` подсвечивается как `entity.name.function.aoclang` во всех 3 TextMate-грамматиках (`docs:201`, `vscode:153`, `injection:369`) — **Подтверждено** (`highlight.ts:276` и `aoclangLanguage.ts:209` уже корректно подсвечивают `do {` как `keyword`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/grammars/aoclang.tmLanguage.json:24, 201`
  - `editors/vscode/syntaxes/aoclang.tmLanguage.json:23, 153`
  - `editors/vscode/syntaxes/aoclang.injection.json:222, 369`
  - (Связанные места: `devtools/src/editor/aoclangLanguage.ts:158`, `docs/src/data/highlight.ts:214`, `editors/antigravity-plugin/ui/src/highlight.ts:214` — пробел после `#`).
- **Воспроизведение / проверка (Shiki + `audit-theme`):**
  - `#DEFINE N 5` и `  # ifdef FOO` не получают `keyword.control.directive.aoclang`.
  - `xs |> do { it + 1 }` -> `do` получает `entity.name.function.aoclang`.
- **Первопричина и группа:** Неполный регекс директив и pipe negative lookahead в TextMate-грамматиках (`RC-TM-GRAMMAR`).
- **Приоритет и план исправления (`P3`):**
  Во всех 3 TextMate-грамматиках:
  1. Заменить правило директив на `(?i)^\\s*#\\s*(?:define|if|ifdef|ifndef|else|endif|undef)\\b`.
  2. В pipe-правиле добавить `do\\b(?=\\s*\\{)|` в negative lookahead после `|>`.
  3. Дополнительно разрешить `#\s*` в `aoclangLanguage.ts:158` и `highlight.ts:214`.

---

### Пункт 221 — `if (encCode)` вместо `if (encCode !== null)` не декодирует валидные share-ссылки с пустым кодом, теряя `input`, `files` и `profile`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟢 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — `if (encCode)` вместо `if (encCode !== null)` не декодирует валидные share-ссылки с пустым кодом, теряя `input`, `files` и `profile`.
- **Статус `review-astra.md`:** 🟢.
- **Разбор подпунктов:** Единственное утверждение — **Подтверждено** (сиблинг в `TryInPlayground.astro:37`: `if (code)` тоже пропускает пустую строку, хотя для inline-кнопки `canRunInline` требует непустой код).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/lib/shareCodec.ts:95` (и строка `110` для `encFiles !== null`)
- **Воспроизведение / проверка:**
  `buildShareUrl("https://example.com/playground/", { code: "", input: "1\n2\n3", profile: "core", files: { "./helper.aoc": "..." } })` даёт `#code=&input=...`, и `parseShareUrl(...)` возвращает `null`.
- **Первопричина и группа:** Проверка truthiness строки `if (encCode)` вместо `if (encCode !== null)` (`RC-DOCS-SHARE`).
- **Приоритет и план исправления (`P3`):**
  Заменить `if (encCode)` на `if (encCode !== null)` в `docs/src/lib/shareCodec.ts:95` (и `if (encFiles !== null)` в строке `110`).

---

### Пункт 222 — Двойной клик по кнопкам Copy/Share за 1.8 с навсегда фиксирует подпись `'Скопировано ✓'`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — Двойной клик по кнопкам Copy/Share за 1.8 с навсегда фиксирует подпись `'Скопировано ✓'`.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. Повторный клик в окне `1800ms`/`1600ms` сохраняет `prev = 'Скопировано ✓'` и ставит второй `setTimeout`, перезаписывающий кнопку на `'Скопировано ✓'` навсегда — **Подтверждено** во всех 5 точках в `docs/src/components/` **и в сиблинге** `editors/antigravity-plugin/ui/src/main.ts:1349-1353` (`orig = 'Copied'`).
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `docs/src/components/IdeWorkbench.astro:1399-1403, 1413-1417`
  - `docs/src/components/Playground.astro:1176-1180, 1190-1194`
  - `docs/src/components/IdeLauncher.astro:135-141`
  - Аудированный сиблинг: `editors/antigravity-plugin/ui/src/main.ts:1349-1353` (и строка `1261` без `clearTimeout`).
- **Воспроизведение / проверка:** Трассировка: клик 1 (`prev = 'Поделиться'`, `t=0`), клик 2 (`prev = 'Скопировано ✓'`, `t=200ms`); на `t=1800ms` ставится `'Поделиться'`, на `t=2000ms` второй таймер навсегда возвращает `'Скопировано ✓'`.
- **Первопричина и группа:** Чтение `textContent` после начала анимации копирования без сохранения исходного текста и отмены предыдущего таймера (`RC-COPY-TIMER`).
- **Приоритет и план исправления (`P3`):**
  Во всех 6 точках хранить исходную подпись в `btn.dataset.origLabel ??= btn.textContent || fallback` и хранить активный timer ID (в замыкании или `WeakMap`) с `clearTimeout` перед новым `setTimeout`.

---

### Пункт 223 — `Cmd/Ctrl+Enter` в read-only виджете `mode: 'code'` запускает `runProgram()` и превращает его в полную Studio
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — `Cmd/Ctrl+Enter` в read-only виджете `mode: 'code'` запускает `runProgram()` и превращает его в полную Studio.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. Глобальный `keydown` (`main.ts:1244-1249`) вызывает `runProgram()` без проверки `state.payload.mode !== 'code'` — **Подтверждено**.
  2. `runProgram()` (`main.ts:1055-1126`) не проверяет `state.payload.mode === 'code'` и при ответе `run_aoclang` перезаписывает `state.payload` с `mode: 'studio'` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/antigravity-plugin/ui/src/main.ts:1055-1126, 1244-1249`
- **Воспроизведение / проверка:** Трассировка `main.ts:1245` (`document.addEventListener('keydown', ...)` без проверки `mode`) -> `runProgram()` (`1082`: `callServerTool({ name: 'run_aoclang', ... })`) -> `server.mjs:285` возвращает `mode: 'studio'` -> `renderAll()` открывает панель ввода/вывода и вкладки редактора.
- **Первопричина и группа:** Отсутствие guard-проверки `state.payload.mode === 'code'` в `keydown` и `runProgram()` (`RC-AGY-MCP` / одиночный).
- **Приоритет и план исправления (`P2`):**
  Добавить `if (state.payload.mode === 'code') return;` в начало `runProgram()` (`main.ts:1055`) и в глобальный обработчик `keydown` (`main.ts:1245`).

---

### Пункт 224 — В Helix (last-match-wins) правило `@type` после ALL_CAPS `@constant` полностью его перекрывает
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — В Helix (last-match-wins) правило `@type` после ALL_CAPS `@constant` полностью его перекрывает.
- **Статус `review-astra.md`:** 🟠 («требует проверки — фактический выбор подсветки установленным Helix»).
- **Разбор подпунктов:**
  1. Установленный `hx --health aoclang` подтверждает `Tree-sitter parser: ✓` и `Highlight queries: ✓`.
  2. В `editors/tree-sitter-aoclang/queries/highlights.scm` вся схема построена под модель Helix last-match-wins (строка `27`: `; General identifiers (placed before more specific captures)` — `(identifier) @variable` в начале перекрывается последующими правилами). Строки `51-52` (`@type` на `^[A-Z][A-Za-z0-9_]*$`) идут **после** строк `48-49` (`@constant` на `^[A-Z][A-Z0-9_]+$`), поэтому любой `ALL_CAPS`-идентификатор (например `SWAMP_COST`) сначала захватывается как `@constant`, а затем безусловно перезаписывается как `@type` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/tree-sitter-aoclang/queries/highlights.scm:48-52`
- **Воспроизведение / проверка:** Инспекция `highlights.scm:27-59` + `hx --health aoclang` (подтверждает активную интеграцию Helix с этими queries). Для `SWAMP_COST`: `^[A-Z][A-Z0-9_]+$` (строка 49) и `^[A-Z][A-Za-z0-9_]*$` (строка 52) оба истинны -> в модели last-match-wins побеждает последний захват (`@type`).
- **Первопричина и группа:** Неверный порядок конкурирующих паттернов `@constant` и `@type` в Helix `highlights.scm` (`RC-TS-GRAMMAR`).
- **Приоритет и план исправления (`P3`):**
  Поменять местами правила в `editors/tree-sitter-aoclang/queries/highlights.scm:48-52`: поставить `@type` (`^[A-Z][A-Za-z0-9_]*$`) *перед* `@constant` (`^[A-Z][A-Z0-9_]+$`), оставив оба перед `@constant.builtin` (`Ok|Err`) и `@type.builtin`.

---

### Пункт 225 — Временный `languages.toml` создаётся в `HELIX_CONFIG_DIR` вместо каталога цели симлинка → падение `EXDEV` между ФС
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — Временный `languages.toml` создаётся в `HELIX_CONFIG_DIR` вместо каталога цели симлинка → падение `EXDEV` между ФС.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. `tempfile.NamedTemporaryFile(..., dir=HELIX_CONFIG_DIR, ...)` создаёт файл в `HELIX_CONFIG_DIR`, а `pending.replace(HELIX_LANGUAGES_TOML.resolve())` переносит его в каталог цели симлинка, что при разных точках монтирования вызывает `EXDEV` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/helix/install.py:262-268`
- **Воспроизведение / проверка (`python3` с симлинком между разными каталогами):**
  `NTF dir vs resolved parent: [(PosixPath('/var/folders/.../tmpkchg_xxl'), PosixPath('/private/var/folders/.../tmp2whyuu06'))] equal? False` — временный файл создаётся в `HELIX_CONFIG_DIR`, а не в `HELIX_LANGUAGES_TOML.resolve().parent`.
- **Первопричина и группа:** Несоответствие каталога `NamedTemporaryFile` целевому пути `HELIX_LANGUAGES_TOML.resolve()` (одиночный в `editors/helix/install.py`).
- **Приоритет и план исправления (`P3`):**
  В `editors/helix/install.py:262-268` сначала вычислить `target_path = HELIX_LANGUAGES_TOML.resolve()`, убедиться в существовании `target_path.parent`, и передавать `dir=target_path.parent` в `NamedTemporaryFile` (и добавить тест с симлинком в `editors/helix/test_install.py`).

---

### Пункт 226 — `postCreateCommand` вызывает сырой `wasm-pack build` вместо `bash aoclang-wasm/build-web.sh`, утекая абсолютные пути контейнера в `.wasm` и ломая `verify:wasm`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟠 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P2** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — `postCreateCommand` вызывает сырой `wasm-pack build` вместо `bash aoclang-wasm/build-web.sh`, утекая абсолютные пути контейнера в `.wasm` и ломая `verify:wasm`.
- **Статус `review-astra.md`:** 🟠 («реальный результат сборки DevContainer и последующего `verify:wasm`»).
- **Разбор подпунктов:**
  1. `.devcontainer/devcontainer.json:10` действительно вызывает `(cd aoclang-wasm && wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm)` без `--remap-path-prefix` из `aoclang-wasm/build-web.sh:33-68` — **Подтверждено**.
  2. `devtools/scripts/sync-wasm.mjs:89-139, 254-278` (`npm --prefix devtools run verify:wasm`) проверяет **оба** файла (`devtools/public/wasm/aoclang_wasm_bg.wasm` и `docs/public/wasm/aoclang_wasm_bg.wasm`) через `findPathLeaks(bytes, repoRoot)`, отклоняя `/home/`, `/root/` и `${repoRoot}/` — поэтому сборка в DevContainer гарантированно встраивает пути контейнера (например `/workspaces/aoc-lang/`, `/home/vscode/`, `/root/`) и проваливает `verify:wasm` (плюс `postCreateCommand` не вызывает `npm --prefix devtools run sync:wasm`, оставляя старый `devtools/public/wasm`) — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `.devcontainer/devcontainer.json:10`
  - `aoclang-wasm/build-web.sh:1-69`
  - `devtools/scripts/sync-wasm.mjs:89-139, 254-278`
- **Воспроизведение / проверка:** Трассировка `devcontainer.json:10` vs `build-web.sh:68-69` и `sync-wasm.mjs:92-118, 256-277`: в `devcontainer.json` `CARGO_ENCODED_RUSTFLAGS` не задаётся -> `rustc` вшивает реальные пути исходников в `panic!`-строки -> `sync-wasm.mjs --check` (`findPathLeaks`) находит `repoRoot/` и `/home/`/`/root/` в `docs/public/wasm/aoclang_wasm_bg.wasm` и завершается `exit(1)`.
- **Первопричина и группа:** Дублирование команды `wasm-pack build` в обход `aoclang-wasm/build-web.sh` (`RC-DEVCONTAINER`).
- **Приоритет и план исправления (`P2`):**
  В `.devcontainer/devcontainer.json:10` заменить `(cd aoclang-wasm && wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm)` на `bash aoclang-wasm/build-web.sh`, и после `npm --prefix devtools ci` вызывать `npm --prefix devtools run sync:wasm`.

---

### Пункт 227 — Debounced `sendSync()` при падении LSP вызывает `runFallbackCheck(doc)` напрямую в обход настройки `aoclang.diagnostics.enabled = false`
- **Заявлено (`review-neon.md`):** Low | **Статус `review-astra.md`:** 🟡 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P3** | **Аудит:** Shard 6B (`docs_editors_ci`)
- **Заявлено (`review-neon.md`):** Low — Debounced `sendSync()` при падении LSP вызывает `runFallbackCheck(doc)` напрямую в обход настройки `aoclang.diagnostics.enabled = false`.
- **Статус `review-astra.md`:** 🟡.
- **Разбор подпунктов:**
  1. `extension.js:524` вызывает `runFallbackCheck(doc)` вместо `scheduleFallbackCheck(doc, 0)` — **Подтверждено**.
  2. `runFallbackCheck(doc)` (`extension.js:588`) не проверяет `isDiagnosticsEnabled()` — **Подтверждено**.
- **Итоговый вердикт:** `ПРИНЯТЬ`
- **Актуальные места в коде:**
  - `editors/vscode/extension.js:522-526, 566, 588-589`
- **Воспроизведение / проверка (Node `vm` с `activate()` и `diagnostics.enabled = false`):**
  `syncDoc(doc, 20)` при готовом LSP; затем `lspClient.ready = false` до срабатывания таймера -> `sendSync()` вызывает `runFallbackCheck(doc)` -> `diagCalls: [{"op":"set","uri":"file:///tmp/test.aoc","count":1,"msg":"CLI fallback error!"}]` несмотря на `diagnostics.enabled = false`.
- **Первопричина и группа:** Прямой вызов `runFallbackCheck` в обход проверки `isDiagnosticsEnabled()` (`RC-VSCODE-LSP`).
- **Приоритет и план исправления (`P3`):**
  В `editors/vscode/extension.js:524` заменить `runFallbackCheck(doc)` на `scheduleFallbackCheck(doc, 0)` И добавить `if (!isDiagnosticsEnabled()) return;` в начале `runFallbackCheck(doc)` (`extension.js:589`).

---

### Пункт S9-1 — Типизированное объявление `it: i64 = 1` в профиле AoC
- **Заявлено (`review-neon.md`):** Сомнение / Раздел 9 | **Статус `review-astra.md`:** Раздел 9 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-IT-RESERVED` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/parser.rs:2715–2734` (`TypedAssign`), `aoclang-core/src/infer/pipe.rs`, `aoclang-wasm/src/eval.rs`.
- **Проверка и воспроизведение:**
  - Программа `part1:\n    it: i64 = 1\n    print(it)\n` в AoC-профиле:
    - Нативно (`aoclangc run`): компилируется и печатает **`1`**.
    - В WASM (`run_project_json` на `aoclang_wasm.wasm`): аварийно завершается трапом **`RuntimeError: unreachable`** (`panic_fmt` в `Evaluator::eval_expr_complex`, так как `ExprKind::It` вне конвейера недопустим).
  - Причина: `it = 1` отклоняется в `check_target` (`parser.rs:2885`), а `it: i64 = 1` в `StmtKind::TypedAssign` (`2715`) проверяет только `is_reserved_in_aoc` (`X`/`Y`/`Z`).
- **Сиблинги:** Проверить также `let it = ...` (`2696`), параметры `fn f(it)` и `pattern_primary` (`for it in ...`, `if it = ...`, `match_pat`) — при желании разрешить или запретить `it` как имя переменной единообразно во всех конструкциях и согласовать `codegen` с `aoclang-wasm`.
- **Как чинить:** Если `it` зарезервирован вне конвейера как имя (согласно `check_target` и диагностике для `it = 1`), запрещать `name == "it"` также в `StmtKind::TypedAssign` (как с `let`, так и без `let`) в `parser.rs` (либо поддерживать его в `pipe.rs` и `aoclang-wasm` единообразно с обычными переменными).

---

### Пункт S9-2 — Сравнение множеств `{1} == {1}` vs `{1} == {1} == {1}`
- **Заявлено (`review-neon.md`):** Сомнение / Раздел 9 | **Статус `review-astra.md`:** Раздел 9 | **Вердикт:** **ПРИНЯТЬ** | **Приоритет:** **P1** | **Группа `RC-*`:** `RC-DATASET-CMP` | **Аудит:** Shard 1 (`core_frontend_types`)
- **Места:** `aoclang-core/src/infer/dataset.rs:124–135`, `aoclang-core/src/infer/collections.rs:1859–1863`, `aoclang-core/src/codegen/mod.rs:7750`, `aoclang-wasm/src/eval.rs`.
- **Проверка и воспроизведение:**
  - `{1} == {1}` через `aoclangc check` и WASM `run_project_json` отклоняется: `маска получается при сравнении двух списков или списка с числом, а здесь множество из целое число`.
  - `{1} == {1} == {1}` через `aoclangc run` и WASM `run_project_json` компилируется и печатает **`true`**.
  - Причина: `collections.rs:1859` вызывает `dataset_compare` только при `rest.len() == 1`, а `dataset_compare` (`dataset.rs:124–135`) перехватывает оба `Set` в ветке `(Some(a), Some(b))` и выдаёт ошибку вместо возврата `None` (скалярного сравнения множеств на равенство `bool`).
- **Сиблинг:** Сравнения `{1} < {2}` (для `Set`, а не `List`): в Rust `BTreeSet` реализует `PartialEq`/`Eq`/`PartialOrd`/`Ord`; если сравнение на порядок для множеств не планируется, в `dataset_compare` возвращать `None` только для `Eq | Ne` (или в `collections.rs:1875` явно запретить `<`/`<=`/`>`/`>=` для `Set`, если в цепочках `s1 < s2 < s3` они сейчас разрешены!).
- **Как чинить:** В `dataset_compare` (после передачи `op: CmpOp`) при `(Some(_), Some(_))` с `Set` и `matches!(op, CmpOp::Eq | CmpOp::Ne)` возвращать `None`, чтобы оба `Set` сравнивались обычным скалярным `==`/`!=` (и выровнять поведение для `<`/`<=`/`>`/`>=` между одиночными и цепочечными сравнениями множеств).

---
