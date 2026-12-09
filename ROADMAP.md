# Архитектурный план и дорожная карта эволюции `aoc-lang` в самостоятельный язык широкого применения с опциональным AoC-контекстом

> **Статус документа**: Архитектурный проект и дорожная карта эволюции языка `aoc-lang` (ревизия от 2026-12-06 по итогам независимого ревью `review/2026-12-06_ROADMAP_REVIEW.md` и сверки дефектов `review/2026-12-06_RECHECK_FINDINGS.md`). Сохраняется название языка `aoc-lang` и рабочие идентификаторы `.aoc`, `aoclangc`, `aoclang.toml`, `aoclang-rt-*`; реализация фаз `Phase 0`..`Phase 5` ведётся в отдельных ветках / `git worktree`.

---

## Краткое резюме (Executive Summary)

Текущий `aoc-lang` представляет собой специализированный DSL для задач Advent of Code с высоким порогом выразительности (нулевые аннотации типов через 3-проходный вывод Хиндли–Милнера, конвейеры `|>`/`|>>`, семантика значений, встроенная геометрия `Grid`/алгоритмы графов и встраивание через процедурный макрос `aoc!`). Анализ реальной кодовой базы (`aoclang-core`, `aoclang-macros`, `aoclang`, `aoclang-wasm`, `devtools/`, `docs/`, `editors/vscode/`, а также внешнего корпуса решений `../src/2026/src/bin/day01.rs`..`day05.rs`) выявляет четыре фундаментальных ограничения, мешающих применению языка за пределами AoC:
1. **Монолитная AoC-модель**: парсер допускает только секции `const`, `common`, `part1`, `part2`, генератор безусловно порождает `fn main()` и `AocConst`/`AocCommon`, таблица `BUILTINS` (`aoclang-core/src/infer/mod.rs:230-377`, записи `231..=376`) жёстко вшивает 146 встроенных функций/конструкторов/констант, а список ключевых слов лексера `KEYWORDS` (`aoclang-core/src/lexer.rs:27-31`, 28 слов) резервирует `const`, `common`, `part1`, `part2`, `X`, `Y`, `Z`, `it`.
2. **Несовместимость рантайма с библиотеками, ядрами и серверами**: `aoclang::rt::fail` (`rt.rs:24-27`) завершает процесс через `std::process::exit(101)`, `show::print` жёстко пишет в `stdout`, `input.rs` порождает `curl`, а замыкания `rt::Func0..Func12` (`rt.rs:782-852`) обёрнуты в `RefCell<Box<dyn CloneFnN + 'static>>` (`!Send`, `!Sync`, `'static`, склонны к `BorrowMutError` при реентерабельности и несовместимы с C ABI).
3. **Отсутствие модульности, номинальных типов и FFI**: закрытый `enum Type` без размерных целых (`i8..u128`, `isize`, `usize`, `f32`), `struct`, `enum`, `Result<T, E>`, сырых указателей и `import`; целопрограммный 3-проходный `infer::analyze` с единственной мономорфной сигнатурой на `FnDef`.
4. **Завязка на единственный proc-macro**: `#[proc_macro] pub fn aoc` опирается на `Span::source_text()` (недоступный в `rust-analyzer-proc-macro-srv`), не позволяет управлять `build.rs` для C/C++ и не отслеживает внешние `.aoc`-файлы.

**Ключевые архитектурные решения плана**:
- **Отделение ядра от AoC (R1)**: вводятся профили `CompileProfile::{Core, NoStd, Aoc}`, исчерпывающее разбиение 146 символов `BUILTINS` по прелюдиям (`core::prelude`, `std::prelude`, `aoc::prelude`), профильное разделение ключевых слов (внутри секций `Profile::Aoc` новые жёсткие ключевые слова не добавляются; `import` разбирается контекстно в прологе до секций, а `target`/`own`/`ref` не являются жёсткими ключевыми словами ни в одном профиле), сохранение прежнего поведения Cargo по переполнению в `Profile::Aoc` (`wrapping` в стандартном `release` по `SPEC.md:644`, тогда как `Profile::Core` по умолчанию использует `overflow = "checked"`), 4 раздельных макроса (`aoc!`, `program!`, `module!`, `tests!`) и автономный компиляторный драйвер `aoclangc` с манифестом `aoclang.toml`. Существующие AoC-программы сохраняют полную совместимость без правки исходного кода, а `import` внутри `aoc!` работает с жёсткой изоляцией `AocCommon` и переносимым инкрементальным отслеживанием через `include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/..."))`.
- **Экосистема Rust и FFI (R2)**: основным бэкендом выбрана транспиляция **Modular HIR → управляемый Cargo-пакет `.aocbuild/{Cargo.toml, Cargo.lock, build.rs, src/*.rs}` → `rustc`** (LLVM для release/таргетов, `rustc_codegen_cranelift` опционально для dev). Сохраняется эргономика без шума внутри модулей при обязательных явных контрактах на границе `pub` (метаданные `.aocmeta`), гибридной модели памяти (`ParamMode` + `Rc`/`Arc` CoW + явные `own`/`ref`/`mut`/`Pin`), политике сбоев `RuntimePolicy::{Exit101, Panic, TrapAbort, ReturnResult}`, 4-уровневой модели замыканий (`FnPtr`, `LocalFuncN`, `SyncFuncN`, `CTrampoline`), прямом импорте Rust (`import rust::...` через `aoclang-rustmeta`), C (`bindgen`) и C++ (`cxx` с перехватом `std::exception` и контролем CRT/STL), а также детерминированном спан-маппинге диагностик `.aocmap`.
- **Равнозначная проработка 5 целевых доменов (R3)**: системные приложения, драйверы (`#![no_std]`, zero-alloc, `fpu = "forbid"`, MMIO/`packed`/ISR, безопасное безпаническое понижение на `slice.get`/`NonZero*`), десктопные приложения (`windows_subsystem = "windows"`, реентерабельность GUI, `winit`/`egui`/`Qt`), мобильные приложения (iOS AOT `staticlib`/`xcframework` без JIT, Android `cdylib` с 16 КБ ELF-выравниванием, `libc++_shared.so`, `JavaVM::attach_current_thread` и JNI-исключениями) и бесшовный Full-Stack Веб (`when target(...)` code-splitting в HIR, `i64` vs JS `Number`/`BigInt`, `SyncFuncN` в `axum` vs `wasm32-unknown-unknown`).
- **Дорожная карта (R4)**: 6 последовательно-верифицируемых фаз (**Phase 0..5**) с матрицами альтернатив, реестром из 14 рисков (`R-01`..`R-14`), явным барьером закрытия открытых дефектов ревью (`review/2026-12-06_RECHECK_FINDINGS.md`: `Н-01`, `Н-02`, стенд `Н-11`..`Н-14`, CI-гейт `Н-19`) в `Phase 0`, разделением герметичных CI-ворот и локальных проверок `../src/2026`, сохранением паритета `aoclang-wasm`, `devtools/`, 4 подсветчиков и содержательной переработкой портала `docs/` в `Phase 5`.

---

## Оглавление

- [Часть I. Верифицированная отправная точка и отделение ядра языка от AoC-контекста (Baseline и R1)](#часть-i-верифицированная-отправная-точка-и-отделение-ядра-языка-от-aoc-контекста-baseline-и-r1)
  - [1.1 Верифицированный срез кодовой базы](#11-верифицированный-срез-кодовой-базы)
  - [1.2 Разделение языка, рантайма и прелюдий на `core` и опциональный AoC-профиль](#12-разделение-языка-рантайма-и-прелюдий-на-core-и-опциональный-aoc-профиль)
  - [1.3 Классификация ключевых слов](#13-классификация-ключевых-слов)
  - [1.4 Автономные проекты (`aoclangc`) против встроенных макросов (`aoclang-macros`)](#14-автономные-проекты-aoclangc-против-встроенных-макросов-aoclang-macros)
  - [1.5 Гарантии обратной совместимости AoC-решений](#15-гарантии-обратной-совместимости-aoc-решений)
  - [1.6 Система `import` внутри AoC-решений и модульные границы](#16-система-import-внутри-aoc-решений-и-модульные-границы)
  - [1.7 Каноническая спецификация синтаксиса ядра, манифеста `aoclang.toml` и базовых абстракций](#17-каноническая-спецификация-синтаксиса-ядра-манифеста-aoclangtoml-и-базовых-абстракций)
  - [1.8 Объём изменений инструментария (`devtools/`, `docs/`, `editors/vscode/`)](#18-объём-изменений-инструментария-devtools-docs-editorsvscode)
- [Часть II. Архитектура Rust-транспиляции, система типов, `import` и граничные случаи FFI (R2)](#часть-ii-архитектура-rust-транспиляции-система-типов-import-и-граничные-случаи-ffi-r2)
  - [2.1 Целевой конвейер компиляции (Modular HIR + `.aocbuild/` + `.aocmap`) и анализ компромиссов](#21-целевой-конвейер-компиляции-modular-hir--aocbuild--aocmap-и-анализ-компромиссов)
  - [2.2 Модульный вывод типов, расширение `Type` и граничные случаи целых чисел](#22-модульный-вывод-типов-расширение-type-и-граничные-случаи-целых-чисел)
  - [2.3 Система `import` и разрешение зависимостей (`aoc-lang`, Rust, C, C++)](#23-система-import-и-разрешение-зависимостей-aoc-lang-rust-c-c)
  - [2.4 Исчерпывающий анализ граничных случаев FFI](#24-исчерпывающий-анализ-граничных-случаев-ffi)
- [Часть III. Равнозначная детальная проработка пяти целевых доменов (R3)](#часть-iii-равнозначная-детальная-проработка-пяти-целевых-доменов-r3)
  - [Домен 1: Системные приложения (System Applications)](#домен-1-системные-приложения-system-applications)
  - [Домен 2: Драйверы (OS / Kernel / Embedded / Firmware)](#домен-2-драйверы-os--kernel--embedded--firmware)
  - [Домен 3: Десктопные приложения (Desktop Applications)](#домен-3-десктопные-приложения-desktop-applications)
  - [Домен 4: Мобильные приложения (iOS и Android)](#домен-4-мобильные-приложения-ios-и-android)
  - [Домен 5: Бесшовный Full-Stack Веб (Backend + Frontend)](#домен-5-бесшовный-full-stack-веб-backend--frontend)
- [Часть IV. Оценка альтернатив, реестр рисков и поэтапная дорожная карта (R4)](#часть-iv-оценка-альтернатив-реестр-рисков-и-поэтапная-дорожная-карта-r4)
  - [4.1 Матрица оценки альтернатив компилятора и бэкенда](#41-матрица-оценки-альтернатив-компилятора-и-бэкенда)
  - [4.2 Матрица оценки моделей управления памятью и владения](#42-матрица-оценки-моделей-управления-памятью-и-владения)
  - [4.3 Матрица оценки стратегий интероперабельности с C и C++](#43-матрица-оценки-стратегий-интероперабельности-с-c-и-c)
  - [4.4 Комплексный реестр рисков (`R-01`..`R-14`)](#44-комплексный-реестр-рисков-r-01r-14)
  - [4.5 Структурированная поэтапная дорожная карта (`Phase 0`..`Phase 5`)](#45-структурированная-поэтапная-дорожная-карта-phase-0phase-5)
  - [4.6 Сводная матрица сквозных инвариантов совместимости (`Phase 0`..`Phase 5`)](#46-сводная-матрица-сквозных-инвариантов-совместимости-phase-0phase-5)
- [Часть V. Приложение: трассируемость к требованиям](#часть-v-приложение-трассируемость-к-требованиям)

---

# Часть I. Верифицированная отправная точка и отделение ядра языка от AoC-контекста (Baseline и R1)

## 1.1 Верифицированный срез кодовой базы

### 1.1.1 Граф крейтов и топология workspace

Текущий проект разделён на два независимых Cargo workspace с нулевым числом внешних runtime-зависимостей в нативной части:

1. **Основной workspace** (`Cargo.toml:1-3`, `resolver = "3"`, `edition = "2024"` в каждом крейте):
   - `aoclang-core` (`aoclang-core/Cargo.toml:1-7`): единственная зависимость — `proc-macro2 = { version = "1", features = ["span-locations"] }`. В компиляторе полностью отсутствуют сторонние фронтенд/бэкенд-крейты (`syn`, `quote`, `cranelift`, `inkwell`, `swc`): транслятор напрямую порождает текст Rust-модуля (`String`).
   - `aoclang-macros` (`aoclang-macros/Cargo.toml:1-11`, `proc-macro = true`): зависит от `aoclang-core` и `proc-macro2` (`span-locations`). Экспортирует единственный процедурный макрос `aoc!`.
   - `aoclang` (`aoclang/Cargo.toml:1-7`): зависит **только** от `aoclang-macros`. Не использует `libc`, `tokio`, `reqwest`, `serde` или другие внешние крейты.
   - `examples` (`examples/aoc/Cargo.toml`): 9 бинарных целей (`y2015d01`, `y2015d02`, `y2020d03`, `y2020d10`, `y2021d01`, `y2021d02`, `y2021d06`, `y2022d01`, `y2022d12`), зависящих от `aoclang = { path = "../../aoclang" }`.
   - `kb/rust`: вспомогательный крейт базы знаний в составе workspace.
2. **Изолированный WASM-workspace** (`aoclang-wasm/Cargo.toml:1-26`, `crate-type = ["cdylib", "rlib"]`):
   - Отдельный `[workspace]`, `edition = "2024"`, зависит от `aoclang-core` (path), `proc-macro2` (`span-locations`), `serde`, `serde_json`, `wasm-bindgen = "0.2"`.
3. **Внешний локальный проект решений Advent of Code** (`../src/2026/Cargo.toml:1-11`, вне git-репозитория `aoc-lang`):
   - `edition = "2024"`, единственная зависимость `aoclang = { path = "../../aoc-lang/aoclang" }`.
   - Явная цель `[[bin]] name = "day01"` (`Cargo.toml:9-11`) и автоматически подхватываемые Cargo бинарники `src/bin/day02.rs`..`day05.rs`.

Текущий DAG крейтов:
```text
src/2026 (day01..day05) ──▶ aoclang ──▶ aoclang-macros ──▶ aoclang-core ──▶ proc-macro2
examples (y2015..y2022) ──┘                                       ▲
aoclang-wasm (playground + eval) ─────────────────────────────────┴──▶ serde / wasm-bindgen
```

### 1.1.2 Текущий конвейер компиляции (`aoclang-core`, `aoclang-macros`)

Любая нативная компиляция начинается и заканчивается внутри `#[proc_macro] pub fn aoc` (`aoclang-macros/src/lib.rs:6-46`):

1. **Извлечение исходника и карта позиций (`extract_source_with_spans`, `aoclang-core/src/lib.rs:281-399`)**:
   - Принимает ровно один именованный блок `aoc! { <ident> { ... } }` или `aoc! { <ident> r#"..."# }` / `"..."`.
   - Для блока в фигурных скобках опирается на `group.span().source_text()` (`aoclang-core/src/lib.rs:322-325`), т. к. Rust `TokenStream` уничтожает пробелы и переводы строк, необходимые лексеру.
   - При недоступности `source_text()` внутри `rust-analyzer-proc-macro-srv` срабатывает обход `in_rust_analyzer()` (`aoclang-macros/src/lib.rs:37-43, 86-94`), возвращающий заглушку `fn main() {}` во избежание ложных ошибок IDE.
   - `SourceMap` (`aoclang-core/src/lib.rs:122-233`) отображает `(line, col)` обратно в `proc_macro2::Span` для `compile_error_at` (`aoclang-macros/src/lib.rs:50-84`), но **всегда** добавляет `fn main() {}` даже при ошибке компиляции, чтобы `rustc` не выдавал вторичную ошибку «main function not found».
   - Поддерживает `AOCLANG_DUMP=<dir>` (`aoclang-macros/src/lib.rs:97-110`) для сброса сгенерированного `<name>.rs`.
2. **Лексер (`aoclang-core/src/lexer.rs`)**:
   - Чувствителен к отступам (`Tok::Indent`, `Tok::Dedent`, `Tok::Newline`, `Tok::Eof`, кратность 4 колонки в `leading_indent`, `lexer.rs:58-69`), отслеживает глубину скобок (`MAX_NESTING = 32`, `lexer.rs:90`) и многострочные конвейеры (`|>`, `|?>`, `|>>`, `|?>>`, `??`, `lexer.rs:42-51, 113-134`).
   - Идентификаторы строго ASCII (`c.is_ascii_alphabetic() || c == '_'`, `lexer.rs:230`).
   - Таблица `KEYWORDS` (`lexer.rs:27-31`, 28 зарезервированных слов) жёстко резервирует AoC-секции (`"const"`, `"common"`, `"part1"`, `"part2"`), оси (`"X"`, `"Y"`, `"Z"`) и тему конвейера (`"it"`). Отсутствуют ключевые слова модульности, типов и системного программирования (`import`, `pub`, `struct`, `enum`, `unsafe`, `extern`, `when`, `type`, `as`, `let`, `mut`, `own`, `ref`, `async`, `await`).
3. **Парсер (`aoclang-core/src/parser.rs`, `aoclang-core/src/ast.rs`)**:
   - `Parser::program()` (`parser.rs:201-223`) допускает на верхнем уровне **только** `SectionKind::{Const, Common, Part1, Part2}` с двоеточием и блоком с отступом. Объявления верхнеуровневых функций, структур, перечислений, импортов или выражений без секции отвергаются.
   - `StmtKind::FnDef { name, params, body }` (`ast.rs:422-426`) не имеет аннотаций типов параметров/возврата, параметров обобщения, модификаторов видимости и владения.
   - Жёсткие пределы: глубина AST-выражений 96 (`parser.rs:172`), глубина вложенности блоков `MAX_NESTING = 32` (`parser.rs:190`).
4. **Система типов, вывод и анализ параметров (`types.rs`, `infer/mod.rs`, `params.rs`)**:
   - Закрытое перечисление `Type` (`types.rs:15-43`): `Int` (`i64`), `Float` (`f64`), `Bool`, `Char`, `Str`, `Grid`, `RectIndex`, `AABox(u8)`, `Segment(u8)`, `Ray(u8)`, `Line(u8)`, `Ball(u8)`, `Unit`, `Never`, `Null`, `Error`, `List(Box<Type>)`, `Tuple(Vec<Type>)`, `Dict(Box<Type>, Box<Type>)`, `Set(Box<Type>)`, `Func(Vec<Type>, Box<Type>)`, `Opt(Box<Type>)`, `Var(TVar)`.
   - Подвижные литералы `Flex::{None, IntLit, CharLit}` (`types.rs:47-53`): целый литерал может унифицироваться с `Float`, однобуквенная строка — с `Char`, а при отсутствии конкретных ограничений `realize_defaults()` (`types.rs:132-138`) фиксирует `Int` / `Str`.
   - **Целопрограммный 3-проходный вывод** (`infer::analyze`, `infer/mod.rs:154-163`): требует полного AST всей программы за один проход; 1-й проход выявляет `may_return_null` (`FnInfo`, `infer/mod.rs:68-73`), 2-й очищает типы от ложных связей с непроверенными `Opt`, 3-й проверяет поток (`FlowState`, `infer/mod.rs:38-65`) и формирует ошибки.
   - **Мономорфность на функцию**: в `whole_program` (`infer/mod.rs:835-842`) каждая `FnDef` получает ровно один вектор `TVar` на весь блок `aoc!`, исключая полиморфные функции.
   - **AoC-привязки в `infer`**: `check_sections` (`infer/mod.rs:555-587`) требует наличие `part1` или `part2` и запрещает `fn` внутри `const` (`infer/mod.rs:828-834`); `BUILTINS` (`infer/mod.rs:230-377`, записи `231..=376`) инжектирует 146 глобальных AoC- и алгоритмических символов (`input`, `Grid`, `DIRS4`, `DIRS8`, `NORTH`..`BACK`, `Rectangle`, `bfs`, `dijkstra`, `crt` и др.) без пространств имён.
   - **`params::analyze`** (`params.rs:14-140`): строит глобальный граф вызовов всех `FnDef` в программе и до неподвижной точки выводит `ParamMode::{Value, Read, Mutate}`, а также вычисляет транзитивный доступ к `AocCommon` (`transitive_common_access`, `params.rs:624-692`).
5. **Кодогенерация (`aoclang-core/src/codegen/mod.rs`, `data.rs`, `geom.rs`, `dataset.rs`)**:
   - `Gen::module()` (`codegen/mod.rs:926-1070`) безусловно генерирует `AocConst` (в `std::sync::Arc<AocConst>`), `#[derive(Clone)] struct AocCommon`, `fn aoc_common() -> AocCommon`, `aoc_part1`/`aoc_part2` и `fn main()`, вызывающий `aoclang::rt::run_part(...)`.
   - Функции, читающие/меняющие `AocCommon`, получают скрытый параметр `__ctx: &AocCommon` или `__ctx: &mut AocCommon` (`ctx_parameter`, `codegen/mod.rs:862-871`).
   - Семантика присваивания — значение с клонированием на чтении в owned-позиции (`Val::{Place, Ref, Owned}`, `Code::value()`, `codegen/mod.rs:239-254`, `is_copy()`, `codegen/mod.rs:316-334`).
   - Отображение типов (`rust_type`, `codegen/mod.rs:278-313`): `Int -> i64`, `Float -> f64`, `Str -> String`, `List(T) -> Vec<T>`, `Dict(K, V) -> std::collections::BTreeMap<K, V>`, `Set(T) -> std::collections::BTreeSet<T>`, `Opt(T) -> Option<T>`, `Func -> aoclang::rt::FuncN<..., R>`.

### 1.1.3 Нативный рантайм (`aoclang/src/*`)

- **`aoclang/src/rt.rs`**:
  - `fail(line, message) -> !` (`rt.rs:24-27`) печатает сообщение в `stderr` и вызывает **`std::process::exit(101)`** (не `panic!`, не `Result`), что несовместимо с библиотечным кодом, ядрами ОС, GUI-циклами событий, мобильными приложениями и серверами.
  - `idiv`/`imod` (`rt.rs:44-73`) реализуют Pythonic floor-деление, с `checked_div` и вызовом `fail` при делении на 0 или `i64::MIN / -1`.
  - `run_part` / `run_selected` (`rt.rs:731-780`) читает `AOC_PART`, клонирует `AocCommon`, замеряет время `Instant::now()` и при некорректном `AOC_PART` также вызывает `exit(101)`.
  - `define_func_types!` (`rt.rs:782-852`) порождает `Func0`..`Func12` как `std::cell::RefCell<Box<dyn CloneFnN + 'static>>` — **!Send, !Sync**, ограничены `'static`, паникуют при реентерабельности и несовместимы с C ABI.
  - Зависит от `std::sync::OnceLock`, `std::process::exit`, `std::time::Instant`, `MAX_NATIVE_ALLOC_BYTES = 1u128 << 30` (`rt.rs:280`).
- **`aoclang/src/input.rs`**: глобальный кэш `OnceLock<Mutex<BTreeMap<CacheKey, String>>>` (`input.rs:22`), чтение `AOC_INPUT` / `AOC_SESSION` / `session.txt`, поиск кандидатов в `cwd` и `CARGO_MANIFEST_DIR`, и автоскачивание с `adventofcode.com` через порождение процесса **`curl`** (`Command::new("curl")`, `input.rs:353-420`).
- **`aoclang/src/show.rs`**: `print()` (`show.rs:23-37`) жёстко пишет в `std::io::stdout().lock()`.
- **`aoclang/src/{algo,comb,geom,grid,rect,seq,sim,text}.rs`**: жёстко привязаны к `std::*` и `crate::rt::fail` без разделения на `core`/`alloc`/`std`.

### 1.1.4 WASM-интерпретатор и инструментарий (`aoclang-wasm`, `devtools/`, `docs/`, `editors/vscode/`)

- **`aoclang-wasm/src/*`**: запускает `aoclang_core::{lexer, parser, infer, codegen}` (поддерживая чистый `aoclang` и `use aoclang::aoc; aoc! { ... }` через `extract_playground_source`, `aoclang-wasm/src/lib.rs:116-123`) и исполняет `ast::Program` дерево-интерпретатором `Evaluator` (`eval.rs`) над `Value` (`value.rs:388-404`, `Rc`-CoW + `SharedEnv = Rc<RefCell<HashMap<String, Value>>>`). Лимиты песочницы (`value.rs:16-20`, `eval.rs:28`): `MAX_SINGLE_ALLOC_BYTES = 1 GiB`, `MAX_PART_ALLOC_BYTES = 2 GiB`, `MAX_OUTPUT_BYTES = 8 MiB`, `MAX_CALL_DEPTH = 500`, `DEFAULT_MAX_STEPS = 5_000_000`. Паритет проверяется в `aoclang-wasm/tests/golden_parity.rs`. На 32-битном `wasm32` индексация требует `usize::try_from` вместо `i64 as usize` (`.agents/skills/aoclang-dev/SKILL.md:25`).
- **`devtools/`**: Chrome MV3 WXT + Vue 3.5 + CodeMirror 6 + WebWorker WASM, привязанный к AoC (`schemas.ts`, `builtinsCatalog.ts`, `typeResolver.ts` по `short_type`, `aoclangCompletion.ts`, `aoclangHover.ts`).
- **`docs/`**: Astro Starlight; все сниппеты `.mdx` в `docs/src/content/docs/` и 16 пресетов в `docs/src/data/presets.json` автоматически проверяются тестами `runs_all_docs_playground_presets` (`aoclang-wasm/tests/integration.rs:442`) и `docs_mdx_code_blocks_and_try_in_playground_compile` (`integration.rs:659`).
- **Подсветка синтаксиса**: дублируется в 4 местах — `docs/src/grammars/aoclang.tmLanguage.json`, `docs/src/data/highlight.ts`, `devtools/src/editor/aoclangLanguage.ts`, `editors/vscode/syntaxes/aoclang.injection.json`.

### 1.1.5 Паттерны во внешнем корпусе `../src/2026` (`day01`..`day05`) и эталоне `examples/aoc/src/bin/y2022d12.rs`

| Файл | Используемые конструкции | Зависимость от текущей архитектуры |
|---|---|---|
| `../src/2026/src/bin/day01.rs` | `common:` + `part1:` + `part2:`, `input(2026).nums()`, list comprehension, `most_common`/`least_common`, `prod`, `print` | Неявное чтение `common`-поля `nums` в обеих частях; `input(2026)` с автоскачиванием по имени блока `day01` и `CARGO_MANIFEST_DIR`. |
| `../src/2026/src/bin/day02.rs` | `const:` (`COLORS`, `ORDER`), `common:` (`program`, `fn dist(prog)`), локальная копия `ring = COLORS` с мутацией `ring.rotate_to!(c)`, `part2:` `sorted!(program, key=c => ORDER.index(c))` | `AocConst` в `Arc` не клонируется; `ORDER` захватывается лямбдой внутри `part2`; `program` в `part1` и `part2` изолирован через `Clone` `AocCommon`, иначе `sorted!(program, ...)` испортил бы данные. |
| `../src/2026/src/bin/day03.rs` | `grid = input(2026) \|> Grid`, хранимая лямбда `is_forest = (x) => x == '#'`, `rect.corners() \|>> grid[it] \|> all(is_forest)`, ось `X` (`b[X] > a[X]`), `all_pairs`, `perp`, `count_if` | Хранимая лямбда `LocalFunc1` в `AocCommon`; `it` как контекстное ключевое слово внутри `\|>>`; `X` как синтаксическая константа-индекс `0` (§1.3); `Grid` и `Rectangle` в AoC-прелюдии. |
| `../src/2026/src/bin/day04.rs` | `fn solve_one(s)` с многострочным конвейером `\|>` / `\|>>`, `1..=len(s) -- it`, `lines \|>> solve_one \|>> min \|> sum \|> print` | UFCS и zero-arg функции (`min`, `sum`, `join`, `print`) в шагах конвейера; `Flex::IntLit` в диапазонах и разности `--`. |
| `../src/2026/src/bin/day05.rs` | `all_combo = 1..4 \|>> choices(buttons, it) \|> flatten`, `fn press` с `match button:` + `parse("[{int}->{int}]", (a, b))`, тернарный `if..else`, `fold`, `dfs(0, d => ...)` | Шаблонный `parse(...)` с генерацией парсера; `div` (`display / val` → Pythonic `idiv`); `Opt` + `match` + рекурсивный `dfs`. |
| `examples/aoc/src/bin/y2022d12.rs` *(внутри репозитория)* | `g = Grid(input())`, `if start != null and goal != null:`, `g[start] = "a"`, `for x, y in g:`, `if goal == null: return` | Потокочувствительное сужение `null` (`FlowState::nonnull`) в `common` и `part1`/`part2`; `return` без значения для досрочного выхода. |

---

## 1.2 Разделение языка, рантайма и прелюдий на `core` и опциональный AoC-профиль

Чтобы превратить `aoc-lang` в язык широкого применения, необходимо развязать три жёсткие зависимости текущей кодовой базы: секционную модель парсера/генератора, глобальную таблицу AoC-символов в `BUILTINS` и монолитность крейта `aoclang`.

### 1.2.1 Профили компиляции (`CompileProfile` и `CompileOptions`)

В `aoclang-core/src/lib.rs` вводится структура конфигурации `CompileOptions { profile, entry_mode, runtime_policy, crate_kind, strict_alloc, target, imports }` и новая точка входа `aoclang_core::compile_with_options(...)`. Существующая функция `aoclang_core::compile(name, source)` (`aoclang-core/src/lib.rs:535`) становится тонкой обёрткой с `Profile::Aoc`.

| Профиль `CompileProfile` | Назначение | Модель верхнего уровня | Прелюдии | Политика сбоев по умолчанию (`RuntimePolicy`) |
|---|---|---|---|---|
| `Profile::Core` | Автономные приложения, библиотеки, системный код, десктоп, мобильные ОС, веб | `import`, `pub`, `const NAME = ...`, `struct`, `enum`, `fn main()`, `test "..."` | `core::prelude` + `std::prelude` | `RuntimePolicy::Panic` (`panic = "unwind"`) |
| `Profile::NoStd` | Ядра ОС, драйверы, прошивки, ISR (`alloc = true \| false`) | То же, что `Core`, + `#![no_std]` / `#![no_main]` / `@entry` / `@isr` | `core::prelude` (+ `alloc` при `alloc = true`) | `RuntimePolicy::TrapAbort` или `ReturnResult` |
| `Profile::Aoc` | Существующие и новые решения Advent of Code (`aoc!` и `profile = "aoc"`) | 4 секции `const:`, `common:`, `part1:`, `part2:` + опциональный `import` перед секциями | `core::prelude` + `std::prelude` + `aoc::prelude` | `RuntimePolicy::Exit101` (`panic = "aoc-exit"`) |

### 1.2.2 Разделение прелюдий (`BUILTINS` → 3 уровня видимости)

Текущий плоский массив `BUILTINS` (`aoclang-core/src/infer/mod.rs:230-377`, ровно **146** символов) полностью и без остатка разбивается на три непересекающихся уровня ($22 + 33 + 91 = 146$):

1. **`core::prelude` (22 символа из текущих 146 `BUILTINS`, доступна во всех профилях, включая `no_std`)**:
   - *базовые без `alloc` (13)*: `int`, `float`, `abs`, `min`, `max`, `sign`, `isqrt`, `divmod`, `gcd`, `lcm`, `clamp`, `len`, `fail` *(при `forbid_implicit_panics = true` `fail` запрещён в HIR; при `fpu = "forbid"` `float` исключается)*;
   - *вещественная математика (4)*: `sqrt`, `floor`, `ceil`, `round` *(в `std` нативно, в `no_std` через `libm`; при `fpu = "forbid"` исключаются)*;
   - *аллоцирующие конструкторы и генераторы при `alloc = true` (5)*: `str`, `list`, `set`, `range`, `repeat` *(при `alloc = false` исключаются из области видимости, кроме прямой неаллоцирующей итерации `for i in a..b:`)*.
2. **`std::prelude` (33 символа из текущих 146 `BUILTINS`, доступна в `Profile::Core` и `Profile::Aoc`, отключается в `Profile::NoStd`)**:
   - *вывод и отладка через `RuntimeSink` (3)*: `print`, `dbg`, `tap`;
   - *алгоритмы коллекций и агрегация (30)*: `sum`, `prod`, `sorted`, `sorted!`, `reversed`, `zip`, `pairs`, `triples`, `count_by`, `group_by`, `unique`, `transpose`, `flatten`, `find`, `all`, `any`, `mean`, `median`, `cumsum`, `diff`, `bsearch`, `windows`, `chunks`, `take`, `drop`, `enumerate`, `rle`, `count`, `most_common`, `least_common`.
3. **`aoc::prelude` (91 символ из текущих 146 `BUILTINS`, подключается автоматически ТОЛЬКО в `Profile::Aoc` или по явному `import std::aoc::*`)**:
   - *ввод AoC (1)*: `input` (`curl`-загрузчик и кэш `adventofcode.com`);
   - *геометрия 2D/3D (28)*: `Grid`, `RectIndex`, `Rectangle`, `Rect`, `Box`, `bbox`, `Segment`, `Ray`, `ray_through`, `Line`, `Circle`, `Sphere`, `intersects`, `intersect`, `in_rect`, `count_in_rect`, `dot`, `cross`, `ccw`, `perp`, `is_parallel`, `is_perp`, `unit_step`, `dist`, `dist2`, `shoelace`, `shoelace2`, `manhattan`;
   - *направления (13)*: `DIRS4`, `DIRS8`, `NORTH`, `EAST`, `SOUTH`, `WEST`, `LEFT`, `RIGHT`, `FORWARD`, `BACK`, `turn_left`, `turn_right`, `turn_back` *(синтаксические оси `X`, `Y`, `Z` не входят в `BUILTINS` — см. §1.3)*;
   - *графы, солверы, комбинаторика, интервалы, теория чисел и циклические сдвиги (49)*: `bfs`, `bfs_multi`, `dfs`, `path`, `dijkstra`, `dijkstra_path`, `dijkstra_best`, `astar`, `components`, `toposort`, `graph`, `digraph`, `wgraph`, `wdigraph`, `count_paths`, `max_clique`, `fixpoint`, `cycle`, `crt`, `solve`, `extrapolate`, `divisors`, `permutations`, `combinations`, `comb_rep`, `product`, `choices`, `subsets`, `all_pairs`, `choose`, `factorial`, `merge_intervals`, `subtract_intervals`, `covered_len`, `mod_pow`, `mod_inv`, `digits`, `from_digits`, `rotate`, `roll`, `rotate!`, `roll!`, `rotate_to`, `roll_to`, `rotate_to!`, `roll_to!`, `repeat_to`, `period`, `period_len`.

- **Отдельно от 146 записей `BUILTINS`**: `assert` и `null` остаются базовыми ключевыми словами синтаксиса (`aoclang-core/src/lexer.rs:28-29`, см. §1.3), а в Phase 2 в `core::prelude` добавляются новые имена типов и конструкторов (`Result`, `Ok`, `Err`, `Bytes`, `i8`..`i128`, `u8`..`u128`, `isize`, `usize`, `f32`, срезные примитивы `&[u8]` и `[T; N]`).

В результате в `Profile::Core` программист может свободно объявлять переменные, поля и модули с именами `input`, `path`, `cycle`, `grid`, `solve`, `X`, `Y`, `Z`, `common`, `part1`, `part2` без конфликтов имён и без линковки `curl` или геометрии.

### 1.2.3 Декомпозиция крейта рантайма `aoclang`

Единый крейт `aoclang` разделяется на внутренние компоненты (при сохранении `aoclang` как публичного фасада с дефолтной feature `aoc`, чтобы `aoclang = { path = "../../aoc-lang/aoclang" }` в `src/2026/Cargo.toml` продолжал работать без изменений):
- **`aoclang-rt-core` (`#![no_std]`)**: арифметика (`idiv`, `imod`, `checked_*`), базовые трейты (`Show` поверх `core::fmt::Write`), `RuntimePolicy::TrapAbort` / `ReturnResult`, `MmioReg`, без аллокатора и без `exit(101)`.
- **`aoclang-rt-alloc` (`#![no_std]` + `extern crate alloc`)**: `LocalFuncN` / `SyncFuncN`, CoW-коллекции и алгоритмы без ОС.
- **`aoclang-rt-std` (`std`)**: `RuntimeSink` (отвязка `show::print` от `stdout`), `RuntimePolicy::Panic`, интеграция с ФС/потоками/платформенными логами (`os_log`, `logcat`, `OutputDebugStringW`).
- **`aoclang-aoc` (под feature `aoc`)**: `input.rs` (`curl`, `AOC_INPUT`, `AOC_SESSION`), `rt::run_part` (`AOC_PART`, `RuntimePolicy::Exit101`), `Grid`, `Geom`, `algo`, `sim`.

---

## 1.3 Классификация ключевых слов

| Категория токенов | Список слов | Правило лексера и парсера |
|---|---|---|
| **Общие жёсткие ключевые слова во всех профилях (`Tok::Kw`, 21 из текущих 28 `lexer.rs:27-31`)** | `if`, `elif`, `else`, `while`, `for`, `in`, `fn`, `return`, `break`, `continue`, `pass`, `assert`, `and`, `or`, `not`, `null`, `true`, `false`, `match`, `case`, `const` | Распознаются как `Tok::Kw` во всех профилях. Для `const`: в `Profile::Aoc` `const:` на верхнем уровне открывает секцию `SectionKind::Const`; в `Profile::Core`/`NoStd` (и на уровне модуля) `const NAME [: T] = expr` объявляет константу времени компиляции. В LL(1) однозначно по следующему токену (`:` vs `Ident`). |
| **Ключевые слова модулей и системного ядра — ТОЛЬКО в `Profile::Core` и `Profile::NoStd` (15 слов)** | `import`, `pub`, `struct`, `enum`, `impl`, `unsafe`, `extern`, `when`, `type`, `as`, `let`, `mut`, `async`, `await`, `test` | Распознаются как `Tok::Kw` в `Profile::Core` и `Profile::NoStd` (при этом после `.` в доступе к полю/методу `obj.type`, `obj.test` разрешён любой идентификатор). **В `Profile::Aoc` в жёсткие `KEYWORDS` не добавляется ни одно новое слово**: внутри секций `const:`, `common:`, `part1:`, `part2:` все 15 слов остаются свободными именами переменных и параметров. В прологе файла `Profile::Aoc` (до первой секции) `Tok::Ident("import")` распознаётся контекстно (LL(2): `import` + путь `./` или `Ident`), позволяя подключать внешние `.aoc`- и Rust/C-модули без риска сломать существующие решения. |
| **Контекстные модификаторы сигнатур и предикатов (`Tok::Ident` во всех профилях)** | `own`, `ref`, `target`, `cfg` | **Ни в одном профиле** не входят в `KEYWORDS`: `target(...)` и `cfg(...)` разбираются контекстно только сразу после ключевого слова `when`, а `own` и `ref` — только в позициях параметров/привязок `Profile::Core`/`NoStd`. Это гарантирует, что переменная и параметр `target` продолжают компилироваться без правок в `aoclang-core/tests/cases/pipelines.rs:322`, `SPEC.md:578-581`, `docs/src/content/docs/algorithms/combinatorics.mdx:170, 192` и пресете `algo-cycles` в `docs/src/data/presets.json`. |
| **Контекстно-позиционные в `Profile::Aoc` (`Tok::Ident`)** | `common`, `part1`, `part2` | Переводятся из `KEYWORDS` (`aoclang-core/src/lexer.rs:27-31`) в обычные `Tok::Ident`. В `Profile::Aoc` парсер в верхнем цикле `program()` распознаёт `Ident("common" \| "part1" \| "part2")` перед `:` как `SectionKind`. В `Profile::Core`/`NoStd` и внутри функций — свободные идентификаторы. |
| **Профильно-контекстные константы-оси и топик (`Tok::Ident`)** | `X`, `Y`, `Z`, `it` | • `X`, `Y`, `Z`: удаляются из `KEYWORDS` и **не** включаются как обычные переменные в `aoc::prelude` (иначе стало бы допустимо затенение в `match`/присваивании, что сломало бы 5 парсерных тестов отклонения `BROKEN` в `aoclang-core/tests/cases/dec03.rs:162-189` и разбор `parse("axis={int}", Z)` в методе парсера `match_pat_parse` (`aoclang-core/src/parser.rs:850`), проверяемый в `aoclang-core/tests/cases/dec03.rs:137-140`). Поэтому `X`/`Y`/`Z` становятся `Tok::Ident` в `lexer.rs`, а в `Profile::Aoc` парсер специально обрабатывает их в `atom`, `match_pat_atom` (`parser.rs:764`, до `MatchPat::Name`), `match_pat_number_or_range` (`parser.rs:688, 782`), `parse_signed_int_bound` (`parser.rs:832`) и `match_pat_parse` (`parser.rs:850`), **отклоняя** `X`/`Y`/`Z` в `ident()`, `pattern()` и в LHS `Assign`/`AugAssign`. В `Profile::Core`/`NoStd` — свободные идентификаторы (напр., `Point { x, y, z }` или generic `<X, Y>`), а при явном `import std::aoc::axes::{X, Y, Z}` — обычные константы `0, 1, 2`.<br>• `it`: контекстно связывается **только в RHS шага конвейера** (`\|>`, `\|?>`, `\|>>`, `\|?>>`) внутри `aoclang-core/src/infer/pipe.rs`; при этом `contains_pipe_it` (`aoclang-core/src/infer/pipe.rs:83`) и `replace_pipe_it` (`aoclang-core/src/infer/pipe.rs:101`) обязаны учитывать лексическое затенение внутри `Lambda { params }`, включений (comprehensions) и паттернов `Match`, чтобы `xs \|>> (it => it + 1)` не подменяло внутренний параметр `it`. Вне конвейера (и в `s.it`) — обычный `Ident`. |
| **Встроенные типы / конструкторы (`core::prelude`)** | `Result`, `Ok`, `Err`, `Bytes`, `i8`..`i128`, `u8`..`u128`, `isize`, `usize`, `f32` | Не резервируются в `KEYWORDS` (аналогично `Int`, `List`, `Opt`), а резолвятся через область видимости `core::prelude`. |

---

## 1.4 Автономные проекты (`aoclangc`) против встроенных макросов (`aoclang-macros`)

### 1.4.1 Автономные проекты (`.aoc` + `aoclang.toml` + `aoclangc`)

1. **Команды CLI `aoclangc` (`aoclang`)**:
   - `aoclang init [--profile core|aoc|no_std]` — создаёт `aoclang.toml` и `src/main.aoc` (или `src/lib.aoc`).
   - `aoclang build` / `run` / `test` / `check` / `bundle` / `dev`: читает `aoclang.toml`, строит граф модулей `.aoc` и зависимостей, детерминированно синтезирует управляемый Cargo-пакет в **`.aocbuild/{Cargo.toml, Cargo.lock, build.rs, src/*.rs}`**, запускает `cargo` и отображает JSON-диагностики `rustc` обратно на `.aoc` через `.aocmap`.
2. **Точки входа в автономном `.aoc`-файле**:
   - **Бинарный модуль (`Profile::Core` / `Profile::NoStd`)**: содержит `fn main()` (формы `-> ()`, `-> i32`, `-> Result<(), E>`, `async fn main()` с `@tokio::main`) или `@entry` для bare-metal `#![no_main]`. Голые исполняемые инструкции на верхнем уровне вне `fn` запрещены.
   - **Библиотечный модуль (`src/lib.aoc`, `src/<mod>.aoc`)**: без `fn main()`, экспортирует `pub fn`, `pub struct`, `pub enum`, `pub const`, `pub type`.
   - **Тестовые блоки**: нативный синтаксис `test "описание":` (транслируется в `#[test]` / `#[tokio::test]` в Cargo, исключается из релизной сборки).
   - **Автономный AoC-файл (`profile = "aoc"` или заголовок `// profile: aoc`)**: допускает `import ...` перед секциями `const:`, `common:`, `part1:`, `part2:`.

### 1.4.2 Четыре раздельных процедурных макроса в `aoclang-macros`

Текущие `aoclang-macros/src/lib.rs:53` и `codegen/mod.rs:1055` **безусловно** генерируют `fn main() {}`. Для встраивания `aoc-lang` в Rust-библиотеки, многофайловые проекты и тесты вводятся четыре макроса с корректной обработкой `emit_errors` и `in_rust_analyzer()`:

| Макрос | Профиль по умолчанию | Генерируемый Rust | Заглушка в `in_rust_analyzer()` и поведение `emit_errors` |
|---|---|---|---|
| `aoclang::aoc! { name { ... } }` | `Profile::Aoc` | Закрытый блок `AocConst`/`AocCommon`/`run_part` + `fn main()` | При ошибке или `in_rust_analyzer()`: `fn main() {}` (+ `compile_error!`). Полная обратная совместимость с `src/2026`. |
| `aoclang::program! { name { ... } }` | `Profile::Core` | `mod name { ... }` + `fn main() { name::main(); }` | При ошибке или `in_rust_analyzer()`: `fn main() {}` (+ `compile_error!`). |
| `aoclang::module! { name { ... } }` | `Profile::Core` | `pub mod name { ... }` **без `fn main()`**; `pub`-элементы видны Rust-крейту | При ошибке или `in_rust_analyzer()`: `pub mod name {}` **без `fn main()`**! Исключает коллизии нескольких блоков в одном крейте. |
| `aoclang::tests! { name { ... } }` | `Profile::Core` | `#[cfg(test)] mod name { #[test] fn ...() ... }` **без `fn main()`** | При ошибке или `in_rust_analyzer()`: `#[cfg(test)] mod name {}` **без `fn main()`**. |

---

## 1.5 Гарантии обратной совместимости AoC-решений

Все существующие программы из набора тестов `aoclang-core/tests/cases/*`, 9 бинарников `examples/aoc/src/bin/` (`y2015d01`, `y2015d02`, `y2020d03`, `y2020d10`, `y2021d01`, `y2021d02`, `y2021d06`, `y2022d01`, `y2022d12`), 16 пресетов `docs/src/data/presets.json`, а также внешний локальный корпус `../src/2026/src/bin/day01.rs`..`day05.rs` обязаны собираться и давать идентичный вывод **без правки исходного кода**:

1. **Автоактивация AoC-профиля**: `use aoclang::aoc;` + `aoc! { name { ... } }` всегда выставляет `profile = CompileProfile::Aoc`, `entry = EntryMode::AocBinary`, `runtime_policy = RuntimePolicy::Exit101`, `overflow = OverflowPolicy::CargoDefault`, `prelude = [Core, Std, Aoc]`. Ни `aoclang.toml`, ни `import std::aoc::*` для существующих решений не требуются.
2. **Неприкосновенность синтаксиса и арифметики `Profile::Aoc`**:
   - внутри секций `const:`, `common:`, `part1:`, `part2:` **не добавляется ни одно новое жёсткое ключевое слово** (§1.3), поэтому переменные вроде `target`, `type`, `let`, `mut`, `test`, `ref`, `own` остаются полностью валидными;
   - арифметические операторы `+`, `-`, `*` над `Int` в `Profile::Aoc` по умолчанию сохраняют текущую семантику `Cargo`/`SPEC.md:643-644` (остановка в debug и перенос по модулю $2^{64}$ в стандартном `release`, если пользователь сам не включил `overflow-checks = true` или `[codegen] overflow = "checked"`), без изменения поведения существующих release-сборок и без накладных расходов в горячих олимпиадных циклах; при этом встроенные проверки переполнения (`covered_len`, комбинаторика, `shoelace2` и др.) продолжают действовать в обоих режимах.
3. **Сохранение семантических инвариантов**:
   - `const:` (`Arc<AocConst>`, запрет `fn` внутри `const:`, возможность локального копирования `ring = COLORS` в `day02.rs`);
   - `common:` (`#[derive(Clone)] struct AocCommon` с независимым клонированием перед `part1` и `part2` в `rt::run_part`, изоляция мутаций вроде `sorted!(program, ...)` в `day02.rs:22`);
   - `input(year)` (`aoclang::input` с поиском `CARGO_MANIFEST_DIR`, `AOC_INPUT`, `AOC_SESSION`/`session.txt`, `curl`-загрузкой и кэшем `OnceLock<Mutex<...>>`);
   - `AOC_PART` и тайминг (`rt::run_selected`);
   - `RuntimePolicy::Exit101` (`eprintln!("aoc! ...")` + `std::process::exit(101)`);
   - `Flex::IntLit` (по умолчанию `i64`), `Flex::CharLit` (по умолчанию `Str`), Pythonic floor-деление `rt::idiv`/`rt::imod`, `FlowState::nonnull` сужение, а также сохранение `LocalFuncN` в `AocCommon` (как `is_forest` в `day03.rs:7`);
   - `aoclang-wasm` по умолчанию исполняет однофайловый код в `Profile::Aoc`, сохраняя 100% прохождение всех 16 пресетов в `docs/src/data/presets.json`.
4. **Два контура верификации (герметичный CI vs локальный корпус AoC)**: поскольку личные входные данные Advent of Code для `../src/2026` не хранятся в git-репозитории, обязательные CI-ворота опираются на герметичный набор внутри репозитория (`aoclang-core/tests/cases/*` с обезличенными синтетическими фикстурами всех паттернов `day01..day05`, 9 бинарников `examples/`, 16 пресетов `presets.json` и `.mdx`-сниппеты), а проверка на `../src/2026` выделена в опциональный локальный приёмочный шаг разработчика.

---

## 1.6 Система `import` внутри AoC-решений и модульные границы

Требование R1 предписывает поддержать `import` внешних модулей и библиотек **внутри AoC-режима** (`aoc! { dayXX { import ...; ... } }`).

### 1.6.1 Взаимодействие `import` с изменяемым состоянием `common` (`AocCommon`)

- **Проблема**: внутри `aoc!` функции из `common:` и `partN:` неявно читают/мутируют `AocCommon` через скрытый сгенерированный аргумент `__ctx: &AocCommon` / `__ctx: &mut AocCommon` (`codegen/mod.rs:862-871`). Если позволить импортированному модулю `shared.aoc` неявно читать `common` вызывающего дня (`day01` с `nums` vs `day03` с `grid`), модуль теряет переносимость и раздельную компиляцию.
- **Архитектурное решение (жёсткая инкапсуляция)**:
  1. Импортированный модуль (`.aoc`, Rust или C/C++) **не имеет** лексической и семантической видимости секций `const:`/`common:` вызывающего `aoc!`; у `pub fn` никогда не генерируется скрытый `__ctx`.
  2. Чтение и изменение состояния происходят **исключительно через явные параметры**: `solve_grid(grid, pts)` (чтение через `ParamMode::Read`) или `mutate_grid!(mut grid)` (`ParamMode::Mutate`). В последнем случае вызов из `partN:` или `common:` с `common`-полем `grid` корректно регистрируется в `record_indirect_common_mutations` (`params.rs:552-615`), помечая вызывающую функцию AoC как требующую `&mut AocCommon`.
  3. Для разделяемого между днями состояния используется явная `pub struct DayState` в общем модуле.
  4. Конфликты имён с импортированными модулями/символами внутри `common:`/`partN:` отслеживаются в области видимости файла (с предупреждением/ошибкой затенения импорта).

### 1.6.2 Граница модульного вывода типов (вместо монолитного 3-проходного `infer::analyze`)

- Текущий 3-проходный `infer::analyze` (`infer/mod.rs:154-163`), глобальное вычисление `may_return_null` (`infer/mod.rs:72`), единственная мономорфизация на `FnDef` (`infer/mod.rs:835-842`) и глобальный расчёт `ParamMode` (`params.rs:14-140`) сохраняются **внутри модуля** — для секций `aoc!` и приватных (не-`pub`) функций.
- На **публичной границе (`pub fn`, `pub struct`, `pub enum`)** вводятся **обязательные явные аннотации типов, возврата (`-> T`, `-> T?`, `-> Result<T, E>`) и режима мутации (`mut`, `own`)**. Это: (1) устраняет ошибку невызванных библиотечных функций (`infer/mod.rs:1195`), (2) убирает скрытый флаг `may_return_null`, (3) позволяет полиморфные `pub fn<T: Ord + Clone>(...)` (транслируются в Rust-дженерики) и (4) фиксирует кэшируемый интерфейс модуля **`.aocmeta`** (подробнее в Части II, §2.2.1). *(В Phase 1 до полного внедрения аннотаций типов локальный `./helper.aoc` внутри одного пакета временно может мономорфизироваться через объединение AST, переходя на строгий `.aocmeta` в Phase 2.)*

### 1.6.3 Инкрементальное отслеживание зависимостей на stable Rust

Внутри `aoc! { day01 { import ./shared; ... } }` макрос `aoclang-macros` читает `./shared.aoc` с диска. Если изменился только `shared.aoc`, Cargo не перезапустит `aoc!` без регистрации зависимости, а `proc_macro::tracked_path` является nightly-only API.

- **Принятый механизм для `aoc!` / `program!` / `module!` / `tests!`**: компилятор собирает транзитивное замыкание локальных импортов (строго **после** отсечения неактивных веток `when target(...)`, чтобы несуществующие платформенные файлы не вызывали ошибок чтения, плюс `aoclang.toml`, если он читается) и генерирует в выходной `TokenStream` переносимый безымянный маркер на базе **`include_bytes!` относительно `CARGO_MANIFEST_DIR`**:
  ```rust
  const _: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/shared.aoc"));
  ```
  (Относительный путь вычисляется от `CARGO_MANIFEST_DIR` с нормализацией разделителей в `/` — включая выход на уровень выше вида `"/../shared/mod.aoc"`, который `include_bytes!` стабильно поддерживает на Unix и Windows; строковый литерал формируется через `proc_macro2::Literal::string(...)`, а безымянный `const _:` исключает предупреждения `dead_code` вне `ALLOW`.) В отличие от абсолютного пути, такой маркер не содержит машинно-зависимых путей в `AOCLANG_DUMP`, не ломает кэши `sccache` и при этом регистрируется `rustc` в файле `.d` (dep-info) на стабильном тулчейне — Cargo гарантированно перекомпилирует `day01.rs` при правке `shared.aoc` без увеличения размера бинарника и без `build.rs`.
- **Разрешение путей в `aoc!`**: если доступен стабилизированный `Span::local_file()` (Rust 1.88+, совместимый с `edition = "2024"`), относительный `./mod` ищется от директории `.rs`-файла; в качестве гарантированного fallback (и для `crate::...`) используется `CARGO_MANIFEST_DIR/src/` и `CARGO_MANIFEST_DIR/`.
- **В автономных проектах (`aoclangc`)**: `.aocbuild/build.rs` стандартно эмитирует `cargo:rerun-if-changed=<path>` для всех `.aoc`, `aoclang.toml` и C/C++-заголовков.

### 1.6.4 Поведение `in_rust_analyzer()` и `aoclang-wasm` при наличии `import`

1. **`in_rust_analyzer()` (`aoclang-macros/src/lib.rs:37-43`)**: при `Span::source_text() == None` макросы возвращают минимальные заглушки (`fn main() {}` для `aoc!`/`program!`, `pub mod <name> {}` для `module!`, `#[cfg(test)] mod <name> {}` для `tests!`). Диагностику `import` в Phase 1–4 выполняет `cargo check` (on-save) / `aoclang check`; в Phase 5 полноценную поддержку в VS Code даёт выделенный **`aoclang-lsp`**, читающий `.aoc` и `.rs` с диска напрямую.
2. **`aoclang-wasm` (3 уровня совместимости)**:
   - **Tier 1 (Браузерная VFS-песочница)**: новое API `*_project_json(entry_name, source, files_json, ...)` передаёт карту `BTreeMap<String, String>` (виртуальные `.aoc`-модули) и исполняет чистый `aoc-lang` (`Core` + `Aoc`) в `Evaluator`.
   - **Tier 2 (Отсутствующий локальный файл)**: понятная диагностика уровня `import` с указанием отсутствующего пути в VFS (например, при вставке фрагмента из `src/2026` с `import ./shared` без загрузки `shared.aoc`).
   - **Tier 3 (Импорт `rust::*`, `c::*`, `cpp::*`)**: детерминированная диагностика `E_WASM_NATIVE_FFI` о необходимости нативной сборки (`aoclang run`) или AOT-таргета `wasm32-unknown-unknown` (Tier 2 из Части II, §2.1.2.Г).

---

## 1.7 Каноническая спецификация синтаксиса ядра, манифеста `aoclang.toml` и базовых абстракций

Ниже зафиксирован единый нормативный контракт, действующий во всех разделах этого документа (Части II–IV).

### 1.7.1 Канонический синтаксис новых конструкций ядра

1. **Видимость (`pub`)**: модификатор `pub` (и `pub(pkg)` в пределах пакета) ставится перед `fn`, `struct`, `enum`, `const`, `type`, `import` (реэкспорт). Поля `struct` по умолчанию приватны внутри модуля; публичное поле помечается `pub field: T`.
2. **Селективные импорты (`import`) — единая точечная нотация `.{...}`**:
   ```text
   ImportStmt := ["pub"] "import" ImportRoot ("::" Ident)* [ "::" "*" | "." "{" ImportItem ("," ImportItem)* "}" | "as" Ident ]
   ImportRoot := ("." | "..") "/" PathSeg ("/" PathSeg)*   // локальный .aoc файл или директория/mod.aoc
               | Ident                                     // пакет из std | rust | c | cpp | [dependencies]
   ImportItem := Ident ("::" Ident)* ["as" Ident] | "*"
   ```
   Примеры:
   ```aoclang
   import ./grid_utils
   import ./math as m
   import ./graph.{bfs_grid, shortest_path as sp}
   import std::aoc.{Grid, DIRS4, bfs}
   import rust::serde_json
   import rust::axum.{Router, Json, routing::post, extract::State, http::StatusCode}
   import rust::wasm_bindgen::prelude::*
   import rust::tokio::sync::Mutex as AsyncMutex
   import c::sqlite3
   import cpp::rocksdb.{DB, Options}
   ```
   Импорты располагаются в начале файла (или в `aoc! { name { ... } }` строго **до** первой секции `const:`/`common:`/`part1:`/`part2:`).
3. **Разделение `::` и `.`, а также канонический синтаксис замыканий (`=>` / `=>:`)**:
   - **`::` против `.`**: оператор `::` используется для обращения к пространствам имён модулей и ассоциированным элементам/конструкторам типов (`Router::new()`, `StatusCode::CREATED`, `PgPool::connect(...)`, `Ordering::Relaxed`, `tokio::spawn(...)`); оператор `.` зарезервирован строго для доступа к полям и методам экземпляра (`self.ring`, `stream.into_split()`, `buf.len()`).
   - **Замыкания (`=>` и многострочные `=>:`) и блок-выражения `do { ... }`**: единым синтаксисом анонимных функций в `aoc-lang` (как для `LocalFuncN`/`SyncFuncN`, так и для Rust `impl Fn`/`CTrampoline`) является стрелка `=>`:
     - однострочная форма: `(x, y) => x + y` или `() => compress_frame(raw, level)`;
     - блок-выражения `do { ... }` *(**уже реализовано в текущем базовом компиляторе и WASM-интерпретаторе**, вместе со сквозным `dbg(...)` без автоматического `\n`)*: однострочная `v => do { print(v); len(g[v]) == 2 }` и многострочная с отступами `do {\n    ...\n}` — работают во всех выражениях и лямбдах;
     - многострочная блочная форма: `(ctx, _frame) =>:` или `async () =>:` с отступным блоком тела;
     - модификатор захвата владения (для `tokio::spawn` / потоков): `move (x) => ...` или `async move () =>:`.
4. **Номинальные структуры (`struct`), блоки `impl` и перечисления (`enum`)**:
   ```aoclang
   @repr(C)
   pub struct PacketHeader:
       pub magic: u32
       pub flags: u16
       payload_len: u32

   impl PacketHeader:
       pub fn is_valid(self) -> bool:
           return self.magic == 0xAABBCCDD

   @repr(u8)
   pub enum IrqStatus:
       Ok = 0
       Busy = 1
       Fault = 255
   ```
   Конструирование: `PacketHeader { magic: 1, flags: 0, payload_len: 4 }` (однозначно отличается от словаря префиксом `TypeIdent`). Сопоставление вариантов: `case Msg::Data(buf): ...` / `case Msg::Error { code, reason }: ...` (допустима также точечная форма `Msg.Data` внутри `Profile::Aoc`).
5. **Восстанавливаемые ошибки (`Result<T, E>` и `?`)**: в `lexer.rs:36-40` добавляется `Tok::Punct("?")` (после `??` и `|?>`). `expr?` разворачивает `Result<T, E>` (возвращая `Err(e)` с конверсией `From`) или `Opt<T>` (возвращая `null`), в отличие от постфиксного `!` (`ExprKind::Unwrap`), который при неудаче обращается к `RuntimePolicy`.
6. **Небезопасные границы (`unsafe`), внешний ABI (`extern`) и условная компиляция (`when target(...)`)**:
   - `unsafe: ...`, выражение `unsafe { ... }`, `pub unsafe fn ...` — разрешают разыменование `*const/*mut T`, вызов `unsafe fn` / `extern`, доступ к полям `union` и ручным низкоуровневым указателям.
   - `extern "C": fn ...` / `extern "C-unwind": ...` и экспорт `@no_mangle pub extern "C" fn ...`.
   - `when target(...)` / `when cfg(...)` (комбинаторы `all`, `any`, `not`, предикаты `os`, `arch`, `family`, `env`, `endian`, `pointer_width`, `feature`, `profile`, `debug_assertions`) — узел AST, где **обе** ветки парсятся синтаксически, а неактивные ветки отсекаются на уровне HIR/модульного графа до кодогенерации.

### 1.7.2 Каноническая схема манифеста `aoclang.toml` и директория `.aocbuild/`

Для автономных проектов `aoclang.toml` является единственным источником правды, детерминированно порождающим `.aocbuild/{Cargo.toml, Cargo.lock, build.rs, src/*.rs}` (тогда как встроенные проекты `aoc!` как `src/2026` продолжают использовать свой `Cargo.toml` напрямую):

```toml
[package]
name = "my_app"
version = "0.1.0"
lang_edition = "1"          # редакция языка aoc-lang; в .aocbuild/Cargo.toml генерируется edition = "2024"
profile = "core"            # "core" | "aoc" | "no_std"
entry = "src/main.aoc"      # или lib = "src/lib.aoc", или [[bin]]
alloc = true                # учитывается при profile = "no_std" (false = zero-alloc)
panic = "unwind"            # "unwind" | "abort" | "trap" | "aoc-exit"

[features]
default = []
frontend = []
server = []

[codegen]
overflow = "checked"                 # по умолчанию: "checked" в core, "cargo-default" в aoc, "wrapping" в no_std
backend = "llvm"                     # "llvm" | "cranelift" (dev only)
forbid_implicit_panics = false
max_single_alloc_bytes = "unlimited" # лимит одной операции (try_check_alloc): в core "unlimited", в aoc 1 GiB
wasm_max_total_alloc_bytes = "2GiB"  # суммарный бюджет кучи в песочнице aoclang-wasm Tier 1 (value.rs:17)

[dependencies]              # Пакеты aoc-lang (path / git / registry)
my_utils = { path = "../my_utils" }

[rust-dependencies]         # Нативные Rust-крейты (1:1 в [dependencies] .aocbuild/Cargo.toml)
tokio = { version = "1.40", features = ["full"] }
serde = { version = "1.0", features = ["derive"] }

[c-dependencies]            # C-библиотеки (build.rs + pkg-config/cc/bindgen)
sqlite3 = { pkg_config = "sqlite3", headers = ["sqlite3.h"], allowlist = ["sqlite3_.*"] }

[cpp-dependencies]          # C++-библиотеки (build.rs + cxx / autocxx / cmake)
rocksdb = { cmake = "vendor/rocksdb", headers = ["rocksdb/db.h"], bridge = "cxx" }

[targets.x86_64-unknown-linux-musl]
rustflags = ["-C", "target-feature=+crt-static"]

[targets.x86_64-unknown-none]
profile = "no_std"
alloc = false
panic = "abort"
fpu = "forbid"

[targets.wasm32-unknown-unknown]
crate-type = ["cdylib"]
features = ["frontend"]

# Для мульти-архитектурных пакетов поддерживаются именованные алиасы с triple = [...]
[targets.ios]
triple = ["aarch64-apple-ios", "aarch64-apple-ios-sim"]
crate-type = ["staticlib"]
bridge = "uniffi"
```

### 1.7.3 Унифицированная модель `RuntimePolicy` и 4-уровневые замыкания

1. **Замена `rt::fail -> exit(101)` (`aoclang/src/rt.rs:24-27`) на `RuntimePolicy`**:
   - `panic = "aoc-exit"` → **`RuntimePolicy::Exit101`** (по умолчанию в `Profile::Aoc`: печать в `stderr` + `std::process::exit(101)`).
   - `panic = "unwind"` → **`RuntimePolicy::Panic`** (по умолчанию в `Profile::Core`: стандартный Rust `panic!`, перехватываемый `catch_unwind` на границах задач/сервера/FFI).
   - `panic = "trap"` или `panic = "abort"` → **`RuntimePolicy::TrapAbort`** (по умолчанию в `Profile::NoStd`, драйверах, FFI без раскрутки и WASM opt-size: немедленный останов без `.eh_frame`).
   - `forbid_implicit_panics = true` (вместе с `panic = "trap" | "abort"`) → **`RuntimePolicy::ReturnResult`** (статический запрет в HIR любых неявно паникующих конструкций: непровёренной индексации `arr[i]`, деления без гарантии `!= 0`, постфиксного `!` unwrap; все отказы выражаются через `Result<T, E>` + `?`).
   - Вывод `print()` (`aoclang/src/show.rs:23-37`) маршрутизируется через подключаемый **`RuntimeSink`** (`stdout`, файл+`OutputDebugStringW` на десктопе, `os_log` на iOS, `logcat` на Android, `console` в браузере).
2. **Замена `rt::Func0..Func12` (`rt.rs:782-852`) на 4-уровневую модель замыканий**:
   - **Уровень 1 (`FnPtr`)**: функции и лямбды без захватов → `fn(...) -> R` или `extern "C" fn(...) -> R` (ноль аллокаций, работает в `no_std`, `Send + Sync`, C ABI).
   - **Уровень 2 (`LocalFuncN`)**: однопоточные замыкания в `Profile::Aoc`, WASM и главном потоке GUI → `Rc<dyn Fn(...) -> R + 'a>` (**без `RefCell`** при иммутабельных захватах — реентерабельно без `BorrowMutError`!). Чисто читающие `'static` замыкания, хранимые в `AocCommon` (как `is_forest` в `day03.rs:7`), также используют `Rc<dyn Fn(...) -> R + 'static>` **без `RefCell`** (клонируются за $O(1)$ через `Rc::clone`). В `Profile::Core`/`NoStd` обёртка `RefCell` удаляется полностью; узкий legacy-fallback на `Rc<RefCell<Box<dyn CloneFnN + 'static>>>` сохраняется **исключительно** в `Profile::Aoc` для хранимых замыканий, мутирующих `AocCommon` (`ctx_mut`, `codegen/data.rs:1308-1317`), причём вызов использует `try_borrow_mut()` с диагностикой строки `aoc-lang` вместо сырой паники Rust (остаточный риск зафиксирован в `R-12`).
   - **Уровень 3 (`SyncFuncN`)**: многопоточные и асинхронные задачи (`std::thread::spawn`, `tokio::spawn`, `axum`) → `Arc<dyn Fn(...) -> R + Send + Sync + 'a>` (или `Arc<Mutex<dyn FnMut(...) -> R + Send + 'a>>` при явном разделяемом мутировании).
   - **Уровень 4 (`CTrampoline`)**: замыкания, передаваемые в C/C++ коллбэки `(extern "C" fn(*mut c_void, ...), user_data: *mut c_void)` с автоматическим `catch_unwind` и парой `__drop_trampoline`.

### 1.7.4 Каноническая таксономия фаз (`Phase 0..5`)

- **Phase 0**: Baseline & Stabilization (фиксация `CompileOptions`, инвариантов `src/2026` и `golden_parity.rs`).
- **Phase 1**: Core/AoC Decoupling & `import` in AoC (`Profile::{Core, NoStd, Aoc}`, контекстуализация ключевых слов, разделение прелюдий, `program!`/`module!`/`tests!`, локальный `import` + `include_bytes!`, CLI `aoclangc` + `aoclang.toml`).
- **Phase 2**: Nominal Types, Sized Ints, `Result`, Modular Inference & `no_std`/`alloc` Split (`struct`/`enum`/`pub`, `i8..u128`/`isize`/`usize`/`f32`/`Bytes`, `Result` + `?`, `.aocmeta`, `aoclang-rt-{core,alloc,std,aoc}`, `RuntimePolicy`, 4-уровневые замыкания).
- **Phase 3**: Rust Crate & C/C++ FFI Bridge (`unsafe`, `extern`, `when target(...)`, `aoclang-rustmeta` + `import rust::...`, `bindgen` + `cxx` + экспорт `.h`, `CTrampoline`, `.aocmap`).
- **Phase 4**: Domain Profiles (`4A` Системные приложения и драйверы → `4B` Десктоп → `4C` Мобильные iOS/Android → `4D` Full-Stack Веб).
- **Phase 5**: Tooling, LSP, `aoclang-wasm` & Docs Parity (`aoclang-lsp`, 4 подсветчика, `devtools/`, VFS в `aoclang-wasm`, `docs/` `.mdx` и `presets.json`).

---

## 1.8 Объём изменений инструментария (`devtools/`, `docs/`, `editors/vscode/`)

1. **Четыре подсветчика синтаксиса (строгий паритет по `.agents/skills/aoclang-dev/SKILL.md:29-33`)**:
   - `docs/src/grammars/aoclang.tmLanguage.json` (Shiki), `docs/src/data/highlight.ts` (Playground / `IdeWorkbench.astro`), `devtools/src/editor/aoclangLanguage.ts` (CodeMirror 6), `editors/vscode/syntaxes/aoclang.injection.json` (VS Code).
   - Все 4 файла синхронно исправляют подсветку «голого» `fn` (`Н-22`), добавляют ключевые слова `Profile::Core` (`import`, `pub`, `struct`, `enum`, `impl`, `unsafe`, `extern`, `when`, `type`, `as`, `let`, `mut`, `async`, `await`, `test` — без глобального резервирования `target`/`own`/`ref`), одиночный `?` (после `??`/`|?>`), типы `i8..u128`, `isize`, `usize`, `f32`, `Result`, `Bytes`, конструкторы `Ok`/`Err`, а в макро-инъекциях добавляются `program!`, `module!`, `tests!`. Контекстные `common`/`part1`/`part2` подсвечиваются как секции только перед `:` / в `Profile::Aoc`. В VS Code (Phase 5) добавляется самостоятельная грамматика `source.aoclang` для `*.aoc` и поднимается версия расширения (`Н-20`).
2. **`devtools/` (Chrome MV3 AoC Studio)**:
   - Сохраняет продуктовый фокус на `Profile::Aoc` и парсинге `adventofcode.com` (`RawPuzzleSnapshot` в `devtools/src/core/domain/schemas.ts:79-99`), но поддерживает локальный `import` `.aoc`-утилит, `struct`, `enum`, `Result<T, E>` и размерные типы внутри AoC-решений.
   - Обновляются: `schemas.ts` (`ReceiverKind`, `BuiltinDoc.profile`, `SymbolInfoSchema` с `module`/`kind`), `builtinsCatalog.ts` (методы `Result`), `typeResolver.ts` (синхронизация `AocType` с `short_type` из `aoclang-wasm`, расширение `NON_RECEIVER_KEYWORDS`), `aoclangCompletion.ts` и `aoclangHover.ts` (поддержка `?` и `Struct`/`Enum`).
3. **`docs/` (инфраструктура и содержательная переработка портала) и `aoclang-wasm/tests/integration.rs`**:
   - **Инструментальная совместимость**: 16 существующих пресетов в `docs/src/data/presets.json` **не имеют поля `profile`** и при его отсутствии трактуются рантаймом и `runs_all_docs_playground_presets` (`integration.rs:442`) как `Profile::Aoc` (опциональное поле `profile?: "aoc" | "core"` вводится только для новых пресетов `Core`); в fenced-блоках `.mdx` добавляются атрибуты `profile="core"`, `profile="no_std"`, `check-only` (считываемые через `extract_fence_attr` в `integration.rs:636`); в `Playground.astro` и `IdeWorkbench.astro` добавляется переключатель профиля (`AoC` / `Core`) и вкладки мультифайлового `import`.
   - **Содержательная переработка сайта (Phase 5)**: (а) разделение документации на вводный курс универсального языка (`Core`) и отдельный олимпиадный раздел (`AoC`), написанные простым, ясным языком без перегруженного компиляторного жаргона; (б) единый **словарь терминов (глоссарий)** — профили, CoW-значения, `ParamMode`, `Opt` vs `Result`, границы FFI; (в) раздел **«Под капотом»** — устройство вывода типов, транспиляции через Rust, модели памяти, стоимости операций и различий нативного рантайма vs WASM-песочницы; (г) проверяемые ссылки на первоисточники алгоритмов и платформенных ABI с автоматическим факт-чекингом примеров тестами `integration.rs`.

---

# Часть II. Архитектура Rust-транспиляции, система типов, `import` и граничные случаи FFI (R2)

## 2.1 Целевой конвейер компиляции (Modular HIR + `.aocbuild/` + `.aocmap`) и анализ компромиссов

### 2.1.1 Целевой многослойный конвейер

Для превращения `aoc-lang` в язык широкого применения с приоритетом на экосистему Rust выбирается **гибридная AOT-архитектура с генерацией читаемого Rust-кода уровня MIR-like HIR**:

```text
  .aoc файлы / aoc! / program! / module! / tests!
        │
        ▼
  [1. Lexer & Parser] ──► AST (контекстные ключевые слова по CompileProfile)
        │
        ▼
  [2. Module Graph & Dependency Resolver] ◄── aoclang.toml + .aocmeta + rustmeta + C/C++ headers
        │  └── Отсечение неактивных веток `when target(...)` до кодогенерации
        ▼
  [3. Modular HIR + Type/Effect/ParamMode Inference]
        │  ├── Локальный 3-проходный HM внутри модуля (для приватных fn и aoc!)
        │  ├── Явные сигнатуры на pub / extern границах -> экспорт .aocmeta
        │  └── Проверки aliasing_errors, ScopedBorrow, DriverVerifier (FPU/alloc/ISR)
        ▼
  [4. Rust MIR-like Source Generator (aoclang-core/codegen)]
        │  ├── Линейные временные переменные (__tN), addr_of!/read_unaligned для packed
        │  ├── Таблица соответствия спанов (.aocmap sidecar)
        │  └── Управляемый Cargo-пакет (.aocbuild/{Cargo.toml, Cargo.lock, build.rs, src/*.rs})
        ▼
  [5. rustc Backend]
        ├── Dev: rustc + Cranelift backend (опционально) + lld/mold + sccache
        └── Release / Targets: rustc + LLVM (LTO, thin-LTO, no_std, wasm32, iOS/Android)
```

Принципиально сосуществуют две точки входа:
- **Первичная для самостоятельных проектов (`aoclangc`)**: читает `aoclang.toml`, разрешает граф `.aoc`/Rust/C/C++ зависимостей, генерирует `.aocbuild/` и запускает `cargo build --message-format=json`, проецируя диагностики через `.aocmap`.
- **Вторичная для встраивания в существующие Rust-крейты (`aoclang-macros`)**: сохраняет `aoc!` (без изменений для `src/2026`) и добавляет `program!`, `module!`, `tests!`, используя `Cargo.toml` пользовательского крейта.

### 2.1.2 Инженерный разбор компромиссов

#### А. Время компиляции (Proc-Macro vs AOT-модули, мономорфизация, Cranelift)
- **Проблема**: в монолитном `aoc!` правка одной строки перекомпилирует весь блок в одной единице компиляции и запрещает `build.rs`; в сгенерированном Rust интенсивная мономорфизация (`BTreeMap`, `Vec`, `serde`, `tokio`) нагружает LLVM (60–80% времени `rustc`).
- **Меры ускорения**:
  1. Раздельная по-модульная генерация `.aocbuild/src/*.rs`: при пересборке `aoclangc` сравнивает хэш AST и `.aocmeta` и **не перезаписывает** неизменённые `.rs`-файлы, сохраняя их `mtime` для инкрементального кэша `rustc`.
  2. Вынос неизменного рантайма (`Grid`, `algo`, `geom`, `rt`) в предкомпилированные крейты `aoclang-rt-*`.
  3. Инкрементальность в `aoc!` на stable Rust через синтетические `include_bytes!` (см. §1.6.3), а в `.aocbuild/build.rs` — через `cargo:rerun-if-changed`.
  4. Опция `[codegen] backend = "cranelift"` для `dev`-профиля (ускорение в 2–4× за счёт отказа от тяжёлых проходов LLVM) с автоматическим откатом на LLVM для `release`, `wasm32`, `no_std` и SIMD-интринсиков, плюс `lld`/`mold` и `sccache` в `.aocbuild/.cargo/config.toml`.

#### Б. Защита от утечки Rust Borrow Checker (`E0499`, `E0502`, `'a`)
- Эргономика `aoc-lang` (`src/2026/day01..day05`) строится на отсутствии `&`, `&mut`, `.clone()`, `'a` в повседневном коде (`Val::{Place, Ref, Owned}`, `Code::value()` в `codegen/mod.rs:239-254`, `ParamMode` и `aliasing_errors` в `params.rs` / `infer/mod.rs:1275`, `materialize_except` в `codegen/mod.rs:753-778`).
- При добавлении структур, срезов и FFI наивная генерация Rust-ссылок выведет ошибки `E0499` / `E0502` / `E0597`.
- **Трёхуровневая защита**:
  1. **CoW по умолчанию для больших коллекций (`Rc`/`Arc`)**: вместо глубокого $O(N)$ `Vec::clone()` на каждое присваивание или снимок `AocCommon`, контейнеры в прикладных профилях используют CoW-обёртку (`Rc::make_mut` в однопоточных профилях, `Arc::make_mut` при `Send + Sync`), а в плотных буферах и `no_std` (`alloc = false`) — прямые `Vec`/`[T; N]`/`&[u8]`.
  2. **Полноценный анализ алиасинга в HIR (`params.rs`) до `rustc`**: конфликты вроде `f(mut a, mut a)` или пересекающихся полей `a` и `a.field` ловятся анализатором `aoclang-core` с диагностикой в терминах `aoc-lang`.
  3. **Явные люки (`own`, `ref`, `mut`, `Pin`) строго на границах zero-copy / FFI**: возвращаемые из FFI/Rust заимствованные срезы (`&[u8]`, `&str`, `MutexGuard`) получают в HIR маркер **`ScopedBorrow { source_var }`** — лексическая проверка запрещает возвращать их из функции или сохранять в `struct`/глобалы до вызова `rustc`.

#### В. Двустороннее отображение диагностик и спанов (`.aocmap`)
- Сейчас `diag::CompileError` (`diag.rs:5-10`) и `SourceMap` (`lib.rs:122-233`) работают только *до* кодогенерации Rust. Ошибки `rustc` на границах Rust-крейтов (`E0308`, `E0277`, `E0599`) без маппинга указывали бы на сгенерированный `.rs`.
- **Решение**: `codegen` генерирует бинарный/JSON sidecar `.aocmap` с двумя таблицами: (1) спан-индекс узлов `(rs_file, byte_start..byte_end) -> (aoc_file, aoc_line, aoc_col, node_kind)` и (2) детерминированная таблица происхождения символов `(rs_file, byte_start..byte_end) -> SymbolOrigin` (`UserBinding { aoc_name, decl_line, scope_id } | CompilerTemp { role } | HiddenCtx`). (От `#line` директив отказываемся, т. к. многострочные выражения и макросы Rust ломают нумерацию.) `aoclangc` запускает `cargo build --message-format=json`, перехватывает `Diagnostic`, проецирует координаты в `.aoc`, подставляет исходные имена **исключительно по точному `DiagnosticSpan` из таблицы `SymbolOrigin`** (а не глобальной текстовой заменой `v_x -> x`, что исключает коллизии с затенёнными или временными привязками; при участии в ошибке двух затенённых одноимённых переменных выводится уточнение `«x» (объявлена в строке N)`, а узлы `CompilerTemp`/`HiddenCtx` переформулируются без утечки `__ctx`) и оборачивает типовые ошибки границ (`E0308`/`E0277`/`E0599`) в шаблоны `diag.rs` (оставляя исходный вывод по `--verbose-rustc`).

#### Г. Паритет с `aoclang-wasm` (3 уровня возможностей)
- **Tier 1 — Браузерная песочница (`aoclang-wasm` AST Evaluator)**: поддерживает весь чистый `aoc-lang` (`Profile::Aoc` + ядро `Profile::Core`: `struct`, `enum`, размерные целые, `Result<T, E>` / `?`, `Bytes`) + локальные `.aoc`-модули через VFS (`*_project_json`) с сохранением `DEFAULT_MAX_STEPS`, `MAX_SINGLE_ALLOC_BYTES` и расширением `golden_parity.rs`.
- **Tier 2 — Продакшен AOT `wasm32-unknown-unknown` / `wasm32-wasip2`**: полная компиляция `aoc-lang` → Rust → `rustc --target wasm32-*` с доступом к чистым Rust-крейтам (`wasm-bindgen`, `serde`, `web-sys`).
- **Tier 3 — Нативные FFI-зависимости (`c::`, `cpp::`, системные Rust-крейты)**: в `aoclang-wasm` Tier 1 выдаётся детерминированная диагностика (`E_WASM_NATIVE_FFI`) с точной строкой несовместимого `import` / `when target(...)`.

---

## 2.2 Модульный вывод типов, расширение `Type` и граничные случаи целых чисел

### 2.2.1 Переход от глобального 3-проходного `infer::analyze` к раздельной компиляции

Текущие ограничения в `aoclang-core/src/infer/mod.rs` (`whole_program` строки 820–883, `analyze` строки 154–163, `ParamMode` в `params.rs:14-140`, запрет `fn` в `const` строки 828–834, требование `part1`/`part2` строки 555–587) преодолеваются двухуровневой моделью:
1. **Внутри модуля (приватные `fn` и блоки `aoc!`)**: сохраняется zero-annotation 3-проходный вывод (`may_return_null`, `FlowState`, локальный `ParamMode` и `AocCommon` в `Profile::Aoc`).
2. **На публичной границе (`pub fn`, `pub struct`, `pub enum`, `extern`)**:
   - Обязательны явные типы параметров, возвращаемого значения (`-> T`, `-> T?`, `-> Result<T, E>`, отсутствие означает `Unit`) и режимов владения (`mut`, `own`, по умолчанию `Read` (`&T`) для не-`Copy` и `Value` для `Copy`; для неаннотированных обобщённых параметров `x: T` в `pub fn<T>` по умолчанию используется `ParamMode::Read` (`&T`), а перемещение по значению требует явного `own x: T`).
   - Поддержка полиморфных `pub fn<T: Ord + Clone>(...)`, транслируемых 1:1 в Rust-дженерики (снимает ошибку унификации `infer/mod.rs:1536-1540` о «единственном наборе типов»).
   - Компиляция модуля выпускает файл метаданных **`.aocmeta`** (таблица `pub` символов, канонические типы, `ParamMode`, `OwnershipMode`, эффекты `is_no_std`, `uses_alloc`, `uses_float`, `can_panic`, `is_unsafe`, `is_async`, `server_only`, layout-метаданные `size`/`align`/`repr`). В `infer::analyze` импорты подаются как read-only `ExternEnv`, что делает модульную проверку независимой и инкрементальной.

### 2.2.2 Расширение перечисления `Type` (`aoclang-core/src/types.rs`)

| Категория | Новые / расширенные варианты `Type` | Отображение в Rust (`rust_type`) | `is_copy` | `is_key_type` (`Dict`/`Set`) |
|---|---|---|---|---|
| **Знаковые целые** | `I8`, `I16`, `I32`, `Int` (`I64`), `I128`, `Isize` | `i8`, `i16`, `i32`, `i64`, `i128`, `isize` | `true` | `true` |
| **Беззнаковые целые** | `U8`, `U16`, `U32`, `U64`, `U128`, `Usize` | `u8`, `u16`, `u32`, `u64`, `u128`, `usize` | `true` | `true` |
| **Вещественные** | `F32`, `Float` (`F64`) | `f32`, `f64` | `true` | `false` (`NaN`) |
| **Байты и срезы** | `Bytes`, `Slice { elem, mutable }`, `StrSlice` | `Vec<u8>` (или `bytes::Bytes`), `&'a [T]`/`&'a mut [T]`, `&'a str` | immut `Slice`: `true`; `Bytes`/`&mut`: `false` | `Bytes` / `&[u8]`: `true` |
| **Номинальные типы** | `Struct { id: TypeId, args: Vec<Type> }`, `Enum { id: TypeId, args: Vec<Type> }` | `mod_path::Name<Args...>` | По деривации / полям | При `Ord + Eq` |
| **Ошибки** | `Result(Box<Type>, Box<Type>)` | `Result<T, E>` | `is_copy(T) && is_copy(E)` | Если `T, E` ключи |
| **Указатели и FFI** | `Ptr { mutable, inner }`, `NonNull(Box<Type>)`, `CStr`, `CString`, `Opaque(TypeId)` | `*const T`/`*mut T`, `core::ptr::NonNull<T>`, `&'a core::ffi::CStr`, `std::ffi::CString`, `OpaqueHandle` | `Ptr`, `NonNull`: `true`; `CString`, `Opaque`: `false` | `Ptr`/`NonNull`: `true`; `Opaque`: `false` |
| **Вызываемые** | `Func { tier: FuncTier, params, ret }` (`FnPtr` / `Local` / `Sync` / `ExternC`) | `fn(...)` / `LocalFuncN` / `SyncFuncN` / `extern "C" fn(...)` | `Ptr`, `ExternC`: `true`; `Local`, `Sync`: `false` | `false` |
| **Внешний Rust** | `ForeignRust { path, args, copy, send_sync }` | Прямой путь крейта (`tokio::fs::File`) | По `rustmeta` | По `rustmeta` |

Инварианты в `types.rs` и `infer/`: `TypeTable::occurs` (`types.rs:490-499`), `Infer::freshen_shape` (`infer/collections.rs:358-390`) и `contains_func` (`infer/mod.rs:766-774`) рекурсивно обходят `Result`, `Slice`, `Ptr`, `NonNull` и `args` у `Struct`/`Enum`/`ForeignRust`. В `TypeTable::unify_concrete` (`types.rs:312-412`) `Struct` и `Enum` унифицируются **номинально по `TypeId`** + попарная унификация `args`; для `Result` отсутствует авто-оборачивание вроде `Null -> Opt(T)`.

### 2.2.3 Крайние случаи семантики целых чисел

1. **Унификация `Flex::IntLit` с размерными/беззнаковыми типами и отрицательными литералами**:
   - В `types.rs:46-53` сейчас `Flex::IntLit` допускает только `Int | Float` с дефолтом `Int` (`i64`), а `ast.rs:23` хранит литерал как `i64`.
   - В целевой модели и узел AST (`ast.rs:23`), и подвижная переменная в таблице типов хранят точное знако-модульное представление **`Flex::IntLit { neg: bool, mag: u128 }`** (это одинаково покрывает как положительные `u128`-литералы $> \text{i128::MAX}$ вплоть до `u128::MAX`, так и граничный `i128::MIN` как `{ neg: true, mag: 1u128 << 127 }`).
   - **Критический крайний случай `-1` для `u8`**: в AST `-1` представлено как `ExprKind::Unary { op: UnOp::Neg, operand: Int(1) }` (`ast.rs:38-41`). Если унифицировать `Int(1)` отдельно, `u: u8 = -1` сначала свяжет `1` с `u8`, а затем упадёт в кодогенерации или даст андерфлоу! Поэтому `infer` сворачивает унарный `-` над литералом в единый **`Flex::IntLit { neg: true, mag: n }`** и при унификации с `T` проверяет попадание в `T::MIN..=T::MAX`, **немедленно отклоняя отрицательный литерал для `u8..u128` и `usize`**.
   - Для `isize`/`usize` переносимая проверка верхнего предела использует минимум 32-битной архитектуры (`<= u32::MAX`), если не задан контекст `when target(pointer_width = "64")`.
   - Если `Flex::IntLit` не получил конкретного типа к концу модуля (`realize_defaults`, `types.rs:132-138`), он по-прежнему фиксируется как `Int` (`i64`), сохраняя совместимость с AoC.
2. **Pythonic floor `/` и `%` (`rt::idiv`/`rt::imod`) против аппаратного деления**:
   - **`Int` (`i64`) и `Profile::Aoc`**: `/` и `%` **всегда** вызывают проверенные `rt::idiv` / `rt::imod` (`rt.rs:44-73`, округление к $-\infty$).
   - **Беззнаковые (`u8..u128`, `usize`)**: математически `floor(a/b) == trunc(a/b)`, генерируется прямая аппаратная инструкция деления (с проверкой `b == 0` через `RuntimePolicy`).
   - **Размерные знаковые (`i8`, `i16`, `i32`, `i128`, `isize`)**: `/` и `%` сохраняют единую Pythonic floor-семантику языка (`idiv_generic` + проверка `b == 0` и `T::MIN / -1`), а для системных/драйверных алгоритмов без ветвлений предоставляются методы **`.div_trunc(b)` / `.rem_trunc(b)`** (прямое аппаратное `a / b`, `a % b`).
3. **Политика переполнения (`[codegen] overflow = "checked" | "cargo-default" | "wrapping" | "saturating"`)**:
   - **Профильные значения по умолчанию без нарушения обратной совместимости**:
     - В **`Profile::Aoc`** по умолчанию действует **`overflow = "cargo-default"`**: обычные `+`, `-`, `*` над `Int` генерируют стандартные операторы Rust, сохраняя 100% текущее поведение из `SPEC.md:643-644` (остановка в debug, перенос по модулю $2^{64}$ в стандартном `release`, если не заданы `overflow-checks = true` или `[codegen] overflow = "checked"`), без регрессий в существующих release-сборках и без цены веток в горячих циклах; при этом встроенные функции (`covered_len`, комбинаторика, `shoelace2` и др.) сохраняют явные проверки переполнения.
     - В **`Profile::Core`** по умолчанию действует **`overflow = "checked"`** в обоих режимах (debug и release), предотвращая тихое переполнение размеров буферов и индексов на границах FFI через `checked_*` и `RuntimePolicy::Panic` (в горячих участках доступно явное `.wrapping_*` / `.saturating_*` или переопределение в `aoclang.toml`).
     - В **`Profile::NoStd`** (драйверы) по умолчанию действует **`overflow = "wrapping"`** (либо явные `.checked_add()?` при `forbid_implicit_panics = true`).

---

## 2.3 Система `import` и разрешение зависимостей (`aoc-lang`, Rust, C, C++)

### 2.3.1 Разрешение модулей, циклы и `when target(...)`

- **Единица модуля**: каждый `.aoc`-файл — отдельное пространство имён (по умолчанию всё приватно; наружу экспортируются только `pub`-объявления). Локальные и импортированные имена имеют приоритет над прелюдиями (`BUILTINS`) с предупреждением о затенении.
- **Детекция циклов**: граф импортов `.aoc` проверяется алгоритмом Тарьяна/DFS при построении модульного графа. Межфайловые циклы `a.aoc -> b.aoc -> a.aoc` строго запрещены (что гарантирует ацикличность `.aocmeta` и инкрементальность), тогда как взаимная рекурсия внутри одного файла разрешена.
- **Условная компиляция `when target(...)`**: транслируется в `#[cfg(...)]` в сгенерированном Rust **и** вычисляется резолвером зависимостей `aoclangc` до кодогенерации — неактивные ветки `import` на другой ОС не пытаются искать и линковать отсутствующие системные C/C++ заголовки, но проверяются синтаксически.

### 2.3.2 Синхронизация `aoclang.toml` ↔ `.aocbuild/Cargo.toml` / `Cargo.lock`

При запуске `aoclang build/run/test/check` компилятор собирает граф зависимостей из всех `.aoc`-пакетов и генерирует `.aocbuild/Cargo.toml` (с заголовком `# AUTO-GENERATED BY aoclangc — DO NOT EDIT`) и `.aocbuild/Cargo.lock` (копируемый/синхронизируемый как `aoclang.lock` для воспроизводимости). Зависимости `[rust-dependencies]` переносятся 1:1 в `[dependencies]` Cargo, `[c-dependencies]` и `[cpp-dependencies]` добавляют `bindgen`, `cxx-build`, `cc`, `pkg-config`, `cmake` в `[build-dependencies]` и синтезируют `.aocbuild/build.rs`. Встроенные проекты с `aoc!` / `module!` используют собственный `Cargo.toml` напрямую.

### 2.3.3 Импорт Rust-крейтов (`import rust::...`)

1. **Извлечение метаданных (`aoclang-rustmeta`)**:
   - Для изоляции `aoclang-core` от тяжёлого крейта `syn` парсинг публичного API Rust выносится в отдельный инструмент `aoclang-rustmeta` с кэшем `.aocbuild/rustmeta/<crate>-<hash>.bin`.
   - **Гарантированный stable-путь**: `syn`-парсер публичного API + `cargo check --message-format=json` для разрешения реэкспортов и типов без nightly-флагов; при наличии nightly опционально ускоряется через `cargo rustdoc --output-format json`. Для сложных макро-DSL предусмотрен fallback-блок `extern rust`.
2. **Отображение типов и механизмы Rust**:
   - Примитивы, `String` ↔ `String`/`&str` (авто-заимствование `.as_str()` по `rustmeta`), `List<T>` ↔ `Vec<T>`/`&[T]`/`&mut [T]`, `Opt<T>` ↔ `Option<T>`, `Result<T, E>` ↔ `Result<T, E>`, `Dict<K, V>` ↔ `BTreeMap<K, V>` (`HashMap` — как `ForeignRust`).
   - **Дженерики и трейты**: унификация по свежим переменным типа с проверкой bounds из `rustmeta`, автоматический `use <Trait> as _;` для UFCS-методов.
   - **`async fn` / `Future`**: вызов `async fn` возвращает `Future<T>`, принимаемый `await` (`expr.await`); вызов `await` из не-`async` функции отклоняется в HIR.
   - **Времена жизни (`'a`)**: заимствованные возвраты (`&str` из `trim`, `MutexGuard<'a, T>`) помечаются в HIR как **`ScopedBorrow { source_var }`**, не позволяя значению пережить лексический блок или попасть в `struct`.
   - **Билдеры и макросы**: метод-чейнинг билдеров работает нативно; вызовы Rust-макросов (`println!`, `serde_json::json!`, `sqlx::query!`) пробрасываются в Rust-макрос, а атрибуты (`#[derive(Serialize)]`) задаются через `@derive(rust::serde::Serialize)`.

### 2.3.4 Импорт и экспорт C и C++ библиотек (`import c::...`, `import cpp::...`)

- **Импорт C (`[c-dependencies]`)**: `.aocbuild/build.rs` вызывает `pkg_config::Config` / `cmake::Config` / `cc::Build` + `bindgen::Builder` с `.ctypes_prefix("core::ffi")` (для совместимости с `no_std`) и `.layout_tests(false)` (для кросс-компиляции). Экстрактор регистрирует `extern "C" fn`, `#[repr(C)] struct`, `union`, `enum` в `c::<lib>`, помечая вызовы эффектом `unsafe`.
- **Импорт C++ (`[cpp-dependencies]`)**:
  - **Основной механизм — автоматический `cxx`-бридж** (`#[cxx::bridge]` + `cxx_build::bridge`): безопасные `struct` с общим layout, `UniquePtr<T>`/`SharedPtr<T>`/`Pin<&mut T>` для непрозрачных C++ RAII-классов, автоматический перехват `std::exception` (`try/catch` → `Result<T, cxx::Exception>`), явные шаблонные инстанциации из `aoclang.toml` (`instantiate = ["Matrix<double>"]`), `TrampolineSubclass` для виртуальных методов.
  - **`autocxx`** поддерживается как opt-in (`bridge = "autocxx"`) для плоских API; **ручные `extern "C"` шимы** — для ядер ОС/RTOS без C++ STL.
- **Экспорт `aoc-lang` библиотек в C/C++**: из `.aocmeta` (с опциональной проверкой `cbindgen`) при `crate_type = ["cdylib", "staticlib"]` компилятор генерирует C99/C11 заголовок `include/<pkg>.h` (с `extern "C"` guards и `stdint.h`) и, при наличии `cxx`, `include/<pkg>.hpp`.

---

## 2.4 Исчерпывающий анализ граничных случаев FFI

1. **ABI и размещение данных в памяти (Data Layout)**:
   - **`@repr(...)`**: по умолчанию `#[repr(Rust)]`; на границе ABI обязательны `@repr(C)`, `@repr(transparent)`, `@repr(C, align(N))`, `@repr(C, packed)`. Для C-`enum` — `@repr(u8 | i32 | u32 | C)`, для tagged union — `@repr(C)`.
   - **`#[repr(C, packed)]` и ловушка `E0793` / Unaligned UB**: создание обычной ссылки `&s.field` на невыровненное поле — UB в Rust/LLVM (`rustc E0793`). Поэтому при `is_packed = true` `Code::place()`/`refer()` запрещают `&s.field` и генерируют `unsafe { core::ptr::addr_of!(s.field).read_unaligned() }` при чтении, `addr_of_mut!(s.field).write_unaligned(val)` при записи и копирование во временную переменную на стеке при передаче по `ParamMode::Read`. Для индексации массивного поля внутри упакованной структуры (`s.words[i]`) кодогенератор также избегает создания ссылки на массив и понижает доступ в адресную арифметику: `unsafe { core::ptr::addr_of!(s.words).cast::<T>().add(i).read_unaligned() }`.
   - **C `union` и битовые поля**: `union` требует `unsafe` при чтении и `ManuallyDrop<T>` для не-`Copy` полей. Битовые поля C не имеют переносимого ABI и оборачиваются `bindgen` в методы доступа поверх `__BindgenBitfieldUnit`; в `aoc-lang` для драйверов вводится встроенный `bitfield` поверх явных `u8..u64`.
   - **Вариадические функции (`...`)**: вызов внешних C-функций (`printf`, `ioctl`) поддерживается с авто-промоушеном (`f32 -> f64`, `i8/u8/i16/u16 -> c_int`); определение вариадической `pub extern "C" fn` в `aoc-lang` запрещено на stable Rust (используются структуры или срезы `(ptr, len)`).
   - **Строки**: NUL-терминированные `*const c_char`/`CStr` (требуют `CString::new` с проверкой отсутствия внутренних `\0`, либо `to_string_lossy`/`OsStr`/`Bytes` для не-UTF-8 путей ОС) против zero-copy срезов `(ptr: *const u8, len: usize)`.
   - **`Option<NonNull<T>>`**: nullable C-указатели (`T*`) маппятся на `NonNull<T>?` и `Option<extern "C" fn(...)>` — гарантированный размер 1 указателя (`None == 0`) с обязательной проверкой на `null` в `aoc-lang`.
   - **Разрядность платформенных типов**: строгое разделение `usize`/`isize` (32 бита на `wasm32`/`armv7`, 64 бита на `x86_64`/`aarch64`), `c_long` (64 бита на Linux/macOS **LP64**, но **32 бита на Windows LLP64**!) и `c_char` (`i8` на x86_64, но `u8` на Linux `aarch64`); обязательное использование `usize::try_from` вместо `as usize` на 32-битных целях.
2. **Владение, `Pin` и времена жизни через границу FFI**:
   - **Заимствованные представления**: синхронный срез `(ptr, len)` валиден только на время вызова (`ScopedBorrow`); для асинхронного C I/O (`io_uring`) буфер закрепляется (`Pin<Box<[u8]>>`/`Arc<[u8]>`) до завершения коллбэка.
   - **Непрозрачные дескрипторы**: `Box::into_raw`/`Arc::into_raw` с парным `extern "C" fn ..._free(ptr)` (с проверкой на `NULL`); импортированные C-ресурсы (`FILE*`, `sqlite3*`) оборачиваются в линейный `!Clone` `struct` с `Drop` (исключает UAF и double-free); для многостороннего доступа применяются `Arena<T>` + поколенческие `Handle { idx: u32, gen: u32 }`.
   - **Неперемещаемые C++ RAII-типы (`Pin`)**: типы с внутренними указателями на себя (`std::string` с SSO, `std::mutex`, `QWidget`) помечаются в HIR `pinned = true` (`!Unpin`, `!Clone`), запрещают побитовое перемещение (`Val::Owned` по значению) и передаются строго за `UniquePtr<T>` / `Pin<&mut T>`.
3. **Коллбэки и 4-уровневые замыкания (замена `rt::FuncN`)**:
   - Для синхронных C-коллбэков (`qsort`, `sqlite3_exec`): иммутабельный (`Fn`) коллбэк передаёт `&f as *const F as *mut c_void` (трамплин восстанавливает `&F` — безопасно при реентерабельности), а мутирующий (`FnMut`) оборачивает `&f` в локальный `RefCell` / `Mutex` с `try_borrow_mut` + `catch_unwind` (никогда не создавая сырой `&mut F`, склонный к UB при реентерабельном вызове из C!).
   - Для регистрируемых/асинхронных C-коллбэков с `destroy_notify` замыкание пакуется через `Box::into_raw`, а компилятор генерирует парный `extern "C" fn __drop_trampoline<F>(ctx: *mut c_void)` (внутри трамплина вызова для `FnMut` также используется `Mutex` или `RefCell::try_borrow_mut`, переводя реентерабельность в контролируемую ошибку). Если C API не принимает `destroy_notify`, требуется RAII `CallbackGuard` (отменяющий регистрацию в `Drop`, с `join`/синхронизацией потока или `Arc`-владением).
   - Для устаревших C API *без* `user_data` HIR принимает **только `FnPtr`** (уровень 1, без захватов), отклоняя захватывающие замыкания на этапе компиляции (так как JIT-трамплины уровня `libffi` не работают на iOS без JIT и в WASM).
4. **Раскрутка стека, C++ `std::exception` и замена `exit(101)`**:
   - В `edition = "2024"` раскрутка Rust-паники через `extern "C"` вызывает `abort` / UB. Поэтому **каждая** `pub extern "C" fn` и `CTrampoline` в `std`-профиле при `panic = "unwind"` оборачивается в `std::panic::catch_unwind(AssertUnwindSafe(...))` с трансляцией паники в статус/ошибку (либо явно объявляется `extern "C-unwind"`). Важно: при `panic = "abort"` `catch_unwind` является no-op и не останавливает немедленный abort — поэтому FFI-библиотеки, требующие изоляции паник, обязаны собираться с `panic = "unwind"` или в безпаническом режиме `RuntimePolicy::ReturnResult` с явным `Result`.
   - **`std::panic::catch_unwind` НЕ МОЖЕТ перехватить C++ `std::exception`** (у них несовместимая структура RTTI `__cxxabiv1`/MSVC EH; проход C++ исключения в `extern "C"` вызывает `nounwind`-аборт/UB). Поэтому C++ вызовы обязаны идти либо через `cxx` (который генерирует C++ `try { ... } catch (...)` на границе), либо через явные `extern "C"` шимы с `try/catch`.
   - `rt::fail -> exit(101)` заменяется конфигурируемой политикой `RuntimePolicy::{Exit101, Panic, TrapAbort, ReturnResult}`.
5. **Конфликты аллокаторов, CRT (Windows) и STL (Unix)**:
   - **Кросс-освобождение запрещено**: указатель из C `malloc` освобождается строго C-деструктором (`CAllocated<T>`), а из Rust `Box::into_raw` — строго Rust-функцией (`RustBoxed<T>`), особенно при наличии `jemalloc`/`mimalloc` или несовпадающего CRT.
   - **Windows CRT (`/MD` vs `/MT`)**: `[targets.x86_64-pc-windows-msvc] crt = "dynamic" | "static"` передаёт единый флаг как в `rustc` (`-/+crt-static`), так и в `cc::Build`/`cmake` в `.aocbuild/build.rs`.
   - **Unix C++ STL (`libstdc++` vs `libc++`) и `musl`**: `std::__cxx11::` и `std::__1::` бинарно несовместимы. `.aocbuild/build.rs` фиксирует единый `CXXSTDLIB` на весь граф `[cpp-dependencies]` (`libstdc++` на Linux, `libc++` на macOS, `c++_shared` на Android; для полностью статических сборок `musl` требуется статическая линковка `libstdc++.a` / `libc++.a` + `libunwind` того же тулчейна без зависимости от системной `glibc`) и запрещает передачу не-`cxx` `std::*` типов через сырой `extern "C"`.

---

# Часть III. Равнозначная детальная проработка пяти целевых доменов (R3)

Каждый из пяти целевых доменов проработан по единому **8-секционному шаблону**: (1) Целевая модель исполнения и конвейер сборки, (2) Подмножество языка, stdlib и ограничения рантайма, (3) Управление памятью и модель конкурентности, (4) Границы FFI, ABI и интеграции с платформой, (5) Безопасность, обработка ошибок и режимы отказов, (6) Инструментарий, отладка и тестирование, (7) Конкретный сквозной пример сценария, (8) Конкретные этапы внедрения по `Phase 0..5`.

---

## Домен 1: Системные приложения (System Applications)

К домену относятся CLI-утилиты, фоновые демоны, сетевые прокси/сервисы и высоконагруженные потоковые обработчики для Linux, macOS, Windows и FreeBSD.

### 1.1 Целевая модель исполнения и конвейер сборки
- Компиляция в **`Profile::Core`** (`profile = "core"` в `aoclang.toml`) через `.aocbuild/{Cargo.toml, Cargo.lock, build.rs, src/*.rs}` в нативный бинарник ELF / Mach-O / PE (`.exe`), без генерации `AocConst`/`AocCommon`/`run_part`.
- **Точка входа `fn main()`**: поддерживает формы `fn main():` (`-> ()`), `fn main() -> i32:`, `fn main() -> Result<(), E>:` (при `Err` печатает ошибку в `stderr` и возвращает ненулевой код выхода ОС без `exit(101)`) и `async fn main()` с `@tokio::main`. Для встраивания в Rust-крейты используются `program!` и `module!`.
- **Целевые триплеты и кросс-компиляция**:
  - `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl` (статические одиночные бинарники без зависимости от `glibc`, `-C target-feature=+crt-static`, `CC_<triple>` и `PKG_CONFIG_ALL_STATIC=1` в `.aocbuild/build.rs`);
  - `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` (через `cargo-zigbuild` или `cross`);
  - `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` (явный выбор `crt = "dynamic" | "static"` — `/MD` vs `/MT`);
  - `aarch64-apple-darwin` + `x86_64-apple-darwin` (universal Mach-O через `lipo`).
- **Оптимизация размера и LTO**: секция `[profile.release]` в `aoclang.toml` транслируется в `lto = "thin" | "fat"`, `codegen-units = 1`, `opt-level = "z" | "s" | 3`, `strip = "symbols"`, `panic = "abort"` (для минимальных контейнеров `FROM scratch`), при полном исключении мёртвого AoC-кода (`input.rs`/`curl`/`geom`).

### 1.2 Подмножество языка, стандартная библиотека и ограничения рантайма
- Подключаются **`aoclang-rt-core`** и **`aoclang-rt-std`**; `aoclang-aoc` исключён (доступен только через явный `import std::aoc::*`).
- **Замена `rt::fail` (`rt.rs:24-27`)**: по умолчанию `RuntimePolicy::Panic` (`panic = "unwind"`), а для всех I/O и системных операций используется `Result<T, E>` + `?`.
- **Управление лимитами выделения памяти (`MAX_NATIVE_ALLOC_BYTES = 1 GiB`, `rt.rs:280`)**: конфигурируется через `[codegen] max_single_alloc_bytes = "unlimited" | <size>` (лимит одной операции `try_check_alloc`, в `Profile::Core` по умолчанию `"unlimited"` с опорой на `try_reserve_exact`, в `Profile::Aoc` — `1 GiB`; в песочнице `aoclang-wasm` Tier 1 дополнительно действует суммарный предел `wasm_max_total_alloc_bytes = "2GiB"`, `aoclang-wasm/src/value.rs:16-17`).
- **Типы и `std`-модули**: `i8..i128`, `u8..u128`, `isize`, `usize`, `f32`, `f64`, `Bytes`, `&[u8]`/`&mut [u8]`/`&str`, `OsStr`/`PathBuf`, `Result`, `struct`, `enum`; `std::env`, `std::fs`, `std::io` (потоковое чтение без загрузки всего файла в `String`), `std::net` (`TcpListener`, `UdpSocket`, `UnixStream` под `when target(family = "unix")`), `std::process`, `std::sync`, `std::time`, `std::sys::signal`.
- `print()` (`show.rs:23-37`) перенаправляется через `RuntimeSink` (stdout/stderr/`tracing`), а контекстные слова `common`, `part1`, `part2`, `X`, `Y`, `Z` полностью свободны.

### 1.3 Управление памятью и модель конкурентности
- **Zero-Copy I/O и устранение лишних `.clone()`**: буферизованное чтение (`BufRead::read_line_into(&mut buf)`, `fill_buf() -> &[u8]`) возвращает `ScopedBorrow`, не покидающий лексический цикл; разделяемые фрагменты пакетов используют `Bytes` ($O(1)$ атомарный подсчёт ссылок при `slice`); передача владения без клонирования задаётся через `own buf` (`Val::Owned`), а чтение без мутации — через `ParamMode::Read` (`&[T]`).
- **Многопоточность и `tokio` (замена `!Send` `rt::FuncN`)**:
  - Синхронные комбинаторы используют **Уровень 1 (`FnPtr` / мономорфный `impl Fn`)** без аллокаций.
  - Для `std::thread::spawn` и `tokio::spawn` HIR проверяет требование `Send + Sync` до вызова `rustc`: иммутабельные захваты понижаются в **`SyncFuncN`** (`Arc<dyn Fn(...) + Send + Sync>`), а попытка передать `LocalFuncN` (`Rc`) за границу `Send` отклоняется на уровне `aoclang-core` с понятной диагностикой.
  - В язык добавляются `async fn` и `await` (транслируется в `.await`), а также поддержка `tokio::task::spawn_blocking` / `rayon`.

### 1.4 Границы FFI, ABI и интеграции с платформой
- **POSIX и Win32**: подключение `rust::nix`, `rust::rustix`, `rust::libc`, `rust::windows-sys` через `[targets.<triple>.rust-dependencies]` и `when target(...)`. Явное разведение `RawFd` (`i32`) vs `HANDLE`/`SOCKET` (`usize` на Win64), `c_long` (LP64 vs LLP64), `OsStr` vs UTF-16 `PCWSTR`. Ошибки `errno` (`-1`) и `GetLastError()`/`HRESULT` маппятся в `Result<T, SysError>`.
- **Прямые C-библиотеки**: `libsystemd`, `openssl`, `sqlite3`, `zstd`, `liburing` через `[c-dependencies]` (`pkg_config` + `bindgen`) с безопасными `pub fn`-обёртками над `unsafe:`.
- **CLI и сигналы ОС**: прямой импорт `rust::clap` (с пробросом `@derive(Parser)`, `@arg(...)`). Обработка `SIGINT`/`SIGTERM`/`SIGHUP` (`tokio::signal::unix::signal` под `when target(family = "unix")` и `ctrl_c` на Windows) с распространением `CancellationToken` для graceful shutdown, закрытием `accept` и корректным `Drop` ресурсов (включая документированное поведение `SIGPIPE`).

### 1.5 Безопасность, обработка ошибок и режимы отказов
- Все ожидаемые сбои идут через `Result<T, E>` + `?`; границы worker-потоков, задач `tokio` и `CTrampoline` изолируют неожиданные паники (`RuntimePolicy::Panic`) через `catch_unwind`, не роняя весь демон.
- Системные дескрипторы (`File`, `Socket`, `Mmap`, C-хендлы) не имеют неявного `.clone()` (`!Clone`, линейный `own`).
- Опция `[codegen] forbid_unsafe_in_app = true` транслируется в `#![forbid(unsafe_code)]` для прикладных модулей, изолируя `unsafe:` строго в FFI-адаптерах.
- Единый `overflow = "checked"` в debug и release предотвращает тихое переполнение размеров буферов перед C FFI.

### 1.6 Инструментарий, отладка и тестирование
- `aoclang build --release --target x86_64-unknown-linux-musl` с `--message-format=json` и проекцией ошибок `rustc` через `.aocmap`; `AOCLANG_DUMP` для инспекции сгенерированных `.rs`.
- `test "..."` (включая `async test "..."` → `#[tokio::test]`), `proptest`/`cargo-fuzz`, мокируемый `RuntimeSink` для перехвата `print`.
- Полная генерация DWARF/PDB (`gdb`, `lldb`, `perf`, `flamegraph`, `tokio-console`, `AddressSanitizer` на границах C FFI).

### 1.7 Конкретный сквозной пример: многопоточный TCP-индексатор логов (`tokio` + C `zstd` + graceful shutdown)

**`aoclang.toml`**:
```toml
[package]
name = "log-relay"
version = "0.1.0"
lang_edition = "1"
profile = "core"
entry = "src/main.aoc"
panic = "unwind"

[codegen]
overflow = "checked"
max_single_alloc_bytes = "unlimited"

[rust-dependencies]
tokio = { version = "1.40", features = ["rt-multi-thread", "net", "io-util", "signal", "sync", "time", "macros"] }
tokio-util = "0.7"
bytes = "1.7"
clap = { version = "4.5", features = ["derive"] }

[c-dependencies]
zstd = { pkg_config = "libzstd", headers = ["zstd.h"], allowlist = ["ZSTD_compress", "ZSTD_compressBound", "ZSTD_isError", "ZSTD_getErrorName"] }

[targets.x86_64-unknown-linux-musl]
rustflags = ["-C", "target-feature=+crt-static"]

[targets.x86_64-pc-windows-msvc]
crt = "dynamic"
```

**`src/codec.aoc`**:
```aoclang
import c::zstd
import rust::core::ffi.{c_char, CStr}

pub enum CodecErr:
    InputTooLarge(usize)
    ZstdFailed(Str)

pub fn compress_frame(src: &[u8], level: i32) -> Result<Bytes, CodecErr>:
    if src.len() > 16 * 1024 * 1024:
        return Err(CodecErr::InputTooLarge(src.len()))

    bound = unsafe { zstd::ZSTD_compressBound(src.len()) }
    mut out = Bytes::with_capacity(bound)

    written = unsafe:
        zstd::ZSTD_compress(out.as_mut_ptr() as *mut u8, bound, src.as_ptr(), src.len(), level)

    if unsafe { zstd::ZSTD_isError(written) != 0 }:
        msg_ptr = unsafe { zstd::ZSTD_getErrorName(written) as *const c_char }
        msg = unsafe { CStr::from_ptr(msg_ptr).to_string_lossy().into_owned() }
        return Err(CodecErr::ZstdFailed(msg))

    unsafe { out.set_len(written) }
    return Ok(out)
```

**`src/main.aoc`**:
```aoclang
import ./codec.{compress_frame, CodecErr}
import rust::tokio
import rust::tokio::io.{AsyncBufReadExt, AsyncWriteExt, BufReader}
import rust::tokio::net.{TcpListener, TcpStream}
import rust::tokio_util::sync::CancellationToken
import rust::std::sync::atomic.{AtomicU64, Ordering}
import rust::std::sync::Arc
import rust::std::io
import rust::clap::Parser

@derive(Parser)
struct CliArgs:
    @arg(long, default_value = "127.0.0.1:9090")
    listen: Str
    @arg(long, default_value_t = 3)
    zstd_level: i32

enum AppErr:
    Io(io::Error)
    Codec(CodecErr)

when target(family = "unix"):
    async fn wait_shutdown_signal() -> Result<(), io::Error>:
        import rust::tokio::signal::unix.{signal, SignalKind}
        mut sigterm = signal(SignalKind::terminate())?
        tokio::select!:
            _ = tokio::signal::ctrl_c() => return Ok(())
            _ = sigterm.recv() => return Ok(())
else:
    async fn wait_shutdown_signal() -> Result<(), io::Error>:
        tokio::signal::ctrl_c().await?
        return Ok(())

async fn handle_conn(own stream: TcpStream, stats: Arc<AtomicU64>, level: i32, token: CancellationToken) -> Result<(), AppErr>:
    (reader, mut writer) = stream.into_split()
    mut lines = BufReader::new(reader)
    mut buf = Bytes::new()

    while true:
        buf.clear()
        n = tokio::select!:
            _ = token.cancelled() => return Ok(())
            res = lines.read_until(b'\n', mut buf) => res.map_err(AppErr::Io)?

        if n == 0:
            return Ok(())

        raw_copy = buf.freeze_slice()
        // Замыкание понижается в SyncFuncN (Send + Sync) для spawn_blocking
        compressed = tokio::task::spawn_blocking(
            () => compress_frame(raw_copy.as_slice(), level)
        ).await.unwrap().map_err(AppErr::Codec)?

        writer.write_all(compressed.as_slice()).await.map_err(AppErr::Io)?
        stats.fetch_add(1, Ordering::Relaxed)

@tokio::main
async fn main() -> Result<(), AppErr>:
    args = CliArgs::parse()
    listener = TcpListener::bind(args.listen.as_str()).await.map_err(AppErr::Io)?
    token = CancellationToken::new()
    stats = Arc::new(AtomicU64::new(0))

    shutdown_tok = token.clone()
    tokio::spawn(async move () =>:
        let _ = wait_shutdown_signal().await
        shutdown_tok.cancel()
    )

    while true:
        tokio::select!:
            _ = token.cancelled() => break
            accepted = listener.accept() =>
                (stream, _addr) = accepted.map_err(AppErr::Io)?
                st = stats.clone()
                tk = token.clone()
                lvl = args.zstd_level
                tokio::spawn(async move () =>:
                    if Err(e) = handle_conn(own stream, st, lvl, tk).await:
                        print_err("connection error:", e)
                )

    print("total frames processed:", stats.load(Ordering::SeqCst))
    return Ok(())
```

### 1.8 Конкретные этапы внедрения (`Phase 0..5`)

| Фаза | Задачи для Домена 1 (Системные приложения) | Зависимости и затрагиваемые компоненты |
|---|---|---|
| **Phase 0** | Фиксация `CompileOptions`, инвентаризация точек `rt::fail` (`rt.rs:24-27`) и `!Send` `FuncN` (`rt.rs:782-852`). | `aoclang-core/src/lib.rs`, `aoclang/src/rt.rs`. |
| **Phase 1** | Ввод `Profile::Core`, контекстуализация `common`/`part1`/`part2`/`X`/`Y`/`Z`/`it`, макросы `program!`/`module!`/`tests!`, CLI `aoclangc` + `aoclang.toml`. | `aoclang-core/{lexer,parser,infer}.rs`, `aoclang-macros/src/lib.rs`. Зависит от Phase 0. |
| **Phase 2** | Размерные целые, `Bytes`, `&[u8]`, `struct`/`enum`/`Result` + `?`, модульный вывод с `ScopedBorrow`, разделение `aoclang-rt-{core,std,aoc}`, `RuntimePolicy::Panic`, `RuntimeSink`, `max_single_alloc_bytes`, `SyncFuncN`. | `aoclang-core/{types,infer,params,codegen}.rs`, разделение `aoclang`. Зависит от Phase 1. |
| **Phase 3** | `unsafe:`, `extern "C"`, `when target(...)`, `import rust::...` (`aoclang-rustmeta`), `bindgen`/`cc`/`pkg-config`, `CTrampoline` + `catch_unwind`, `@derive(...)`, `.aocmap`. | `aoclangc` (`.aocbuild/`), `build.rs`-синтезатор. Зависит от Phase 2. |
| **Phase 4 (4A)** | `async fn`/`await`, пресеты кросс-компиляции (`musl`, `gnu`, `windows-msvc` `/MD` vs `/MT`), LTO/strip, `std::sys::signal` и zero-copy I/O. | Профили целей `aoclangc`, `aoclang-rt-std`. Зависит от Phase 3. |
| **Phase 5** | `aoclang-lsp` (переход в `rust::` и `.aoc`), подсветка ключевых слов и документация по CLI/async-сервисам. | `aoclang-lsp`, `editors/vscode/`, `docs/`. Зависит от Phase 4. |

---

## Домен 2: Драйверы (OS / Kernel / Embedded / Firmware)

К домену относятся модули ядра Linux, драйверы Windows WDM/KMDF/UMDF, bare-metal прошивки микроконтроллеров (ARM Cortex-M, RISC-V, AVR/Xtensa), загрузчики и обработчики аппаратных прерываний (ISR).

### 2.1 Целевая модель исполнения и конвейер сборки
- В `aoclang.toml` задаётся `profile = "no_std"` (с подпрофилем `subprofile = "kernel" | "embedded" | "isr"`):
  - Генератор безусловно эмитирует `#![no_std]` в корне `.aocbuild/src/{lib,main}.rs`; `extern crate alloc;` добавляется только при `alloc = true`.
  - Для bare-metal (`entry_kind = "bare_metal"`) генерируется `#![no_main]`, точка входа помечается `@entry` (в `#[cortex_m_rt::entry]` / `#[riscv_rt::entry]` / `#[no_mangle] pub extern "C" fn _start() -> !`).
  - Для модулей ядра ОС `fn main()` отсутствует (`crate_type = ["staticlib"]` / `rlib` / `cdylib`).
- **Цели и артефакты**:
  - **Embedded**: `thumbv7em-none-eabihf`, `thumbv6m-none-eabi`, `riscv32imac-unknown-none-elf`, `riscv64gc-unknown-none-elf` → ELF с `linker_script = "memory.x"` (`-C link-arg=-Tlink.x`) и `objcopy` в `.bin`/`.hex`/UF2.
  - **Linux Kernel (`.ko`)**: `x86_64-unknown-none` / kernel JSON target с `-C soft-float`, `-C relocation-model=static|pic`, `-C code-model=kernel`, `-C no-redzone`, сборка через `Kbuild` с крейтом `kernel` (Rust-for-Linux).
  - **Windows Kernel (`.sys`)**: `x86_64-pc-windows-msvc` / `aarch64-pc-windows-msvc` с `crate_type = ["cdylib"]`, подсистемой `NATIVE`, точкой входа `GsDriverEntry` (`wdk-sys` / `windows-drivers-rs`), без CRT (`-C link-arg=/NODEFAULTLIB`).

### 2.2 Подмножество языка, стандартная библиотека и ограничения рантайма
Драйверный профиль опирается только на **`aoclang-rt-core` (`#![no_std]`)** (без `aoclang-rt-std`, `aoclang-aoc`, `exit(101)`, `curl`, `stdout`) и накладывает 4 жёстких статических ограничения в `DriverVerifier` (в HIR до `rustc`):
1. **Разделение `alloc = false` vs `alloc = true`**: при `alloc = true` требуется аллокатор ядра/RTOS (`ExAllocatePool2`, `GFP_KERNEL`, `@global_allocator`); при `alloc = false` (по умолчанию для ISR и жёсткого embedded) динамическая куча отсутствует полностью.
2. **Статический запрет скрытых аллокаций (`|>>`, `[...]`, `xs[a:b]`, `++`/`--`, `String`, `Grid`, `range_vec_at`)**:
   - В текущем `aoclang-core` включения (`comp_common` в `codegen/data.rs:1141-1150`), `|>>`/`|?>>`, срезы списков `xs[a:b]`, конкатенация/разность `++` и `--`, `range_vec_at`/`step_range_vec` (`rt.rs:330, 417`), `Str`/`List`/`Dict`/`Set`/`Grid` и замыкания с `Box::new` неявно аллоцируют кучу.
   - При `alloc = false` (и внутри `@isr`) все типы с флагом `requires_alloc = true`, материализованные диапазоны `r = 0..N` (кроме прямого цикла `for i in 0..N:`, `codegen/data.rs:988`), `[...]`, `|>>`, `xs[a:b]` и `++`/`--` над коллекциями **отвергаются ошибкой компиляции `E_NO_ALLOC_TYPE` / `E_NO_ALLOC_COMPREHENSION`**. Допускаются: примитивы, `[T; N]`, `&[T]`, `heapless::Vec<T, N>` / `heapless::String<N>` / `heapless::spsc::Queue`, статические пулы и явный `iter |> map(...) |> collect_into(mut fixed_buf)`. Замыкания ограничены **Уровнем 1 (`FnPtr` / мономорфный `impl Fn`)**.
3. **Запрет FPU (`fpu = "forbid"`) и изоляция FPU-подкрейта**: в ядрах ОС и ISR регистры FPU/SSE/AVX/NEON не сохраняются при входе (или аппаратно отсутствуют на MCU); одна инструкция `xmm` портит состояние пользовательского процесса. В базовом драйверном профиле `Phase 4A` действует единый режим **`fpu = "forbid"` на весь пакет**: `Float`/`F32`, дробные литералы и `geom` отвергаются в HIR (`E_KERNEL_FPU_FORBIDDEN`), а в `.cargo/config.toml` выставляются мягкие флаги ABI (`-C target-feature=-mmx,-sse,-sse2,-x87` / soft-float) для подавления LLVM-автовекторизации. Если ядру действительно требуется аппаратное SIMD/FPU-ускорение (криптография/DSP вне `@isr`), оно выделяется на уровне рабочего пространства Cargo в **отдельный подкрейт с `fpu = "enabled"`** (отдельный `Cargo.toml`/unit-of-compilation, не разделяющий флаг `-sse2` с основным драйвером). На стыке этих двух крейтов `DriverVerifier` статически допускает **только `extern "C"` функции с целочисленными и указательными параметрами (`*const`/`*mut` буферы и `u32`/`u64` без передачи и возврата `f32`/`f64` по значению**, так как System V AMD64 ABI передаёт `f32`/`f64` в регистре `xmm0` и несовместим с `-sse2`), а сам вызов обёрнут на стороне драйвера в RAII-страж `kernel_fpu_begin()`/`kernel_fpu_end()` (статически запрещённый внутри `@isr`).
4. **Политика отсутствия паник (`RuntimePolicy::TrapAbort` / `ReturnResult` + `forbid_implicit_panics = true`)**:
   - Непроверенная индексация `slice[i]`, деление `/` на неизвестный ненулевой делитель (без `NonZero*` или `checked_div`) и постфиксный `!` unwrap (`ExprKind::Unwrap`) **запрещаются в HIR (`E_PANIC_FREE_UNWRAP`)**, а `overflow` переводится на `"wrapping"` или явный `.checked_add()?`.
   - **Без генерации небезопасного индексирования**: компилятор **не** понижает «доказанные» обращения в `unsafe` с пропуском проверок границ (чтобы ошибка в анализе диапазонов HIR никогда не приводила к UB без диагностики). Вместо этого при `forbid_implicit_panics = true` кодогенератор использует **исключительно безопасные безпанические примитивы `core`**: `slice.get(idx)` (возвращающий `Opt<T>` / `.ok_or(err)?`), `slice.split_at_checked(n)`, итераторы `for x in slice:` и `NonZero*` для делителей — они не содержат ветки `core::panicking::panic` даже в `-O0`/`dev`-сборках и не требуют ручных доказательств безопасности. На этапе линковки секция/проверка `no_panic` гарантирует отсутствие символа `core::panicking::panic` в критичном объектнике (исключая раздувание `.rodata` строками `core::fmt`).

### 2.3 Управление памятью и модель конкурентности
- **MMIO (`core::mmio`)**: типизированные регистры `MmioReg<T>` с фантомными правами (`ReadOnly`, `WriteOnly`, `ReadWrite`), транслируемые в `core::ptr::read_volatile` / `write_volatile`, плюс барьеры `core::sync::atomic::fence(Ordering)` и аппаратные барьеры DMA (`dsb`/`dmb`, `sfence`/`mfence`).
- **Выровненные DMA-кольца и упакованные дескрипторы**:
  - `@repr(C, align(4096))` / `align(64)` для буферов DMA в `.bss` или когерентной памяти;
  - `@repr(C, packed)` для аппаратных дескрипторов с кодогенерацией `addr_of!`/`read_unaligned` и `addr_of_mut!`/`write_unaligned` (исключение `rustc E0793` и unaligned UB, см. §2.4.1) + явные endianness-обёртки `BeU16`/`BeU32`/`LeU32`.
- **Прерывания (`@isr`), спинлоки и стековый бюджет**:
  - На одноядерных MCU — `critical_section::Mutex` + `RefCell` (маскирование IRQ без deadlock); на многоядерных ОС — `spin_lock_irqsave` (Linux) или `KeAcquireSpinLock` на `DISPATCH_LEVEL` (WDK), а также lock-free `atomic` и `heapless::spsc::Queue`.
  - В функциях `@isr` HIR запрещает `alloc`, FPU, блокирующие операции и вызовы ниже текущего уровня IRQL (`@irql(DISPATCH_LEVEL)` vs `PASSIVE_LEVEL`). При `forbid_recursion = true` запрещается рекурсия для статического расчёта глубины стека (8–16 КБ стек ядра).

### 2.4 Границы FFI, ABI и интеграции с платформой
- **Платформенные SDK**: Linux `rust::kernel` + `Kbuild`; Windows `rust::wdk_sys` / `rust::wdk` (`extern "system"` адаптируется под `"stdcall"` на x86 и `"C"` на x86_64/aarch64); Embedded `embedded-hal` v1.0, `svd2rust` PAC-крейты, `embassy` (статические задачи без кучи).
- **C Kernel Header FFI (`bindgen --use-core`)**: `.aocbuild/build.rs` автоматически настраивает `.use_core()`, `.ctypes_prefix("core::ffi")`, `-nostdinc` и пути ядра.
- **Строгий `no_unwind` ABI (`extern "C"`)**: в ядре/bare-metal нет `.eh_frame` и `catch_unwind`; все `pub extern "C" fn` и ISR компилируются с `panic = "abort"`/`"trap"`, коллбэки используют **Уровень 1 (`FnPtr`)** или `CTrampoline` со статическим/стековым контекстом без `Box::new`.

### 2.5 Безопасность, обработка ошибок и режимы отказов
- Восстанавливаемые ошибки железа (`Timeout`, `Busy`, `CrcMismatch`) возвращаются через `Result<T, DriverErr>` + `?` (маппятся в `kernel::error::code::*` в Linux, `NTSTATUS` в WDK, `nb::Error` в `embedded-hal`).
- Фатальные нарушения аппаратных инвариантов переводятся в `RuntimePolicy::TrapAbort` (`udf #0` / `ud2` / `defmt::panic!`).
- Доступ к сырым указателям, `MmioReg::from_raw`, `asm!` и внешним C-вызовам ядра изолирован строго в блоках `unsafe:`. Проход `DriverVerifier` проверяет все 5 статических инвариантов (no-alloc, no-FPU, ISR/IRQL, panic-freedom, no-recursion) до `codegen`.

### 2.6 Инструментарий, отладка и тестирование
- **Embedded**: `aoclang run --target thumbv7em-none-eabihf` через `probe-rs` + `defmt` (форматирование на хосте без кучи на MCU) и **QEMU** (`qemu-system-arm`, `qemu-system-riscv32`) для CI.
- **OS Kernel**: QEMU / `virtme-ng` (`KUnit`, `dmesg`) и WDK WinDbg/KDNET с трансляцией адресов в `.aoc` через `.aocmap` и `addr2line`.
- **Host-side Mock & Miri**: подмена аппаратных интерфейсов (`embedded-hal-mock`, `MockMmio`) под `when target(...)` с прогоном через `aoclang test` и **`cargo miri test`** для верификации `packed`/MMIO указателей без железа. Анализ стековых фреймов (`-Z emit-stack-sizes`) и размеров секций (`--size-report` / `llvm-size`).

### 2.7 Конкретный сквозной пример: драйвер DMA-кольца сетевой карты (`no_std`, zero-alloc, FPU-free, ISR)

**`aoclang.toml`**:
```toml
[package]
name = "nic-ring-drv"
version = "0.1.0"
lang_edition = "1"
profile = "no_std"
alloc = false
panic = "abort"

[codegen]
overflow = "wrapping"
fpu = "forbid"
forbid_implicit_panics = true
forbid_recursion = true

[rust-dependencies]
heapless = "0.8"
critical-section = "1.2"
embedded-hal = "1.0"

[c-dependencies]
board_irq = { headers = ["bsp_irq.h"], allowlist = ["bsp_ack_irq", "IRQ_STAT_RX_READY"], use_core = true }

[targets.thumbv7em-none-eabihf]
crate-type = ["staticlib"]
linker_script = "memory.x"
```

**`src/ring_drv.aoc`**:
```aoclang
import c::board_irq
import rust::core::sync::atomic.{AtomicU32, Ordering, fence}
import rust::core::cell::RefCell
import rust::critical_section::Mutex
import rust::heapless::spsc::Queue

pub const RING_SIZE: usize = 16
pub const BUF_SIZE: usize = 256

@repr(C, packed)
pub struct RxDesc:
    pub buf_addr: u32
    pub len_le: u16
    pub flags: u8
    pub status: u8

@repr(C, align(4096))
pub struct DmaRingStorage:
    pub descs: [RxDesc; RING_SIZE]
    pub buffers: [[u8; BUF_SIZE]; RING_SIZE]

pub enum DrvErr:
    NullRegBase
    BadFrameLen(u16)
    HardwareFault(u8)

const REG_STATUS: usize = 0x00
const REG_DOORBELL: usize = 0x04
const DESC_ERR_MASK: u8 = 0x80

static RX_READY: Mutex<RefCell<Queue<u8, 16>>> = Mutex::new(RefCell::new(Queue::new()))
static RX_DROPPED: AtomicU32 = AtomicU32::new(0)

pub struct NicController:
    mmio_base: usize
    ring: DmaRingStorage

impl NicController:
    pub fn init(base_addr: usize) -> Result<NicController, DrvErr>:
        if base_addr == 0 or (base_addr % 4) != 0:
            return Err(DrvErr::NullRegBase)

        mut ctrl = NicController { mmio_base: base_addr, ring: DmaRingStorage::zeroed() }

        for i in 0..RING_SIZE:
            // На 64-битных хост-тестах (cargo miri test) трансляция в DMA-адрес проверяет диапазон u32 без усечения указателя
            phys_addr = u32::try_from(ctrl.ring.buffers[i].as_ptr() as usize)
                .map_err((_) => DrvErr::HardwareFault(0xFE))?
            // Кодогенератор преобразует запись в packed-поле в addr_of_mut!(...).write_unaligned(...)
            ctrl.ring.descs[i].buf_addr = phys_addr
            ctrl.ring.descs[i].len_le = BUF_SIZE as u16
            ctrl.ring.descs[i].flags = 0
            ctrl.ring.descs[i].status = 0

        fence(Ordering::Release)
        unsafe:
            ((ctrl.mmio_base + REG_DOORBELL) as *mut u32).write_volatile(0)
        return Ok(ctrl)

    pub fn poll_packet(mut self, out_buf: &mut [u8]) -> Result<usize?, DrvErr>:
        idx_opt = critical_section::with((cs) => RX_READY.borrow_ref_mut(cs).dequeue())
        idx = match idx_opt:
            case Some(v): v as usize
            case None: return Ok(null)

        if idx >= RING_SIZE:
            return Err(DrvErr::HardwareFault(0xFF))

        fence(Ordering::Acquire)
        // Чтение packed-полей через read_unaligned() — ноль E0793 ссылок
        status = self.ring.descs[idx].status
        if (status & DESC_ERR_MASK) != 0:
            return Err(DrvErr::HardwareFault(status))

        raw_len = u16::from_le(self.ring.descs[idx].len_le) as usize
        if raw_len > BUF_SIZE or raw_len > out_buf.len():
            return Err(DrvErr::BadFrameLen(raw_len as u16))

        out_buf[..raw_len].copy_from_slice(self.ring.buffers[idx][..raw_len])
        self.ring.descs[idx].status = 0
        fence(Ordering::Release)
        unsafe:
            ((self.mmio_base + REG_DOORBELL) as *mut u32).write_volatile(idx as u32)
        return Ok(Some(raw_len))

@isr
@no_mangle
pub extern "C" fn nic_rx_isr(mmio_base: usize, active_idx: u8):
    stat = unsafe { ((mmio_base + REG_STATUS) as *const u32).read_volatile() }
    if (stat & board_irq::IRQ_STAT_RX_READY) != 0:
        pushed = critical_section::with((cs) => RX_READY.borrow_ref_mut(cs).enqueue(active_idx).is_ok())
        if not pushed:
            RX_DROPPED.fetch_add(1, Ordering::Relaxed)
        unsafe { board_irq::bsp_ack_irq(stat) }
```

### 2.8 Конкретные этапы внедрения (`Phase 0..5`) и сравнение Доменов 1 и 2

| Фаза | Задачи для Домена 2 (Драйверы: OS / Kernel / Embedded) | Зависимости и затронутые компоненты |
|---|---|---|
| **Phase 0** | Инвентаризация зависимостей `std::*` в `aoclang/src/*` (`rt.rs`, `show.rs`, `text.rs`, `rect.rs`) и выделение примитивов без `exit(101)`. | `aoclang/src/rt.rs`, `aoclang-core/src/codegen/mod.rs`. |
| **Phase 1** | Поддержка `profile = "no_std"` и `alloc = true \| false` в `CompileOptions` и `aoclang.toml`; исключение `aoclang-aoc` и `std` прелюдии. | `aoclang-core/src/{lib,infer/mod}.rs`. Зависит от Phase 0. |
| **Phase 2** | `RuntimePolicy::{TrapAbort, ReturnResult}`, указатели (`*const/*mut T`, `NonNull<T>`), `@repr(C, packed)` / `align(N)`, генерация `addr_of!`/`read_unaligned`/`write_unaligned` (`E0793`), разделение `aoclang-rt-core` (`#![no_std]`) и `aoclang-rt-alloc`. | `aoclang-core/{types,codegen}.rs`, `aoclang-rt-core`. Зависит от Phase 1. |
| **Phase 3** | `unsafe:`, `extern "C"` без раскрутки (`no_unwind`), `bindgen --use-core` + `ctypes_prefix("core::ffi")`, `core::mmio` + `fence`, импорт `heapless`/`critical-section`/`embedded-hal`. | `aoclangc` (`.aocbuild/`), `build.rs`-синтезатор. Зависит от Phase 2. |
| **Phase 4 (4A-drv)** | `DriverVerifier` в HIR (`alloc = false` запрет скрытых аллокаций, `fpu = "forbid"` + опциональный изолированный FPU-подкрейт с указательным `extern "C"` ABI, `@isr`/`@irql`, `forbid_implicit_panics` на безопасных `slice.get`/`NonZero*`, `forbid_recursion`), таргеты Linux `Kbuild`, Windows WDK, Cortex-M/RISC-V `memory.x`. | `aoclang-core/src/infer/driver.rs`, `aoclangc` таргеты. Зависит от Phase 3. |
| **Phase 5** | `probe-rs`/QEMU runner в `aoclang run`/`test`, Miri-проверки на моках, `--size-report` стека/секций, диагностики `DriverVerifier` в `aoclang-lsp` и документация. | `aoclangc` CLI, `aoclang-lsp`, `docs/`. Зависит от Phase 4. |

| Инвариант | Домен 1: Системные приложения | Домен 2: Драйверы (Kernel / Embedded) |
|---|---|---|
| **Профиль в `aoclang.toml`** | `profile = "core"` | `profile = "no_std"` (`alloc = false \| true`) |
| **Рантайм** | `aoclang-rt-core` + `aoclang-rt-std` | Только `aoclang-rt-core` (+ `alloc` опционально) |
| **Ошибки и паники** | `Result<T, E>` + `?`; `RuntimePolicy::Panic` (`unwind`) | `Result<T, E>` + `?`; `RuntimePolicy::{TrapAbort, ReturnResult}` |
| **Замыкания** | `FnPtr`, `SyncFuncN` (`Arc + Send + Sync`), `CTrampoline` + `catch_unwind` | Только `FnPtr` / мономорфный `impl Fn` (без `Box` и `catch_unwind`) |
| **`Float` / `F32` / FPU** | Разрешено полностью | Запрещено (`fpu = "forbid"`), либо отдельный FPU-подкрейт через указательный `extern "C"` + `kernel_fpu_begin`; запрещено в `@isr` |
| **Переполнение и куча** | `overflow = "checked"`, zero-copy `&[u8]`/`Bytes` | `overflow = "wrapping"`, запрет скрытых аллокаций (`\|>>`, `[...]`, `Str`) |

---

## Домен 3: Десктопные приложения (Desktop Applications)

### 3.1 Целевая модель исполнения и конвейер сборки
- Нативные исполняемые файлы (`profile = "core"`) под: **macOS** (`aarch64-apple-darwin` + `x86_64-apple-darwin`, universal fat-бинарник через `lipo`), **Windows** (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`), **Linux** (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, Wayland + X11).
- `.aocbuild/Cargo.toml` подключает GUI-крейты (`winit`, `wgpu`, `iced`/`egui`/`slint`/`tauri`) или C++/C тулкиты (AppKit/Win32/Qt6 через `cxx`).
- Для Windows при `[targets.x86_64-pc-windows-msvc] subsystem = "windows"` корень `.aocbuild/src/main.rs` генерирует **`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`** (отсоединяя консоль в релизе и опционально оставляя её в `dev`), а `build.rs` компилирует `.rc`-ресурсы, иконку и манифест DPI (`winresource`).
- `aoclangc bundle` формирует пакеты ОС: **macOS** `<App>.app` + `Info.plist` (`NSHighResolutionCapable = true`) + `codesign --options runtime` + `.dmg` + нотаризация `notarytool`; **Windows** `.msi`/MSIX (`PerMonitorV2` + `signtool`); **Linux** `.AppImage`/Flatpak с `.desktop` и `rpath = $ORIGIN/lib`.

### 3.2 Подмножество языка, стандартная библиотека и ограничения рантайма
- Профиль `core` с `core::prelude` + `std::prelude` (`struct`, `enum`, `Result<T, E>` + `?`, `Bytes`, `u8..u64`, `i32`, `f32` для вершин/цветов `wgpu` и HiDPI, `LocalFuncN` и `SyncFuncN`).
- **Проблема Windows `#![windows_subsystem = "windows"]` и замена `show::print` / `rt::fail`**:
  - В текущей базе `show::print` (`show.rs:34-36`) жёстко пишет в `stdout`, а `rt::fail` (`rt.rs:24-27`) — в `stderr` + `exit(101)`. При `windows_subsystem = "windows"` у процесса **нет консоли** (`STD_OUTPUT_HANDLE`/`STD_ERROR_HANDLE` отсутствуют): вывод `print()` молча теряется, а `rt::fail` убивает окно с кодом `101` без единого сообщения пользователю.
  - **Решение (`RuntimeSink` + `RuntimePolicy::Panic`)**: в GUI-профиле (`runtime_sink = "desktop"`) `aoclang-rt-std` направляет `print()` в буфер `tracing` + ротируемый лог-файл (`dirs::data_local_dir()`) и `OutputDebugStringW` на Windows; а `std::panic::set_hook` при фатальной панике пишет крэш-лог и показывает нативный модальный диалог (`rfd` / `MessageBoxW` / `NSAlert` / GTK-диалог).

### 3.3 Управление памятью и модель конкурентности
- **Main-Thread UI Affinity**: macOS `AppKit`/`NSApplication`, `winit` и Win32 `HWND` требуют запуска `EventLoop` и мутации окон строго в главном потоке. Главный поток использует однопоточную модель (`&mut AppState` и `LocalFuncN` без атомарных затрат при 60–120 FPS).
- **Фоновые задачи**: тяжёлый I/O, индексация и SQLite выносятся в `std::thread::spawn`/`tokio` через **`SyncFuncN`** (`Arc<dyn Fn(...) + Send + Sync>`) + `own`/`Arc`-CoW, а результаты отправляются в UI по `mpsc`/`crossbeam_channel` с пробуждением цикла событий (`EventLoopProxy::send_event` / `QMetaObject::invokeMethod`).
- **Устранение паник реентерабельности `RefCell` в GUI-коллбэках (`rt::FuncN` → 4-уровневые замыкания)**:
  - В текущей базе `Func0..Func12` (`rt.rs:782-852`) используют `RefCell<Box<dyn CloneFnN + 'static>>` и вызов `self.0.borrow_mut().call(...)` (`rt.rs:825`). В реальном GUI вложенные события неизбежны (`on_click` вызывает `slider.set_value(0)` → тулкит синхронно вызывает `on_change` → общий диспетчер или перерисовка повторно входит в `borrow_mut()` → мгновенная **паника `BorrowMutError`**!).
  - **Решение**: (1) в Rust-интерфейсах, принимающих обобщённое `impl Fn` / `impl FnMut` (как `eframe::run_simple_native`), замыкание компилируется на **Уровне 1 (мономорфная Rust-лямбда)** без `Box` и `RefCell`, а хранимые/стирающие тип GUI-коллбэки (`on_click`, `on_paint`) используют **`LocalFuncN` на `Rc<dyn Fn(...)>` без `RefCell`**, допуская безопасные вложенные/рекурсивные входы; (2) мутация `AppState` идёт через однонаправленную очередь сообщений **Elm/MVU** (`pending.push(UiAction)` → `handle_action(mut self, action)`), исключая скрытое заимствование состояния внутри замыкания.

### 3.4 Границы FFI, ABI и интеграции с платформой
- **Rust GUI-стек**: `winit` + `wgpu` (`@repr(C)` + `@derive(rust::bytemuck::Pod, Zeroable)` для буферов вершин), `iced`, `egui`, `slint`, `tauri`.
- **Системные C/C++ тулкиты**:
  - Win32/COM через `rust::windows` или `extern "system" fn WndProc(...) -> LRESULT` с обязательным `catch_unwind` (защита стека/SEH);
  - macOS AppKit через `objc2` или Objective-C++ `cxx`-шим с `autoreleasepool` внутри цикла событий;
  - C++/Qt6 (`import cpp::qt6`) через `cxx`-бридж: неперемещаемые объекты (`QWidget`, `QApplication`) помечаются `pinned = true` (`UniquePtr`/`Pin<&mut QWidget>`), а сигналы/слоты подключаются через `CTrampoline` с отпиской по `QObject::destroyed`.
- **HiDPI и Accessibility**: разделение `LogicalSize<f32>` и `PhysicalSize<u32>` по `scale_factor` монитора; интеграция дерева доступности через `accesskit` (UIA, NSAccessibility, AT-SPI).

### 3.5 Безопасность, обработка ошибок и режимы отказов
- Прикладной UI-код пишется в 100% безопасном подмножестве; `unsafe:` локализуется в адаптерах `HWND`/`raw-window-handle`/Qt `Pin`.
- Сбои I/O и потери поверхности GPU (`wgpu::SurfaceError::Lost`) возвращаются через `Result<T, AppError>` + `?` в баннер/статус-бар.
- Точки входа `WndProc`, `CTrampoline` и фоновые потоки защищены `catch_unwind` с доставкой `UiEvent::WorkerPanicked(msg)` в главный поток.

### 3.6 Инструментарий, отладка и тестирование
- `aoclang run` (с опциональным `[codegen] backend = "cranelift"` в dev, откатом на LLVM для `wgpu`/release).
- Маппинг ошибок сложных дженериков `wgpu`/`iced` через `.aocmap`; отладка в `lldb` / `WinDbg` / `CodeLLDB` (`.pdb`/DWARF).
- Headless CI: 90% логики (`update(mut self, action)`) проверяется через `aoclang test` без окна; графические тесты — на программном растеризаторе `wgpu` (WARP / `lavapipe`), `egui_kittest` / `xvfb-run` и прогоне синтетических реентерабельных очередей событий.

### 3.7 Конкретный сквозной пример: кроссплатформенный анализатор логов (`eframe`/`egui` + worker thread + Windows subsystem)

**`aoclang.toml`**:
```toml
[package]
name = "trace_viewer"
version = "0.1.0"
lang_edition = "1"
profile = "core"
entry = "src/main.aoc"
panic = "unwind"

[codegen]
overflow = "checked"
backend = "cranelift" # в release автоматически используется llvm

[rust-dependencies]
eframe = { version = "0.29", default-features = false, features = ["wgpu", "default_fonts"] }
rfd = "0.15"

[targets.x86_64-pc-windows-msvc]
subsystem = "windows"
runtime_sink = "desktop" # лог-файл в %LOCALAPPDATA% + OutputDebugStringW + MessageBoxW

[targets.macos]
triple = ["aarch64-apple-darwin", "x86_64-apple-darwin"]
bundle_id = "dev.aoclang.traceviewer"
high_dpi = true
```

**`src/worker.aoc`**:
```aoclang
import rust::std::fs
import rust::std::thread
import rust::std::sync::mpsc.{Sender}

pub struct LogStats:
    pub total_lines: u64
    pub error_lines: u64
    pub preview: List<Str>

pub enum WorkerMsg:
    Loaded(Result<LogStats, Str>)

pub fn spawn_parse(path: Str, tx: own Sender<WorkerMsg>):
    // Замыкание не содержит RefCell и соответствует SyncFuncN (Send + Sync + 'static)
    thread::spawn(() =>:
        res = parse_file(path)
        let _ = tx.send(WorkerMsg::Loaded(res))
    )

fn parse_file(path: Str) -> Result<LogStats, Str>:
    text = fs::read_to_string(path).map_err((e) => e.to_string())?
    mut total: u64 = 0
    mut errs: u64 = 0
    mut preview: List<Str> = []
    for line in text.lines():
        total += 1
        if line.contains("ERROR"):
            errs += 1
            if len(preview) < 100:
                preview.push(line.to_string())
    return Ok(LogStats { total_lines: total, error_lines: errs, preview: preview })
```

**`src/main.aoc`**:
```aoclang
import ./worker.{LogStats, WorkerMsg, spawn_parse}
import rust::eframe
import rust::eframe::egui
import rust::rfd::FileDialog
import rust::std::sync::mpsc.{channel, Receiver, Sender}

enum UiAction:
    OpenFile
    Reload

struct ViewerApp:
    tx: Sender<WorkerMsg>
    rx: Receiver<WorkerMsg>
    current_path: Str?
    stats: LogStats?
    last_error: Str?
    loading: bool

impl ViewerApp:
    fn new() -> ViewerApp:
        (tx, rx) = channel()
        return ViewerApp { tx: tx, rx: rx, current_path: null, stats: null, last_error: null, loading: false }

    fn handle_action(mut self, action: UiAction, ctx: ref egui::Context):
        match action:
            case UiAction::OpenFile:
                picked = FileDialog::new().pick_file()
                if picked != null:
                    p = picked.to_string_lossy().to_string()
                    self.current_path = p
                    self.loading = true
                    self.last_error = null
                    spawn_parse(p, self.tx.clone())
                    ctx.request_repaint()
            case UiAction::Reload:
                if p = self.current_path:
                    self.loading = true
                    spawn_parse(p, self.tx.clone())
                    ctx.request_repaint()

    fn poll_worker(mut self):
        while true:
            match self.rx.try_recv():
                case Ok(WorkerMsg::Loaded(Ok(st))):
                    self.stats = st
                    self.loading = false
                case Ok(WorkerMsg::Loaded(Err(err))):
                    self.last_error = err
                    self.loading = false
                case Err(_):
                    break

fn main() -> Result<(), Str>:
    print("Инициализация TraceViewer") // В subsystem="windows" идёт в RuntimeSink (файл + DebugView)
    opts = eframe::NativeOptions::default()
    mut app = ViewerApp::new()
    res = eframe::run_simple_native("TraceViewer", opts, (ctx, _frame) =>:
        app.poll_worker()
        mut pending: List<UiAction> = []
        egui::CentralPanel::default().show(ctx, (ui) =>:
            ui.horizontal((ui) =>:
                if ui.button("Открыть лог...").clicked():
                    pending.push(UiAction::OpenFile)
                if app.current_path != null and ui.button("Обновить").clicked():
                    pending.push(UiAction::Reload)
            )
            if app.loading:
                ui.spinner()
            if err = app.last_error:
                ui.colored_label(egui::Color32::RED, err)
            // Сужение через Cond::Let (`if st = app.stats:`); для `if app.stats != null:` FlowState::nonnull (infer/mod.rs:40) расширяется на пути полей
            if st = app.stats:
                ui.label("Строк: " + str(st.total_lines) + ", ошибок: " + str(st.error_lines))
        )
        for act in pending:
            app.handle_action(act, ctx)
    )
    return res.map_err((e) => e.to_string())
```

### 3.8 Конкретные этапы внедрения (`Phase 0..5`)

| Фаза | Задачи для Домена 3 (Десктопные приложения) | Зависимости и затрагиваемые компоненты |
|---|---|---|
| **Phase 0** | Фиксация `CompileOptions`, инвентаризация `show::print` и реентерабельных рисков `RefCell` в `rt::FuncN`. | `aoclang-core/src/lib.rs`, `aoclang/src/{rt,show}.rs`. |
| **Phase 1** | Ввод `Profile::Core`, `fn main() -> Result<(), E>`, отвязка `std::prelude` от `aoc::prelude`. | `aoclang-core/{lexer,parser,infer,codegen}`. Зависит от Phase 0. |
| **Phase 2** | Номинальные `struct`/`enum`, `Result<T, E>` + `?`, `RuntimePolicy::Panic`, ввод `RuntimeSink` (отвязка от `stdout`), разделение замыканий на `FnPtr` + иммутабельный `LocalFuncN` (без `RefCell`) + `SyncFuncN`. | `aoclang/src/{rt,show}.rs`, `aoclang-core/src/{types,codegen}.rs`. Зависит от Phase 1. |
| **Phase 3** | Импорт Rust GUI-крейтов (`winit`/`eframe`/`iced`) через `aoclang-rustmeta`; `cxx`-мост для Qt/AppKit; `CTrampoline` + `catch_unwind` для Win32 `WndProc` и нативных коллбэков. | `aoclangc`, `aoclang-rustmeta`, `.aocbuild/build.rs`. Зависит от Phase 2. |
| **Phase 4 (4B)** | Генерация `#![windows_subsystem = "windows"]`, десктопный `RuntimeSink` (файл + `OutputDebugStringW` + нативный crash-диалог), упаковка `.app`/`.dmg`/`.msi`/`.AppImage` в `aoclang bundle`. | `aoclangc` packager, `aoclang-rt-std`. Зависит от Phase 3. |
| **Phase 5** | Сквозная отладка и диагностика GUI-типов/трейтов через `.aocmap` + `aoclang-lsp` в VS Code. | `aoclang-lsp`, `editors/vscode/`, `docs/`. Зависит от Phase 4. |

---

## Домен 4: Мобильные приложения (iOS и Android)

### 4.1 Целевая модель исполнения и конвейер сборки
- **iOS (строгий запрет JIT)**: политика Apple W^X и `codesign` запрещают динамическое выделение исполняемой памяти (`MAP_JIT` зарезервирован за WebKit). Весь продакшен-код `aoc-lang` компилируется **строго AOT**:
  - Цели: `aarch64-apple-ios` (устройства), `aarch64-apple-ios-sim` (Apple Silicon симулятор), `x86_64-apple-ios`.
  - Формат: **`staticlib` (`lib<pkg>.a`)** (минимизирует холодный старт `dyld` и размер пакета; `cdylib` только для App Extensions). `aoclangc bundle --target ios` объединяет `.a` и заголовки/Swift-обёртки (`module.modulemap`) через `xcodebuild -create-xcframework` в **`<Pkg>.xcframework`**.
- **Android**:
  - Цели: `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`.
  - Формат: **`cdylib` (`lib<pkg>.so`)**, загружаемый ART через `System.loadLibrary("<pkg>")` или `NativeActivity`/`GameActivity`.
  - **Критическое требование Android 15+ — 16 КБ выравнивание ELF-сегментов**: устройства ARM64 переходят на 16 KB страницы; `.so` с `p_align = 0x1000` (4 КБ) **отказываются загружаться** Bionic! `aoclangc` принудительно требует NDK r27+ (`llvm-lld`), пробрасывает `-C link-arg=-Wl,-z,max-page-size=16384` в `.aocbuild/.cargo/config.toml` и проверяет `Align = 0x4000` через `llvm-readelf -l`.
  - **Упаковка `libc++_shared.so` при C++ FFI**: во избежание конфликта ODR при нескольких `.so` с C++ в одном APK выбирается `CXXSTDLIB = c++_shared`, а `aoclangc` автоматически копирует `libc++_shared.so` для каждого ABI в `jniLibs/<abi>/`.

### 4.2 Подмножество языка, стандартная библиотека и ограничения рантайма
- Профиль `core` с `std` (без `Profile::Aoc` и без запрещённых мобильной песочницей вызовов вроде `Command::new("curl")`). Доступны размерные целые (`u8..u64`, `i32`, `f32`), `Bytes`, `struct`, `enum`, `Result<T, E>` + `?`, `SyncFuncN`.
- **32-битный `armv7-linux-androideabi`**: `usize` = 4 байта — индексация по `Int` (`i64`) обязана использовать `usize::try_from` (`.agents/skills/aoclang-dev/SKILL.md:25`) без тихого усечения старших 32 бит.
- **Системные логи вместо `stdout`/`stderr` (`RuntimeSink`)**: на мобильных устройствах `stdout`/`stderr` не видны пользователю; `aoclang-rt-std` подключает:
  - **Android**: прямая запись через **`__android_log_write`** (`android_logger`/`ndk-sys`) в **`adb logcat`** с тегом и уровнем;
  - **iOS**: **`os_log`** (`os_log_create`, C-шим над `<os/log.h>`) в Console.app / Xcode Organizer с поддержкой уровней приватности (`%{public}s` vs `%{private}s`).

### 4.3 Управление памятью и модель конкурентности
- **Сосуществование с ARC (Swift) и GC ART (JVM)**: нативные объекты живут в Rust-куче (`GlobalAlloc`). Во избежание неустранимых циклов удержания **ARC ↔ `Arc`** обратные ссылки из `aoc-lang` в Swift/Kotlin всегда слабые (`weak` в Swift-адаптере / явная отписка). Экспортированные ресурсы реализуют `deinit` (Swift) и `AutoCloseable`/`Cleaner` (Kotlin) с вызовом `..._free(ptr)` и защитой от double-free.
- **Предотвращение переполнения таблицы `LocalRef` в JNI**: таблица локальных ссылок ART ограничена (~512 слотов). Циклы JNI в сгенерированных адаптерах оборачиваются в `env.with_local_frame(capacity, ...)`, а сохраняемые слушатели/коллбэки промоутятся в `GlobalRef` (`env.new_global_ref`) и освобождаются в `Drop`.
- **Фоновые потоки и `JavaVM::attach_current_thread`**: потоки Rust (`pthread`) не зарегистрированы в ART, а `JNIEnv*` строго thread-local (чужой `JNIEnv*` даёт немедленный segfault!). При `JNI_OnLoad` сохраняются глобальный `OnceLock<jni::JavaVM>` и **`GlobalRef` на классы приложения** (поскольку поток, прикреплённый через `attach_current_thread()`, наследует системный boot `ClassLoader` и не видит пользовательские классы Kotlin/Java через `env.find_class(...)`!). Фоновые коллбэки `SyncFuncN` в Kotlin/Java вызывают **`vm.attach_current_thread()`** (либо `attach_current_thread_permanently()` на `on_thread_start`/`detach` на `on_thread_stop` в пуле `tokio`) и используют кэшированные `GlobalRef` классов.
- **Диспетчеризация в UI и lifecycle-хуки**: обновления UI отправляются через `DispatchQueue.main.async` / `AsyncStream` (iOS) и `Handler(Looper.getMainLooper()).post` / `MutableStateFlow` (Android). Хуки `applicationWillResignActive` / `onPause` / `onTrimMemory` сбрасывают WAL/кэши, защищая приложение от убийства iOS watchdog (`0x8badf00d`).

### 4.4 Границы FFI, ABI и интеграции с платформой
- **Мост iOS (`UniFFI` / `swift-bridge` / C ABI)**: по аннотации `@export(uniffi)` `aoclangc` генерирует Swift-модуль через `uniffi-bindgen` (`struct`/`enum` → Swift `Equatable`/`Hashable`/`Codable`, `Bytes` → `Data`, `Str` → UTF-8 `String`, `async fn` → Swift `async throws`). Для Metal/CoreAudio доступен чистый C ABI + `CTrampoline`.
- **Мост Android (`jni-rs` + `ndk` / `UniFFI` Kotlin)**: режим `bridge = "uniffi"` (единый слой через JNA) или `bridge = "jni"` (нулевой оверхед: генерация `pub extern "system" fn Java_<pkg>_<Class>_<method>(mut env: JNIEnv, ...)`, zero-copy `DirectByteBuffer` через `get_direct_buffer_address`, прямой доступ к ресурсам APK через `ndk::AAssetManager`).

### 4.5 Безопасность, обработка ошибок и режимы отказов
- Раскрутка Rust-паники через `extern "C"` (iOS) или `extern "system"` (JNI) — немедленный abort/UB. Все точки входа защищаются `std::panic::catch_unwind`.
- **Трансляция в Swift (`throws` / `NSError**`)**: `Result<T, DomainErr>` и перехваченные паники записываются в `ExternError` / `NSError**` (`UniFFI` маппит `enum` в Swift `Error`, паники — в `UnexpectedException`), преобразуясь в нативный Swift `throws`.
- **Трансляция в Android JNI (обязательный фиктивный возврат)**:
  - Вызов `env.throw_new(...)` **не прерывает** выполнение нативной функции, и вызов почти любых методов `JNIEnv` при взведённом исключении (`exception_check() == true`) является UB / сбоем CheckJNI.
  - Генератор JNI-обёрток обязан оборачивать тело в `catch_unwind`, при `Err`/`panic` вызывать `env.throw_new(...)` и **немедленно возвращать** `DefaultJniSentinel::zero()` (`0`, `false`, `JObject::null()`), после чего ART немедленно бросит исключение в Kotlin/Java.
- **Размер бинарника для App Store / Google Play**: релизный профиль с `opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `.aab` для разбивки по ABI (и `panic = "abort"` при отсутствии `catch_unwind` — экономия 15–25% `.eh_frame`).

### 4.6 Инструментарий, отладка и тестирование
- `aoclang check --target ios|android` (проверка веток `when target(...)` без запуска Xcode/Gradle), `aoclang build --target ios|android` (автонастройка NDK и `16 KB`), `aoclang doctor --android` (проверка `llvm-readelf -l`).
- Отладка: `.dSYM` (`split-debuginfo = "packed"`) + `lldb` + `os_log` на iOS; `ndk-stack`/`llvm-symbolizer` с нестрипнутыми `.so` из `.aocbuild/symbols/` + `adb logcat` на Android.
- Тестирование: бизнес-логика на хосте (`aoclang test`), интеграционные тесты на **iOS Simulator** (`xcrun simctl`) и **Android Emulator** (`connectedAndroidTest` JUnit на выброс `AocException`, отсутствие утечек `LocalRef` и `attach_current_thread`).

### 4.7 Конкретный сквозной пример: кроссплатформенное хранилище заметок (`iOS xcframework` + `Android JNI` + `C++ cxx`)

**`aoclang.toml`**:
```toml
[package]
name = "notes_core"
version = "0.2.0"
lang_edition = "1"
profile = "core"
lib = "src/lib.aoc"
panic = "unwind"

[codegen]
overflow = "checked"

[rust-dependencies]
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"

[cpp-dependencies]
fast_fts = { sources = ["native/fts_index.cc"], headers = ["native/fts_index.hpp"], bridge = "cxx" }

[targets.ios]
triple = ["aarch64-apple-ios", "aarch64-apple-ios-sim"]
crate-type = ["staticlib"]
bridge = "uniffi"
runtime_sink = "os_log"

[targets.android]
triple = ["aarch64-linux-android", "armv7-linux-androideabi", "x86_64-linux-android"]
crate-type = ["cdylib"]
bridge = "jni"
page_size_16kb = true     # -C link-arg=-Wl,-z,max-page-size=16384
bundle_cpp_shared = true  # копирует libc++_shared.so в jniLibs/<abi>/
runtime_sink = "logcat"
```

**`src/lib.aoc`**:
```aoclang
import cpp::fast_fts.{FtsEngine}
import rust::std::thread

@derive(rust::serde::Serialize, rust::serde::Deserialize)
pub struct Note:
    pub id: Str
    pub title: Str
    pub body: Str
    pub updated_at_ms: i64

pub enum VaultError:
    StorageIo(Str)
    InvalidUtf8
    FtsCorrupted(Str)

pub struct NotesVault:
    data_dir: Str
    fts: FtsEngine // UniquePtr-обёртка из cxx (pinned = true, !Clone)

impl NotesVault:
    @export(uniffi)
    pub fn open(data_dir: Str) -> Result<NotesVault, VaultError>:
        print("Открытие хранилища заметок:", data_dir) // os_log (iOS) / logcat (Android)
        fts = FtsEngine::open(data_dir + "/fts.idx")
            .map_err((e) => VaultError::FtsCorrupted(e.to_string()))?
        return Ok(NotesVault { data_dir: data_dir, fts: fts })

    @export(uniffi)
    pub fn index_note(mut self, note: Note) -> Result<(), VaultError>:
        self.fts.pin_mut().upsert(note.id, note.title + " " + note.body)
            .map_err((e) => VaultError::FtsCorrupted(e.to_string()))?
        return Ok(())

    pub fn sync_async(self, dir_copy: Str, on_done: SyncFunc1<Result<u32, VaultError>, ()>):
        thread::spawn(() =>:
            // На Android JNI-адаптер вызывает JavaVM::attach_current_thread()
            res = run_sync_batch(dir_copy)
            on_done(res)
        )

fn run_sync_batch(_dir: Str) -> Result<u32, VaultError>:
    return Ok(12u32)

when target(os = "android"):
    import rust::jni::JNIEnv
    import rust::jni::objects.{JClass, JString}
    import rust::jni::sys::jint
    import rust::std::sync::{Mutex, OnceLock}
    import rust::std::sync::atomic.{AtomicI32, Ordering}

    static VAULTS: OnceLock<Mutex<List<NotesVault?>>> = OnceLock::new()

    fn register_vault_handle(own vault: NotesVault) -> jint:
        store = VAULTS.get_or_init(() => Mutex::new([]))
        mut guard = store.lock().unwrap()
        id = guard.len() as jint
        guard.push(Some(vault))
        return id

    @no_mangle
    pub extern "system" fn Java_dev_aoclang_notes_NativeBridge_nativeOpen(
        mut env: JNIEnv,
        _cls: JClass,
        j_dir: JString,
    ) -> jint:
        // Генератор JNI-границы оборачивает вызов в catch_unwind и local_frame
        res = unsafe { env.get_string(j_dir) }
        match res:
            case Ok(s):
                dir_str = s.to_str().unwrap_or("")
                match NotesVault::open(dir_str.to_string()):
                    case Ok(vault):
                        return register_vault_handle(own vault)
                    case Err(_):
                        let _ = env.throw_new("dev/aoclang/notes/VaultException", "open failed")
                        return -1 // Обязательный немедленный sentinel-возврат
            case Err(_):
                let _ = env.throw_new("dev/aoclang/notes/VaultException", "invalid JNI string")
                return -1
```

### 4.8 Конкретные этапы внедрения (`Phase 0..5`)

| Фаза | Задачи для Домена 4 (Мобильные приложения: iOS & Android) | Зависимости и затронутые компоненты |
|---|---|---|
| **Phase 0** | Фиксация `CompileOptions` и правила `usize::try_from` для 32-битных целей (`armv7` / `wasm32`). | `aoclang-core/src/lib.rs`, `aoclang/src/rt.rs`. |
| **Phase 1** | Ввод `Profile::Core`, отвязка от `aoc::prelude` (`input.rs`/`curl`). | `aoclang-core/{lexer,parser,infer}.rs`. Зависит от Phase 0. |
| **Phase 2** | Размерные целые + `usize::try_from`, `RuntimePolicy::Panic`, плагинный `RuntimeSink`, `SyncFuncN` (`Arc + Send + Sync`) для фоновых потоков. | `aoclang/src/{rt,show}.rs`, `aoclang-core/src/{types,codegen}.rs`. Зависит от Phase 1. |
| **Phase 3** | `cxx` для C++ (`UniquePtr`/`Pin<&mut T>` + `try/catch`), `jni-rs` и `UniFFI`, обязательный `catch_unwind` на границах `extern "C"`/`"system"`. | `aoclangc`, `.aocbuild/build.rs`, `aoclang-core/src/codegen`. Зависит от Phase 2. |
| **Phase 4 (4C)** | Android: `-Wl,-z,max-page-size=16384` (16 KB ELF), автокопирование `libc++_shared.so`, `aoclang-rt-mobile` (`JavaVM::attach_current_thread` + `LocalRef` frame + `throw_new` + sentinel return), `logcat` sink. iOS: AOT `staticlib` → `xcframework`, `os_log` sink, UniFFI Swift `throws`/`async`. | `aoclang-rt-mobile`, `aoclangc` (`bundle --target ios\|android`). Зависит от Phase 3. |
| **Phase 5** | Кросс-проверка `when target(os = "ios" \| "android")` в `aoclang-lsp` и документация мобильного FFI. | `aoclang-lsp`, `docs/`. Зависит от Phase 4. |

---

## Домен 5: Бесшовный Full-Stack Веб (Backend + Frontend)

### 5.1 Целевая модель исполнения и конвейер сборки
Монорепозиторий с общим слоем `shared/*.aoc` (доменные модели, валидация, контракты RPC/WebSocket), компилируемым в два таргета:
1. **Бэкенд (`server`)**: нативный сервер (`x86_64-unknown-linux-musl`/`gnu`, `aarch64-*`) или edge-воркер (`wasm32-wasip2`), стек `tokio` + `axum` / `actix-web`, `sqlx`/`sea-orm`/`rustls`, раздача embedded-статики.
2. **Фронтенд (`frontend`)**: **`wasm32-unknown-unknown`** (`crate-type = ["cdylib"]`), стек `wasm-bindgen`, `web-sys`/`js-sys` (DOM, Fetch, WebSocket, WebGPU через `wgpu`), `wasm-bindgen-futures`, реактивный UI и `wasm-opt`. Поддерживается **SSR + Hydration** (сервер рендерит `ui/*.aoc` в HTML без `web-sys`, клиент гидратирует DOM).

**Принципиальное разграничение `aoclang-wasm` (песочница) vs Продакшен AOT `wasm32`**:

| Характеристика | Существующий `aoclang-wasm` (Playground / DevTools, Tier 1) | Продакшен AOT Web Frontend (`aoc-lang` → Rust → `wasm32`, Tier 2) |
|---|---|---|
| **Исполнение** | Дерево-интерпретатор `Evaluator` (`eval.rs`) над `ast::Program` и `Value` (`value.rs:388-404`) | Полная AOT-компиляция в машинный байткод WASM + `wasm-bindgen` |
| **Память и типы** | `Rc<String>`/`Rc<Vec<Value>>`, `SharedEnv = Rc<RefCell<HashMap<...>>>` | Статически типизированные плоские структуры Rust без `Value`-боксинга |
| **Лимиты и доступ** | Жёсткий бюджет `DEFAULT_MAX_STEPS = 5_000_000`, `MAX_CALL_DEPTH = 500`, `8 MiB` вывода; только VFS `.aoc` | Нативная скорость WASM, полный доступ к DOM, WebSocket, WebGPU и Rust-крейтам |

### 5.2 Подмножество языка, стандартная библиотека и ограничения рантайма
- **Гарантированное исключение серверных секретов из `.wasm` (Code-Splitting через `when target(...)`)**:
  - В отличие от пост-фактум DCE, компилятор `aoc-lang` **отсекает неактивные ветки `when target(feature = "server")` на уровне HIR и модульного графа** ещё до кодогенерации Rust! Серверные импорты (`sqlx`, `c::openssl`), строки подключения к БД и секреты физически не попадают ни в `.aocbuild-web/src/*.rs`, ни в `.aocbuild-web/Cargo.toml`.
  - Анализ эффектов в `infer` отслеживает taint `server_only`: вызов серверной функции из общего/клиентского кода без `when target(feature = "server")` отклоняется ошибкой `E_CROSS_BOUNDARY_LEAK`.
- **Ловушка `i64` vs JS `Number` ($2^{53}-1$) и `BigInt` (`JSON.stringify`)**:
  - В `aoc-lang` `Int` = `i64` (`codegen/mod.rs:280`). В JS это порождает 2 конфликта: (1) `wasm-bindgen` экспортирует `i64`/`u64` как **`BigInt`**, на котором падает `JSON.stringify(...)` с `TypeError: Do not know how to serialize a BigInt`; (2) преобразование `i64` в JS `Number` (`f64`) молча портит 64-битные ID/хэши $> 2^{53}-1$.
  - **Четырёхуровневое решение**: (1) для UI-индексов и счётчиков в общих типах рекомендуются `i32`/`u32`/`f64`; (2) для 64-битных ID/меток времени при `json_i64 = "string"` в `aoclang.toml` (или `@json_str`) кодогенератор навешивает `#[serde(with = "aoclang_rt::serde_i64_str")]` на поля `i64`/`u64` (управляет `serde_json` и `serde_wasm_bindgen`, а при прямом `#[wasm_bindgen]` экспорте структур/методов дополнительно генерируются `#[tsify(type = "string")]` или строковые обёртки, чтобы `.d.ts` и JS-значения точно совпадали); (3) при необходимости JSON-арифметики предоставляется тип `JsInt` (`i53`), возвращающий `Err(PrecisionLoss)` при выходе за $\pm(2^{53}-1)$; (4) для внутреннего `aoc-lang` ↔ `aoc-lang` трафика предпочтителен бинарный RPC (`postcard`/`cbor` поверх `Uint8Array`), передающий `i64`/`u64`/`Bytes` побитово без потерь.
- **32-битная индексация в WASM (`usize`)**: обязательный `usize::try_from` (`.agents/skills/aoclang-dev/SKILL.md:25`).

### 5.3 Управление памятью и модель конкурентности
- **Сервер (`axum`/`tokio`) против `!Send` `rt::FuncN`**: в `tokio` задачи `Future` мигрируют между потоками на каждом `.await`; старые `rt::FuncN` (`RefCell`, `rt.rs:805-807`) и `Rc` вызывают `rustc E0277`. На сервере компилятор выбирает **`SyncFuncN`** (`Arc<dyn Fn(...) + Send + Sync>`) и потокобезопасный `Arc`-CoW (`Arc::make_mut`) для `AppState`. Пересечение не-`Send` значения (`LocalFuncN`/`Rc`) через `.await` ловится в HIR до `rustc`.
- **Фронтенд (`wasm32-unknown-unknown`)**:
  - Однопоточный JS Event Loop без атомарных расходов: лёгкий **`LocalFuncN`** (`Rc<dyn Fn(...)>` без `RefCell` для иммутабельных захватов) и `Rc`-CoW.
  - `async fn` исполняется через `wasm_bindgen_futures::spawn_local`, связывая `Future` с JS `Promise` (`fetch`, `WebSocket`) без блокировки UI.
  - **Утечки `wasm-bindgen` `Closure`**: вместо `Closure::forget()` обёртка `EventListener` хранит `Closure` внутри RAII-структуры компонента и автоматически вызывает `removeEventListener` + освобождает `Closure` в `Drop` (привязано к `Scope`/`Owner` компонента).
  - **Линейная память WASM (`memory.grow`)**: память расширяется по 64 КиБ и не возвращается ОС до закрытия вкладки (риск OOM в мобильном Safari ~1–2 ГБ); используется стандартный `dlmalloc` и сброс крупных бинарных ответов (`Bytes`/WebGPU) в `js_sys::Uint8Array` / переиспользуемые пулы.

### 5.4 Границы FFI, ABI и интеграции с платформой
- **Типизированные общие RPC-контракты (`shared/api.aoc`)**: единые `@derive(Serialize, Deserialize)` DTO и декларации маршрутов (`@rpc(post = "/api/orders")`) порождают `axum::Router` на сервере и `fetch`-клиент `Future<Result<Resp, RpcError>>` на фронтенде — расхождение схем между клиентом и сервером невозможно на этапе компиляции.
- **Браузер и JS/TS**: доступ к `web_sys`, `localStorage`, `History API`, `WebGPU`; интеграция с npm/TypeScript через `extern "js"` / `#[wasm_bindgen(module = "...")]` и генерацию `.d.ts` (`tsify`).
- **Серверная часть**: полный доступ к `sqlx::PgPool`, `rustls`, `import c::...`, OpenTelemetry и graceful shutdown.

### 5.5 Безопасность, обработка ошибок и режимы отказов
- **Изоляция запросов на сервере**: `exit(101)` запрещён; ошибки возвращаются через `Result<T, ApiError>` (HTTP `400`/`404`/`422`/`500` без утечки деталей БД), а паники запроса изолируются через `tower_http::catch_panic::CatchPanicLayer`.
- **Паники на фронтенде (`wasm32`)**: при `panic = "abort"` паника переводит WASM-модуль в poisoned-состояние (`RuntimeError: unreachable`), поэтому все операции браузера используют `Result<T, UiError>` + `?`, а в `dev` подключается `console_error_panic_hook` + JS Error Boundary для мягкого перезапуска UI.
- **XSS и утечки**: текстовые узлы DOM экранируются по умолчанию (`textContent`, для сырого HTML требуется явный `unsafe_html(...)`); серверные секреты отрезаются в HIR.

### 5.6 Инструментарий, отладка и тестирование
- **Единый `aoclang dev --fullstack`**: параллельно пересобирает клиентский `wasm32` (HMR/LiveReload по WebSocket) и серверный бинарник (Cranelift в dev), раздавая `.wasm`/`.js` и `/api/*` на одном origin без проблем с CORS.
- **Отладка**: DWARF / source maps и `console_error_panic_hook` в Chrome DevTools, `tracing_wasm` в `console.log`, серверные ошибки через `.aocmap`.
- **Тестирование**: `aoclang test` прогоняет `shared/*.aoc` одновременно на нативном хосте (`SyncFuncN`) и в headless Chrome (`wasm-bindgen-test`, проверка `usize` 32-bit и `i64` JSON), плюс E2E-контракты через `tower::ServiceExt::oneshot`.

### 5.7 Конкретный сквозной пример: сервис трекинга задач (`axum` + `sqlx` + `wasm32` клиент + защита `i64`)

**`aoclang.toml`**:
```toml
[package]
name = "taskboard"
version = "0.1.0"
lang_edition = "1"
profile = "core"
panic = "unwind"

[features]
default = []
server = []
frontend = []

[codegen]
overflow = "checked"
json_i64 = "string" # i64/u64 в @derive(Serialize/Deserialize) кодируются строкой (безопасно для JS JSON.stringify)

[rust-dependencies]
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"

[targets.server]
entry = "src/server.aoc"
features = ["server"]
[targets.server.rust-dependencies]
axum = "0.7"
tokio = { version = "1.40", features = ["full"] }
sqlx = { version = "0.8", features = ["runtime-tokio", "postgres"] }
tower-http = { version = "0.6", features = ["catch-panic", "fs"] }

[targets.frontend]
entry = "src/client.aoc"
triple = "wasm32-unknown-unknown"
crate-type = ["cdylib"]
features = ["frontend"]
[targets.frontend.rust-dependencies]
wasm-bindgen = "0.2"
wasm-bindgen-futures = "0.4"
web-sys = { version = "0.3", features = ["Window", "Document", "Element", "HtmlInputElement", "Request", "Response"] }
serde-wasm-bindgen = "0.6"
```

**`src/shared/protocol.aoc`**:
```aoclang
@derive(rust::serde::Serialize, rust::serde::Deserialize)
pub struct CreateTaskReq:
    pub title: Str
    pub priority: u8 // u8 -> JS Number (без BigInt)

@derive(rust::serde::Serialize, rust::serde::Deserialize)
pub struct TaskDto:
    // В JSON сериализуется строкой благодаря json_i64 = "string" — без потери точности > 2^53-1 и без BigInt-краша
    pub id: i64
    pub title: Str
    pub priority: u8
    pub done: bool

pub fn validate_title(title: Str) -> Result<Str, Str>:
    trimmed = title.trim()
    if len(trimmed) < 3 or len(trimmed) > 120:
        return Err("Название задачи должно содержать от 3 до 120 символов")
    return Ok(trimmed.to_string())
```

**`src/server.aoc`**:
```aoclang
when target(feature = "server"):
    import ./shared/protocol.{CreateTaskReq, TaskDto, validate_title}
    import rust::axum.{Router, Json, routing::post, extract::State, http::StatusCode}
    import rust::sqlx::PgPool
    import rust::std::sync::Arc
    import rust::tower_http::catch_panic::CatchPanicLayer

    struct ServerState:
        db: PgPool
        app_secret: Str // Физически отрезано от .wasm на этапе HIR

    async fn create_task_handler(
        State(_state): State<Arc<ServerState>>,
        Json(req): Json<CreateTaskReq>,
    ) -> Result<(StatusCode, Json<TaskDto>), (StatusCode, Str)>:
        clean_title = validate_title(req.title).map_err((msg) => (StatusCode::BAD_REQUEST, msg))?
        new_id: i64 = 9007199254740993 // > 2^53 - 1
        dto = TaskDto { id: new_id, title: clean_title, priority: req.priority, done: false }
        return Ok((StatusCode::CREATED, Json(dto)))

    async fn main() -> Result<(), Str>:
        pool = PgPool::connect("postgres://localhost/tasks").await.map_err((e) => e.to_string())?
        state = Arc::new(ServerState { db: pool, app_secret: "server-only-hmac-key" })
        app = Router::new()
            .route("/api/tasks", post(create_task_handler))
            .layer(CatchPanicLayer::new())
            .with_state(state)
        listener = rust::tokio::net::TcpListener::bind("0.0.0.0:3000").await.map_err((e) => e.to_string())?
        rust::axum::serve(listener, app).await.map_err((e) => e.to_string())?
        return Ok(())
```

**`src/client.aoc`**:
```aoclang
when target(arch = "wasm32", feature = "frontend"):
    import ./shared/protocol.{CreateTaskReq, TaskDto, validate_title}
    import rust::wasm_bindgen::prelude::*
    import rust::wasm_bindgen_futures::{JsFuture, spawn_local}
    import rust::web_sys::{Request, RequestInit, Response}
    import rust::serde_json

    async fn fetch_post_json(url: Str, body: Str) -> Result<Str, Str>:
        mut opts = RequestInit::new()
        opts.set_method("POST")
        opts.set_body(&JsValue::from_str(body.as_str()))
        req = Request::new_with_str_and_init(url.as_str(), &opts)
            .map_err((e) => format!("{:?}", e))?
        window = rust::web_sys::window().ok_or("no window")?
        resp_val = JsFuture::from(window.fetch_with_request(&req)).await
            .map_err((e) => format!("{:?}", e))?
        resp: Response = resp_val.dyn_into().map_err((e) => format!("{:?}", e))?
        text_val = JsFuture::from(resp.text().map_err((e) => format!("{:?}", e))?).await
            .map_err((e) => format!("{:?}", e))?
        return text_val.as_string().ok_or("non-string response".to_string())

    pub async fn submit_task(title: Str, priority: u8) -> Result<TaskDto, Str>:
        clean = validate_title(title)?
        payload = serde_json::to_string(&CreateTaskReq { title: clean, priority: priority })
            .map_err((e) => e.to_string())?
        resp_text = fetch_post_json("/api/tasks", payload).await?
        dto: TaskDto = serde_json::from_str(&resp_text).map_err((e) => e.to_string())?
        return Ok(dto)

    @wasm_bindgen(start)
    pub fn start_ui():
        // Инициализация DOM-слушателей через RAII EventListener (без Closure::forget())
        print("TaskBoard WASM клиент запущен")
```

### 5.8 Конкретные этапы внедрения (`Phase 0..5`) и сравнение Доменов 3–5

| Фаза | Задачи для Домена 5 (Бесшовный Full-Stack Веб) | Зависимости и затрагиваемые компоненты |
|---|---|---|
| **Phase 0** | Фиксация `CompileOptions`, аудит `usize::try_from` для 32-битного `wasm32` и заморозка `golden_parity.rs`. | `aoclang-core/src/lib.rs`, `aoclang-wasm/src/*`. |
| **Phase 1** | Ввод `Profile::Core`, CLI `aoclangc` + `aoclang.toml` с секциями `[features]` и `[targets.<triple>]`. | `aoclang-core/{lexer,parser}.rs`, `aoclangc`. Зависит от Phase 0. |
| **Phase 2** | `struct`/`enum`/`Result`, `RuntimePolicy::Panic`, разделение замыканий на `LocalFuncN` (однопоточный WASM без `RefCell`) и `SyncFuncN` (`axum`/`tokio`). | `aoclang-core/{types,infer,codegen}.rs`, `aoclang/src/rt.rs`. Зависит от Phase 1. |
| **Phase 3** | `when target(...)`, импорт Rust-крейтов (`axum`, `tokio`, `serde`, `wasm-bindgen`, `web-sys`), `@derive(...)`, `async fn`/`await`, `Arc`-CoW. | `aoclang-rustmeta`, `aoclang-core/src/{ast,infer,codegen}`. Зависит от Phase 2. |
| **Phase 4 (4D)** | Отсечение серверных веток `when target` в HIR + taint `E_CROSS_BOUNDARY_LEAK`, `json_i64 = "string"`/`JsInt`/бинарный RPC, RAII-обёртки DOM `Closure`, `aoclang dev --fullstack` + `wasm-bindgen` + `wasm-opt`. | `aoclangc`, `aoclang-rt-std`, `aoclang-rt-web`. Зависит от Phase 3. |
| **Phase 5** | Чёткое разграничение и паритет Tier 1 `aoclang-wasm` vs Tier 2 AOT `wasm32`, обновление `docs/` и `IdeWorkbench.astro`. | `aoclang-wasm`, `docs/`, `aoclang-lsp`. Зависит от Phase 4. |

| Инвариант | Домен 3: Десктоп | Домен 4: Мобильные (iOS & Android) | Домен 5: Full-Stack Веб |
|---|---|---|---|
| **Артефакт сборки** | `.app`/`.dmg`, `.exe`/`.msi`, AppImage | iOS `staticlib`→`.xcframework`; Android `cdylib` `.so` (`16 KB` ELF) | Сервер ELF/`wasm32-wasip2`; Клиент `wasm32-unknown-unknown` `cdylib` |
| **Вывод `print()` и паники** | `RuntimeSink`: файл + `OutputDebugStringW` + диалог (`subsystem="windows"`) | `os_log` (iOS) / `logcat` (Android); `Result` → Swift `throws` / JNI `throw_new`+sentinel | Сервер `tracing` + `CatchPanicLayer`; Клиент `console_error_panic_hook` + Error Boundary |
| **Потоки и замыкания** | Главный поток `LocalFuncN` (без `RefCell` паник) + фоновые `SyncFuncN` + MVU | `SyncFuncN` + `JavaVM::attach_current_thread` (Android) + UI dispatch | Сервер `SyncFuncN` (`Send + Sync`); Клиент `LocalFuncN` + RAII `Closure` |
| **Критический крайний случай** | Реентерабельный `BorrowMutError` в GUI; консоль `windows_subsystem` | Запрет JIT на iOS; 16 KB ELF, `libc++_shared.so`, `LocalRef` overflow | Утечка секретов в `.wasm`; потеря `i64` $> 2^{53}-1$ / краш `JSON.stringify(BigInt)` |

---

# Часть IV. Оценка альтернатив, реестр рисков и поэтапная дорожная карта (R4)

## 4.1 Матрица оценки альтернатив компилятора и бэкенда

| Критерий | 1. Транспиляция MIR-like HIR → `.aocbuild/` + `rustc` *(Рекомендуемый основной)* | 2. Прямой бэкенд LLVM IR (`inkwell`) / Cranelift IR | 3. Транспиляция в C11/C23 → Clang/GCC | 4. Регистровая байткод-VM + FFI-заглушки |
|---|---|---|---|---|
| **Прямой доступ к Rust-крейтам (`import rust::...`)** | **Нативный (100%)**: прямой доступ к `tokio`, `serde`, `axum`, `winit`, `jni`, `wasm-bindgen`, дженерикам, трейтам и `async`. | **Критический провал**: Rust не имеет стабильного ABI (`#[repr(Rust)]`, мономорфизация); любой крейт требует ручных `extern "C"` обёрток. | **Критический провал**: невозможность напрямую вызывать Rust-дженерики/трейты/крейты. | **Провал**: требует предкомпилированных C-обёрток под каждую мономорфную инстанциацию крейта. |
| **Интеграция с C/C++ FFI** | **Отлично**: полная экосистема Cargo (`bindgen`, `cxx`, `cc`, `cmake`, `pkg-config`, экспорт `.h` из `.aocmeta`). | **Хорошо для C / Плохо для C++**: требует собственного парсера заголовков (`libclang`) и C++-моста. | **Идеально для C / Средне для C++**: прямое `#include`, но конфликты C-макросов и сложности с C++-шаблонами/исключениями в C11. | **Слабо**: маршалинг через `libffi` или заглушки, нет `Pin` и инлайновых заголовков. |
| **Скорость компиляции** | **Средне-хорошая (с мерами)**: по-модульные `.rs` (сохранение `mtime`), `.aocmeta`, `sccache`, `lld`/`mold` и `cranelift` в `dev`. | **Очень высокая (Cranelift) / Средняя (LLVM)**: нет шага `rustc`-парсинга и MIR. | **Высокая**: Clang `-O0` быстр, но падает на тяжёлых C++-заголовках. | **Мгновенная**: миллисекунды, идеально для REPL, но медленное исполнение без JIT. |
| **`no_std`, ядра ОС и драйверы** | **Отлично**: `#![no_std]`, `#![no_main]`, `volatile`, `#[repr(C, packed)]`, `kernel` / WDK / `embedded-hal`. | **Хорошо (LLVM) / Слабо (Cranelift)**: придётся заново поддерживать linker scripts, `compiler-builtins` и драйверные SDK. | **Отлично**: индустриальный стандарт, но без гарантий безопасности памяти и borrow-изоляции уровня Rust. | **Непригодно**: драйверы ядра, ISR и bare-metal прошивки не могут нести байткод-VM. |
| **Мобильные платформы (iOS no-JIT, Android)** | **Отлично**: AOT `staticlib`/`xcframework` на iOS; Android `cdylib` + `jni`/`ndk`, `uniffi`. | **Средне**: нет готовой интеграции с `uniffi`, `jni-rs` и Cargo-тулчейнами NDK/Xcode. | **Хорошо**: нативно для NDK/Xcode, но высокий риск ручных утечек памяти и UAF. | **Непригодно для iOS / Слабо для Android**: запрет JIT на iOS (W^X), просадка CPU в 10–50×. |
| **WASM размер и паритет (`aoclang-wasm`)** | **Отлично**: Tier 2 AOT `wasm32` + `wasm-bindgen` + `wasm-opt`, плюс сохранение Tier 1 `aoclang-wasm` для песочницы. | **Хорошо для AOT / Нет `wasm-bindgen`**: придётся клонировать всю связку с JS DOM/`serde`. | **Средне (Emscripten)**: тяжёлый рантайм и слабая интеграция с современным Rust/JS стеком. | **Плохо для продакшена**: тянуть VM внутрь `.wasm` даёт накладные расходы и замедление 20–50×. |
| **UX диагностик и трудоёмкость** | **Высокая (с `.aocmap`)**, **минимальная трудоёмкость**: развивает существующий `aoclang-core/src/{lexer,parser,infer,params,codegen}`. | **Экстремально высокая (10–20×)**: написание SSA-генератора, stdlib, DWARF/PDB и линковки с нуля. | **Высокая (4–6×)**: полная замена `codegen`, написание C-рантайма (дженерики, `BTreeMap`, замыкания, RAII); плохие диагностики `clang`. | **Не решает R2 и R3**: `eval.rs` остаётся отличным **Tier 1** для песочницы, но не для нативного/драйверного продакшена. |

**Вердикт**: выбирается **Вариант 1 (Транспиляция MIR-like HIR → `.aocbuild/` + `rustc`)**, с сохранением улучшенного AST-интерпретатора в `aoclang-wasm` как **Tier 1** песочницы в браузере и `devtools/`.

## 4.2 Матрица оценки моделей управления памятью и владения

| Критерий | 1. Чистый GC / Tracing Runtime | 2. Чистый аффинный Borrow Checker (как в Rust) | 3. Чистое глубокое клонирование (текущий `aoclang-core`) | 4. **Гибрид: `ParamMode` + `Rc`/`Arc` CoW + явные `own`/`ref`/`mut`/`Pin` + zero-alloc `no_std`** *(Рекомендуемый)* |
|---|---|---|---|---|
| **Эргономика (AoC + прикладной код)** | **Максимальная**: нет `&`, `'a`, `.clone()`. | **Низкая для целевой аудитории**: ломает простоту AoC, вынуждает бороться с `'a` и `E0499`/`E0502`. | **Высокая**: код чистый (`ring = COLORS` в `day02.rs`), без аннотаций. | **Высокая (100% сохранена)**: в 90% кода без шума; явные модификаторы только на `pub`/FFI/zero-copy границах. |
| **Стоимость копирования и задержки** | **Паузы STW / барьеры**; 2–3× расход RAM. | **Идеальная**: детерминированный `Drop`, ноль лишних копий. | **Плохая на больших данных**: $O(N)$ клонирования `Vec`/`BTreeMap`/`Grid`. | **Высокая**: $O(1)$ CoW (`Rc::make_mut`/`Arc::make_mut`) для значений + `&[u8]`/`ParamMode::Read` + `own` без копий. |
| **Многопоточность (`Send + Sync`)** | Нужен concurrent GC. | **Идеальная**. | Ломается об `!Send` `rt::FuncN` (`RefCell`). | **Полная**: `LocalFuncN`/`Rc` в single-thread (`aoc`/`wasm32`) и `SyncFuncN`/`Arc` в потоках/`tokio`/`axum`. |
| **Пригодность для `no_std` и FFI `Pin`** | **Непригодно**: несовместимо с ISR, ядром и C++ RAII. | **Идеальная**. | **Опасно**: скрытые кучи и побитовое копирование ломают `!Unpin` C++ объекты. | **Полная**: при `alloc = false` куча и CoW отключаются статически; `Opaque`/`!Unpin` работают строго через `Pin`/`UniquePtr`/`own`. |
| **Обратная совместимость с `src/2026`** | Ломает `ring = COLORS` (создаёт алиас вместо копии). | Ломает 100% программ. | 100% совместимо. | **100% совместимо**: сохраняет value-изоляцию через CoW и `ParamMode`. |

## 4.3 Матрица оценки стратегий интероперабельности с C и C++

| Стратегия | Поддержка C ABI | Поддержка C++ (RAII, шаблоны, `std::exception`) | Совместимость с `no_std` / ядром | Инфраструктура `.aocbuild/build.rs` | Место в архитектуре `aoc-lang` |
|---|---|---|---|---|---|
| **1. `bindgen` (C) + `cxx` (C++) + экспорт `.h` из `.aocmeta`** *(Рекомендуемая)* | **Отличная**: `#[repr(C)]`, `union`, bitfields, `ctypes_prefix("core::ffi")`. | **Высокая**: безопасный `#[cxx::bridge]`, `UniquePtr`/`Pin`, автоматический `try/catch → Result<T, cxx::Exception>`. | **Полная для C (`--use-core`)**; `cxx` в userspace не мешает `no_std`-драйверам на C. | Стандартизованные `bindgen::Builder`, `cxx_build::bridge`, `cc::Build`, `pkg_config`, `cmake`. | **Основной путь**: `import c::...` → `bindgen`; `import cpp::...` → `cxx` с явной инстанциацией шаблонов. |
| **2. `autocxx` (`bindgen` + `cxx`)** | Покрывается `bindgen`. | Автоматическая, но **хрупкая** на сложном Boost/STL/Windows SDK. | Не подходит для `no_std`. | Тяжёлая (`libclang` в окружении, медленный парсинг STL). | **Opt-in (`bridge = "autocxx"`)** для плоских C++ API. |
| **3. Ручные `extern "C"` шимы** | Полная (ручная). | Только через ручной `try/catch` на каждый метод. | **Идеальная**: ноль зависимостей, минимальный код. | Простой `cc::Build`. | **Обязательный fallback для `no_std`/RTOS/ядра** и вариадиков/сложных перегрузок. |
| **4. SWIG или собственный C++ парсер в `aoclang-core`** | Потребует переписывания препроцессора и ABI. | Экстремальная сложность (C++20, шаблоны, Itanium/MSVC mangling). | Неприменимо. | Огромная зависимость (`clang-sys` внутри ядра компилятора). | **Отвергнуто**: нарушает минимальность `aoclang-core`. |

## 4.4 Комплексный реестр рисков (`R-01`..`R-14`)

| ID | Риск и первопричина в кодовой базе | Вероятность | Влияние | Ранний индикатор | Конкретная мера снижения (Mitigation) | Запасной план (Fallback) |
|---|---|---|---|---|---|---|
| **R-01** | **Утечка ошибок Rust Borrow Checker (`E0499`, `E0502`, `E0597`, `'a`)**: при вводе структур/срезов ошибки начнут падать в `rustc`, а не в `aoclang-core/src/infer/`. | Высокая | Критическое | Доля ошибок на этапе `rustc` >5% в тестах вместо `diag.rs`. | (1) `Rc`/`Arc` CoW по умолчанию; (2) проверка алиасинга и `ScopedBorrow` в `params.rs`/HIR до `rustc`; (3) JSON-транслятор `rustc` через `.aocmap`. | Автоматическая вставка локальных материализаций (`materialize_except`, `codegen/mod.rs:753-778`) в безопасном профиле с предупреждением. |
| **R-02** | **Взрыв времени компиляции `rustc`**: монолитный proc-macro и тяжёлая мономорфизация (`BTreeMap`, `serde`, `tokio`). | Высокая | Высокое | Пересборка при правке одной строки >5–8 сек локально. | (1) По-модульные `.aocbuild/src/*.rs` с сохранением `mtime` + `.aocmeta`; (2) предкомпилированные `aoclang-rt-*`; (3) `backend = "cranelift"` в `dev`, `lld`/`mold`, `sccache`. | Разделение крупных пакетов на под-крейты workspace в `.aocbuild/` для параллельной работы LLVM CGUs. |
| **R-03** | **Регрессия обратной совместимости AoC-решений (`tests/cases/*`, `examples/`, `presets.json`, внешний `../src/2026`)**: поломка секций, ключевых слов, `X`/`Y`/`Z`/`it`, `-1` в `Flex::IntLit`, переполнения в `release`, `idiv`, `AocCommon` или `exit(101)`. | Средняя | Критическое | Сбой хотя бы одного теста в `tests/cases/*`, `examples/`, `presets.json` (CI) или локального прогона `../src/2026`. | (1) Неприкосновенный `Profile::Aoc` в `aoc!` с `RuntimePolicy::Exit101` и `overflow = "cargo-default"` (`SPEC.md:643-644`); (2) отсутствие новых жёстких ключевых слов внутри секций AoC + контекстные `common`/`part1`/`part2`/`X`/`Y`/`Z`/`it` и неключевой `target`; (3) `Flex::IntLit { neg, mag }` с дефолтом `i64`; (4) герметичный CI-прогон всех синтетических эталонов + локальный прогон `../src/2026`. | Фиксация `lang_edition = "1"` + `Profile::Aoc` внутри `compile_with_options`. |
| **R-04** | **Расхождение `aoclang-wasm` и нативного компилятора (`golden_parity.rs`)**: новые типы, `import`, 32-битный `usize` на `wasm32`. | Высокая | Высокое | Сбой `golden_parity.rs`, ошибки индексации $\ge 2^{32}$. | (1) Строгий `usize::try_from` (`SKILL.md:25`); (2) расширение `golden_parity.rs` на каждую фичу ядра; (3) матрица Tier 1–3. | Строгий отказ `E_WASM_NATIVE_FFI` (Tier 3) вместо неполной эмуляции FFI в браузере. |
| **R-05** | **Ловушки C++ ABI (`std::exception` не ловится `catch_unwind`, конфликт `/MD` vs `/MT` и `libstdc++` vs `libc++`)**. | Высокая | Высокое | Ошибки линковки `LNK2038`, `undefined symbol: std::__1::...`, `abort` при исключении из C++. | (1) Обязательный `cxx` (`try/catch` в C++) для C++; (2) фиксация `crt` (Windows) и `CXXSTDLIB` (Unix) в `.aocbuild/build.rs`; (3) запрет сырых `std::*` через `extern "C"`. | Ручные `extern "C"` шимы с локальным `try/catch` и статической линковкой C++ внутрь изолированного `.so`/`.dll`. |
| **R-06** | **Скрытые аллокации, паники и утечка FPU в `no_std`/драйверах и ISR** + unaligned UB в `packed` (`E0793`). | Средняя | Критическое | Появление `alloc::alloc` или `core::panicking::panic` в бинарнике (`nm`), kernel panic / `#NM`, `E0793`. | (1) `Profile::NoStd { alloc: false, fpu: "forbid" }` + `DriverVerifier` в HIR; (2) `RuntimePolicy::{TrapAbort, ReturnResult}` + link-test без паник; (3) `addr_of!`/`read_unaligned` для `packed`. | Переключение на bounded `heapless`-буферы с фиксированной ёмкостью. |
| **R-07** | **Отказы мобильных сборок (iOS & Android)**: iOS запрет JIT/размер; Android 15+ 16 КБ ELF, потеря `libc++_shared.so`, забытый `attach_current_thread` в JNI. | Средняя | Высокое | `llvm-readelf -l` `Align < 16384`, краш `JNI DETECTED ERROR IN APPLICATION`, отказ App Store. | (1) AOT `staticlib`/`xcframework` (`strip`, `opt-level = "z"`) на iOS; (2) `-Wl,-z,max-page-size=16384` и автоупаковка `libc++_shared.so` на Android; (3) `with_local_frame`, `attach_current_thread` и sentinel return при `throw_new`. | Использование C-совместимого `uniffi`/`cbindgen` слоя с минимальным ABI вместо прямой генерации сложных JNI-мостов. |
| **R-08** | **Потеря точности `i64` vs JS `Number`/`BigInt` и утечка серверных секретов в `.wasm` (Full-Stack Web)**. | Высокая | Высокое | Искажение ID $> 2^{53}-1$, `TypeError` в `JSON.stringify`, утечка ключей БД/символов `sqlx` в клиентский бандл. | (1) HIR-отсечение веток `when target(...)` до кодогенерации + taint `E_CROSS_BOUNDARY_LEAK`; (2) `json_i64 = "string"` / `JsInt` (`i53`) / бинарный RPC; (3) раздельные `.aocbuild/server` и `.aocbuild/client`. | Полный переход на бинарный RPC (`postcard` поверх `Uint8Array`) между сервером и клиентом. |
| **R-09** | **Рассинхронизация `devtools/`, `docs/`, `editors/vscode/` и 4 подсветчиков**: поломка `.mdx` сниппетов и `presets.json`. | Высокая | Среднее | Падение `docs_mdx_code_blocks_and_try_in_playground_compile` (`integration.rs:659`) или расхождение `short_type`. | (1) Phase-gate на синхронное обновление всех 4 подсветчиков (`SKILL.md:29-33`) и прохождение `integration.rs`; (2) `devtools/` фиксирован в `Profile::Aoc`. | Автогенерация таблиц ключевых слов/типов для 4 подсветчиков из единого JSON-манифеста в `aoclang-core`. |
| **R-10** | **Деградация IDE UX в `in_rust_analyzer()`**: `Span::source_text()` возвращает `None` (`aoclang-macros/src/lib.rs:37-43`), скрывая ошибки `import`. | Высокая | Среднее | Отсутствие подсказок и диагностики `import` до ручного `cargo build`. | (1) На Phase 1–4: `cargo check` (on-save) + `aoclang check`, заглушки `pub mod` для `module!`; (2) на Phase 5: выделенный `aoclang-lsp`, читающий `.aoc` и `.rs` с диска. | Интегрированная задача VS Code `problemMatcher` поверх JSON-вывода `aoclang watch`/`check` до готовности LSP. |
| **R-11** | **Пропуски инкрементальной пересборки `aoc!` на stable Rust** при изменении импортированного `./shared.aoc`. | Средняя | Высокое | Повторный `cargo run --bin day01` использует устаревший бинарник после правки `shared.aoc`. | Генерация переносимого стабильного маркера `const _: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/..."));` в `aoclang-macros` для всех транзитивных `.aoc`-импортов (без машинно-зависимых абсолютных путей). | Однострочный `build.rs` с `cargo:rerun-if-changed` для экзотических графов за пределами относительных путей. |
| **R-12** | **Реентерабельная паника `RefCell::borrow_mut()` и конфликт `!Send`/`'static` в `rt::FuncN` (`rt.rs:782-852`)**. | Высокая | Критическое | Runtime panic `BorrowMutError` в десктопном GUI; `rustc E0277` в `tokio`/`axum`. | Полное удаление `RefCell` в `Profile::Core`/`NoStd` (4-уровневая модель `FnPtr`, `LocalFuncN` на `Rc<dyn Fn>`, `SyncFuncN`, `CTrampoline`) и для читающих хранимых замыканий в `Profile::Aoc` (как `is_forest` в `day03.rs`). **Остаточный риск**: узкий legacy-случай хранимого замыкания в `Profile::Aoc`, мутирующего `AocCommon` (`ctx_mut`), сохраняет `Rc<RefCell<...>>`, но вызывает `try_borrow_mut()` с диагностикой строки `aoc-lang` вместо сырой паники Rust. | Принудительная очередь сообщений (command/event channel) для мутирующих GUI-обработчиков; запрет рекурсивного вызова мутирующей хранимой лямбды в `Profile::Aoc`. |
| **R-13** | **Конфликт аллокаторов (`malloc` vs `GlobalAlloc`) и висячий `user_data` в C-коллбэках**. | Средняя | Критическое | `SIGSEGV`/`STATUS_HEAP_CORRUPTION` на границах FFI (особенно на Windows или с `jemalloc`). | (1) Разделение `CAllocated<T>` и `RustBoxed<T>`; (2) генерация парных `__drop_trampoline` / `CallbackGuard` для регистрируемых коллбэков. | Передача срезов `(ptr, len)` с копированием на границе вместо передачи владения сырыми аллоцированными буферами. |
| **R-14** | **Недоступность `cargo rustdoc --output-format json` на stable Rust для `rustmeta`**. | Высокая | Среднее | Сбой `aoclang build` на стабильном тулчейне при `import rust::...`. | Двухуровневый экстрактор в `aoclang-rustmeta`: (1) `syn` + `cargo check --message-format=json` (100% stable Rust); (2) кэшируемый `rustdoc-json` при наличии nightly. | Ручные/полуавтоматические блоки `extern rust` для редких макро-сгенерированных API. |

---

## 4.5 Структурированная поэтапная дорожная карта (`Phase 0`..`Phase 5`)

```text
Phase 0: Baseline & Stabilization
   │  (Закрытие открытых дефектов ревью Н-01/Н-02/Н-11..14/Н-19,
   │   CompileOptions, golden_parity, usize::try_from, герметичный CI-контур)
   ▼
Phase 1: Core/AoC Decoupling & `import` in AoC
   │  (Profile::{Core, NoStd, Aoc}, профильные keywords без поломки AoC, разделение 146 BUILTINS,
   │   program!/module!/tests!, локальный `import` + переносимый include_bytes!, aoclangc + aoclang.toml)
   ▼
Phase 2: Nominal Types, Sized Ints, `Result`, Modular Inference & `no_std`/`alloc` Split
   │  (struct/enum/pub, i8..u128/isize/usize/f32/Bytes, Result+?, .aocmeta,
   │   aoclang-rt-{core,alloc,std,aoc}, RuntimePolicy, 4-уровневые замыкания)
   ▼
Phase 3: Rust Crate & C/C++ FFI Bridge
   │  (unsafe, extern "C"/"C-unwind", when target(...), Ptr/NonNull/packed,
   │   aoclang-rustmeta + import rust::..., bindgen + cxx + .h, CTrampoline, .aocmap)
   ▼
Phase 4: Domain Profiles (вертикальные срезы: 4A-sys → 4B Desktop / 4D Web → 4A-drv no_std / 4C Mobile)
   │  (CLI/async-сервисы, GUI non-reentrant + RuntimeSink, server/wasm32 code-split,
   │   no_std/zero-alloc/FPU-forbid/MMIO/ISR, iOS staticlib/xcframework & Android 16KB ELF/JNI)
   ▼
Phase 5: Tooling, LSP, `aoclang-wasm` & Docs Parity
      (aoclang-lsp, VFS в aoclang-wasm + Tier 1..3, devtools/ AoC+import + e2e,
       4 подсветчика + *.aoc, содержательная переработка docs/ + presets.json)
```

### Phase 0: Базовая стабилизация, закрытие дефектов ревью и фиксация регрессионного контура (Baseline & Stabilization)
- **Цели и затрагиваемые файлы**: устранение открытых дефектов из `review/2026-12-06_FINAL.md` и `review/2026-12-06_RECHECK_FINDINGS.md`, укрепление тестового стенда и CI-паритета, подготовка границ `aoclang-core/src/{lib,diag,types}.rs`, `aoclang-macros/src/lib.rs`, `aoclang/src/{comb,geom,grid,rt,seq,text}.rs`, `aoclang-wasm/src/{eval,geom,stdlib,value}.rs`, `aoclang-wasm/tests/golden_parity.rs`, `devtools/`, `.github/workflows/docs.yml` без изменения публичного поведения языка.
- **Задачи**:
  0. **Входной барьер стабилизации по открытым находкам код-ревью (`review/2026-12-06_RECHECK_FINDINGS.md`)** *(закрывается до начала архитектурного ветвления Phase 1)*:
     - **Дефекты P2**: `Н-01` (в `devtools/src/adapters/wasmWorkerRunner.ts` таймаут `LINT`/`CHECK` отклоняет только свой запрос и не завершает воркер с активным `RUN_SUITE`) и `Н-02` / остаток `Б10` (проверка `try_check_alloc` и передача `line` в нативном `aoclang/src/comb.rs::all_pairs` и `aoclang-core/src/codegen/data.rs` для паритета с WASM);
     - **Паритет натив ↔ WASM и спецификация**: согласование текстов и порядка проверки лимита памяти до `usize::try_from` на 32-битном `wasm32` (`Н-03`, `Н-04`, `Н-05`), фиксация и тестирование поперечного допуска дробной геометрии (`Н-06`), проверка холодного старта глубокой рекурсии в браузерном воркере (`Б14`), актуальность формулировки стека WASM/ОС (`Н-18` в `SPEC.md:647` и `docs/src/content/docs/reference/errors.mdx:120`);
     - **Укрепление тестового стенда (`aoclang-core/tests/support/mod.rs`)**: принудительный `env_remove` для `AOC_INPUT`/`AOC_PART`/`AOC_SESSION` (`Н-11`), таймауты сборки/запуска (`Н-12`), межпроцессная изоляция временного Cargo-проекта для `cargo nextest` (`Н-13`), очистка `inputs/` (`Н-14`) и усиление регрессионных тестов (`Н-08`–`Н-10`, `Н-15`–`Н-17`);
     - **CI, редакторы и Studio**: расширение паритет-гейта `.github/workflows/docs.yml` (`Н-19` — проверка свежести `aoclang_wasm.js`/`.wasm` при пересборке из `aoclang-wasm`, а не только `.d.ts`, + предупреждение в `docs/scripts/ensure-wasm.mjs` по `Н-23`), подсветка «голого» `fn` (`Н-22`), поднятие версии и проверка Python ≥ 3.10 в `editors/vscode` (`Н-20`, `Н-21`), закрытие P3-дефектов Studio (`Н-24`–`Н-34`) и регламент прогона сквозных тестов `npm --prefix devtools run test:e2e`.
  1. Инкапсуляция `CompileOptions` и `compile_with_options(name, source, opts)` в `aoclang-core/src/lib.rs` (при сохранении `compile` как обёртки с `Profile::Aoc`).
  2. Аудит и фиксация `usize::try_from(...)` вместо `as usize` на 32-битных целях (`aoclang` и `aoclang-wasm`).
  3. Заморозка **герметичного CI-контура**: добавление обезличенных синтетических тестов в `aoclang-core/tests/cases/` с маленькими фикстурами `AOC_INPUT`, покрывающих все паттерны `day01..day05` (без личных данных AoC), проверка всех 9 бинарников `examples/` и введение `RuntimeErrorKind` в `diag.rs`/`rt.rs`.
- **Ключевое решение 0.1**: введение лёгкого слоя **MIR-like HIR** между `infer`/`params` и `codegen` для постепенного отделения семантического lowering от текстовой эмиссии Rust и сбора `.aocmap`.
- **Ворота выхода (Exit Gates)**:
  - **Герметичный CI (обязательный)**: `cargo test --offline --workspace` (включая синтетические фикстуры паттернов AoC и укреплённый стенд `Н-11`..`Н-14`), `cargo check --offline --bins -p examples`, `cargo test --offline --manifest-path aoclang-wasm/Cargo.toml` (`golden_parity.rs` + `integration.rs`), усиленный WASM-гейт `Н-19`, `devtools` (`typecheck && test && build`, плюс локальный/выделенный прогон `test:e2e`) и `docs` (`check && build:pages`).
  - **Локальная приёмка разработчика (опционально, вне CI при наличии `../src/2026` и личных входов)**: сборка и сравнение вывода `../src/2026/src/bin/day01.rs`..`day05.rs`.
- **Активные риски**: `R-03`, `R-04`.

### Phase 1: Отделение ядра от AoC-контекста и `import` внутри AoC
- **Цели и затрагиваемые файлы**: `aoclang-core/src/{lexer,parser,ast,types,params,lib}.rs`, `infer/mod.rs`, `codegen/mod.rs`; `aoclang-macros/src/lib.rs`; `aoclang/src/{lib,rt,input,show}.rs`; новый крейт `aoclangc`; минимальная синхронизация 4 подсветчиков.
- **Задачи**:
  1. Контекстуализация `common`/`part1`/`part2`/`X`/`Y`/`Z`/`it`; ввод профильных ключевых слов `Profile::Core`/`NoStd` (`import`, `pub`, `struct`, `enum`, `impl`, `unsafe`, `extern`, `when`, `type`, `as`, `let`, `mut`, `async`, `await`, `test`) **без добавления новых жёстких ключевых слов внутри секций `Profile::Aoc`** (контекстный `import` в прологе до секций; `target`/`own`/`ref`/`cfg` — не ключевые слова ни в одном профиле); полное разбиение всех 146 записей `BUILTINS` ($22 + 33 + 91$) на `core::prelude`, `std::prelude`, `aoc::prelude`; поддержка `Profile::{Core, NoStd, Aoc}` в парсере.
  2. Реализация 4 макросов в `aoclang-macros`: `aoc!`, `program!`, `module!`, `tests!` (с корректным `emit_errors` и `in_rust_analyzer()`).
  3. Локальный `import ./mod` (с детекцией циклов Тарьяна/DFS), жёсткая изоляция `AocCommon` (без скрытого `__ctx` в импортированных модулях, с учётом `record_indirect_common_mutations`) и переносимое отслеживание зависимостей через `include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/..."))`.
  4. Выпуск CLI `aoclangc` (`init`/`build`/`run`/`test`/`check`), чтение `aoclang.toml` (`lang_edition = "1"`) и генерация `.aocbuild/{Cargo.toml, build.rs, src/*.rs}` (`edition = "2024"`).
- **Ключевое решение 1.1**: в Phase 1 до полного внедрения аннотаций типов локальный `import ./helper` в одном пакете временно мономорфизируется через объединение AST, а с Phase 2 переходит на строгие контракты `.aocmeta` на границе `pub`.
- **Ворота выхода**:
  - **Герметичный CI**: 0 регрессий в `tests/cases/*` (включая `target` в `pipelines.rs:322`), `examples/`, `presets.json` (`algo-cycles`) и `.mdx` (`combinatorics.mdx`); тесты `Profile::Core` (с переменными `common`/`part1`/`X`/`Y`/`Z`/`input`/`target`), инкрементальной пересборки `aoc!` при правке `shared.aoc` без абсолютных путей в `AOCLANG_DUMP`, ошибки цикла импортов, запрета чтения чужого `common` и совместной сборки `program!`+`module!`+`tests!` без коллизии `fn main()`; синхронизация 4 подсветчиков.
  - **Локальная приёмка (вне CI)**: сборка и прогон `../src/2026`.
- **Зависимости и риски**: от Phase 0; `R-03`, `R-09`, `R-10`, `R-11`.

### Phase 2: Номинальные типы, размерные целые, `Result`, модульный вывод и разделение `no_std`/`alloc`
- **Цели и затрагиваемые файлы**: `aoclang-core/src/{lexer,parser,ast,types,params,diag}.rs`, `infer/*`, `codegen/*`; разделение `aoclang` на `aoclang-rt-{core,alloc,std}` + `aoclang-aoc` (под фасадом `aoclang`); `aoclang-wasm/src/{value,eval,lib}.rs` + `golden_parity.rs`; 4 подсветчика + `devtools/src/editor/typeResolver.ts`.
- **Задачи**:
  1. Расширение `Type` (`i8..u128`, `isize`, `usize`, `f32`, `Bytes`, `Slice`, `StrSlice`, `Struct`, `Enum`, `impl`, `Result<T, E>` + `?`), обновление `occurs`/`unify_concrete`/`freshen_shape`/`contains_func`.
  2. Реализация `Flex::IntLit { neg, mag }` (`u8 = -1` запрещён, `u128::MAX` и `i128::MIN` поддерживаются), сохранение `Int` (`i64`) с Pythonic `idiv`/`imod`, `.div_trunc()`/`.rem_trunc()`, и профильных политик переполнения (`overflow = "checked"` в dev и release для `Profile::Core`, `"cargo-default"` с сохранением `SPEC.md:643-644` для `Profile::Aoc`, `"wrapping"` для `Profile::NoStd`), а также разведение `max_single_alloc_bytes` и `wasm_max_total_alloc_bytes`.
  3. Модульный вывод типов и формат `.aocmeta`: обязательные явные сигнатуры и `mut`/`own` на `pub fn`/`pub struct`/`pub enum`, полиморфные `pub fn<T: ...>`, сохранение 3-проходного HM внутри модулей.
  4. Физическое выделение `aoclang-rt-core` (`#![no_std]`) и `aoclang-rt-alloc`; замена `rt::fail -> exit(101)` на `RuntimePolicy::{Exit101, Panic, TrapAbort, ReturnResult}`, ввод `RuntimeSink` и замена `rt::FuncN` на 4-уровневую модель (`FnPtr`, `LocalFuncN` на `Rc<dyn Fn>` без `RefCell` включая читающие `'static` лямбды в `AocCommon`, `SyncFuncN` на `Arc`/`Arc<Mutex>`, `Rc`/`Arc` CoW; `try_borrow_mut()` для остаточного `ctx_mut` в `Profile::Aoc`).
- **Ключевые решения**: `pub fn<T: Trait>` транслируется 1:1 в Rust-дженерики как основной путь; `aoclang` сохраняется как фасад с дефолтной фичей `aoc` для `../src/2026`.
- **Ворота выхода**: **Герметичный CI** — `workspace` + `examples/` + `golden_parity.rs` pass; `cargo check --no-default-features --target thumbv7em-none-eabihf` на `aoclang-rt-core` (подтверждение чистого `#![no_std]`); тесты `u8 = -1`, `overflow = "checked"` в `Profile::Core` (release) при сохранении `overflow = "cargo-default"` в `Profile::Aoc`, `Result` + `?`, `SyncFuncN` в `std::thread::spawn`, реентерабельных замыканий без `BorrowMutError`; **локально** — регрессия `../src/2026`.
- **Зависимости и риски**: от Phase 1; `R-01`, `R-03`, `R-04`, `R-12`.

### Phase 3: Прямой импорт Rust-крейтов и C/C++ FFI-мост
- **Цели и затрагиваемые файлы**: `aoclang-core`, новый инструмент `aoclang-rustmeta` (на `syn` вне `aoclang-core`), `aoclangc` (генерация `.aocbuild/build.rs`, `.aocmap`, JSON-фильтр `rustc`, генерация `.h`/`.hpp` из `.aocmeta`).
- **Задачи**:
  1. Языковые конструкции: `unsafe`, `extern "C"` / `"C-unwind"`, `Ptr`/`NonNull<T>?`/`CStr`/`CString`, `@repr(C/transparent/packed/align)`, `union`, `bitfield`, `when target(...)`, генерация `addr_of!`/`read_unaligned`/`write_unaligned` для `packed` (устранение `E0793`), `ScopedBorrow` и `pinned = true` (`Pin`).
  2. `import rust::...` через `aoclang-rustmeta` (`syn` + `cargo check --message-format=json` на stable Rust, `rustdoc-json` опционально), отображение типов, `@derive(...)`, `async fn`/`await`, проброс Rust-макросов.
  3. `import c::...` (`bindgen` с `ctypes_prefix("core::ffi")`) и `import cpp::...` (`cxx` по умолчанию, `autocxx` opt-in, контроль `CXXSTDLIB` и Windows `/MD` vs `/MT`), `CTrampoline` с обязательным `catch_unwind` на `extern "C"` и `try/catch` в C++, `CAllocated<T>` vs `RustBoxed<T>`, экспорт `.h` из `.aocmeta`.
  4. Спан-индексированная трассировка `.aocmap` (`SymbolOrigin` без текстовых коллизий) и опциональный dev-бэкенд `cranelift` + `sccache`/`lld`/`mold`.
- **Ворота выхода**: **Герметичный CI** — сквозные тесты `import rust::serde_json` + `tokio`, `import c::...` (с `packed`, `NonNull<T>?`, `CTrampoline` + перехват паники через `catch_unwind`), `import cpp::...` (`cxx` `UniquePtr`/`Pin` + ловля `std::exception`), экспорт `staticlib`/`.h` в C-тест, проверка `.aocmap` на ошибку типов Rust-крейта и затенённые переменные, диагностика `E_WASM_NATIVE_FFI` в `aoclang-wasm`; **локально** — регрессия `../src/2026`.
- **Зависимости и риски**: от Phase 2; `R-01`, `R-02`, `R-05`, `R-13`, `R-14`.

### Phase 4: Целевые домены и профили исполнения (поэтапные вертикальные срезы `4A-sys → 4B / 4D → 4A-drv / 4C`)
Архитектура всех 5 доменов зафиксирована в Части III с равной детализацией, но **реализация выполняется поэтапно вертикальными срезами** с независимыми воротами (чтобы не блокировать ранний выход универсального языка разработкой сразу пяти платформенных стеков):
- **4A-sys (Системные приложения — первый приоритет)**: zero-copy `&[u8]`/`Bytes`, `tokio`/POSIX/Win32, `musl`/LTO, graceful shutdown. *Ворота*: статический `musl` CLI/TCP-сервис с `zstd` C-FFI и тестом `CancellationToken`.
- **4B (Десктопные приложения) и 4D (Full-Stack Веб) — вторая волна**:
  - **4B**: `winit`/`egui`/`iced`/`slint`/Qt `cxx`, `#![windows_subsystem = "windows"]` + десктопный `RuntimeSink` (файл + `OutputDebugStringW` + диалог), реентерабельная устойчивость без `RefCell`, упаковка `.app`/`.dmg`/`.msi`/`.AppImage`. *Ворота*: многопоточный GUI-тест с реентерабельными событиями и проверкой `subsystem = "windows"`.
  - **4D**: HIR-отсечение `when target(feature = "server")` + taint `E_CROSS_BOUNDARY_LEAK`, `json_i64 = "string"`/`JsInt`/бинарный RPC, `SyncFuncN` в `axum` vs `LocalFuncN` + RAII DOM `Closure` в `wasm32-unknown-unknown`, `aoclang dev --fullstack`. *Ворота*: сборка `shared` + `axum` + `wasm32`, аудит отсутствия секретов в `.wasm` (`wasm-objdump`/`strings`), проверка точности `i64::MAX` через границу.
- **4A-drv (Драйверы `no_std`) и 4C (Мобильные iOS и Android) — третья волна**:
  - **4A-drv**: `Profile::NoStd` (`#![no_std]`, `#![no_main]`, `DriverVerifier`: запрет скрытых аллокаций при `alloc = false`, `fpu = "forbid"` + опциональный изолированный FPU-подкрейт с указательным `extern "C"` ABI, `@isr`/`@irql`, `forbid_implicit_panics` на безопасных `slice.get`/`NonZero*` без `unsafe`-индексирования + link-test без `core::panicking::panic`, `MmioReg<T>`, `Kbuild`/WDK/`embedded-hal`). *Ворота*: bare-metal ELF в QEMU без `alloc`/`panic`/`fpu`, драйверный `packed`+MMIO тест под Miri.
  - **4C**: iOS AOT `staticlib`→`.xcframework` + `uniffi` Swift `throws` + `os_log`; Android `cdylib` `.so` с `-Wl,-z,max-page-size=16384` (16 КБ ELF), автокопированием `libc++_shared.so`, `jni-rs` (`JavaVM::attach_current_thread`, `LocalRef` frame, `throw_new` + sentinel return), `logcat`. *Ворота*: iOS simulator XCTest с `throws`; Android `llvm-readelf -l` (`Align >= 0x4000`) + JNI-тест.
- **Зависимости и риски**: от Phase 3 (подэтапы внутри волн независимы и допускают параллельную разработку); `R-06`, `R-07`, `R-08`, `R-12`.

### Phase 5: Паритет инструментария, LSP, `aoclang-wasm` и содержательная переработка документации
- **Цели и затрагиваемые файлы**: новый `aoclang-lsp`; `aoclang-wasm/src/*` и `tests/{golden_parity,integration}.rs`; `devtools/src/*`; `docs/src/*`; `editors/vscode/*`.
- **Задачи**:
  1. **`aoclang-lsp` + VS Code**: полноценный LSP на базе `aoclang-core`, читающий `.aoc`, `aoclang.toml`, `.aocmeta`, `rustmeta` и блоки `aoc!`/`program!`/`module!`/`tests!` напрямую с диска (решение `R-10`), + грамматика `source.aoclang` для `*.aoc` и обновление версии расширения (`Н-20`).
  2. **`aoclang-wasm` (Tier 1–3)**: `*_project_json` с VFS `BTreeMap<String, String>` (обратно совместимо со старыми экспортами), поддержка новых типов ядра в `Evaluator` и диагностика `E_WASM_NATIVE_FFI`.
  3. **`devtools/`**: поддержка локальных `import` и новых типов ядра в рамках `Profile::Aoc` (`schemas.ts`, `builtinsCatalog.ts`, `typeResolver.ts`, `aoclangCompletion.ts`, `aoclangHover.ts`), включение сквозного прогона `test:e2e` в регулярный чеклист релиза.
  4. **Строгий паритет 4 подсветчиков и содержательная переработка `docs/`**: синхронизация всех 4 грамматик; обновление `docs/src/content/docs/*.mdx` (разделение вводного трека `Core` и олимпиадного раздела `AoC`, простой и ясный язык изложения, единый **словарь терминов**, раздел **«Под капотом»**, проверяемые первоисточники с факт-чекингом, атрибуты `profile="core"`, `check-only`, `snippet`, `compile-error`) и `presets.json` (с сохранением 16 существующих записей без поля `profile` как `Profile::Aoc` по умолчанию); пересборка WASM в `docs/public/wasm` с сохранением `docs/public/wasm-worker.js`.
- **Ворота выхода (полный чеклист по `.agents/skills/aoclang-dev/SKILL.md`)**:
  1. **Герметичный CI**: `cargo test --offline --workspace` и `cargo test --offline --manifest-path aoclang-wasm/Cargo.toml` (`golden_parity.rs` + `integration.rs`) — 100% pass.
  2. `wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm` + `npm --prefix devtools run sync:wasm && typecheck && test && build` (плюс проверка свежести бандла `Н-19` и прогон `npm --prefix devtools run test:e2e`) — 0 ошибок.
  3. `npm --prefix docs run check && npm --prefix docs run build:pages` + проверка смонтированного `docs/dist` на `/aoc-lang/` в headless Chrome (0 ошибок консоли/HTTP >= 400, `fontSize >= 12px`).
  4. Интеграционный тест `aoclang-lsp` (Go to Definition через `import`, диагностика `.aoc` и `aoc!`).
  5. **Опциональная локальная приёмка (вне CI)**: финальная регрессия всех бинарников `../src/2026` и 9 бинарников `examples/`.

---

## 4.6 Сводная матрица сквозных инвариантов совместимости (`Phase 0`..`Phase 5`)

| Инвариант | Phase 0 | Phase 1 | Phase 2 | Phase 3 | Phase 4 | Phase 5 |
|---|---|---|---|---|---|---|
| **Герметичный CI (`tests/cases/*`, 9 бинарников `examples/`, 16 `presets.json`) без правок** | Обязательно | Обязательно | Обязательно | Обязательно | Обязательно | Обязательно |
| **Локальный приёмочный прогон внешнего `../src/2026` (при наличии входов)** | Обязательно (локально) | Обязательно (локально) | Обязательно (локально) | Обязательно (локально) | Обязательно (локально) | Обязательно (локально) |
| **Стабильный тулчейн Rust (`edition = "2024"` в Cargo, без mandatory nightly)** | Да | Да (`include_bytes!` + `CARGO_MANIFEST_DIR`) | Да | Да (`syn` probe) | Да | Да |
| **`golden_parity.rs` (натив ↔ `aoclang-wasm` для чистого ядра/AoC)** | Заморожен + закрыты `Н-02`..`Н-05`, `Н-08`..`Н-10` | Расширен (`import` VFS) | Расширен (`struct`/`enum`/`Result`/ints) | Tier 3 (`E_WASM_NATIVE_FFI`) | Поддержка `when target` | Полный Tier 1–3 паритет |
| **Паритет 4 подсветчиков + `.mdx` compile-check** | Фикс `fn` (`Н-22`) | Синхронизация Phase 1 | Синхронизация Phase 2 | Синхронизация Phase 3 | Синхронизация атрибутов | Финальный аудит + VS Code `*.aoc` + переработка `docs/` |

---

# Часть V. Приложение: трассируемость к требованиям

## 5.1 Матрица трассируемости к требованиям R1–R4 и замечаниям ревью

| Область требований / источник аудита | Раздел настоящего документа |
|---|---|
| **Baseline**: привязка к реальным компонентам репозитория (`aoclang-core`, `aoclang-macros`, `aoclang`, `aoclang-wasm`, `devtools/`, `docs/`, `editors/vscode/`, `examples/`) и внешнему корпусу `../src/2026` | Часть I (§1.1.1–1.1.5), конкретные номера строк в `lexer.rs`, `parser.rs`, `types.rs`, `infer/mod.rs`, `infer/pipe.rs`, `params.rs`, `codegen/mod.rs`, `rt.rs`, `input.rs`, `show.rs`, `value.rs`, `eval.rs`, `integration.rs`. |
| **R1**: отделение ядра от AoC-контекста, полное разбиение 146 `BUILTINS` ($22 + 33 + 91$), обратная совместимость AoC без новых жёстких ключевых слов и без смены `release`-переполнения, `import` в AoC (`common`-изоляция, переносимый `include_bytes!`, `in_rust_analyzer()`, `aoclang-wasm`) | Часть I (§1.2–1.8). |
| **R2**: приоритет экосистемы Rust, `aoclang.toml` (`lang_edition = "1"`) → `.aocbuild/` (`edition = "2024"`), компромиссы транспиляции, спан-индексированный `.aocmap`, модульный вывод `.aocmeta`, расширение `Type`/целых, `import` (`.aoc`/Rust/C/C++), крайние случаи ABI/владения/`Pin`/4-уровневых замыканий/`std::exception`/`RuntimePolicy`/аллокаторов | Часть II (§2.1–2.4). |
| **R3**: равнозначная 8-секционная проработка всех 5 целевых доменов (вкл. изолированный FPU-подкрейт и безопасное безпаническое понижение без `unsafe`-индексирования в драйверах) | Часть III: Домен 1 (§1.1–1.8), Домен 2 (§2.1–2.8), Домен 3 (§3.1–3.8), Домен 4 (§4.1–4.8), Домен 5 (§5.1–5.8). |
| **R4**: оценка альтернатив (бэкенд, память, C/C++ интероперабельность), комплексный реестр рисков (`R-01`..`R-14`) и поэтапная дорожная карта `Phase 0`..`Phase 5` с разделением герметичных CI-ворот и локальных проверок | Часть IV (§4.1–4.6). |
| **Аудит и открытые дефекты**: учёт всех замечаний `review/2026-12-06_ROADMAP_REVIEW.md` и включение закрытия открытых находок `review/2026-12-06_FINAL.md` и `review/2026-12-06_RECHECK_FINDINGS.md` (`Н-01`..`Н-34`, `Б10`, `Б14`) во входной барьер `Phase 0` + переработка портала `docs/` в `Phase 5` | Шапка документа, Часть I (§1.1–1.8), Часть II (§2.1–2.2), Часть III (Домены 1–2), Часть IV (§4.3–4.6). |
