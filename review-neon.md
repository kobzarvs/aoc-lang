# Код-ревью проекта `aoc-lang` (полное рабочее дерево)

**Дата:** 2026-12-12  
**Охват:** все 15 подсистем (~235 тыс. LOC, включая текущие незакоммиченные правки и новые файлы рабочего дерева): `aoclang-core`, `aoclang-macros`, `aoclang`, `aoclang-rt-{core,alloc,std}`, `aoclang-aoc`, `aoclang-cli`, `aoclang-rustmeta`, `aoclang-lsp`, `aoclang-wasm`, `devtools`, `shared`, `docs`, `editors` (Antigravity MCP plugin, VS Code, Helix, Tree-sitter), `kb`, `examples`, `tests/parity.json`, `Makefile`, `.github/workflows/docs.yml`, `.devcontainer/devcontainer.json`.

**Базовая read-only проверка:** `cargo fmt --check`, `cargo clippy --locked --all-targets -D warnings` (workspace + `aoclang-wasm`), `cargo test --locked` (workspace + `aoclang-wasm`), `kb/tools/lint.py`, `editors/vscode/install.py --verify-only`, `editors/vscode/test-run.cjs`, `editors/helix` unittest, `devtools` `verify:wasm` / `test-wasm.mjs` / `typecheck` / `vitest`, `docs` `astro check`, `editors/antigravity-plugin/test/revisions.mjs` — все прошли без ошибок.

**Итог верификации:** из 239 первичных гипотез после независимой состязательной проверки и дедупликации (2 опровергнуты — `H053` и `H087`, 10 дублей объединены в общие первопричины) подтверждено **227 дефектов**: **3 Critical**, **70 High**, **105 Medium**, **49 Low**.

---

## CRITICAL (3)

### `aoclang-core` (вывод типов и кодогенерация)

1. **[aoclang-core/src/infer/mod.rs:7685](aoclang-core/src/infer/mod.rs#L7685)** — **Затенение `let` портит внешний `FlowState` (`nonnull`/`defined`) и утекает между ветками `if`/`else`.**
   - **Условие → Ожидаемое / Фактическое:** (1) Внешняя `x: Opt<int> = null` затеняется `let x = 1` в обеих ветках `if c: ... else: ...`, в `unsafe:` или перед `break` в `while`; `block_inner` вызывает `pop_binding`, но не восстанавливает `state.nonnull`/`defined` (и `break_states`/`continue_states`). Ожидается ошибка компиляции о проверке на `null` при последующем `x + 1`; фактически `x` считается non-null и компилируется в `v_x.as_ref().unwrap()` → runtime-паника на `None`. (2) `if cond: let x = 1 else: let x = 2; print(x)` без внешнего `x`: `then` пишет в `v_x`, `else` видит утечку в `self.vars` и пишет в `scoped_1_x`, выставляя `defined("x")`; после `if` `print(x)` компилируется и при `cond == false` читает дефолтный `0`. (3) Внешняя non-null `x = 1` и `do { let x = null; 0 }` выдают ложную ошибку о присваивании `null` внешней переменной.
   - **Исправление:** В `TypedAssign` (`is_let == true`) всегда создавать shadow-binding при `block_depth > 0` или `find_var.is_some()`, сохранять в `let_scopes` `(scope, name, prev_defined, prev_nonnull)` (+ отметки `break_states`/`continue_states`) и восстанавливать их при выходе из `block_inner` и перед проверкой в `do_block` (по аналогии с `run_cond_let_body`).

2. **[aoclang-core/src/infer/mod.rs:7538](aoclang-core/src/infer/mod.rs#L7538)** — **`for_slice_or_array` не создаёт shadow-binding и безусловно помечает элементы `Opt<T>` как `nonnull`.**
   - **Условие → Ожидаемое / Фактическое:** (1) `for x in arr:` / `for i, x in arr:` по `[T; N]`, `&[T]` или `Bytes` при наличии внешней `x` вызывает `bind_key` без `push_binding`/`pop_binding` и перезаписывает тип внешней переменной в `self.vars`. (2) Для `arr: [Opt<int>; 2] = [1, null]` строки 7611 и 7647 безусловно добавляют переменную цикла в `nonnull`, из-за чего `x + 1` компилируется без проверки и паникует на `.unwrap()` при `None`.
   - **Исправление:** Вызывать `push_binding`/`pop_binding` для имён образца, привязывать переменные цикла через `define_loop_var` (учитывающий `Opt`/`Null` и `var_lines`), восстанавливать сохранённые флаги на `break_states`/`continue_states`.

3. **[aoclang-core/src/codegen/mod.rs:567](aoclang-core/src/codegen/mod.rs#L567)** (также [aoclang-core/src/codegen/mod.rs:2214](aoclang-core/src/codegen/mod.rs#L2214)) — **`default_value` для `FuncTier::ExternC` генерирует `unsafe { core::mem::zeroed() }` (немедленное UB).**
   - **Условие → Ожидаемое / Фактическое:** Любая локальная переменная, поле `common` или структуры типа `extern "C" fn(...) -> ...` не попадает в guard `uninit` (`mod.rs:4538`) и инициализируется через `unsafe { core::mem::zeroed() }`. В Rust указатели на функции не могут быть нулевыми — это немедленное UB (паника в современном `rustc`) и отказ сборки под `#![forbid(unsafe_code)]`.
   - **Исправление:** Добавить `Type::Func { tier: FuncTier::ExternC, .. }` в список `uninit`/`needs_generic_default`, а в контекстах, требующих выражения, генерировать безопасную заглушку `{ extern "C" fn __aoc_uninit(...) -> R { unreachable!() } __aoc_uninit }`.

---

## HIGH (70)

### `aoclang-core` — фронтенд (лексер, парсер, типы, HIR, карты)

4. **[aoclang-core/src/hir.rs:922](aoclang-core/src/hir.rs#L922)** (сиблинг: [aoclang-core/src/codegen/mod.rs:6564](aoclang-core/src/codegen/mod.rs#L6564)) — **Недостижимый `TemplateArg` после `return`/`break`/`continue`/`fail` роняет компилятор и LSP паникой `unreachable!`.**
   - **Условие → Ожидаемое / Фактическое:** `infer` пропускает операторы после расходящегося оператора, поэтому `TemplateArg` (например `s.parse("{int}")` после `return`) не попадает в `analysis.lowered`; `hir::Lowerer::lower_stmts` обходит мёртвый код и падает в `unreachable!("resolved template")`.
   - **Исправление:** В `hir.rs:922` и `codegen/mod.rs:6564` понижать неразрешённый `TemplateArg { literal, .. }` как `literal` (либо единообразно пропускать недостижимый код).

5. **[aoclang-core/src/types.rs:893](aoclang-core/src/types.rs#L893)** — **`TypeTable::occurs` не обходит конкретные ссылки в `self.links`, а ветки `Null`/`Opt` в `unify_concrete` пропускают occurs-check → переполнение стека.**
   - **Условие → Ожидаемое / Фактическое:** При циклических ограничениях (например `x = [x]` через промежуточную переменную с уже привязанным конкретным типом или через `Null`/`Opt`-rebind) `occurs` останавливается на `root_index` и возвращает `false`, создавая цикл в `links`, на котором `resolve_inner` падает со stack overflow.
   - **Исправление:** В `occurs` для `Type::Var(v)` проверять `self.links[root]` и рекурсивно вызывать `occurs(concrete, var)`; добавить occurs-check перед всеми `rebind` в ветках `Null`/`Opt` (`types.rs:640-693`).

6. **[aoclang-core/src/parser.rs:469](aoclang-core/src/parser.rs#L469)** — **`pending_gt` не маскирует `peek()`/`eat_punct()`, ломая `Result<List<List<T>>, E>` и тихо искажая `List<List<T>>?`.**
   - **Условие → Ожидаемое / Фактическое:** После разбиения `>>` внутренним `List<T>` выставляется `pending_gt = true`, но `pos` уже указывает на `,` или `?`; внешний `eat_punct(",")` / `eat_punct("?")` срабатывает раньше `expect_gt_angle()`, из-за чего `Result<List<List<T>>, E>` не парсится, а `List<List<T>>?` молча разбирается как `List<List<T>?>`.
   - **Исправление:** Заменить `pending_gt: bool` на синтетический `pending_gt: Option<Token>` (обрабатываемый в `peek()`, `after()`, `bump()` аналогично `pending_newline`).

7. **[aoclang-core/src/map.rs:341](aoclang-core/src/map.rs#L341)** — **Бесконечный цикл и OOM в `AocMap::from_json` на некорректном массиве вида `[}`.**
   - **Условие → Ожидаемое / Фактическое:** В `parse_value` ветка `Some(_)` останавливается на `b',' | b'}' | b']'`, не сдвигая `self.pos`, и возвращает `Ok(JsonVal::Other)`; `parse_arr` добавляет элемент и снова читает тот же `}` до OOM.
   - **Исправление:** В fallback-ветке принимать только `true`/`false`/`null`, возвращать `Err` на неожиданных байтах (`}`, `,`), проверять синтаксис разделителей и ограничить глубину вложенности.

8. **[aoclang-core/src/parser.rs:667](aoclang-core/src/parser.rs#L667)** — **Отсутствует лимит глубины рекурсии в `parse_type_expr` и `parse_when_item` (stack overflow).**
   - **Условие → Ожидаемое / Фактическое:** Глубоко вложенные типы (`*const *const ...` / `List<List<...>>`) или вложенные `when`-блоки не обёрнуты в `self.nested(...)`, что вызывает падение компилятора/LSP/WASM по переполнению стека.
   - **Исправление:** Обернуть тела `parse_type_expr` (`parser.rs:667`) и `parse_when_item` (`parser.rs:1673`) в `self.nested(...)`.

### `aoclang-core` — вывод типов, `params`, `pipe`, `web_taint`, `driver`

9. **[aoclang-core/src/infer/mod.rs:6245](aoclang-core/src/infer/mod.rs#L6245)** — **`finish()` передаёт `root_module_id = None` в `CompileProfile::Aoc`, теряя `param_modes` и мутации в `impl`-методах.**
   - **Условие → Ожидаемое / Фактическое:** Для `impl`-методов в AoC-профиле не рассчитываются `param_modes`, проверки алиасинга и `@pinned`; кодогенерация откатывается к передаче `self`/аргументов по значению, молча теряя мутации.
   - **Исправление:** Передавать `Some(ROOT_MODULE_ID)` при непустом `program.items` (или безусловно).

10. **[aoclang-core/src/infer/mod.rs:11876](aoclang-core/src/infer/mod.rs#L11876)** — **Поломана инстанциация generic `impl` для ассоциированных функций (`Type::new(...)`) и обёрнутых/переставленных параметров.**
    - **Условие → Ожидаемое / Фактическое:** `call_user_fn` игнорирует `impl_method_generics`, а `call_impl_method` заранее связывает `struct_defs.generics` в `gmap`, ломаясь при совпадении имён параметров `impl <T> Wrap<Pair<T>>`.
    - **Исправление:** В `call_user_fn` инстанцировать `impl_method_generics` перед `sig.sig.generics`; в `call_impl_method` создавать свежие `TVar` из `impl_method_generics`, позволять `sig.sig.generics` затенять их и затем унифицировать `self_param_ty` с `recv_ty`.

11. **[aoclang-core/src/infer/mod.rs:7929](aoclang-core/src/infer/mod.rs#L7929)** — **Прямая унификация не-optional локальной переменной с явным `Opt<T>` превращает саму переменную в `Opt<T>`.**
    - **Условие → Ожидаемое / Фактическое:** `y = 1; x: int? = y; print(y + 1)` унифицирует `y` напрямую с `Opt<Int>`, вызывая осцилляцию трёх проходов и ложную ошибку о проверке `y` на `null`.
    - **Исправление:** Во всех 6 точках явной унификации с `Opt<T>` при не-optional и не-`Null` источнике унифицировать с внутренним `T` (как в `unify_arg_to_param`, строки 11298-11305).

12. **[aoclang-core/src/params.rs:138](aoclang-core/src/params.rs#L138)** — **Затенённые присваивания (`let` и переменные циклов/лямбд в `do { ... }`) ошибочно переводят внешний параметр в `ParamMode::Value`.**
    - **Условие → Ожидаемое / Фактическое:** Переприсваивание затенённой локальной переменной с тем же именем, что у параметра (или `common`-переменной), попадает в `reassigned`, из-за чего контейнерный параметр теряет in-place мутацию и ломается `fn_locals` для чтения `common`.
    - **Исправление:** Учитывать `bound` и внутренние `#`-имена (`names`/`typed_assign_vars`) в `params.rs:138-149`, а в `infer/mod.rs:2184` исключать `TypedAssign { is_let: true }` из внешних `assigned_names`.

13. **[aoclang-core/src/infer/mod.rs:6281](aoclang-core/src/infer/mod.rs#L6281)** — **Перезапись `OwnershipMode::Default` сбрасывает `ParamMode::Value`/`Mutate` в `Read`, а `call_impl_method` не вызывает `mark_mutated` для не-`self` `mut`-параметров.**
    - **Условие → Ожидаемое / Фактическое:** Generic-параметры теряют режим `Value`/`Mutate`, а `OwnershipMode::Mut` применяется после fixed-point в `params.rs`, генерируя некомпилируемый Rust.
    - **Исправление:** Удалить безусловную перезапись `Some(Type::Generic(_)) => *slot = ParamMode::Read`, вызывать `mark_mutated` для явных `OwnershipMode::Mut` аргументов в `call_impl_method` и инициализировать ими `changing` до fixed-point.

14. **[aoclang-core/src/params.rs:1869](aoclang-core/src/params.rs#L1869)** — **`loop_modified_vars` игнорирует мутирующие `impl`-методы и пишет сырые имена для `TypedAssign` → вынос устаревших кэшей из циклов.**
    - **Условие → Ожидаемое / Фактическое:** Мутации `RectIndex`/строк через `ExprKind::Method` (`impl`) или затенённые `TypedAssign` не регистрируются в `loop_modified_vars`, позволяя и Rust-кодогенерации, и WASM кэшировать устаревшие данные за пределами цикла.
    - **Исправление:** В `collect_loop_mods_expr` проверять `resolved_call_targets` и `param_modes` для `ExprKind::Method`, а для `TypedAssign` брать ключ из `analysis.typed_assign_vars`.

15. **[aoclang-core/src/params.rs:805](aoclang-core/src/params.rs#L805)** — **Пропуски в `params.rs`: `ExprKind::Method` в косвенных мутациях `common`, `module_constants` в проверках алиасинга/мутации констант и затенение в `transitive_common_access`/`ctx_mutable`.**
    - **Условие → Ожидаемое / Фактическое:** Косвенные мутации `common` через методы не отмечаются, константы Core-модулей можно мутировать без диагностики, а локальное затенение ложно помечает функции как обращающиеся к `common`.
    - **Исправление:** Обрабатывать `ExprKind::Method` через `resolved_call_targets`, учитывать `module_constants`/`imported_consts` в `aliasing_errors_with_modules_and_impls` и `infer/mod.rs:8223`, и пропускать затенённые имена в `transitive_common_access`/`ctx_mutable`.

16. **[aoclang-core/src/infer/web_taint.rs:410](aoclang-core/src/infer/web_taint.rs#L410)** — **Несовпадение ключей `impl`-методов в `web_taint` (`Type::method` vs `__impl_{tid}_{method}`) и отсутствие диагностики для `@server_only` в `TopItem::Impl`.**
    - **Условие → Ожидаемое / Фактическое:** Все вызовы `@server_only`-методов `impl` с клиентской/wasm32 стороны полностью обходят проверку `E_CROSS_BOUNDARY_LEAK`.
    - **Исправление:** Использовать канонический ключ `(Scope::Module(mid), format!("__impl_{type_id}_{name}"))` и выдавать `E_CROSS_BOUNDARY_LEAK` при `emit_errors && is_annotated` в `TopItem::Impl`.

17. **[aoclang-core/src/infer/web_taint.rs:606](aoclang-core/src/infer/web_taint.rs#L606)** — **`web_taint` игнорирует `analysis.lowered`, позволяя UFCS-коллбэкам и pipe-методам обходить `E_CROSS_BOUNDARY_LEAK`.**
    - **Условие → Ожидаемое / Фактическое:** `[1].map(srv::leak)` и `x |> obj.secret_method` переписываются в `analysis.lowered`, но `web_taint` обходит только исходный AST.
    - **Исправление:** Передать `analysis.lowered` в `web_taint` и при наличии пониженного выражения обходить его.

18. **[aoclang-core/src/infer/web_taint.rs:759](aoclang-core/src/infer/web_taint.rs#L759)** — **Пропуски в `web_taint`: `MacroCall`, поля `Enum`, `rust_aliases` и ранний `return None` в `StructLit`.**
    - **Условие → Ожидаемое / Фактическое:** `std::env!("DATABASE_URL")`, `sqlx::query!(...)`, `@server_only` типы в вариантах `enum` и импортированных `StructLit` (из-за раннего `return None`) обходят `E_CROSS_BOUNDARY_LEAK`.
    - **Исправление:** Убрать ранний `return None` в `StructLit`, проверять пути и аргументы `ExprKind::MacroCall` с раскрытием `rust_aliases`, проверять поля/пейлоады `TopItem::Enum` и `rust_aliases` в `type_expr_is_server_only`.

19. **[aoclang-core/src/infer/driver.rs:1043](aoclang-core/src/infer/driver.rs#L1043)** — **`DriverVerifier` не обходит `analysis.lowered`, позволяя конвейерам `|>`/`|?>` и UFCS-коллбэкам обходить все проверки безопасности драйверов.**
    - **Условие → Ожидаемое / Фактическое:** IRQL, `@isr`, FPU-изоляция, `forbid_implicit_panics` (`fail`) и `forbid_recursion` обходятся через конвейеры и UFCS.
    - **Исправление:** В начале `check_expr`, `scan_direct_effects_expr` и `collect_calls_expr` проверять `self.analysis.lowered.get(&expr.id)` (с защитой от саморекурсии) и проверять пониженное выражение.

20. **[aoclang-core/src/infer/driver.rs:900](aoclang-core/src/infer/driver.rs#L900)** — **Линейный (path-insensitive) подсчёт `fpu_depth` в `DriverVerifier` пропускает утечки `kernel_fpu_begin()` на ранних `return` и несбалансированных ветках.**
    - **Условие → Ожидаемое / Фактическое:** Ранний `return` после `kernel_fpu_begin()` и несбалансированные `if`/`match`/замыкания не ловятся, а корректный cleanup перед `return` ложно отвергается.
    - **Исправление:** Отслеживать `fpu_depth` по веткам управления: требовать `fpu_depth == 0` на `Return`/`break`/`continue`, клонировать глубину по веткам `If`/`Match`, требовать совпадения на слиянии и проверять лямбды с отдельной `lambda_depth = 0`.

21. **[aoclang-core/src/infer/driver.rs:143](aoclang-core/src/infer/driver.rs#L143)** — **Предикаты типов `DriverVerifier` игнорируют поля `Struct`/`Enum`.**
    - **Условие → Ожидаемое / Фактическое:** `contains_fpu_by_value`, `contains_alloc_type`, `contains_float_type` и `type_expr_uses_float_by_value` пропускают структуры/enum с float- или heap-полями через `fpu_isolated` ABI и `@isr`.
    - **Исправление:** Обходить поля `struct_defs`/`enum_defs` с `visited: &mut HashSet<TypeId>`, добавить `Segment`/`Ray`/`Line`/`Ball` в `contains_float_type` и `RectIndex`/`Bits`/`VisScene` в `contains_alloc_type`.

22. **[aoclang-core/src/infer/driver.rs:977](aoclang-core/src/infer/driver.rs#L977)** — **`forbid_implicit_panics = true` пропускает неисчерпывающий `match` и паникующие `i64` `**`/`<<`/`>>`.**
    - **Условие → Ожидаемое / Фактическое:** Эти конструкции проходят `DriverVerifier`, но кодогенерация вставляет вызовы `aoclang_rt_core::fail_core` в `no_std`-драйвер.
    - **Исправление:** Проверять исчерпываемость `StmtKind::Match`/`ExprKind::Match` по критериям кодогенерации и запрещать `**`/`<<`/`>>` (и `**=`/`<<=`/`>>=`), когда кодогенерация генерирует `fail_core`.

23. **[aoclang-core/src/infer/pipe.rs:818](aoclang-core/src/infer/pipe.rs#L818)** — **`replace_pipe_it_stmt` и `stmt_shadows_it` ломают лексическое затенение `it` в блоках конвейера Core/NoStd.**
    - **Условие → Ожидаемое / Фактическое:** `it = ...` переписывает цель присваивания во внешнюю переменную конвейера, `for it in xs:` инвертирует область видимости (внутри цикла читается внешний `it`, а после цикла `it` считается затенённым), а `if let`/`while let`/`match` не учитываются.
    - **Исправление:** Ввести `replace_pipe_it_target`, единый `replace_pipe_it_stmts` с последовательным `shadowed`, проверять привязки `For`/`If`/`While`/`Match` и убрать `StmtKind::For` из `stmt_shadows_it` (строка 174).

24. **[aoclang-core/src/infer/collections.rs:3624](aoclang-core/src/infer/collections.rs#L3624)** — **`flat_map` передаёт `Some(arg_expr)` в `resolved_fresh` для `raw_ret`, порча возвращаемый тип на `Type::Func`.**
    - **Условие → Ожидаемое / Фактическое:** На 2–3 проходе `raw_ret` унифицируется с типом самого коллбэка (`Type::Func`), давая ложные ошибки типов в higher-order обёртках над `flat_map`.
    - **Исправление:** Передать `None` вместо `Some(arg_expr)` в `self.resolved_fresh(arg_expr.line, &raw_ret, None)`.

25. **[aoclang-core/src/infer/collections.rs:4112](aoclang-core/src/infer/collections.rs#L4112)** (также [aoclang-core/src/codegen/data.rs:3707](aoclang-core/src/codegen/data.rs#L3707), [aoclang-core/src/codegen/data.rs:3689](aoclang-core/src/codegen/data.rs#L3689)) — **Рассинхрон таблиц методов `Bytes`, `CStr` и `Result`: ICE компилятора на `Bytes.as_slice()` и ошибка `rustc` на `CStr.to_str()`.**
    - **Условие → Ожидаемое / Фактическое:** `Bytes.as_slice()` проходит `infer`, но падает в `unreachable!` в `codegen/data.rs:3707`; `CStr.to_str()` выводится как `Result<&str, _>`, а кодогенерация делает `.map(|s| s.to_string())` (ошибка E0308 и поломка `no_std` без `alloc`); `Result.expect` и методы `Bytes` (`append`/`clear`/`to_list`/`to_str`/`decode`/запись по индексу) расходятся между `infer`, `codegen` и WASM.
    - **Исправление:** Согласовать все таблицы методов: обработать `Bytes.as_slice` в `codegen/mod.rs:6805`, выровнять тип возврата `CStr.to_str()`, добавить недостающие ветки `Result.expect`/`Bytes` в `collections.rs`.

26. **[aoclang-core/src/infer/collections.rs:1052](aoclang-core/src/infer/collections.rs#L1052)** — **`mark_mutated` пропускает неизменяемые срезы `&[T]` → ICE `unreachable!` в кодогенерации.**
    - **Условие → Ожидаемое / Фактическое:** `s[0].append(1)` или `s[0][0] = 5` на `s: &[List<int>]` проходят `infer`, т.к. `mark_mutated` проверяет только `Type::Tuple(_)`, и роняют компилятор в кодогенерации.
    - **Исправление:** Проверять `Type::Slice { mutable: false, .. }` наравне с `Type::Tuple(_)` в `mark_mutated` с диагностикой «неизменяемый срез нельзя менять по индексу».

### `aoclang-core` — кодогенерация

27. **[aoclang-core/src/codegen/data.rs:1594](aoclang-core/src/codegen/data.rs#L1594)** — **Сохранённая лямбда расщепляет состояние `common` при захвате и переменной, и функции из `common` (и утекает `building_common`).**
    - **Условие → Ожидаемое / Фактическое:** Переменная копируется в отдельный локал `v_*`, а функция работает с клонированным `__ctx` — их изменения расходятся; также `building_common` не сбрасывается для тела сохранённой лямбды, а `TypedAssign`/`assign_to` (`mod.rs:4951, 5936`) не проверяют `captured_common`.
    - **Исправление:** При `uses_common_fn == true` не выносить отдельные `Scope::Common`-переменные в локалы, чтобы всё шло через единый `__ctx`; сохранять и обнулять `building_common = false` для сохранённой лямбды; добавить проверки `captured_common`.

28. **[aoclang-core/src/codegen/mod.rs:9792](aoclang-core/src/codegen/mod.rs#L9792)** — **Не подставляются generic-аргументы структур и enum в `match`-образцах и конструкторах кортежных вариантов.**
    - **Условие → Ожидаемое / Фактическое:** Вызывает ICE (`unreachable!()`), тихое несовпадение `Opt`-полей и ошибки `rustc` на generic `struct`/`enum`.
    - **Исправление:** Собирать `gmap` из `generics` и `args` и применять `subst_generic_type` во всех 7 точках (`call` для `EnumVariant`, `match_pat_pred`, `emit_match_pat`).

29. **[aoclang-core/src/codegen/mod.rs:10309](aoclang-core/src/codegen/mod.rs#L10309)** (также [aoclang-core/src/infer/driver.rs:1040](aoclang-core/src/infer/driver.rs#L1040)) — **Знаковые `NonZeroI*` `/` и `%` генерируют усекающие Rust-операторы вместо `idiv`/`imod` и паникуют на `MIN / -1` даже под `forbid_implicit_panics`.**
    - **Условие → Ожидаемое / Фактическое:** `is_safe_divisor` разрешает знаковые `NonZeroI*`, а кодогенерация выдаёт сырые `a / b.get()` и `a % b.get()` — неверный знак на отрицательных делимых и паника (`core::panicking`) на `MIN / -1` и `MIN % -1`.
    - **Исправление:** Для знаковых `rhs_nonzero` маршрутизировать `/` и `%` через `idiv`/`imod` (с соблюдением `RuntimePolicy` на `MIN / -1` и `0` на `MIN % -1`) и не считать `NonZeroI*` безопасным от переполнения в `is_safe_divisor`.

30. **[aoclang-core/src/codegen/mod.rs:10720](aoclang-core/src/codegen/mod.rs#L10720)** — **`stmt_list_always_returns` опускает `no_return_call` после `match` и длинных (>32 ветвей) `if/elif/else`, вызывая `rustc E0308`.**
    - **Условие → Ожидаемое / Фактическое:** В сгенерированном Rust такие конструкции не имеют финального `else`, поэтому `rustc` считает их тип `()` и отвергает функцию под `forbid_implicit_panics`.
    - **Исправление:** Возвращать `true` для `If` только при `arms.len() <= 32` (или генерировать финальный `else`), а для `Match` — только при гарантированно исчерпывающей ветке `else` в сгенерированном Rust.

31. **[aoclang-core/src/codegen/mod.rs:5474](aoclang-core/src/codegen/mod.rs#L5474)** — **`aug_assign_index` молча теряет запись в смешанных цепочках `arr[0].xs[1] += 5`, а `aug_assign_attr` дважды вычисляет получатель с побочным эффектом (`arr[bump()].x += 5`).**
    - **Условие → Ожидаемое / Фактическое:** Запись в `arr[0].xs[1] += 5` выполняется во временную копию и пропадает; `bump()` вызывается дважды.
    - **Исправление:** Добавить `AugStep::Attr` и унифицировать обход произвольных цепочек `Attr`/`Index`/`Unwrap` с однократным сохранением индексов во временные переменные.

32. **[aoclang-core/src/codegen/mod.rs:6720](aoclang-core/src/codegen/mod.rs#L6720)** — **Непроверенные `as usize` в zero-copy `Slice`, `.get()` и `.split_at_checked()` усекают индексы на 32-bit/128-bit; `Slice` обходит `RuntimePolicy` и дважды вычисляет получатель.**
    - **Условие → Ожидаемое / Фактическое:** Индексы `>= 2^32` на `wasm32`/32-bit или `u128`/`i128` тихо оборачиваются через `as usize`; срез с опущенным `stop` вычисляет получатель дважды и теряет `deferred_effect`.
    - **Исправление:** Конвертировать через `usize::try_from`, замораживать получатель при эффектах и проверять границы через `self.index_oob_fail(line)` с пробросом `deferred_effect`.

33. **[aoclang-core/src/codegen/data.rs:62](aoclang-core/src/codegen/data.rs#L62)** (сиблинг: [aoclang-core/src/params.rs:937](aoclang-core/src/params.rs#L937)) — **`Bytes.push` отсутствует в `MUTATING` и `params::is_mutating_method`.**
    - **Условие → Ожидаемое / Фактическое:** `xs[0].push(1)` и `x => do: b.push(x)` генерируют неизменяемое заимствование / `Fn` вместо `FnMut` → `rustc E0596`.
    - **Исправление:** Добавить `"push"` в `MUTATING` (`codegen/data.rs:62`) и `is_mutating_method` (`params.rs:937`).

34. **[aoclang-core/src/codegen/mod.rs:533](aoclang-core/src/codegen/mod.rs#L533)** — **Захардкоженные пути `std::` ломают `#![no_std]` (`E0433`), а `std::mem::take` ломает пользовательские типы без `Default` (`E0277`).**
    - **Условие → Ожидаемое / Фактическое:** `BTreeMap`, `BTreeSet`, `CString`, `OnceCell`, `mem::take` генерируются с префиксом `std::`, а `take_common`/передача `&mut Option<T>` требует `Default` для пользовательских структур/enum.
    - **Исправление:** Использовать `core::mem::take` / `core::cell::OnceCell`, `alloc::collections::*` под `NoStd`, и `core::mem::replace(..., self.default_value(&ty))` (или `Option::take`) для типов без `Default`.

35. **[aoclang-core/src/codegen/mod.rs:10438](aoclang-core/src/codegen/mod.rs#L10438)** — **`for_slice_or_array_stmt` генерирует `for v_x in (place).iter().copied()`, затеняя `mut`-переменные неизменяемо и удерживая заимствование контейнера.**
    - **Условие → Ожидаемое / Фактическое:** Мутация переменной цикла (`E0384`), обновление внешней переменной и мутация контейнера внутри тела цикла (`E0502`) не компилируются (см. также Critical #2).
    - **Исправление:** Итерировать по индексу или присваивать временный элемент в заранее объявленные `v_x`/`v_i` с `self.stored`/`wrap_optional` (как в `for_over`).

36. **[aoclang-core/src/codegen/mod.rs:2176](aoclang-core/src/codegen/mod.rs#L2176)** — **`default_value`/`default_value_rec` генерируют `[elem; len]` для массивов не-`Copy` типов (`rustc E0277`).**
    - **Условие → Ожидаемое / Фактическое:** Локальные/польные массивы вроде `[str; 4]` или `[List<int>; 2]` не компилируются в Rust.
    - **Исправление:** При `!self.is_copy_val(elem)` генерировать `core::array::from_fn(|_| {elem_default})`.

37. **[aoclang-core/src/codegen/mod.rs:9257](aoclang-core/src/codegen/mod.rs#L9257)** — **`prefixed_brace_block` (`do`/`unsafe`/`async`) молча отбрасывает ленивые хвостовые выражения типа `Type::Never`.**
    - **Условие → Ожидаемое / Фактическое:** `res_code.value()` не эмитится для `Type::Never` — в `async`-блоке выражение не выполняется вообще, а в `do`/`unsafe` заменяется на `unreachable!()`.
    - **Исправление:** Эмитить `let _ = <res_code.value()>;` внутри блока при `res_code.ty == Type::Never` (когда `val` не временный идентификатор).

38. **[aoclang-core/src/codegen/mod.rs:10131](aoclang-core/src/codegen/mod.rs#L10131)** — **Арифметика кортежей хардкодит `i64`/`f64` в делении (`E0308` на sized-int/`f32`) и игнорирует `OverflowPolicy` в `+`/`-`/`*`/унарном `-`.**
    - **Условие → Ожидаемое / Фактическое:** `(a, b) / (c, d)` для `i32`/`f32` не компилируется, а `+`/`-`/`*` на кортежах обходят `checked`/`saturating`/`wrapping`.
    - **Исправление:** Делегировать покоординатные операции в `self.numeric_text` и хелпер унарного минуса с реальным типом координаты `elem_ty`.

39. **[aoclang-core/src/codegen/mod.rs:8866](aoclang-core/src/codegen/mod.rs#L8866)** — **`call_value` замораживает не-`Name` stateful `LocalFunc` через `Clone`, молча теряя мутации состояния замыкания.**
    - **Условие → Ожидаемое / Фактическое:** При вызове `fs[0](bump())` или `s.cb(bump())`, где аргумент имеет побочный эффект, `ByValue::snapshot` клонирует `LocalFunc`, и все мутации состояния замыкания пропадают.
    - **Исправление:** Сохранять индексы, но вызывать place-замыкание без глубокого клонирования (если аргументы не мутируют сам контейнер), синхронизировав семантику с `aoclang-wasm`.

40. **[aoclang-core/src/codegen/mod.rs:4653](aoclang-core/src/codegen/mod.rs#L4653)** — **`emit_test`, `function`, `part` и `lambda` пропускают `uninit`-guard из `module_function` → `rustc E0277` на типах без `Default`.**
    - **Условие → Ожидаемое / Фактическое:** Локальные переменные типов `ForeignRust`, `Result<T, NonDefaultErr>`, `Opaque`, `Future` внутри тестов/функций/частей/лямбд получают `Default::default()` и не компилируются.
    - **Исправление:** Вынести `uninit`-хелпер из `module_function` (`mod.rs:4538-4572`, включая `FuncTier::ExternC`) и переиспользовать во всех 5 местах (`emit_test`, `function`, `part`, оба цикла локалов лямбд в `data.rs:1735, 5209`).

41. **[aoclang-core/src/codegen/mod.rs:6970](aoclang-core/src/codegen/mod.rs#L6970)** — **Ранний рукав `ForeignRust` в `ExprKind::Attr` затеняет `data.rs:2666`, клонируя получатель, игнорируя `mutate` и пропуская экранирование ключевых слов.**
    - **Условие → Ожидаемое / Фактическое:** Ломает не-`Clone` `ForeignRust`-типы, молча теряет вложенные мутации полей и генерирует невалидный Rust на именах-ключевых словах.
    - **Исправление:** Удалить дублирующий блок в `mod.rs:6971-6982`, передав обработку `Type::ForeignRust` в `self.attr` (`data.rs:2666-2673`).

### `aoclang-aoc` (нативный рантайм и геометрия)

42. **[aoclang-aoc/src/geom.rs:2534](aoclang-aoc/src/geom.rs#L2534)** — **`linear_box_intersect_points` использует немасштабируемый `EPS` по параметру `t`, не проверяет перпендикулярные границы в `on_border` и игнорирует `border=false` для параллельных рёбер.**
    - **Условие → Ожидаемое / Фактическое:** На длинных отрезках/лучах теряются реальные пересечения или возвращаются ложные точки вне прямоугольника / на границе при `border=false`.
    - **Исправление:** Масштабировать допуск по `t` (`EPS / dx.hypot(dy).max(1.0)`), для параллельных slab проверять `if border { q < -EPS } else { q <= EPS }`, зажимать `pt` в `[lx-tol, rx+tol] x [ty-tol, by+tol]` и использовать точные рациональные границы при `lin.exact.is_some()`.

43. **[aoclang-aoc/src/geom.rs:2667](aoclang-aoc/src/geom.rs#L2667)** — **Квадратичные допуски `EPS * r^2` в пересечениях и касательных окружности (`linear_circle_intersect`, `circle_circle_intersect`, `tangents_from`, `tangent_lines`).**
    - **Условие → Ожидаемое / Фактическое:** При радиусах порядка `10^9` `EPS * r^2 ≈ 10^9`, из-за чего широкие секущие схлопываются в одну неверную точку, а внутренние/непересекающиеся объекты ошибочно считаются касательными.
    - **Исправление:** Перейти от сравнения квадратов с `EPS * r^2` к линейным расстояниям с линейным допуском `EPS.max(64.0 * f64::EPSILON * r_scale)` и формулой разности квадратов `(r - d) * (r + d)` без катастрофического сокращения.

### `aoclang-cli` и `aoclang-rustmeta`

44. **[aoclang-cli/src/ffi_build.rs:293](aoclang-cli/src/ffi_build.rs#L293)** (сиблинги: [aoclang-cli/src/ffi_build.rs:386](aoclang-cli/src/ffi_build.rs#L386), [aoclang-cli/src/ffi_build.rs:455](aoclang-cli/src/ffi_build.rs#L455)) — **Инъекция произвольного Rust-кода и Cargo-директив в `build.rs` через неэкранированные `link_libs` и `cxx_stdlib`.**
    - **Условие → Ожидаемое / Фактическое:** Значения из манифеста подставляются через `{}` прямо внутрь строкового литерала `println!("cargo:rustc-link-lib={}")` (тогда как строка 180 использует `{:?}`).
    - **Исправление:** Запретить управляющие символы (`\n`, `\r`, `\0`) и форматировать через `println!("cargo:rustc-link-lib={}", {:?});`.

45. **[aoclang-cli/src/targets_sys.rs:62](aoclang-cli/src/targets_sys.rs#L62)** — **Инъекция секций TOML в `.cargo/config.toml` и `Cargo.toml`/`aoclang.toml` через неэкранированные `triple`, `package.name` и ключи зависимостей.**
    - **Условие → Ожидаемое / Фактическое:** `[target.{triple}]` не экранирован (ломает JSON-пути кастомных target-spec и позволяет через `\n` инжектить `[build]\nrustc-wrapper = ...`).
    - **Исправление:** Квотировать не-bare TOML-ключи (валидируя отсутствие `\n`/`\r`), экранировать все строковые значения через `escape_toml_string` (расширив его на все control chars `< 0x20` и `0x7f`).

46. **[aoclang-cli/src/targets_driver.rs:418](aoclang-cli/src/targets_driver.rs#L418)** — **Path traversal и произвольная перезапись файлов при сборке через невалидированные `fpu-subcrate`, `linker-script`, `package.name` и ключи `[rust-dependencies]`.**
    - **Условие → Ожидаемое / Фактическое:** `Path::join` с `../` или абсолютным путём и прямой `fs::write` позволяют писать файлы за пределами `build_dir`/`project_root`.
    - **Исправление:** Валидировать эти поля как одиночные безопасные компоненты пути (без `/`, `\`, `..`, NUL), регистрировать подкаталоги драйвера в `build_dir::prepare` и использовать `write_if_changed`.

47. **[aoclang-cli/src/bundle_desktop.rs:174](aoclang-cli/src/bundle_desktop.rs#L174)** (сиблинг: `aoclang-cli/src/mobile_bundle.rs`) — **Path traversal в desktop- и mobile-бандлерах через `package.name`, `jni-package`/`bundle_id` и `jni-class`.**
    - **Условие → Ожидаемое / Фактическое:** Несанитизированные значения подставляются в `Path::join`, позволяя создавать/перезаписывать файлы вне `out_dir`.
    - **Исправление:** Валидировать `display_name` (без `/`, `\`, `..`, NUL), `jni_pkg` как dot-разделённые Java-идентификаторы и `jni_cls` как одиночный идентификатор до склейки путей.

48. **[aoclang-cli/src/bundle_desktop.rs:233](aoclang-cli/src/bundle_desktop.rs#L233)** — **Инъекция команд shell в `package_dmg.sh` и неэкранированная генерация JSON / Windows RC / XML / `.desktop`.**
    - **Условие → Ожидаемое / Фактическое:** Имя пакета/иконки без квотирования попадает в исполняемый `package_dmg.sh`, обратные слэши портят Windows `.rc`, SemVer `+build` ломает XML-версию, а `\n` позволяет инъекцию ключей в `.desktop`.
    - **Исправление:** Квотировать shell-аргументы в `package_dmg.sh` (как `mobile_bundle::shell_literal`), писать JSON через `serde_json`, парсить `(maj, min, pat)` с отсечением `-` и `+`, экранировать строки `.rc` и запрещать переводы строк в `.desktop`.

49. **[aoclang-cli/src/build_dir.rs:24](aoclang-cli/src/build_dir.rs#L24)** — **`normalized()` разыменовывает симлинк корня сборки до вызова `check()`, делая проверку `dir.is_symlink()` мёртвым кодом.**
    - **Условие → Ожидаемое / Фактическое:** Если `.aocbuild` или `--build-dir` — симлинк на существующий каталог вне проекта, `out.canonicalize()` разрешает его, и `dir.is_symlink()` на строке 43 всегда возвращает `false`.
    - **Исправление:** Перед канонизацией финального не-`CurDir` компонента `root` проверять `fs::symlink_metadata` и отклонять симлинки (сохраняя канонизацию родительских каталогов для `/tmp` → `/private/tmp` на macOS).

50. **[aoclang-cli/src/header_export.rs:178](aoclang-cli/src/header_export.rs#L178)** — **ABI-несовместимость `CStr`: C-заголовок экспортирует 8-байтный `const char*`, тогда как Rust-кодогенерация выдаёт 16-байтный fat pointer `&'static core::ffi::CStr`.**
    - **Условие → Ожидаемое / Фактическое:** Вызов экспортируемой `extern "C"` функции с `CStr` из C/C++ приводит к порче памяти/крашу.
    - **Исправление:** Удалить `"CStr" => Some("const char*")` из `map_c_type` (переводя содержащие структуры в opaque и пропуская функции с предупреждением), пока кодогенерация не понижает `CStr` в `*const c_char`.

51. **[aoclang-cli/src/header_export.rs:212](aoclang-cli/src/header_export.rs#L212)** — **Параметры-массивы `[T; N]` в C-прототипах генерируются как `T name[N]` (распадаются в `T*`), тогда как Rust передаёт `[T; N]` по значению (плюс допускается невалидный ISO C `[T; 0]`).**
    - **Условие → Ожидаемое / Фактическое:** Несовпадение ABI при вызове из C и некомпилируемый ISO C при нулевой длине массива в структуре.
    - **Исправление:** Разделить рендеринг полей структур и параметров функций (`allow_array: bool`), требовать `len > 0` для полей структур и отклонять массивы по значению в параметрах C-прототипов.

52. **[aoclang-cli/src/header_export.rs:503](aoclang-cli/src/header_export.rs#L503)** — **Структуры `@repr(transparent)` экспортируются как C `struct`-обёртки вместо `typedef`, ломая ABI на Windows x64 и 32-bit.**
    - **Условие → Ожидаемое / Фактическое:** На ряде ABI (например, возврат/передача скаляра vs 1-польной `struct` в регистрах/стеке) C-обёртка несовместима с `@repr(transparent)`.
    - **Исправление:** Обрабатывать `repr(transparent)` отдельно от `repr(C)`: находить единственное не-ZST поле и эмитить `typedef <c_type> <Name>;` (иначе — opaque с предупреждением).

53. **[aoclang-cli/src/header_export.rs:69](aoclang-cli/src/header_export.rs#L69)** — **Парсер `@repr` для `enum` отбрасывает `align(N)`, неверно задаёт размер `@repr(C, u8)` как C `enum` и пропускает `@repr(u8, align(N))`/`isize`/`usize`.**
    - **Условие → Ожидаемое / Фактическое:** Несовпадение размеров/выравнивания `enum` между C и Rust, пропуск экспортируемых enum.
    - **Исправление:** Разбивать `e.repr` по `,`, поддержать `isize`→`intptr_t` и `usize`→`uintptr_t` в `fixed_width_c_int_type` и учитывать `ReprAlignment` при генерации enum.

54. **[aoclang-cli/src/ffi_build.rs:56](aoclang-cli/src/ffi_build.rs#L56)** — **`detect_host_toolchain` не проверяет `target_os = "linux"` для `lld` и добавляет `-fuse-ld=*` в глобальные `[build] rustflags`.**
    - **Условие → Ожидаемое / Фактическое:** При наличии `lld` в `PATH` на macOS/Windows и при кросс-сборке (`wasm32`, `dev --fullstack`) сборка ломается из-за несовместимого флага линковщика.
    - **Исправление:** Ограничить автодетект `mold`/`lld` условием `cfg!(target_os = "linux")` и помещать `-fuse-ld=*` под `[target.<host-linux-triple>]` вместо глобального `[build]`.

55. **[aoclang-cli/src/manifest.rs:617](aoclang-cli/src/manifest.rs#L617)** — **`AocManifest::crt_policy()` протаскивает per-target `crt` (первого по алфавиту таргета) в глобальные `[build] rustflags` и `cc::Build`.**
    - **Условие → Ожидаемое / Фактическое:** При мультитаргетном манифесте настройка CRT одного таргета ломает сборку всех остальных таргетов.
    - **Исправление:** Ограничить глобальный `CargoConfigInputs::crt` полем `manifest.codegen.crt`, а в `build.rs` определять CRT из активного таргета или `CARGO_CFG_TARGET_FEATURE`.

56. **[aoclang-cli/src/mobile_bundle.rs:161](aoclang-cli/src/mobile_bundle.rs#L161)** — **Для iOS Simulator передаётся девайсный флаг `-mios-version-min=`, в `Info.plist` xcframework указано PascalCase имя `lib{module_name}.a` вместо `lib{crate_ident}.a`, а `min-sdk` игнорируется.**
    - **Условие → Ожидаемое / Фактическое:** Линковка iOS Simulator и сборка XCFramework/Android с кастомным `min-sdk` ломаются.
    - **Исправление:** Использовать `-mios-simulator-version-min=` для `*-sim`/`x86_64-apple-ios`, передавать `crate_ident` в `LibraryPath` и подставлять `and_cfg.min_sdk.unwrap_or(21)` в `ANDROID_API_LEVEL`.

57. **[aoclang-rustmeta/src/lib.rs:1515](aoclang-rustmeta/src/lib.rs#L1515)** — **`extract_items()` пропускает приватные модули (теряя все `pub use` реэкспорты из них), а `to_extern_crate_meta()` теряет методы реэкспортированных типов, glob- и многошаговые реэкспорты.**
    - **Условие → Ожидаемое / Фактическое:** Типичные Rust-крейты (организованные через `mod inner; pub use inner::Foo;`) экспортируются в `.aocmeta` пустыми или без методов.
    - **Исправление:** Обходить приватные модули во внутренний индекс, разрешать `pub use` (включая glob и цепочки) по публичным+внутренним элементам и алиасить методы реэкспортированных struct/enum.

### `aoclang-lsp`

58. **[aoclang-lsp/src/protocol.rs:138](aoclang-lsp/src/protocol.rs#L138)** — **`path_to_uri` не снимает Windows-префиксы `\\?\` / `\\?\UNC\` от `canonicalize()`, генерируя битые URI `file:////%3F/C:/...`.**
    - **Условие → Ожидаемое / Фактическое:** На Windows переходы к определениям между файлами возвращают невалидный URI, который клиент LSP не может открыть.
    - **Исправление:** Под `#[cfg(windows)]` снимать `\\?\UNC\` (в `//server/share/...`) и `\\?\` до нормализации слэшей и URI-кодирования.

59. **[aoclang-lsp/src/analysis.rs:4894](aoclang-lsp/src/analysis.rs#L4894)** — **`find_expr_ending_near` выбирает самый правый внутренний аргумент/индекс вместо внешнего получателя.**
    - **Условие → Ожидаемое / Фактическое:** Dot-автодополнение на `xs.map(f).`, `foo(a, b).` или `arr[idx].` определяет тип по `f`/`b`/`idx` вместо результата вызова/индексации и предлагает неверные методы.
    - **Исправление:** Вычислять начальную колонку получателя (`recv_start_col`) и выбирать самое внешнее выражение на строке с `e.col == recv_start_col` (при простом идентификаторе без совпадения возвращать `None` для фолбэка на `lookup_var_type_in_scope`).

60. **[aoclang-lsp/src/analysis.rs:4136](aoclang-lsp/src/analysis.rs#L4136)** — **Go-to-definition для локальных переменных переходит к затенённым глобальным элементам, утекает из `part1:` в `part2:`, из `test` и завершённых блоков, и указывает `elif`-привязки на строку `if`.**
    - **Условие → Ожидаемое / Фактическое:** Навигация по локальным переменным перескакивает в чужие секции, импорты и закончившиеся блоки.
    - **Исправление:** Приоритетно использовать `good.analysis.names` + `var_lines`; в AST-фолбэке искать локальные привязки раньше глобальных/импортированных, ограничивать поиск текущей секцией/блоком, содержащим `cursor_line`, и брать `cond.expr().line` для `elif`.

### `aoclang-wasm` (интерпретатор и паритет)

61. **[aoclang-wasm/src/lib.rs:2604](aoclang-wasm/src/lib.rs#L2604)** — **`VfsGraphBuilder::visit_local` сбрасывает `next_expr_id`/`next_stmt_id` в `0` после модуля без выражений/операторов, вызывая коллизии AST ID.**
    - **Условие → Ожидаемое / Фактическое:** Если VFS-проект импортирует модуль, содержащий только определения `struct`/`enum`, `program.next_free_ids()` возвращает `(0, 0)` и перезаписывает счётчики, из-за чего последующие модули получают те же `ExprId`/`StmtId`, что и предыдущие.
    - **Исправление:** Парсить через `parser::parse_with_profile_offsets` (как в `aoclang-core/src/module_graph.rs:207`) и обновлять счётчики через `.max(...)`.

62. **[aoclang-wasm/src/eval.rs:4847](aoclang-wasm/src/eval.rs#L4847)** — **`match_pat` безусловно трактует `MatchPat::Name` как wildcard-привязку вместо сопоставления неквалифицированного unit-варианта `enum`.**
    - **Условие → Ожидаемое / Фактическое:** `match color: case Red: ... case Blue: ...` в WASM всегда попадает в первую ветку `Red` для любого значения `color` (аналогично в `collect_match_pat_names`).
    - **Исправление:** В `MatchPat::Name(name)` проверять, является ли `val` `Value::Enum(ev)`, чей `enum_defs` содержит `EnumVariantInfo::Unit` с именем `name`, и сравнивать `ev.variant == *name` без добавления в `bindings`.

63. **[aoclang-wasm/src/eval.rs:8676](aoclang-wasm/src/eval.rs#L8676)** — **Массовые операции со строками, срезами, коллекциями, сетками и графами выделяют память до `reserve_bytes` (или вообще без него) → OOM-ловушки wasm32.**
    - **Условие → Ожидаемое / Фактическое:** `split`, `lines`, `words`, `chars`, `blocks`, `Str`-срез (`eval.rs:3313` собирает весь текст в `Vec<char>`), `Grid`-методы, булевы маски (`4780`) и обходы графов могут выбить wasm32 trap в обход `MAX_SINGLE_ALLOC_BYTES`/`MAX_PART_ALLOC_BYTES`.
    - **Исправление:** Предварительно/инкрементально учитывать память через `check_single_alloc`/`reserve_bytes` (включая накладные расходы `Rc<String>`), использовать байтовый fast-path для ASCII-срезов и добавить `reserve_bytes` в операции `Grid`, масок, `collect_iter_items` и графовых алгоритмов.

64. **[aoclang-wasm/src/stdlib.rs:2670](aoclang-wasm/src/stdlib.rs#L2670)** — **`cast_value` переводит float→int через `i128`/`u128` (оборачивание вместо насыщения) и int→`f32` через `f64` (двойное округление).**
    - **Условие → Ожидаемое / Фактическое:** `inf as int` даёт `-1`, `300.0 as u8` даёт `44` вместо насыщения по правилам Rust `as`, а каст больших целых в `f32` даёт погрешность двойного округления — расхождение с нативным бэкендом.
    - **Исправление:** Кастить `f64`/`f32` напрямую в целевую ширину (`f as i8`, `f as u8`, …), а целые в `Type::F32` — напрямую в `f32`.

65. **[aoclang-wasm/src/geom.rs:2773](aoclang-wasm/src/geom.rs#L2773)** — **`eval_tuple_binop` сохраняет только `Value::Int`, тихо превращая кортежи `SizedInt` и `F32` в `f64`.**
    - **Условие → Ожидаемое / Фактическое:** Валидный типизированный код `(a, b) + (c, d)` для `i32`/`f32`-кортежей молча портит тип до `f64` и падает в дальнейших операциях.
    - **Исправление:** Поддержать в `eval_tuple_binop` `Value::SizedInt` через `sized_int_binop_with_policy` (с учётом `OverflowPolicy`) и `Value::F32` с сохранением `Value::F32`.

66. **[aoclang-wasm/src/stdlib.rs:1881](aoclang-wasm/src/stdlib.rs#L1881)** — **`solve` ($O(n^3)$, нелимитированная $O(n^2)$ матрица) и `extrapolate` ($O(n^2)$) не проверяют бюджет шагов/памяти (и `max_clique` тикает раз в $O(|P|(|P|+|X|))$).**
    - **Условие → Ожидаемое / Фактическое:** Тривиальный DoS/зависание WASM-воркера даже при малом `max_steps`.
    - **Исправление:** Прокинуть батчевый `tick_n` в `solve`, `extrapolate` и внутренний цикл `max_clique`, а в `solve` предварительно проверять `n * (n + 1) * 8` через `check_single_alloc`/`reserve`.

### `kb/rust`

67. **[kb/rust/src/seq.rs:235](kb/rust/src/seq.rs#L235)** — **`IndexList::move_after(item, item)` разрушает связи списка и выкидывает элемент из обхода.**
    - **Условие → Ожидаемое / Фактическое:** `unlink(item)` отвязывает `item`, после чего `link_after(item, item)` создаёт самоцикл `prev[item] = item`, оставляя `len()` и `is_linked(item)` истинными, но элемент исчезает из `iter()`.
    - **Исправление:** Добавить `if item == pos { return; }` сразу после `assert!`.

68. **[kb/rust/src/seq.rs:167](kb/rust/src/seq.rs#L167)** — **`IndexList::ring` оставляет sentinel `dummy` отвязанным с `next[d] = 0` → бесконечный цикл в `iter()` и устаревший `Some(0)` в `first()` (плюс `around()` утекает индекс `dummy` в линейном списке).**
    - **Условие → Ожидаемое / Фактическое:** Вызов `iter()` на кольце зацикливается навсегда, `first()` возвращает `Some(0)` даже после удаления `0` или на пустом кольце.
    - **Исправление:** Хранить флаг `circular` (и обновляемый `head: Option<usize>` для колец), ограничивать `iter()` длиной `self.len` и проверять `self.circular` в `around()`.

### `devtools` (Chrome MV3 Extension)

69. **[devtools/src/adapters/workers/wasm.worker.ts:136](devtools/src/adapters/workers/wasm.worker.ts#L136)** — **В профиле Core тесты Part 2 отбрасывают вывод `fn main()` и безусловно падают.**
    - **Условие → Ожидаемое / Фактическое:** `buildCaseExecutionResult` игнорирует `profile` и при `tc.partFilter === 2` обнуляет `rawPart1`, где лежит вывод Core-программы `fn main()`, оставляя `rawPart2 = null`.
    - **Исправление:** Передать `profileArg` в `buildCaseExecutionResult`; для `profile === 'core'` направлять единственный вывод `mainRun` в `rawPart2` при `tc.partFilter === 2`.

### `editors` (Antigravity MCP Plugin и VS Code)

70. **[editors/antigravity-plugin/ui/src/highlight.ts:4](editors/antigravity-plugin/ui/src/highlight.ts#L4)** (сиблинг: [docs/src/data/highlight.ts:4](docs/src/data/highlight.ts#L4), использование: [editors/antigravity-plugin/ui/src/main.ts:638](editors/antigravity-plugin/ui/src/main.ts#L638), [editors/antigravity-plugin/ui/src/main.ts:775](editors/antigravity-plugin/ui/src/main.ts#L775)) — **DOM XSS / инъекция HTML-атрибутов и обрезка Copy/tooltips из-за отсутствия экранирования кавычек в `escapeHtml()`.**
    - **Условие → Ожидаемое / Фактическое:** `escapeHtml` не экранирует `"` и `'`, но подставляется в 5 атрибутов в двойных кавычках (`title="..."`, `data-copy-value="..."`). Любой вывод программы или текст диагностики с `"` разрывает атрибут (позволяя инъекцию обработчиков вроде `" onmouseover="...`) и обрезает копируемое значение.
    - **Исправление:** Добавить `.replace(/"/g, '&quot;').replace(/'/g, '&#39;')` в `escapeHtml` в обоих файлах `highlight.ts` (и хранить payload для Copy в JS-мапе вместо HTML-атрибута).

71. **[editors/antigravity-plugin/server/src/server.mjs:437](editors/antigravity-plugin/server/src/server.mjs#L437)** — **Неограниченное чтение локальных файлов через `file_path`, эксфильтрация соседних `.txt` и необработанный `EACCES`.**
    - **Условие → Ожидаемое / Фактическое:** MCP-обработчики читают произвольные файлы вне `.aoc`/`.rs` без лимита размера, вызывают `tryReadSiblingInput` даже для несуществующего `file_path` с inline `code` (утекая соседний `input.txt`/`<stem>.txt` в вывод модели) и роняют запрос необработанным исключением при `EACCES`.
    - **Исправление:** Валидировать расширение (`.aoc`, `.rs`), проверять лимит размера через `stat.size` до `readFileSync`, читать соседний `.txt` только если исходный файл существует (тоже с лимитом размера), опционально ограничивать корнями проекта и ловить `fs`-ошибки в `try/catch`.

72. **[editors/antigravity-plugin/server/src/server.mjs:103](editors/antigravity-plugin/server/src/server.mjs#L103)** — **Сброс `wasmMod = null` при WASM-трапе не восстанавливает инстанс из-за кэша ESM-модулей Node.js.**
    - **Условие → Ожидаемое / Фактическое:** После `wasmMod = null` (`server.mjs:346`) повторный `await import(...)` возвращает тот же закэшированный синглтон `aoclang_wasm.js`, где `initSync` сразу возвращает прежний отравленный `wasm` (`if (wasm !== undefined) return wasm;`). Сервер навсегда остаётся сломанным.
    - **Исправление:** Запускать WASM-вызовы в `worker_threads` Worker с перезапуском воркера после любого трапа (либо создавать свежий `WebAssembly.Instance` мимо кэша синглтона).

73. **[editors/vscode/extension.js:694](editors/vscode/extension.js#L694)** — **`shellQuote` + `terminal.sendText` полностью ломает `aoclang.runFile` в Windows PowerShell и уязвим к инъекции команд.**
    - **Условие → Ожидаемое / Фактическое:** В PowerShell команда `"C:\...\aoc.exe" "run" "file.aoc"` без оператора `&` — это строковый литерал, а не запуск; кроме того, в двойных кавычках PowerShell/cmd и fish раскрываются `$(...)`, `%VAR%`, переводы строк и обратные слэши из пути файла.
    - **Исправление:** Заменить `shellQuote` + `sendText` на `vscode.Task` с `vscode.ProcessExecution(cli, args, { cwd })` (или `createTerminal({ shellPath: cli, shellArgs: args })`) для передачи `argv` напрямую без shell.

---

## MEDIUM (105)

### `aoclang-core` — фронтенд

74. **[aoclang-core/src/types.rs:536](aoclang-core/src/types.rs#L536)** — `TypeTable::bind` на `Opt` отвергает `Flex::CharLit` для `char?`/`&str?` и пропускает проверку границ целых для `Opt<Var>`. **Исправление:** Обработать `Flex::CharLit` аналогично строке 581 и вызывать `check_int_lit_bounds` перед фолбэком на `default`.
75. **[aoclang-core/src/parser.rs:3234](aoclang-core/src/parser.rs#L3234)** — Follow-set в `pipe_rhs` не содержит `?` и `as`, ломая `x |> (f(it))?` и `x |> (it + 1) as f64`. **Исправление:** Добавить `"?"` в исключения пунктуации и `&& !self.at_as_kw()`.
76. **[aoclang-core/src/parser.rs:3401](aoclang-core/src/parser.rs#L3401)** — `at_struct_lit_brace` принимает только `Tok::Ident`, отвергая литералы структур, начинающиеся с Core-ключевого слова (`Event { type: 1 }`). **Исправление:** Разрешить также `Tok::Kw(w)` из `CORE_KEYWORDS` (как в `field_ident`).
77. **[aoclang-core/src/parser.rs:4270](aoclang-core/src/parser.rs#L4270)** — Лексер не сверяет пары открывающих/закрывающих скобок, `collect_raw_macro_args` молча глотает файл при непарных скобках до EOF (в `const` без ошибки), а `parse_attrs` игнорирует `[`/`{`. **Исправление:** Хранить тип скобки в `GroupKind::Bracket(char)`, возвращать `CompileError` на несовпадении/незакрытом стеке в `collect_raw_macro_args` и отслеживать `[`/`{` в `parse_attrs`.
78. **[aoclang-core/src/module_graph.rs:104](aoclang-core/src/module_graph.rs#L104)** — `load_module_graph_with_overlay` канонизирует `entry_file` через `fs::canonicalize`, а `resolve_local_path` — через `module_path` (который ещё и не сворачивает `..` через несуществующие каталоги), ломая детектор циклов для несохранённых файлов в LSP под симлинками. **Исправление:** Использовать `module_path(entry)` везде и лексически нормализовать `.`/`..` в `module_path`.
79. **[aoclang-core/src/hir.rs:133](aoclang-core/src/hir.rs#L133)** — `HirType::is_scoped_borrow` пропускает `Array`, `Dict`, `Future` и generic-аргументы `Struct`/`Enum`/`ForeignRust`, а проверка `E_SCOPED_BORROW_ESCAPE` не проверяет поля `TopItem::Enum` и `TopItem::Union`. **Исправление:** Расширить рекурсию `is_scoped_borrow` и добавить проверку `Enum`/`Union`.
80. **[aoclang-core/src/meta.rs:510](aoclang-core/src/meta.rs#L510)** — `estimated_primitive_layout` выдаёт `(8, 8)` для fat pointer `&str` и игнорирует 32-битную ширину указателя для `isize`/`usize`/указателей в `.aocmeta`. **Исправление:** Передавать `pointer_width_bytes` (`StrSlice` → `(2*ptr, ptr)` или `None`, указатели/size → `(ptr, ptr)`).
81. **[aoclang-core/src/directives.rs:68](aoclang-core/src/directives.rs#L68)** — `directives::prepare` неверно разбирает `extern fn`, VBA `Property`, VBA `Rem`-комментарии и `#define NAME//comment`, молча эскалируя аннотацию функции на весь файл или отклоняя валидный код. **Исправление:** Поддержать `extern ["ABI"] fn`, VBA `Property Get/Let/Set`, `is_vba_rem` с любым whitespace/EOL и разбиение `#define` до комментария.
82. **[aoclang-core/src/hir.rs:1934](aoclang-core/src/hir.rs#L1934)** — Верификатор `E_PINNED_MOVE` пропускает `HirExprKind::Cast` и подвыражения в `Assign.targets`/`AugAssign.target`. **Исправление:** Добавить `HirExprKind::Cast` в `check_pinned_expr` и хелпер `check_pinned_place` для целей присваивания.

### `aoclang-core` — вывод типов, `params`, `web_taint`, `driver`, `bounds`, `collections`, `geom`, `dataset`

83. **[aoclang-core/src/infer/mod.rs:5936](aoclang-core/src/infer/mod.rs#L5936)** — Проверка диапазона в `int_lit_exprs` смотрит на `flex` корня union-find вместо собственных `(neg, mag)` каждого литерала (игнорируя `extra_lits`), пропуская переполненные `i64`-литералы в `rustc`. **Исправление:** Сохранять `(neg, mag)` каждого литерала в `int_lit_exprs` и проверять их индивидуально в `finish()`.
84. **[aoclang-core/src/infer/mod.rs:7919](aoclang-core/src/infer/mod.rs#L7919)** (сиблинг: [aoclang-core/src/infer/mod.rs:9541](aoclang-core/src/infer/mod.rs#L9541)) — `TypedAssign` и `Cast` передают пустой `HashMap::new()` в `resolve_type_expr`, отвергая локальные аннотации и `as`-приведения к generic-параметрам `T`. **Исправление:** Добавить `scope_generics_map(scope)` из `impl_method_generics` + `fn_sigs` и передавать его в обоих местах.
85. **[aoclang-core/src/infer/mod.rs:9840](aoclang-core/src/infer/mod.rs#L9840)** — `try_expr` (`?`) не снимает `nonnull` (как это делают `!`, `??`, `if v = x`), ложно отвергая `x?` на проверенных `Opt<T>` и преждевременно фиксируя `Type::Var` в `Result`. **Исправление:** Временно снимать `n` из `nonnull` на клонированном `state` при проверке `inner`.
86. **[aoclang-core/src/infer/mod.rs:6180](aoclang-core/src/infer/mod.rs#L6180)** — `has_explicit_sig` пусто-истинна на пустом `FnSig::default()` для неаннотированных приватных `impl`-методов, скрывая диагностику неразрешённых типов и утекая `Type::Var` как `()`. **Исправление:** Требовать `s.sig.params.len() == params.len()`.
87. **[aoclang-core/src/infer/mod.rs:10207](aoclang-core/src/infer/mod.rs#L10207)** — Операторы сдвига `<<`, `>>` на 1-м проходе преждевременно фиксируют свободные `Type::Var` к `Int`/`right_kind`, ломая полиморфные хелперы для sized-int и `Bits`. **Исправление:** Откладывать фиксацию свободных `Type::Var` на 1-м проходе и не привязывать тип `lhs` к `right_kind`.
88. **[aoclang-core/src/params.rs:518](aoclang-core/src/params.rs#L518)** (также [aoclang-core/src/codegen/data.rs:2417](aoclang-core/src/codegen/data.rs#L2417), сиблинг: [aoclang-core/src/params.rs:1036](aoclang-core/src/params.rs#L1036)) — `walk_statements_scoped`, `walk_targets`, `collect_free_captures_stmts_full` и `lambda_mutates_var` пропускают цели `StmtKind::TypedAssign` (`x: T = ...`), классифицируя мутирующие замыкания как `FnPtr` и ломая сборку `rustc`. **Исправление:** Обрабатывать не-`let` `TypedAssign` во всех четырёх обходах и помечать `lambda_has_capture` в `bind_target_mode`.
89. **[aoclang-core/src/infer/web_taint.rs:812](aoclang-core/src/infer/web_taint.rs#L812)** — `stmts_first_transitive_taint` и обходы `Do`/`Unsafe`/`Async`-блоков игнорируют `TypedAssign.name` и `TypedAssign.ty`, пропуская секретные имена и `@server_only`-типы в клиентских телах. **Исправление:** Проверять `is_secret_ident(name)` и `type_expr_is_server_only(ty)` для `TypedAssign` и обходить блоки через `stmts_direct_taint_reason`.
90. **[aoclang-core/src/infer/web_taint.rs:1085](aoclang-core/src/infer/web_taint.rs#L1085)** — `compute_server_only` передаёт пустой `root_local_imports` и не включает `server_only_local_mods`, групповые Rust-импорты (`rust::std::{fs}`) и FFI-импорты, записывая ложный `effects.server_only = false` в `.aocmeta`. **Исправление:** Передавать `root_local_imports` и включать `server_only_local_mods` в итоговый предикат.
91. **[aoclang-core/src/infer/driver.rs:1558](aoclang-core/src/infer/driver.rs#L1558)** — `ExprKind::Method` пропускает проверки `@isr` (`uses_alloc`/`uses_fpu`) и isolated-FPU, оба `Call`/`Method` пропускают `caller_irql >= 2` для транзитивно блокирующих вызовов, а `TopItem::Impl` не валидирует `@irql(...)`. **Исправление:** Вынести единый хелпер проверки вызовов для `Call` и `Method` и валидировать `@irql` в `TopItem::Impl`.
92. **[aoclang-core/src/infer/bounds.rs:1051](aoclang-core/src/infer/bounds.rs#L1051)** — Затенённые `Set<T>`-ограничения (`filter`/`partition` без `Ord`), недостающие bounds (`Dict.update`, `Set.join`, `AugAssign` над `Set`, `Ptr`/`NonNull` `.as_ref`/`.as_mut`) и лишний `Ord` на `fixpoint`/`cycle` (отвергает `f64`). **Исправление:** Отделить `Type::Set` в строке 1051, добавить недостающие трейт-границы и разделить `fixpoint` (`PartialEq + Clone`) и `cycle` (`AocCmp + Clone`).
93. **[aoclang-core/src/infer/collections.rs:5748](aoclang-core/src/infer/collections.rs#L5748)** — `solve` и `extrapolate` принимают произвольные sized-числа в `infer`, тогда как кодогенерация вызывает только `i64`/`f64`-хелперы → ошибка `rustc`. **Исправление:** Ограничить `Type::Int | Type::Float` в `infer` либо конвертировать в `codegen/data.rs:4771`.
94. **[aoclang-core/src/infer/collections.rs:4625](aoclang-core/src/infer/collections.rs#L4625)** — `period_len`/`period`/`rotate_to`, `rle`, `fixpoint` и маски `==`/`!=` добавляют `cmp_sites` (`AocCmp`) вместо `eq_sites` (`PartialEq`), ложно отвергая `PartialEq`-структуры. **Исправление:** Использовать `eq_sites` везде, где нужен только `==`/`!=` (оставив `cmp_sites` для `cycle` и операторов порядка).
95. **[aoclang-core/src/infer/geom.rs:61](aoclang-core/src/infer/geom.rs#L61)** — `infer/geom.rs` принимает произвольные sized-числа (`i32`/`u32`/`f32`), а `codegen/geom.rs` поддерживает только `i64`/`f64` → некомпилируемый Rust. **Исправление:** Ограничить `infer/geom.rs` до `Int | Float` или привести любые числовые типы через `as f64` в `codegen/geom.rs`.
96. **[aoclang-core/src/infer/geom.rs:726](aoclang-core/src/infer/geom.rs#L726)** — `check_intersect_pair` жадно унифицирует `(AABox(2), Var)` с `AABox(2)`, ломая полиморфные вызовы `Rect.intersect(x)` с `Segment`/`Ray`/`Line`/`Circle`. **Исправление:** Ограничить жадный рукав только `(AABox(3), Var)`, оставив 2D-случай на `self.silent()`.
97. **[aoclang-core/src/infer/dataset.rs:116](aoclang-core/src/infer/dataset.rs#L116)** — `dataset_compare` затеняет исходные типы результатом `resolved_fresh` до унификации с элементом списка, ломая приведение flex-литералов (`[1.5, 2.5] > 2`, `"ab".chars() == "a"`). **Исправление:** Сохранить `raw_left`/`raw_right` до `resolved_fresh` и унифицировать элемент с ними (как в `dataset_binary`).

### `aoclang-core` — кодогенерация

98. **[aoclang-core/src/codegen/mod.rs:6816](aoclang-core/src/codegen/mod.rs#L6816)** — `StrSlice.as_str()` на нелитеральном `&str` генерирует нестабильный `(&str).as_str()` (`rustc E0658`). **Исправление:** При `recv_ty == Some(Type::StrSlice)` возвращать `r` напрямую.
99. **[aoclang-core/src/codegen/mod.rs:8195](aoclang-core/src/codegen/mod.rs#L8195)** — `tap(val, cb)` оборачивает временное значение в `Code::owned` вместо `Val::Place`, перемещая не-`Copy` значение в `Some(tmp)` до возврата `tmp` (`rustc E0382`). **Исправление:** Передавать `Val::Place(tmp.clone())` в `self.stored`.
100. **[aoclang-core/src/codegen/mod.rs:5840](aoclang-core/src/codegen/mod.rs#L5840)** — Отсутствие `self.stored(...)` для optional-приведения ломает `rustc E0308` на `Result<T?, E>.unwrap_or`, записи `T` в `[T?; N]`/`&mut [T?]` и операциях с `Dict<K?, V>` по ключу `K`. **Исправление:** Пропустить ключи `Dict`, элементы `Array`/`Slice` в `store_index` и аргумент `Result.unwrap_or` (`data.rs:3623`) через `self.stored(...)`.
101. **[aoclang-core/src/codegen/data.rs:3839](aoclang-core/src/codegen/data.rs#L3839)** — `len(s)` для `Type::StrSlice` возвращает число байт UTF-8 (`.len()`) вместо числа символов (`.chars().count()`), расходясь с `len(Str)` и WASM на не-ASCII тексте. **Исправление:** Расширить ветку на `Type::Str | Type::StrSlice =>`.
102. **[aoclang-core/src/codegen/mod.rs:4238](aoclang-core/src/codegen/mod.rs#L4238)** — `TopItem::Enum` не получает `#[serde(with = "...")]` при `json_i64 = "string"`, `web.rs` не распознаёт `Option<i64>`/`Opt<i64>`, а optional `serde(with)`-поля не получают `#[serde(default)]`. **Исправление:** Применить `web::field_serde_with_attr` к полям вариантов `Enum`, поддержать `Option`/`Opt` и генерировать `#[serde(default, with = "...")]`.
103. **[aoclang-core/src/codegen/data.rs:3835](aoclang-core/src/codegen/data.rs#L3835)** — Незамороженные выражения с отложенными эффектами вычисляются несколько раз (или 0 раз) в `len(Grid)`, `!alloc` `divmod` и `min`/`max(list/set, scalar)`. **Исправление:** Привязывать аргумент во временную переменную до повторного использования/замыкания.
104. **[aoclang-core/src/codegen/mod.rs:10369](aoclang-core/src/codegen/mod.rs#L10369)** — `Pow` (`**`) для sized-int приводит показатель через `as u32`, молча оборачивая отрицательные и `> u32::MAX` степени (расхождение с `ipow` и WASM). **Исправление:** Конвертировать показатель через `u32::try_from` с обработкой отрицательных/переполненных степеней по `RuntimePolicy`.
105. **[aoclang-core/src/codegen/mod.rs:2089](aoclang-core/src/codegen/mod.rs#L2089)** — `default_value_rec` для `union` расходится с `TopItem::Union` в обёртке `ManuallyDrop` (`E0308`), а `is_copy_val` игнорирует generic-аргументы структур/enum (`E0507`/`E0277`). **Исправление:** Использовать единый `self.is_copy_val`, рекурсивно проверяющий `args.iter().all(|a| self.is_copy_val(a))`.
106. **[aoclang-core/src/codegen/mod.rs:3930](aoclang-core/src/codegen/mod.rs#L3930)** — `emit_imported_module` пропускает `use {trait} as _;` для импортов `rust::`-трейтов в подмодулях (`E0599`) и `Box`/`BTreeMap`/`BTreeSet` в `NoStd`+`alloc` прелюде подмодулей. **Исправление:** Вынести генерацию trait-импортов и `alloc`-прелюда в общие хелперы для корня и подмодулей.
107. **[aoclang-core/src/codegen/data.rs:2772](aoclang-core/src/codegen/data.rs#L2772)** — `method()` (и `collection_builtin` на строке 3760) отключает `snapshot` для всех значений `Type::Func`, вызывая `rustc E0502` на `xs.insert(0, xs[0])`. **Исправление:** Пропускать `snapshot` только для inline не-stored лямбд.
108. **[aoclang-core/src/codegen/mod.rs:5032](aoclang-core/src/codegen/mod.rs#L5032)** — `with_loop_strings` вставляет объявления кэшей в `self.out` через `insert_str` без сдвига `self.rs_line` и уже записанных `.aocmap` spans/symbols, ломая sourcemaps. **Исправление:** Считать число вставленных `\n`, инкрементировать `self.rs_line` и сдвигать записи `.aocmap`, добавленные внутри цикла.

### `aoclang-rt-{core,alloc,std}` и `aoclang-aoc`

109. **[aoclang-rt-alloc/src/lib.rs:29](aoclang-rt-alloc/src/lib.rs#L29)** (сиблинг: [aoclang-rt-std/src/vis.rs](aoclang-rt-std/src/vis.rs)) — Безусловный `AtomicU64` ломает сборку на поддерживаемых 32-битных таргетах без 64-битных атомиков (`thumbv7em-*`, `riscv32imac-*`, `arm-linux-androideabi`). **Исправление:** Использовать `AtomicUsize` в `aoclang-rt-alloc` и насыщаемый `AtomicU32` в `vis.rs`.
110. **[aoclang-rt-core/src/lib.rs:195](aoclang-rt-core/src/lib.rs#L195)** (также [aoclang-wasm/src/stdlib.rs:69](aoclang-wasm/src/stdlib.rs#L69)) — Рассинхрон `MIN.rem_trunc(-1)`: `$try_rem_trunc` в `aoclang-rt-core` падает с ошибкой переполнения, а `aoclang-wasm` и `$try_imod` возвращают `0`. **Исправление:** Добавить `if b == -1 { return Ok(0); }` в `$try_rem_trunc` (либо согласовать оба бэкенда).
111. **[aoclang-rt-core/src/lib.rs:99](aoclang-rt-core/src/lib.rs#L99)** — `trap_abort()` на non-wasm32 вызывает раскручивающий `panic!` вместо немедленного abort, нарушая контракт `RuntimePolicy::TrapAbort` при `panic = "unwind"`. **Исправление:** Паниковать внутри `extern "C" fn` (в Rust 2024 гарантирует немедленный abort в `#![no_std]`).
112. **[aoclang-rt-core/src/lib.rs:108](aoclang-rt-core/src/lib.rs#L108)** (сиблинг: `aoclang-rt-alloc/src/rt.rs`) — `fail_core` и `fail_alloc` сворачивают `RuntimePolicy::Exit101` в `panic!`, обходя `RuntimeSink`, `vis::flush()` и `exit(101)` в `Profile::Core`. **Исправление:** Добавить `#![no_std]` хук-обработчик ошибок в `aoclang-rt-core`, регистрируемый `aoclang-rt-std`.
113. **[aoclang-rt-alloc/src/lib.rs:424](aoclang-rt-alloc/src/lib.rs#L424)** (также [aoclang-aoc/src/rt.rs:434](aoclang-aoc/src/rt.rs#L434)) — Реентеральное клонирование `LocalFunc0..12` и `Func0..12` паникует сырым `BorrowError` в `RefCell::clone`/`borrow()`, обходя `on_reentrant` и `RuntimePolicy`. **Исправление:** Использовать `try_borrow()` с вызовом `on_reentrant(line)` / `fail_kind(ReentrantBorrow)` при ошибке.
114. **[aoclang-rt-alloc/src/seq.rs:1029](aoclang-rt-alloc/src/seq.rs#L1029)** — `try_windows`, `join_chars` и `join_any` выполняют квадратичные аллокации в обход `max_single_alloc_bytes`, а `join_chars` паникует с `capacity overflow` при `cap > isize::MAX`. **Исправление:** Проверять суммарный объём через `try_check_alloc` и использовать `try_vec_with_capacity` / `try_reserve`.
115. **[aoclang-aoc/src/geom.rs:2360](aoclang-aoc/src/geom.rs#L2360)** — Неполный фикс Н-06: `point_on_linear2`, `linear_intersects` и `linear_intersect_point` по-прежнему масштабируют перпендикулярный допуск на `EPS * length` / `EPS * ||q - p||`, давая ложные пересечения на координатах `10^9`. **Исправление:** Использовать `linear_float_tol(...)` во всех трёх функциях.
116. **[aoclang-aoc/src/sim.rs:117](aoclang-aoc/src/sim.rs#L117)** (также [kb/rust/src/math.rs:181](kb/rust/src/math.rs#L181) и `aoclang-wasm/src/stdlib.rs`) — `solve` / `solve_linear` выбирает `NaN` ведущим элементом через `total_cmp`, и `NaN <= eps` даёт `false`, возвращая `Some([NaN/inf, ...])` вместо `None`. **Исправление:** Отклонять не-конечные входы в начале, проверять `!rel.is_finite() || rel <= eps` и конечность результата перед `Some(...)`.
117. **[aoclang-aoc/src/bits.rs:1586](aoclang-aoc/src/bits.rs#L1586)** — `Bits::bits` выделяет до 2 GiB без проверки `max_single_alloc_bytes` (нарушая лимит 1 GiB и паникуя с `capacity overflow` на 32-bit). **Исправление:** Добавить `bits_at(line)` с `try_check_alloc`/`try_vec_with_capacity` и передавать `line` из кодогенерации.

### `aoclang-cli` и `aoclang-rustmeta`

118. **[aoclang-cli/src/header_export.rs:598](aoclang-cli/src/header_export.rs#L598)** — Неэкранированные поля манифеста допускают инъекцию в `#include`/C/C++/Rust/Kotlin/INF, а хелперы идентификаторов пропускают ведущие цифры и пустые строки (`2026-lib`). **Исправление:** Валидировать поля на границе манифеста, санитизировать идентификаторы и экранировать комментарии/строки.
119. **[aoclang-cli/src/build_dir.rs:107](aoclang-cli/src/build_dir.rs#L107)** — Многосистемный lock-free `build_dir::check()` гоняется с конкурентными обновлениями `project_lock.rs`, удалением конфига и холодной записью `.aoclang-build`. **Исправление:** Делать один `symlink_metadata`, обрабатывать `NotFound` как отсутствие файла, атомарно писать `.aoclang-build` и координироваться с `.aoc-project-lock.guard`.
120. **[aoclang-cli/src/header_export.rs:184](aoclang-cli/src/header_export.rs#L184)** — Префикс `const ` для `*const` выдаёт неверную константность (`const uint8_t**` вместо `uint8_t* const*`) и невалидный дубль `const const` для вложенных указателей. **Исправление:** Если `inner_c.ends_with('*')`, возвращать `format!("{inner_c} const*")`, иначе `format!("const {inner_c}*")`.
121. **[aoclang-cli/src/targets_driver.rs:76](aoclang-cli/src/targets_driver.rs#L76)** — `driver_rustflags_for_triple()` выдаёт несуществующую фичу `+soft-float` для RISC-V вместо `-f,-d`, оставляя аппаратный FPU включённым при `fpu = "forbid"`. **Исправление:** Выделить ветку `riscv*` с `target-feature=-f,-d`.
122. **[aoclang-cli/src/targets_driver.rs:145](aoclang-cli/src/targets_driver.rs#L145)** — `driver_blocks()` отбрасывает ключи `[targets.<triple>]`, теряя драйверные флаги или дублируя `rustflags` совместно с `targets_sys.rs`. **Исправление:** Сохранять ключ таблицы и использовать его как fallback-трипл (как в `targets_sys.rs:91`), не дублируя `target_cfg.rustflags`.
123. **[aoclang-cli/src/manifest.rs:327](aoclang-cli/src/manifest.rs#L327)** — `.try_into().ok()` молча отбрасывает целые секции `[profile.release]` и `[targets.*]` при ошибке типа поля, а `cmd_check --stdin` игнорирует `opts.target` и проглатывает сломанный манифест. **Исправление:** Валидировать эти секции в `load_manifest()` с возвратом `Err` и пробрасывать ошибки манифеста в `cmd_check --stdin`.
124. **[aoclang-cli/src/lib.rs:1139](aoclang-cli/src/lib.rs#L1139)** — Именованные `--target`-переопределения затираются первым по алфавиту сиблингом с тем же триплом, а `fullstack` игнорирует role-override без явного `triple`. **Исправление:** Передавать `None` в `apply_triple_to_compile_options`, если таргет уже разрешён по имени, и применять именованные/ролевые переопределения поверх него.
125. **[aoclang-cli/src/fullstack.rs:694](aoclang-cli/src/fullstack.rs#L694)** — `host_triple_hint()` выдаёт невалидный трипл `"host"` на неперечисленных хостах (и путает musl/MinGW), а `find_fullstack_manifest`/`cmd_bundle` молча откатываются на `cwd` при несуществующем явном пути. **Исправление:** Запрашивать хост-трипл через `rustc -vV` (с кэшем `OnceLock`) и возвращать ошибку для несуществующего явного пути.
126. **[aoclang-rustmeta/src/lib.rs:1427](aoclang-rustmeta/src/lib.rs#L1427)** — `Item::Impl` кладёт в `pending_impls` неразрешённый `target_base` вместо `target_full`, путая методы одноимённых типов из разных модулей и теряя квалифицированные `impl`. **Исправление:** Разрешать `target_base` через `resolve_use_target` и искать сначала по `target_full`.
127. **[aoclang-rustmeta/src/lib.rs:1054](aoclang-rustmeta/src/lib.rs#L1054)** — Четыре бага экстракции в `rustmeta`: подстрочное совпадение `Copy` (`ZeroCopy`/`NoCopy`), неверная классификация типизированных/атрибутированных `self`, пути `::self` для `{self}` в `use` и неверный корень крейта через `src_path.parent().parent()`. **Исправление:** Парсить сегменты `#[derive(...)]`, проверять `rec.reference`/`rec.colon_token`, особо обрабатывать `ident == "self"` в `UseTree` и брать `.parent()` от `v["manifest_path"]`.

### `aoclang-lsp`

128. **[aoclang-lsp/src/lib.rs:500](aoclang-lsp/src/lib.rs#L500)** — Непроверенная арифметика `lsp_line + 1` / `hover.line - 1` и усечение `u64 as u32` паникуют в debug на `u32::MAX` и оборачивают строку `0` в release. **Исправление:** Использовать `u32::try_from`, `checked_add(1)` и `saturating_sub(1)`.
129. **[aoclang-lsp/src/analysis.rs:2723](aoclang-lsp/src/analysis.rs#L2723)** — Кросс-файловые `definition` и фолбэк `collect_imported_type_completions` обходят оверлей открытых буферов и читают устаревшие/отсутствующие файлы с диска. **Исправление:** Ввести `read_module_source`, проверяющий `self.buffers` / `self.documents` перед `fs::read_to_string`.
130. **[aoclang-lsp/src/analysis.rs:5712](aoclang-lsp/src/analysis.rs#L5712)** — `word_at_col` безусловно захватывает хвостовой `!`, ломая hover/definition на `opt!` и `x!=0`, а `extract_receiver_expr` отвергает `!`/`?`, ломая дополнение на `opt!.` / `res?.`. **Исправление:** Включать `!` только перед `(`, `[`, `{` (и никогда перед `=`), и разрешить постфиксные `!`/`?` в `extract_receiver_expr` (сиблинг: `protocol.rs:267`).
131. **[aoclang-lsp/src/analysis.rs:4525](aoclang-lsp/src/analysis.rs#L4525)** — `stmt_max_line` игнорирует выражения и блочные выражения (`DoBlock`/`UnsafeBlock`/`AsyncBlock`/`Match`), ломая определение области видимости, дополнение и символы документа на многострочных хвостовых выражениях. **Исправление:** Добавить `expr_max_line` и использовать его в `stmt_max_line`, `TopItem::Const` и struct-вариантах `Enum`.
132. **[aoclang-lsp/src/analysis.rs:2722](aoclang-lsp/src/analysis.rs#L2722)** — Хелперы определений в загруженных модулях (`find_in_loaded_module_rec`, `find_*_by_module_id`) пропускают проверку `allowed_roots`, обходя защиту от выхода за пределы корня проекта. **Исправление:** Вынести `is_within_allowed_roots` и проверять его перед чтением/возвратом `loaded.path`.
133. **[aoclang-lsp/src/analysis.rs:4354](aoclang-lsp/src/analysis.rs#L4354)** — `search_rust_symbol_in_dir` обходит симлинки без защиты от циклов и лимита глубины, а при отсутствии `root/src` сканирует `target/` и `.git/`. **Исправление:** Проверять `entry.file_type()?.is_dir()` (не следует за симлинками) или `visited` + лимит глубины и пропускать `target`/`.git`.
134. **[aoclang-lsp/src/rs_blocks.rs:238](aoclang-lsp/src/rs_blocks.rs#L238)** — `skip_rust_char_or_lifetime` обрабатывает только односимвольные escape после `\`, из-за чего `\xHH`/`\u{...}` оставляют закрывающий `'` и при соседнем `'"'` рассинхронизируют сканер и теряют `aoc!`-блоки. **Исправление:** Явно разбирать `\xHH` и `\u{...}` перед поиском закрывающего `'`.
135. **[aoclang-lsp/src/project.rs:437](aoclang-lsp/src/project.rs#L437)** — `resolve_project_context` протаскивает `no_std`/`alloc=false`/`[codegen]` из `aoclang.toml` в `.rs` proc-macro блоки (расхождение с `aoclang-macros`), а `to_compile_options` ставит `EntryMode::Bin` для `staticlib`/`cdylib`/`rlib` с полем `entry` (расхождение с `aoclang-cli`). **Исправление:** Для `fixed_profile` конструировать `CompileOptions::for_profile(prof)` напрямую и вычислять `crate_kind` до `entry_mode`.
136. **[aoclang-lsp/src/analysis.rs:5526](aoclang-lsp/src/analysis.rs#L5526)** — Hover возвращает `None` для `std::aoc`-builtins в профиле Core и из-за отсутствия `path_prefix.is_empty()` на шаге 3 показывает ложный hover глобальных встроенных функций на квалифицированных путях. **Исправление:** Откатываться на `CompileOptions::aoc_default()` для `ResolvedRef::Builtin`, поддержать `std::aoc` в path-hover и добавить guard `path_prefix.is_empty()` на строке 599.
137. **[aoclang-lsp/src/analysis.rs:6065](aoclang-lsp/src/analysis.rs#L6065)** — `collect_code_braces_on_line`, `strip_line_comment` и `compute_folding_ranges` игнорируют строки в одинарных кавычках `'...'`, ломая дополнение типов после `'{'` и свёртку кода после `'//'`. **Исправление:** Отслеживать `in_quote: Option<char>` для `"` и `'` во всех трёх сканерах.
138. **[aoclang-lsp/src/analysis.rs:756](aoclang-lsp/src/analysis.rs#L756)** — Автодополнение раскрывает приватные импортированные `impl`-методы и сливает одноимённые типы разных модулей, hover/definition по `::` ищут без учёта модуля, а `hover_member` пропускает `ForeignRust`-enum. **Исправление:** Фильтровать импортированные методы по `is_pub`, добавить `resolve_enum_def_by_name` и цикл по `rm.enums` в `hover_member`.
139. **[aoclang-lsp/src/analysis.rs:3251](aoclang-lsp/src/analysis.rs#L3251)** — Hover/definition полей в struct-паттернах игнорирует struct-варианты enum (`Msg::Move { x }`), отбрасывает префиксы модулей (`m::Point { x }`) и пропускает `Match` внутри `do`/`unsafe`/`async`. **Исправление:** Различать `m::Point` и `Msg::Move`/`m::Msg::Move` при `pat_path.len() >= 2` и обходить тела блочных выражений.

### `aoclang-wasm`

140. **[aoclang-wasm/src/eval.rs:1036](aoclang-wasm/src/eval.rs#L1036)** (также [aoclang-wasm/src/stdlib.rs:1374](aoclang-wasm/src/stdlib.rs#L1374)) — Утечка разделяемого состояния `Rc<Closure>` через `captured_common`, привязки `for`/`match`, конструкторы контейнеров/enum/`Result` и `stdlib` (`rotate_val`, `permutations`, `combinations`, `subsets`) из-за отсутствия `fork_if_shared()` и раннего выхода `value.rs:959` при внешнем `strong_count == 1`. **Исправление:** Прогонять `active_common` через `.fork_closures()` в `capture_stored_lambda` и вызывать `fork_if_shared()` при клонировании элементов (рекурсивно проверяя внутренние замыкания даже при внешнем `strong_count == 1`).
141. **[aoclang-wasm/src/eval.rs:2429](aoclang-wasm/src/eval.rs#L2429)** — `exec_aug_assign` (и `read_place`/`write_place`) не диспатчит `get:{name}`/`set:{name}` для свойств `HostModule`, ломая `r.value += "!"`. **Исправление:** Перехватывать `ExprKind::Attr` для структур из `self.host_modules` в начале `exec_aug_assign` (как в `assign_target`).
142. **[aoclang-wasm/src/value.rs:2159](aoclang-wasm/src/value.rs#L2159)** — `aoc_partial_cmp_depth`/`iter` откатываются на `total_cmp` + `Rc::ptr_eq` для `Struct`, `Enum`, `Result`, `Dict`, нарушая паритет `PartialOrd` на `NaN` и `-0.0`. **Исправление:** Рекурсивно обрабатывать `Struct`/`Enum`/`Result`/`Dict` через `aoc_partial_cmp_depth` без `Rc::ptr_eq`.
143. **[aoclang-wasm/src/eval.rs:2676](aoclang-wasm/src/eval.rs#L2676)** — Трекинг живых `for`-циклов пропускает `captured_locals` сохранённых лямбд, не снапшотит rebind для `captured_locals`/`captured_common` и смешивает `CapturedCommon` с `Common` через `scope_idx: None`. **Исправление:** Добавить `LiveLoopRoot::CapturedLocal`, хранить полный `LiveLoopRoot` в `LoopSourceWatcher` и вызывать `notify_rebind` в `assign_var`/`assign_aug_var`.
144. **[aoclang-wasm/src/eval.rs:3173](aoclang-wasm/src/eval.rs#L3173)** — Унарный минус игнорирует `OverflowPolicy::Saturating` на `i64` и не поддерживает `Value::SizedInt` (и политику переполнения) на кортежах/списках (`-(1i32, 2i32)` падает в рантайме). **Исправление:** Поддержать `Saturating` на `i64` и переиспользовать общий хелпер (включая `sized_int_neg`) для элементов кортежей и списков.
145. **[aoclang-wasm/src/eval.rs:4570](aoclang-wasm/src/eval.rs#L4570)** — `apply_f32_binop` аварийно останавливается на делении/остатке на 0 и использует евклидов `fmod` вместо IEEE-754 `/` и `%`, а `apply_float_binop` вызывает `fdiv`/`fmod` даже в `NoStd` (расхождение с нативной кодогенерацией). **Исправление:** Выровнять `apply_f32_binop` и `NoStd` `apply_float_binop` с `codegen/mod.rs:10299-10335` (либо унифицировать оба бэкенда).
146. **[aoclang-wasm/src/lib.rs:2798](aoclang-wasm/src/lib.rs#L2798)** — `analyze_project_pipeline` запускает `check_wasm_native_ffi` на корневом модуле до `prune_when_program`, отвергая мёртвые платформо-зависимые ветки `when`. **Исправление:** Вызывать `prune_when_program` до `check_wasm_native_ffi` в `analyze_project_pipeline` и `analyze_pipeline`.
147. **[aoclang-wasm/src/eval.rs:6914](aoclang-wasm/src/eval.rs#L6914)** — Все 10 inline step-коллбэков в комбинаторике, `divisors`, `toposort`, `max_clique`, `period`/`period_len` пропускают `HostModule::checkpoint()` при `max_steps == u32::MAX`, ломая кооперативную отмену. **Исправление:** Вынести общий конструктор замыкания-счётчика, вызывающий `host.checkpoint()` и при `max_steps == u32::MAX`.
148. **[aoclang-wasm/src/stdlib.rs:299](aoclang-wasm/src/stdlib.rs#L299)** — `BinOp::Pow` для sized-int игнорирует `OverflowPolicy::Saturating` и падает на промежуточном переполнении `i128`/`u128` под `Wrapping`/`CargoDefault`. **Исправление:** Диспатчить `checked_pow`/`wrapping_pow`/`saturating_pow` по конкретной ширине `SizedIntKind`.

### `kb/rust`

149. **[kb/rust/src/seq.rs:93](kb/rust/src/seq.rs#L93)** — `pair_with_sum` складывает `sorted[l] + sorted[r]` в `i64` (паника в debug, оборачивание и ложный `None` в release). **Исправление:** Складывать и сравнивать в `i128`.
150. **[kb/rust/src/grid.rs:250](kb/rust/src/grid.rs#L250)** — `grid::intersect` переводит `i128` векторные произведения в `f64` до проверки `[0, 1]` (ложные пересечения непересекающихся отрезков масштаба `10^8`) и вычитает координаты в `i64`. **Исправление:** Вычитать в `i128` и проверять попадание `t_num`/`u_num` в `[0, denom]` в точной целой арифметике.
151. **[kb/rust/src/grid.rs:139](kb/rust/src/grid.rs#L139)** — `count_around` и `ray` используют непроверенное сложение `i64` (в отличие от `neighbors4`/`neighbors8`), а `ray` зацикливается на `d == (0, 0)`. **Исправление:** Использовать `checked_add` и проверять `d != (0, 0)`.
152. **[kb/rust/src/math.rs:305](kb/rust/src/math.rs#L305)** — `mat_mul` накапливает сумму `i128`-произведений без промежуточного взятия по модулю `m` (переполнение `i128`), а `mat_pow(a, 0, 1)` возвращает `1` вместо `1 % m`. **Исправление:** Редуцировать операнды и аккумулятор по `% m` внутри цикла `k` и ставить `1 % m` на диагональ.
153. **[kb/rust/src/math.rs:152](kb/rust/src/math.rs#L152)** — `math::extrapolate` молча усекает `i128` через `as i64` и вычисляет конечные разности в `i64`. **Исправление:** Вести `diff`/`coeffs` в `i128` с `checked_mul`/`checked_add` и конвертировать итог через `i64::try_from`.
154. **[kb/rust/src/math.rs:113](kb/rust/src/math.rs#L113)** — `math::crt` (а также `mat_pow`, `subtract_all`, `transpose_lines`) вызывает приватные хелперы вне тела функции, которые `build.py` `AUTO:code` не включает, делая фрагменты в `algorithms.md` некомпилируемыми. **Исправление:** Вложить приватные хелперы внутрь публичной функции `crt` (и аналогично для остальных).

### `devtools` (Chrome MV3 Extension)

155. **[devtools/src/adapters/wasmWorkerRunner.ts:302](devtools/src/adapters/wasmWorkerRunner.ts#L302)** — `kill()` во время пост-трап респавна воркера реджектит `runSuite()` вместо `{ cancelled: true }`; `dispose()` и `hasActiveSuiteRun()` гоняются с окном респавна. **Исправление:** Проверять `capturedEpoch !== this.epoch` в catch респавна, учитывать респавн в `hasActiveSuiteRun()` и завершать pending-записи в `dispose()`.
156. **[devtools/src/adapters/wasmWorkerRunner.ts:319](devtools/src/adapters/wasmWorkerRunner.ts#L319)** — `handleMessage` отбрасывает `WORKER_TRAP` для уже истёкших по таймауту `LINT`/`CHECK` (оставляя отравленный воркер привязанным), а ошибка `INIT` при тёплом респавне оставляет неинициализированный воркер. **Исправление:** Обрабатывать `WORKER_TRAP` даже при отсутствии `entry` и вызывать `terminateCurrentWorker()` при `ERROR` от `INIT`.
157. **[devtools/src/editor/typeResolver.ts:4142](devtools/src/editor/typeResolver.ts#L4142)** — Методы `Slice`/`Array` (`.len`, `.is_empty`, `.get`, `.split_at_checked`) и индексация/`for`-итерация `Bytes`/`Slice`/`Array` отсутствуют в `ReceiverKindSchema`, `builtinsCatalog` и `typeResolver` (нарушение паритета каталога из `.agents/skills/aoclang-dev/SKILL.md`). **Исправление:** Добавить `'Slice'` и `'Array'` в схемы/каталог и обработать их вместе с `'Bytes'` в индексации и `bindLoopPattern`.
158. **[devtools/src/editor/typeResolver.ts:1029](devtools/src/editor/typeResolver.ts#L1029)** — `isSymbolVisibleInScope` возвращает `true` по умолчанию для неизвестных скоупов, утекая локалы `test #N` и не-корневых VFS-модулей `module #N` в автодополнение/hover корня. **Исправление:** Возвращать `false` в ветке по умолчанию.
159. **[devtools/src/adapters/chromeStorageVault.ts:104](devtools/src/adapters/chromeStorageVault.ts#L104)** — `removeRecord` не удаляет ключи из `LEGACY_MAP_KEY`, из-за чего удалённые/вытесненные записи (в т.ч. `personalInput`) «воскресают» в `getRecord` и не освобождают квоту; `getRecord` использует `in` без проверки own-property. **Исправление:** Удалять ключ из `LEGACY_MAP_KEY[ns]` в обоих Vault-реализациях и заменить `in` на `Object.prototype.hasOwnProperty.call`.
160. **[devtools/src/adapters/chromeAocPageClient.ts:135](devtools/src/adapters/chromeAocPageClient.ts#L135)** (сиблинги: `devtools/entrypoints/background.ts:26`, `devtools/src/core/messaging/mv3Policy.ts:14`) — Префиксная проверка origin подделывается (например `https://adventofcode.com.evil.tld`), отсутствует счётчик поколений навигации (`navSeq`), `background.ts` fail-open при отсутствии `port.sender?.id`, а `isAllowedAocTabUrl` не проверяет `parsed.port === ''`. **Исправление:** Использовать `isAllowedAocTabUrl` с проверкой `parsed.port === ''`, добавить `navSeq` и fail-closed проверку `isTrustedExtensionSender`.
161. **[devtools/src/core/translator/chromeTranslator.ts:213](devtools/src/core/translator/chromeTranslator.ts#L213)** — Жёсткий 10-секундный таймаут `api.create()` не отписывает `downloadprogress` и не уничтожает поздно созданный `Translator`. **Исправление:** Охранять коллбэк флагом `settled` и вызывать `inst.destroy?.()` при позднем резолве после таймаута.
162. **[devtools/src/components/PlaygroundPane.vue:254](devtools/src/components/PlaygroundPane.vue#L254)** — Клик по вкладке свёрнутого нижнего дока дважды переключает `exampleOutputCollapsed` (`setActiveBottomTab` → `false`, затем устаревший `props.outputCollapsed` вызывает `toggleOutputCollapse` → обратно `true`). **Исправление:** Эмитить `toggleOutputCollapse` только при `!visBridge` (или перейти на явное `setOutputCollapsed(false)`).
163. **[devtools/src/composables/useStudioState.ts:915](devtools/src/composables/useStudioState.ts#L915)** — `applySnapshot` переключает `snapshot`/`dayKey` до загрузки/сброса `customTests` и `submittedAnswers`, оставляя тесты и ответы прошлого дня активными и записываемыми под новым `dayKey` во время 4 `await`. **Исправление:** Загружать все 4 записи в начальном `Promise.all` до коммита `snapshot.value = snap`.
164. **[devtools/src/composables/useStudioState.ts:1658](devtools/src/composables/useStudioState.ts#L1658)** — `killExecution()` инкрементирует `runSeq` до `wasmRunner.kill()`, из-за чего `isStillCurrent()` становится `false`, теряя `deferredLintAfterRun` и статус `'cancelled'` одиночного кейса. **Исправление:** Записывать `'cancelled'` и сбрасывать `deferredLintAfterRun` напрямую в `killExecution()`.
165. **[devtools/src/components/vis/camera2d.ts:531](devtools/src/components/vis/camera2d.ts#L531)** — `MIN_SCALE = 1e-8` не позволяет уместить и зумировать 2D-данные масштаба `i64` (`>= 1e11`), выдавая ~200 слипшихся линий сетки без подписей. **Исправление:** Понизить `MIN_SCALE` до `1e-18` и учитывать `gridStep * safetySkip` при расстановке подписей.
166. **[devtools/src/composables/useStudioState.ts:1571](devtools/src/composables/useStudioState.ts#L1571)** — `runOnPersonalInput` захватывает `code` до `fetch(input.txt)`, а VFS/профиль — после (рваный снапшот), а `onCompiled` не проверяет `exportRevision`, перезаписывая `generatedRust`/диагностику свежих правок. **Исправление:** Захватывать `code`, `projectOpts` и `exportRevision` вместе непосредственно перед `runSuite` и проверять `capturedRev === exportRevision` в `onCompiled`.
167. **[devtools/src/composables/useStudioState.ts:823](devtools/src/composables/useStudioState.ts#L823)** — Конкурентные вызовы `translateCurrentBrief` не защищены счётчиком `translateSeq`, позволяя устаревшему фолбэку перезаписать результат TranslateKit и рано сбросить `translating = false`. **Исправление:** Добавить монотонный `translateSeq` и проверять его перед каждой записью состояния.
168. **[devtools/src/components/ExampleOutputPane.vue:115](devtools/src/components/ExampleOutputPane.vue#L115)** (сиблинги: `devtools/src/components/TestBenchPane.vue:128`, `devtools/src/composables/useStudioState.ts:1951`) — `copyFullOutput` обходит `copyTextToClipboard` (ломаясь в DevTools-iframe с Permissions-Policy) и показывает «Скопировано» даже при ошибке записи. **Исправление:** Использовать `copyTextToClipboard` во всех трёх местах и показывать подтверждение только при `ok === true`.
169. **[devtools/src/components/PlaygroundPane.vue:279](devtools/src/components/PlaygroundPane.vue#L279)** — Вкладка `generated.rs` остаётся пустой, если при уже открытой вкладке сменить профиль, день, шаблон, VFS-файлы или дождаться инициализации WASM. **Исправление:** Добавить watcher на `[activeTab, wasmReady, profile, dayKey, code, projectFiles]`, эмитящий `openGeneratedRust` при `activeTab === 'rust' && wasmReady && !generatedRust`.

### `docs` (Astro Starlight портал)

170. **[docs/src/components/IdeWorkbench.astro:1223](docs/src/components/IdeWorkbench.astro#L1223)** (сиблинг: [docs/src/components/Playground.astro:1049](docs/src/components/Playground.astro#L1049)) — `hydrateFromUrl()` оставляет SSR `defaultPreset.input` или ввод предыдущего пресета, если `#code=...` share-ссылка не содержит `input`. **Исправление:** Заменить на `puzzleInput.value = parsed.input ?? '';` (и сериализовать `resolvedInput` в `TryInPlayground.astro:40`).
171. **[docs/src/grammars/aoclang.tmLanguage.json:225](docs/src/grammars/aoclang.tmLanguage.json#L225)** (также [editors/vscode/syntaxes/aoclang.tmLanguage.json:177](editors/vscode/syntaxes/aoclang.tmLanguage.json#L177), [editors/vscode/syntaxes/aoclang.injection.json](editors/vscode/syntaxes/aoclang.injection.json)) — Включаемый раньше `#operators` перехватывает голый `@`, делая подсветку `@attribute` (`storage.modifier.attribute.aoclang`) на 100% недостижимой во всех трёх TextMate-грамматиках. **Исправление:** Поднять правило `@attribute` выше `#operators` или сузить оператор до `@(?![A-Za-z_])`.

### `editors`, CI и DevContainer

172. **[.devcontainer/devcontainer.json:11](.devcontainer/devcontainer.json#L11)** — `postStartCommand` (`sh -c 'pgrep -f "astro dev" || ...'`) всегда находит собственный родительский `sh -c`, поэтому dev-сервер Astro в Dev Container никогда не запускается. **Исправление:** Заменить на `pgrep -f "[a]stro dev"`.
173. **[editors/antigravity-plugin/ui/src/types.ts:101](editors/antigravity-plugin/ui/src/types.ts#L101)** — `normalizePayload` игнорирует явный `filePath: null`, а `ontoolinput` сохраняет старый `state.payload.filePath`, навсегда утекая путь предыдущего файла в последующие inline-сессии Studio. **Исправление:** Явно обрабатывать `filePath === null` в `normalizePayload` и не пробрасывать старый `filePath` в `ontoolinput`/`ontoolresult`.
174. **[editors/vscode/extension.js:429](editors/vscode/extension.js#L429)** — Конкурентные вызовы `initLspOrFallback()` гоняются во время `await stop()`, перезаписывая `lspClient` без остановки нового и навсегда оставляя осиротевшие процессы `aoclang-lsp`. **Исправление:** Обнулять `lspClient` синхронно до `await prev.stop()` и сериализовать/охранять перезапуски через счётчик поколений `initGen`.
175. **[editors/vscode/extension.js:214](editors/vscode/extension.js#L214)** — `LspClient` не вешает обработчик `'error'` на `proc.stdin`, из-за чего `EPIPE` при раннем выходе `aoclang-lsp` кидает необработанное исключение EventEmitter. **Исправление:** Добавить `proc.stdin.on("error", (err) => this.failAndDispose(err))` сразу после `spawn`.
176. **[editors/tree-sitter-aoclang/grammar.js:261](editors/tree-sitter-aoclang/grammar.js#L261)** (сиблинги: [devtools/src/editor/aoclangLanguage.ts:183](devtools/src/editor/aoclangLanguage.ts#L183), TextMate-грамматики) — Неограниченный суффикс `!` в `mut_identifier` / подсветчиках жадно съедает `!` из `!=` без пробелов (`x!=0`, `it!=0`, `true!=false`). **Исправление:** Ограничить `!` отрицательным просмотром `!(?!=)` в CodeMirror/TextMate и разделить токен `!` / поднять приоритет `!=` в Tree-sitter.
177. **[editors/tree-sitter-aoclang/grammar.js:133](editors/tree-sitter-aoclang/grammar.js#L133)** — Tree-sitter грамматика не содержит правил для `?`, `@attr` и `#directive` (выдавая `(ERROR)`), ошибочно интерполирует `'...'`, ограничивает `template_placeholder` 9 старыми ключевыми словами и поглощает `}}` в `/[^"\\{\n]+/`. **Исправление:** Добавить недостающие правила, убрать интерполяцию из `'...'`, исключить `}` из текстового чанка и перегенерировать `src/parser.c`.
178. **[.github/workflows/docs.yml:126](.github/workflows/docs.yml#L126)** (сиблинг: [Makefile:177](Makefile#L177)) — Сборка/typecheck UI, `revisions.mjs` и `e2e.mjs` плагина Antigravity полностью отсутствуют в CI и `make ci` (плюс в `Makefile:177-179` захардкожен голый `node` вместо `$(NODE)`). **Исправление:** Добавить проверки Antigravity-плагина в CI и `make ci` и заменить `node` на `$(NODE)`.

---

## LOW (49)

### `aoclang-core`

179. **[aoclang-core/src/meta.rs:1125](aoclang-core/src/meta.rs#L1125)** — `meta::JsonParser::parse_str` не поддерживает `\b`/`\f` и суррогатные пары UTF-16 и принимает `\u+00a`. **Исправление:** Выровнять с `map.rs:399-450`.
180. **[aoclang-core/src/hir.rs:1266](aoclang-core/src/hir.rs#L1266)** — Корневой модуль и первый импортированный модуль (`m.id == 0`) оба получают `file_id = 0` в `HirProgram`. **Исправление:** Передавать `(m.id + 1) as u32`.
181. **[aoclang-core/src/lexer.rs:562](aoclang-core/src/lexer.rs#L562)** — `lex_escape` не проверяет `is_ascii_hexdigit()`, поэтому `"\x+a"` декодируется как `"\n"`. **Исправление:** Проверить `s.iter().all(char::is_ascii_hexdigit)` перед `from_str_radix`.
182. **[aoclang-core/src/infer/collections.rs:1384](aoclang-core/src/infer/collections.rs#L1384)** — `grid_index` пропускает `Type::Var(_)`/`Type::Error`, а `assign_index` для `Grid` пропускает `index_ok`/`item_ok`. **Исправление:** Добавить ветки `Var`/`Error` и guard-проверки `index_ok`/`item_ok`.
183. **[aoclang-core/src/codegen/mod.rs:8232](aoclang-core/src/codegen/mod.rs#L8232)** — Отсутствие guard для `Type::Never` в `Bytes(...)`/`Bytes::from(...)`/`Bytes::from_static(...)` даёт невалидные касты на `()`. **Исправление:** Добавить проверку `if c.ty == Type::Never`.

### `aoclang-rt-*` и `aoclang-aoc`

184. **[aoclang-rt-std/src/vis.rs:886](aoclang-rt-std/src/vis.rs#L886)** — `push_json_f64` печатает экстремальные float в фиксированном формате (до 327 байт при учёте 8 байт в `MAX_VIS_BYTES`), допуская >40× раздувание JSON. **Исправление:** Использовать экспоненциальную запись `{clean:e}` при `abs >= 1e16 || abs < 1e-6`.
185. **[aoclang-rt-std/src/web.rs:182](aoclang-rt-std/src/web.rs#L182)** — `js_i64_string_value` не защищена `target_arch = "wasm32"` и паникует при вызове на нативном хосте с `--features web`. **Исправление:** Изменить атрибут на `#[cfg(all(feature = "web", target_arch = "wasm32"))]`.
186. **[aoclang-aoc/src/geom.rs:297](aoclang-aoc/src/geom.rs#L297)** (сиблинг: `aoclang-wasm/src/geom.rs`) — Непроверенные сложения `i128` в `dot2_int`/`dot3_int` паникуют в debug на экстремальных `i64` вместо `fail(line, ...)`. **Исправление:** Использовать `.checked_add(...)` на `i128`-произведениях.
187. **[aoclang-aoc/src/input.rs:347](aoclang-aoc/src/input.rs#L347)** — `load_session` не снимает UTF-8 BOM в `session.txt` и проглатывает не-`NotFound` ошибки I/O (в отличие от `read_first`). **Исправление:** Вызывать `strip_bom` и продолжать цикл только на `ErrorKind::NotFound`.
188. **[aoclang-aoc/src/comb.rs:18](aoclang-aoc/src/comb.rs#L18)** — `try_check_comb_alloc` хардкодит `1 GiB` вместо `max_single_alloc_bytes()`, игнорируя настройку из `[codegen]`. **Исправление:** Сравнивать с `crate::rt::max_single_alloc_bytes()`.

### `aoclang-cli`

189. **[aoclang-cli/src/header_export.rs:219](aoclang-cli/src/header_export.rs#L219)** — Имена полей и параметров, совпадающие с ключевыми словами C/C++ (`default`, `class`, `new`, `long`, `template`), не экранируются. **Исправление:** Добавить `sanitize_c_ident` для полей/параметров и предупреждение для экспортируемых имён.

### `aoclang-lsp`

190. **[aoclang-lsp/src/analysis.rs:838](aoclang-lsp/src/analysis.rs#L838)** — `complete_dot` предлагает невалидный синтаксис `.0`/`.1` на кортежах (в `aoclang` используется `t[0]`). **Исправление:** Удалить рукав `Type::Tuple` в `complete_dot`.
191. **[aoclang-lsp/src/analysis.rs:4717](aoclang-lsp/src/analysis.rs#L4717)** — `collect_program_exprs` не обходит `ExprKind::TemplateArg`, теряя hover/definition внутри интерполяции для не-`Str` вызовов `parse`/`scan`/`matches`. **Исправление:** Добавить обход `literal` и `ordinary`.
192. **[aoclang-lsp/src/analysis.rs:3706](aoclang-lsp/src/analysis.rs#L3706)** — `document_symbols` и `hover_module_item_rec` индексируют устаревший `GoodSnapshot.analysis.expr_types` новыми `Expr::id` после правок с ошибками типов. **Исправление:** Отслеживать флаг `good_is_current` и читать `expr_types` только когда он `true`.
193. **[aoclang-lsp/src/analysis.rs:6732](aoclang-lsp/src/analysis.rs#L6732)** — `is_type_annotation_context` игнорирует `[`/`]`, принимая двоеточие среза `print(xs[0:` за аннотацию типа параметра. **Исправление:** Отслеживать `bracket_depth` и выходить с `false` на незакрытом `[`.
194. **[aoclang-lsp/src/lib.rs:73](aoclang-lsp/src/lib.rs#L73)** — `LspServer::run` продолжает обслуживать запросы после `shutdown` и шлёт `"id": null` в ответ на уведомления без `id`. **Исправление:** Возвращать `-32600` после `shutdown` (кроме `exit`) и отвечать только при `id.is_some()`.
195. **[aoclang-lsp/src/rs_blocks.rs:332](aoclang-lsp/src/rs_blocks.rs#L332)** — `parse_macro_inner` игнорирует обычные строковые тела `aoc!("...")`, поддерживаемые `aoclang-core`/`aoclang-macros`. **Исправление:** Добавить ветку `Some('"')`.

### `aoclang-wasm`

196. **[aoclang-wasm/src/geom.rs:3201](aoclang-wasm/src/geom.rs#L3201)** — `Line2`/`Line3` `.contains` передают `border` вместо `true` в `contains_int` (расхождение с нативным на вырожденных линиях с `border=false`). **Исправление:** Передавать `true` в строках 3201 и 3209.
197. **[aoclang-wasm/src/geom.rs:2284](aoclang-wasm/src/geom.rs#L2284)** — `GeomValue::geom_eq` использует IEEE `==` вместо `total_cmp` (расхождение с нативным `PartialEq` и собственным `impl PartialEq for GeomValue` на `NaN`). **Исправление:** Делегировать `geom_eq` в `self == other`.
198. **[aoclang-wasm/src/stdlib.rs:2608](aoclang-wasm/src/stdlib.rs#L2608)** — `parse_sized_num` вызывает `.trim()`, тогда как нативный парсинг sized-чисел пробелы отвергает. **Исправление:** Убрать `.trim()` в WASM или добавить `.trim()` в `codegen/mod.rs:8297`.
199. **[aoclang-wasm/src/stdlib.rs:146](aoclang-wasm/src/stdlib.rs#L146)** — `int_abs`/`sized_int_abs` игнорируют `forbid_implicit_panics` (ошибка на `MIN` вместо `wrapping_abs()`, как в нативном бэкенде). **Исправление:** Прокинуть `forbid_implicit_panics` в `Evaluator` и обе функции.

### `kb` и `examples`

200. **[kb/rust/src/seq.rs:61](kb/rust/src/seq.rs#L61)** — `sliding_max` паникует на `unwrap()` при `k == 0` и непустом `xs`. **Исправление:** Вернуть `Vec::new()` (или `assert!(k > 0)`) в начале.
201. **[kb/rust/src/parse.rs:94](kb/rust/src/parse.rs#L94)** — `eval_math` пропускает только пробел `0x20` (обрываясь на `\t`/`\n`), игнорирует лишние `)`/хвост и индексирует `b[*pos]` без проверки конца. **Исправление:** Использовать `is_ascii_whitespace()`, проверять `*pos < b.len()` и `assert_eq!(pos, b.len())`.
202. **[kb/rust/src/dp.rs:41](kb/rust/src/dp.rs#L41)** — `count_paths_dag` паникует с OOB на внешних соседях/цели `>= edges.len()`, допускаемых `toposort` и `count_paths_memo`. **Исправление:** Использовать `ways.get_mut(goal)` и `ways.get(n)`.
203. **[kb/rust/src/graph.rs:26](kb/rust/src/graph.rs#L26)** — `bfs_multi` не дедуплицирует стартовые вершины, раскрывая их многократно. **Исправление:** Добавлять в очередь только при `dist.insert(s, 0).is_none()`.
204. **[kb/tools/build.py:625](kb/tools/build.py#L625)** — `write_stats` генерирует сломанные 404-ссылки `/blob/<commit>` без пути файла для всех 58 строк `kb/stats.md`. **Исправление:** Ссылаться на первый файл решения или страницу задачи AoC.
205. **[kb/tools/build.py:301](kb/tools/build.py#L301)** — Регулярка `AUTO` молча пропускает маркеры с хвостовыми пробелами, а `impl_re` (`line 703`) пропускает `impl Trait for Type`. **Исправление:** Добавить `[ \t]*` в `AUTO` и опциональное `... for` в `impl_re`.
206. **[kb/tools/lint.py:51](kb/tools/lint.py#L51)** — `re.search(r"<!--.*?-->", line)` пропускает незакрытые HTML-комментарии и битый второй маркер в той же строке. **Исправление:** Проверять `("<!--" in stripped or "-->" in stripped)` как в `build.py:774`.
207. **[examples/06_fullstack_web/static/index.html:279](examples/06_fullstack_web/static/index.html#L279)** (и `examples/06_fullstack_web/src/server.aoc:55`) — При отсутствии `/app.wasm` сервер отдаёт пустой HTTP 200, а клиент показывает зелёный аудит отсутствия утечки до `WebAssembly.compile`. **Исправление:** Отдавать `404` в `server.aoc`, проверять `resp.ok` и компилировать WASM до показа зелёного бейджа.

### `devtools`

208. **[devtools/src/adapters/workers/wasm.worker.ts:436](devtools/src/adapters/workers/wasm.worker.ts#L436)** — При трапе `compiled.check_json()` блок `finally` вызывает `compiled.free()` на отравленном wasm32-инстансе. **Исправление:** Выставлять `trapped = true` в `catch` при `classifyTrap(err).isTrap`.
209. **[devtools/src/core/extractor/domExtractor.ts:252](devtools/src/core/extractor/domExtractor.ts#L252)** — `resolveYearAndDay` не валидирует диапазоны `2015..2100` и `1..25`, роняя валидацию схемы на 404/битых URL. **Исправление:** Валидировать год и день до возврата.
210. **[devtools/src/components/vis/VisCanvas2D.vue:1636](devtools/src/components/vis/VisCanvas2D.vue#L1636)** — `syncHostSize()` не вызывает `cancelCameraAnimation()`, из-за чего активная анимация перезаписывает новый масштаб старым. **Исправление:** Вызывать `cancelCameraAnimation()` при изменении размеров.
211. **[devtools/src/composables/useStudioState.ts:1471](devtools/src/composables/useStudioState.ts#L1471)** — `runExampleSuite` сбрасывает `visMaximized` только при `onlyCaseId`, оставляя его застрявшим в `true` после полного прогона без визуализации. **Исправление:** Сбрасывать при `onlyCaseId || activeBottomTab.value === 'vis'`.
212. **[devtools/src/components/PlaygroundPane.vue:412](devtools/src/components/PlaygroundPane.vue#L412)** — Клавиатурная навигация вкладок редактора хардкодит `['aoc', 'rust']`, рассинхронизируясь с VFS-вкладками (у которых нет `@keydown`). **Исправление:** Собирать список вкладок динамически и повесить `@keydown` на VFS-вкладки.
213. **[devtools/src/components/vis/VisStagePane.vue:238](devtools/src/components/vis/VisStagePane.vue#L238)** — Горячая клавиша `Space` перехватывает нажатие на сфокусированных `<button>` внутри сцены. **Исправление:** Пропускать `Space`, если `target?.closest('button, a')`.
214. **[devtools/src/composables/useStudioState.ts:1144](devtools/src/composables/useStudioState.ts#L1144)** — `setProfile` пишет в хранилище fire-and-forget в обход очереди `saveDay`/`flushPendingCodeSave`, проглатывая ошибки. **Исправление:** Хранить грязный профиль в `dirtyProfileByDay` и сохранять в `saveDay`.
215. **[devtools/src/components/ExampleOutputPane.vue:239](devtools/src/components/ExampleOutputPane.vue#L239)** — `ExampleOutputPane` (и `PlaygroundPane.vue:837,857`) не отображает и не передаёт `diag.file` при клике по ошибке компиляции в VFS-модуле. **Исправление:** Отображать `diag.file` и пробрасывать его вторым аргументом `jumpToLine`.

### `docs`

216. **[docs/src/lib/editorUi.ts:256](docs/src/lib/editorUi.ts#L256)** (и `docs/src/components/TryInPlayground.astro:173`) — При runtime-ошибке в Core-профиле показывается лишний непрерванный блок вывода, а в `TryInPlayground.astro` отсутствует `data-role="common-label"`. **Исправление:** Добавить условие `coreDirectOutput !== null` и атрибут `data-role="common-label"`.
217. **[docs/src/data/highlight.ts:452](docs/src/data/highlight.ts#L452)** (также [editors/antigravity-plugin/ui/src/highlight.ts:452](editors/antigravity-plugin/ui/src/highlight.ts#L452)) — `highlightRustCode()` ищет закрывающий `'` с `i + 2` вместо `i + 3`, ломая `'\''`, а ограничение `end - i <= 8` отвергает 5–6-значные `\u{...}`. **Исправление:** Искать с `i + 3`, расширить лимит до `11` и запретить `\n` внутри литерала.
218. **[docs/src/lib/editorUi.ts:198](docs/src/lib/editorUi.ts#L198)** (сиблинг: `editors/antigravity-plugin/ui/src/main.ts:1204`) — `Shift+Tab` в позиции `0` на пустой первой строке вычисляет `lineStart = 1` (`lastIndexOf('\n', -1)`), снимает отступ со 2-й строки и телепортирует туда курсор. **Исправление:** `const lineStart = start === 0 ? 0 : val.lastIndexOf('\n', start - 1) + 1;`.
219. **[docs/src/lib/wasmRunner.ts:313](docs/src/lib/wasmRunner.ts#L313)** — Обработчик `'error'` воркера не проверяет `activeWorker === worker`, из-за чего запоздалый `ErrorEvent` убитого воркера может убить новый. **Исправление:** Добавить `if (activeWorker !== worker) return;` в `'error'` и `'message'`.
220. **[docs/src/grammars/aoclang.tmLanguage.json:24](docs/src/grammars/aoclang.tmLanguage.json#L24)** — TextMate-грамматики не подсвечивают регистронезависимые/с пробелом `#`-директивы и считают `do` в `|> do { ... }` вызовом функции. **Исправление:** Добавить `(?i)^\s*#\s*...` и `do\b(?=\s*\{)|` в negative lookahead (во всех грамматиках и `highlight.ts:214`).
221. **[docs/src/lib/shareCodec.ts:95](docs/src/lib/shareCodec.ts#L95)** — `if (encCode)` вместо `if (encCode !== null)` не декодирует валидные share-ссылки с пустым кодом, теряя `input`, `files` и `profile`. **Исправление:** Проверять `encCode !== null`.
222. **[docs/src/components/IdeWorkbench.astro:1399](docs/src/components/IdeWorkbench.astro#L1399)** (сиблинги: `docs/src/components/Playground.astro`, `docs/src/components/IdeLauncher.astro`) — Двойной клик по кнопкам Copy/Share за 1.8 с навсегда фиксирует подпись `'Скопировано ✓'`. **Исправление:** Сохранять исходную подпись один раз и сбрасывать предыдущий таймер.

### `editors` и DevContainer

223. **[editors/antigravity-plugin/ui/src/main.ts:1244](editors/antigravity-plugin/ui/src/main.ts#L1244)** — `Cmd/Ctrl+Enter` в read-only виджете `mode: 'code'` запускает `runProgram()` и превращает его в полную Studio. **Исправление:** Игнорировать шорткат и возвращаться из `runProgram()` при `mode === 'code'`.
224. **[editors/tree-sitter-aoclang/queries/highlights.scm:48](editors/tree-sitter-aoclang/queries/highlights.scm#L48)** — В Helix (last-match-wins) правило `@type` после ALL_CAPS `@constant` полностью его перекрывает. **Исправление:** Переместить `@type` выше `@constant`.
225. **[editors/helix/install.py:262](editors/helix/install.py#L262)** — Временный `languages.toml` создаётся в `HELIX_CONFIG_DIR` вместо каталога цели симлинка → падение `EXDEV` между ФС. **Исправление:** Создавать временный файл в `HELIX_LANGUAGES_TOML.resolve().parent`.
226. **[.devcontainer/devcontainer.json:10](.devcontainer/devcontainer.json#L10)** — `postCreateCommand` вызывает сырой `wasm-pack build` вместо `bash aoclang-wasm/build-web.sh`, утекая абсолютные пути контейнера в `.wasm` и ломая `verify:wasm`. **Исправление:** Вызывать `bash aoclang-wasm/build-web.sh`.
227. **[editors/vscode/extension.js:524](editors/vscode/extension.js#L524)** — Debounced `sendSync()` при падении LSP вызывает `runFallbackCheck(doc)` напрямую в обход настройки `aoclang.diagnostics.enabled = false`. **Исправление:** Вызывать `scheduleFallbackCheck(doc, 0)` или проверять `isDiagnosticsEnabled()` в начале `runFallbackCheck`.

---

## Сомнения и вероятные дефекты (требуют уточнения контракта / среды)

- **[aoclang-core/src/parser.rs:120](aoclang-core/src/parser.rs#L120):** `peek`/`after`/`bump` вычисляют `self.toks.len() - 1` без проверки на пустой срез `&[]` (стандартный `lexer::lex*` всегда добавляет `Tok::Eof`, но публичный API `parse(&[])` паникует).
- **[aoclang-core/src/directives.rs:133](aoclang-core/src/directives.rs#L133):** `#define N 5` + `print("{N}")` не раскрывает `N` (соответствует `SPEC.md`: «вне строк и комментариев», но потенциально неожиданно для интерполяции, т.к. `interpolation_expr` перелексит без `defines`).
- **[aoclang-core/src/parser.rs:2715](aoclang-core/src/parser.rs#L2715):** В AoC-профиле `it: i64 = 1` (`TypedAssign`) обходит запрет `it = 1` в `check_target`, проверяя только `is_reserved_in_aoc` (`X`/`Y`/`Z`).
- **[aoclang-core/src/module_graph.rs:216](aoclang-core/src/module_graph.rs#L216):** Импортируемый из AoC модуль парсится с `CompileProfile::Core`, но `prune_when_program` получает `self.opts` с профилем `Aoc` (нужна проверка контракта `when profile = ...` в импортах).
- **[aoclang-core/src/infer/mod.rs:212](aoclang-core/src/infer/mod.rs#L212) / [:8809](aoclang-core/src/infer/mod.rs#L8809):** `is_copy_rec` доверяет `@derive(Copy)` без проверки `Copy`-полей (поймается в `rustc`); `define_internal` пробрасывает `lambda_of_var` только через `Lambda`/`Name`/`Call`, пропуская `IfExp`/`Match`/`DoBlock`/`Coalesce`.
- **[aoclang-core/src/infer/dataset.rs:130](aoclang-core/src/infer/dataset.rs#L130):** `dataset_compare` отвергает `Set == Set` (ошибка маски), тогда как цепочка `s1 == s2 == s3` обходит `dataset_compare` и компилируется.
- **[aoclang-core/src/codegen/mod.rs:8496](aoclang-core/src/codegen/mod.rs#L8496):** В `standalone_core && !alloc` скалярные `min`/`max` генерируют сырое `<`/`>` (расхождение с `min_val`/`max_val` на `NaN`).
- **[aoclang-rt-std/src/web.rs:170](aoclang-rt-std/src/web.rs#L170) и [aoclang-rt-alloc/src/rt.rs:502](aoclang-rt-alloc/src/rt.rs#L502):** `decode_rpc_frame` молча отбрасывает хвостовые байты после `payload_end`; `pub fn stepped_bounds` при прямом вызове с `step == 0` паникует делением на ноль.
- **[aoclang-aoc/src/geom.rs:458](aoclang-aoc/src/geom.rs#L458) / [:2254](aoclang-aoc/src/geom.rs#L2254):** `dist_3d`/`dist_arr` возвращают `NaN` вместо `+inf` на бесконечных разностях координат; для вектора направления длины `EPS < ||r|| <= sqrt(2)*EPS` доминирующая компонента может оказаться `<= EPS`, схлопывая `Line`/`Ray` в точку.
- **[aoclang-cli/src/ffi_build.rs:402](aoclang-cli/src/ffi_build.rs#L402), [aoclang-cli/src/aocmap.rs:239](aoclang-cli/src/aocmap.rs#L239), [aoclang-cli/src/lib.rs:1895](aoclang-cli/src/lib.rs#L1895):** `autocxx_build` хардкодит `src/lib.rs` при `EntryMode::Bin`; `rewrite_text_with_symbols` может повторно переписать уже замещённый `«...»`-идентификатор; `cmd_check --stdin` использует предсказуемый кэш-путь в `/tmp`.
- **[aoclang-lsp/src/lib.rs:76](aoclang-lsp/src/lib.rs#L76):** `initialize` читает только `rootUri`/`rootPath`, игнорируя `workspaceFolders`.
- **[aoclang-wasm/src/eval.rs:2068](aoclang-wasm/src/eval.rs#L2068) / [:1708](aoclang-wasm/src/eval.rs#L1708) и [aoclang-wasm/build.rs:159](aoclang-wasm/build.rs#L159):** Порядок вычисления `xs[i].field = rhs` при мутации `i` в `rhs` отличается от `codegen/mod.rs:5733`; `resolve_place` берёт `expr_type` вместо `effective_type` для ширины bitfield; `build.rs` пропускает `rerun-if-changed` для отсутствующих путей и отличается обработкой не-UTF-8 от `sync-wasm.mjs`.
- **[devtools/src/editor/CodeEditor.vue:83](devtools/src/editor/CodeEditor.vue#L83) и [devtools/src/composables/useStudioState.ts:2004](devtools/src/composables/useStudioState.ts#L2004):** `documents` Map кэширует `EditorState` с undo-историей без LRU-вытеснения; начальная загрузка настроек в `onMounted` может перезаписать ранние пользовательские клики.
- **[editors/vscode/install.py:156](editors/vscode/install.py#L156):** `--allow-headless` распаковывает расширение в `~/.vscode-server/extensions/` без обновления `extensions.json` и удаления старых версий.

---

## Пробелы охвата и заметки по правилам

- **Дизайн-правило (`font-size >= 12px`, `body == 16px`, `max(0.75rem, ...)` для `em`/`%`) и подпути `DOCS_BASE=/aoc-lang`:** статически проверены по всему CSS/Vue/Astro/MDX (нарушений не выявлено); живой рендер в headless Chrome (`getComputedStyle`) не запускался, чтобы не собирать артефакты и не нарушать read-only инвариант.
- **Кросс-платформенная сборка** (Windows, Android, iOS, 32-bit `thumbv7em`/`riscv32`) проверялась статически по исходникам и `rustc`-правилам, без реального запуска кросс-тулчейнов.
