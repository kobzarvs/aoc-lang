# Детальный план исправлений `aoc-lang`

План объединяет подтверждённые дефекты из обоих независимых ревью, отсеивает ложные срабатывания (сверенные по `SPEC.md` и журналу решений `.superpowers/sdd/2026-12-01-aoclang-front-end/progress.md`) и разбивает работу на **7 атомарных этапов (Tasks)**. Каждый этап самодостаточен, выполняется по циклу **RED → GREEN** (сначала падающий тест, затем исправление) и завершается полным прогоном проверок без коммитов (если не дана отдельная команда на коммит).

---

## Зафиксированные проектные решения перед правками

1. **Алиасинг параметра функции с переменной `common` (`add_to(xs)`):** по `SPEC.md` (раздел «Значения», стр. 151–155) в языке нет `Rc<RefCell>`, а передача одного контейнера по двум путям заимствования — ошибка компиляции (`both(best, best)`). Вызов функции, получающей поле `common` по ссылке (`Read`/`Mutate`) и одновременно обращающейся к этому же полю напрямую (при изменении хотя бы с одной стороны), отвергается на этапе компиляции в `params::aliasing_errors`.
2. **Смешивание `List` и `Set` в `-- & | ^`:** по решению из `progress.md` (стр. 94) результат имеет тип левого операнда. `[1, 2] -- {2}` остаётся списком; `{1, 2} -- [2]` и `{1, 2} | {2, 3}` возвращают `BTreeSet`. Поэлементная арифметика `{1, 2} + {3, 4}` над двумя множествами запрещается.
3. **Встраивание текста в `aoc!` и лексер `rustc`:** стандартная запись `aoc! { day01 { … } }` сохраняется, а в `extract_source` дополнительно поддерживается сырая строка `aoc! { day01 r#" … "# }` для кода с произвольными символами в комментариях `# …`. В `SPEC.md` фиксируется ограничение токенизатора Rust внутри `{ … }` и поправляется тире `—` в комментарии примера (стр. 111).
4. **Сравнение и сортировка `Float` и `Grid`:** добавляется внутренний типаж тотального порядка `AocCmp` + обёртка `OrdKey<T>` в `aoclang` (`f64::total_cmp` для дробных, `#[derive(PartialOrd, Ord, Hash, Debug)]` для `Grid`), чтобы `sorted`, `sort`, `min(key=)`, `max(key=)`, `median` и `cycle` работали для всех типов значений языка, сохраняя при этом запрет `Float`/`List` в ключах словарей и элементах множеств (`is_key_type`).
5. **Образцы цикла `for` со скобками:** явные внешние скобки `for (a, (b, c)) in …` и `for (k, (s, n)) in dict:` всегда разбирают элемент на части (`*paren == true`), задействуя `Part::ValuePath`. Запись без внешних скобок `for i, (a, b) in xs:` сохраняет семантику «номер и элемент» из таблицы `SPEC.md` (стр. 76, 80).

---

## Этап 1. Сборка workspace и вход макроса `aoc!`

**Закрываемые пункты:** конфликт `kb/rust` с workspace; отказ `rustc` на комментариях `# закрывающая скобка )` и `# … — …` до запуска лексера; неточность в `diag.rs`.

**Файлы:**
- `Cargo.toml`
- `kb/rust/Cargo.lock` (удаление лишнего lock-файла вложенного пакета)
- `aoclang-core/src/lib.rs`
- `aoclang-core/src/diag.rs`
- `SPEC.md`
- `aoclang-core/tests/end_to_end.rs`

### Шаги реализации

1. **`Cargo.toml`:**
   - Включить `"kb/rust"` в `workspace.members`:
     ```toml
     [workspace]
     resolver = "3"
     members = ["aoclang", "aoclang-core", "aoclang-macros", "examples", "kb/rust"]
     ```
   - Удалить `kb/rust/Cargo.lock`, чтобы весь workspace использовал единый корневой `Cargo.lock`, а команда `cd kb/rust && cargo test` из `kb/README.md` работала штатно.

2. **`aoclang-core/src/lib.rs` (`extract_source`):**
   - После чтения имени блока (`TokenTree::Ident`) поддержать два варианта второго токена:
     - `TokenTree::Group` с `Delimiter::Brace` — текущее поведение через `group.span().source_text()` и `block_body`;
     - `TokenTree::Literal` — разбор строкового или сырого строкового литерала Rust (`"..."`, `r"..."`, `r#"..."#` и т. д.) без внешних зависимостей; аналогично `block_body`, если сразу после открывающей кавычки идут пробелы/табы и `\n` (или `\r\n`), сдвигать начало на следующую физическую строку для совпадения нумерации строк.
   - При форме `aoc! { day01 r#" … "# }` лексер Rust не разбирает содержимое строки как Rust-токены, поэтому внутри комментариев `#` допустимы любые скобки, кавычки и Юникод (`—`, `«»`, `'`).

3. **`SPEC.md` и `aoclang-core/src/diag.rs`:**
   - В `SPEC.md` (раздел «Синтаксис»): заменить `—` на `-` в комментарии на стр. 111 (`# start проверен - внутри ветки это позиция`), чтобы пример компилировался при прямом копировании в `aoc! { … { … } }`; кратко пояснить, что внутри `{ … }` комментарии не могут содержать незакрытых скобок/кавычек и не-Rust лексем, а для произвольного текста доступна запись `aoc! { day01 r#" … "# }`.
   - В `aoclang-core/src/diag.rs` (стр. 2): уточнить doc-комментарий о нумерации строк в соответствии с `block_body`.

4. **Тесты (RED → GREEN):**
   - Юнит-тест в `aoclang-core/src/lib.rs` на `extract_source` с `r#"..."#` и `"..."`.
   - Сквозной тест в `aoclang-core/tests/end_to_end.rs`: программа `aoc! { day01 r#"\n    part1:\n        print(1) # скобка ) и тире —\n"# }` успешно проходит `cargo check`.

---

## Этап 2. Порядок вычисления выражений, `+=`, короткое замыкание сравнений и запись в словарь

**Закрываемые пункты:**
- `[P1]` правый операнд меняет левый до его чтения (`xs[0] + xs.pop(0)`, `print(xs[1], xs.pop(0))`, литералы контейнеров, вызовы);
- `[P1]` операция `+=` дважды вычисляет получатель и индекс (`xs[indices.pop()] += 5`);
- `[P2]` цепочка сравнений `3 < 2 < xs.pop()` вычисляет правые части без короткого замыкания;
- `[P2]` `m["missing"].append(1)` молча вставляет пустое значение через `entry().or_default()` вместо остановки.

**Файлы:**
- `aoclang-core/src/codegen/mod.rs`
- `aoclang-core/src/codegen/data.rs`
- `aoclang/src/rt.rs`
- `aoclang-core/tests/cases/review.rs`

### Шаги реализации

1. **Материализация прочитанных операндов перед последующими побочными эффектами (`codegen/mod.rs`, `codegen/data.rs`):**
   - Добавить в `Gen` вспомогательный метод `sequence(&mut self, exprs: &[&Expr]) -> (Vec<Line>, Vec<Code>)` (и парный хелпер для двух операндов `pair(&mut self, lhs: &Expr, rhs: &Expr)`):
     - Сначала вычислить `Code` для каждого операнда.
     - Проверить справа налево, есть ли у какого-либо более правого операнда `j > i` непустой `codes[j].pre` (все вызовы функций, изменяющие методы и включения порождают строки в `pre` через `self.result`).
     - Если после операнда `i` встречается непустой `pre`, а `codes[i]` ещё не заморожен в константе или собственной временной переменной `__tN` (проверка `is_frozen(&Code)` — литерал либо `Val::Owned(s)` с именем `__t…`), выпустить сразу после `codes[i].pre` строку `let mut __tK = <codes[i].value()>;` и заменить `codes[i].val` на `Val::Owned(__tK)`.
     - При отсутствии `pre` у правых операндов (99% выражений) сгенерированный код остаётся идентичным текущему.
   - Применить этот механизм в:
     - `Gen::binary` (`lhs`, `rhs`);
     - `Gen::call` (`print`, `min`/`max`), `Gen::collection_builtin`, `Gen::call_value`;
     - `Gen::call_function` — материализовать аргументы с режимами `ParamMode::Value` и `ParamMode::Read`, если правее есть аргумент с непустым `pre`; для `ParamMode::Mutate` сохранять само изменяемое место, но в `Gen::index_mut` всегда связывать вычисленный индекс во временную переменную в `pre`;
     - `Gen::method` (неизменяющий `recv` + позиционные и именованные аргументы; для изменяющего метода `recv` — место, а аргументы материализуются по порядку);
     - `Gen::values` (`list_literal`, `set_literal`, `tuple_literal`), `Gen::dict_literal`, `Gen::slice_of`, `Gen::contains`.

2. **Однократное вычисление цели и индекса в `aug_assign` (`codegen/mod.rs:842`):**
   - Разделить `Gen::aug_assign(&mut self, target: &Expr, op: BinOp, value: &Expr)` по виду `target.kind`:
     - **`ExprKind::Name(_)`:** вычислить `lhs` и `rhs` через `pair(target, value)`, применить `binary_text` и сохранить через `self.store(target, ...)`.
     - **`ExprKind::Index { .. }`:**
       1. Развернуть цепочку вложенных индексов `base[idx_1]…[idx_k]` от корня к листьям.
       2. Вычислить корневой контейнер (если это не просто переменная, а выражение) и каждый индекс `idx_1 … idx_k` **строго один раз** во временные переменные `__idx1 … __idxk`.
       3. Прочитать старое значение элемента `let __old = …` по сохранённым индексам (`at` для списка, `dict_at` для словаря; для некопируемых типов — `.clone()`). При этом заимствование контейнера сразу заканчивается до вычисления `value` (поэтому `xs[0] += xs.pop()` не нарушает правила заимствования Rust).
       4. Вычислить `rhs = self.expr(value)` и сформировать новое значение через `binary_text(op, &__old_code, &elem_ty, &rhs, &rhs_ty, &result_ty, target.line)`.
       5. Записать новое значение по тем же уже вычисленным `__idx1 … __idxk` (`*at_mut(...) = __new` для списка, `dict_insert(...)` для словаря).

3. **Короткое замыкание цепочек сравнений (`codegen/mod.rs:1339`):**
   - Для одиночного сравнения (`rest.len() == 1`) использовать материализацию пары операндов (`pair(first, rhs)`).
   - Для цепочки длины `rest.len() >= 2` (`e_0 op_1 e_1 op_2 e_2 … op_k e_k`) генерировать ленивое вложенное выражение с блоками:
     ```rust
     {
         <e_0.pre>
         let __c0 = <e_0.value()>;
         <e_1.pre>
         let __c1 = <e_1.value()>;
         ((&__c0) op_1 (&__c1)) && {
             <e_2.pre>
             let __c2 = <e_2.value()>;
             ((&__c1) op_2 (&__c2)) // и далее рекурсивно для op_3 … op_k
         }
     }
     ```
     Сравнение по ссылкам `(&__c_i)` избавляет от лишнего `.clone()` строк и списков, каждый промежуточный операнд вычисляется не более одного раза, а при ложном первом сравнении хвост (`xs.pop()`) не выполняется вовсе.

4. **Строгая проверка ключа при изменяющем доступе к словарю (`rt.rs`, `codegen/data.rs:175`):**
   - Добавить в `aoclang/src/rt.rs`:
     ```rust
     pub fn dict_at_mut<'a, K: Ord + std::fmt::Debug, V>(
         map: &'a mut BTreeMap<K, V>,
         key: &K,
         line: u32,
     ) -> &'a mut V {
         map.get_mut(key)
             .unwrap_or_else(|| fail(line, format!("в словаре нет ключа {key:?}")))
     }
     ```
   - В `Gen::index_mut` для `Type::Dict(..)` заменить `.entry(...).or_default()` на `*aoclang::rt::dict_at_mut(&mut {}, {}, {line})`.

5. **Тесты (RED → GREEN):**
   - `xs = [10, 30]; indices = [1, 0]; xs[indices.pop()] += 5` → `[15, 30] [1]`, а также `xs = [10, 20]; xs[0] += xs.pop()` → `[30]`.
   - `xs = [2, 4]; print(xs[0] + xs.pop(0))` → `4`; `xs = [2, 4]; print(xs[1], xs.pop(0))` → `4 2`.
   - `xs = []; print(3 < 2 < xs.pop())` → `false` без падения на `pop`.
   - `m = {"a": [1]}; m["b"].append(2)` → остановка с `"в словаре нет ключа \"b\""`.

---

## Этап 3. Потоковый анализ (`common`, `while`/`break`, `continue`) и `IfExp` с `null`

**Закрываемые пункты:**
- `[P1]` переменные `common`, заданные только внутри условной ветки (`if false: answer = 42`), считаются заданными в частях и функциях; голый `return` в `common` ломает возврат `AocCommon`;
- `[P1]` `while p == null: break` ошибочно помечает `p` проверенным на `null` после цикла (`unwrap()` на `None`);
- `[P1]` `continue` после `p = null` теряет сведение об обнулении к следующей итерации (`unwrap()` на `None`);
- `[P2]` условное выражение `p = 1 if true else null` не компилируется в `rustc`.

**Файлы:**
- `aoclang-core/src/infer/mod.rs`
- `aoclang-core/src/infer/collections.rs`
- `aoclang-core/src/codegen/mod.rs`
- `aoclang-core/tests/cases/review.rs`

### Шаги реализации

1. **Передача `FlowState` из `common` в части и функции (`infer/mod.rs:496–579`, `codegen/mod.rs:1038`):**
   - Сохранять итоговый `common_state: FlowState` после `self.block_inner(&Scope::Common, &common.body, &mut common_state)`.
   - При инициализации `state` для `Part1` / `Part2`: добавлять имя `c` из `common_names()` в `state.defined` **только если** `common_state.defined.contains(&c)`; в `state.nonnull` — если переменная задана и (`!self.common_is_optional(&c)` либо `common_state.nonnull.contains(&c)`).
   - При инициализации `state` для `function_body`: добавлять `c` в `state.defined` только при `common_state.defined.contains(&c)`; в `state.nonnull` — только при `!self.common_is_optional(&c)` (поскольку вызывающая часть могла переприсвоить опциональной общей переменной `null` перед вызовом функции).
   - В `infer/mod.rs` (`StmtKind::Return`): запретить `return` в секции `common` с понятным сообщением `"return допустим только внутри функции или части задачи (part1, part2)"` (либо возвращать `c` в `codegen`, но в `common` ранний выход оставлял бы поля `AocCommon` со значениями по умолчанию — явный запрет безопаснее и чище).

2. **Разделение нормального выхода из `while` и выхода по `break` (`infer/mod.rs:1314–1330`):**
   - Применять `else_facts` (факты из ложности условия `while`) **только к нормальному выходу по условию**, до слияния с `break_states`:
     ```rust
     let exits = self.break_states.pop().unwrap_or_default();
     let endless = always_true(cond);
     if endless && exits.is_empty() {
         return true; // бесконечный цикл без break не передаёт управление дальше
     }
     let mut after = if endless {
         exits[0].clone()
     } else {
         let mut normal = current.clone(); // состояние в заголовке при проверке условия
         for n in &else_facts {
             normal.nonnull.insert(n.clone());
         }
         normal
     };
     for exit in &exits[if endless { 1 } else { 0 }..] {
         after = FlowState::merge(&after, exit);
     }
     *state = after;
     ```
   - Использование `current` (неподвижной точки входа в заголовок `while`) вместо `merge(&entry, &body_state)` автоматически учитывает и все пути через `continue`.

3. **Учёт `continue` в неподвижной точке `while` и `for` (`infer/mod.rs`, `infer/collections.rs`):**
   - Добавить в `Infer` стек `continue_states: Vec<Vec<FlowState>>` по аналогии с `break_states`.
   - В `StmtKind::Continue` записывать `state.clone()` в `self.continue_states.last_mut()`.
   - На каждой итерации анализа тела `while` (`infer/mod.rs:1281–1313`) и `for` (`infer/collections.rs:961–996`):
     - Перед `self.block(scope, body, &mut probe)` класть пустой `Vec::new()` в `continue_states`.
     - Пусть `diverged = self.block(scope, body, &mut probe);` и `continues = self.continue_states.pop().unwrap_or_default();`.
     - Состояние конца итерации `iter_end` образуется слиянием (`FlowState::merge`) всех путей, дошедших до следующей итерации: `(!diverged).then_some(probe).into_iter().chain(continues)`.
     - Если такой путь хотя бы один, `next = FlowState::merge(&entry, &iter_end)`, иначе `next = entry.clone()`.
     - Аналогично объединять `body_state` с `continues` при расчёте состояния после цикла `for`.

4. **Кодогенерация `IfExp` с опциональным результатом (`codegen/mod.rs:1200–1219`):**
   - Вычислять обе ветки с подсказкой целевого типа `ty`:
     `let left = self.expr_as(then, Some(&ty));`
     `let right = self.expr_as(otherwise, Some(&ty));`
   - Вместо `braced(&left, level)` использовать `self.braced_as(&left, &ty, level)`, где итоговое выражение ветки проходит через `self.stored(&ty, code)`: если `is_optional(&ty)` и ветка имеет неопциональный тип (`1i64`), она заворачивается в `Some(1i64)`, а литерал `null` благодаря `hint = Some(&ty)` генерируется как `None::<T>`.

5. **Тесты (RED → GREEN):**
   - `common: if false: answer = 42` + `part1: print(answer)` → ошибка компиляции `"переменная «answer» может быть не задана в этом месте"`.
   - `p = g.find("Z"); while p == null: break; print(p[0])` → ошибка компиляции `"значение может оказаться null…"`.
   - `p = f(1); if p != null: for i in range(2): print(p + 1); if i == 0: p = null; continue` → ошибка компиляции `"значение может оказаться null…"`.
   - `p = 1 if true else null; q = null if false else "ok"; print(p, q)` → собирается и печатает `1 ok`.

---

## Этап 4. Стрелочные функции (`stored_lambdas`), режимы параметров и алиасинг

**Закрываемые пункты:**
- `[P1]` 3 сбоя кодогенерации сохранённых стрелочных функций (`HashMap` `enclosing_owner` → `E0382`, захват переменных `common` → `E0425`/`E0502`, захват `&mut`-параметра → `E0277`);
- `[P1]` обход проверки `null` у сохранённой лямбды при передаче в `map`/`filter`/`sorted(key=)` и вызове из вложенной лямбды;
- `[P1]` потеря изменений общей коллекции при передаче её в изменяющий вызов с `mem::take` (`add_to(xs)`);
- `[P2]` косвенная мутация параметра через индекс (`update(groups)` → `push(groups[0])` → `E0596`).

**Файлы:**
- `aoclang-core/src/params.rs`
- `aoclang-core/src/infer/mod.rs`
- `aoclang-core/src/infer/collections.rs`
- `aoclang-core/src/codegen/mod.rs`
- `aoclang-core/src/codegen/data.rs`
- `aoclang-core/tests/cases/review.rs`

### Шаги реализации

1. **Распространение мутации параметров по индексам (`params.rs:80`):**
   - В `params::analyze` при построении графа вызовов `edges` заменить `if let ExprKind::Name(name) = &arg.value.kind` на `if let Some(name) = place_root(&arg.value)`. Теперь `push(groups[0])` помечает параметр `groups` вызывающей функции как `ParamMode::Mutate`.

2. **Проверка скрытого алиасинга аргумента с переменной `common` (`params.rs:288`):**
   - Вычислить для каждой функции пользователя:
     - множество `common`-переменных, которые она (включая вложенные лямбды и транзитивно вызываемые функции) **читает** (`transitive_common_reads`);
     - множество `common`-переменных, которые она транзитивно **меняет на месте** (`transitive_common_muts`).
   - В `params::aliasing_errors` для каждого вызова `callee(args)` и каждого аргумента `i` с `modes[i] != ParamMode::Value`:
     - Если корень места `place_root(&args[i].value)` разрешается в текущей области видимости в общую переменную `x` (`Scope::Common`, т. е. не затенён локальной переменной/параметром или циклом):
     - Выдавать `CompileError` на строке вызова, если `callee` транзитивно меняет `x` (`transitive_common_muts.contains(x)`), либо если `modes[i] == ParamMode::Mutate` и `callee` транзитивно читает `x` (`transitive_common_reads.contains(x)`).
     - Текст ошибки: `"общий контейнер «{x}» передан параметром функции «{callee}», которая сама обращается к «{x}»"`.

3. **Полнота проверки `null`-захватов у сохранённых стрелочных функций (`infer/mod.rs`, `infer/collections.rs`):**
   - В `Infer::lambda` (`infer/collections.rs:1100`): собирая захваченные необязательные имена, учитывать также вызовы уже сохранённых стрелочных функций внутри `body` (объединяя их `lambda_captures`), чтобы `h = y => g(y)` наследовала требования `g`.
   - Выделить метод `Infer::check_stored_lambda_use(&mut self, line: u32, scope: &Scope, fname: &str, state: &FlowState)`: находить `(owner, internal, _)` через `self.find_var(scope, fname)` и проверять `self.lambda_of_var.get(&(owner, internal))` вместо `&(scope.clone(), fname.clone())`.
   - Вызывать `check_stored_lambda_use` и при прямом вызове `g(...)` в `Infer::call`, и при передаче переменной-функции в `Infer::unify_function` (`xs.map(g)`, `sorted(xs, key=g)`, `fixpoint(x, g)` и т. д.).

4. **Детерминированный захват снимков значений в `Gen::lambda` (`codegen/data.rs:675–804`, `codegen/mod.rs:1248`):**
   - Удалить `enclosing_owner` (обходивший `HashMap` `analysis.vars.keys()`).
   - Для сохранённой лямбды (`stored == true`):
     - Обойти `body` через `walk_expr` и собрать упорядоченное множество (`BTreeSet` или `Vec` с сохранением порядка без повторов) пар `(owner, key)` из `self.analysis.names.get(&sub.id)` для всех `ExprKind::Name`, принадлежащих областям снаружи самой `lambda_scope` (исключая `DIRS4`/`DIRS8`, параметры самой лямбды и переменные включений внутри неё).
     - Перед `move |…|` создавать локальные копии снимков:
       - если `owner == Scope::Common`: `let v_{key} = ({owned_place}).clone();` и добавить `key` во временное множество `self.captured_common` на время генерации тела лямбды (в `Gen::name` при `self.captured_common.contains(&key)` обращаться к локальной `v_{key}`, а не к `__ctx.c_{key}` — блок `let __ctx = &*__ctx;` больше не нужен);
       - если `self.by_ref.contains(&key)` (`&T` или `&mut T` параметр внешней функции): `let {ident} = (*{ident}).clone();` и временно убрать `key` из `by_ref`/`by_mut` на время генерации тела лямбды, чтобы внутри `move`-замыкания хранился клонируемый владеющий тип `T`, а не `&mut T`;
       - иначе (обычная локальная переменная или переменная цикла `v_s_aoc5`): `let {ident} = ({ident}).clone();`.

5. **Тесты (RED → GREEN):**
   - Несколько последовательных циклов `for s in ["a"]: …` + `for s in ["x", "y"]: g = k => s + k; print(s, g("!"))`.
   - `common: p = 1; xs = [10]` + `part1: g = x => p + xs[0] + x; p = 2; xs.append(20); print(g(5))` → `16`.
   - `fn f(xs): xs.append(1); g = i => xs[i]; xs.append(2); print(g(0), xs)` → `10 [10, 1, 2]`.
   - `fn update(groups): push(groups[0])` → собирается и меняет `groups[0]`.
   - `add_to(xs)` (общий `xs` и параметр `p`) → ошибка компиляции на строке вызова.
   - `p = f(1); if p != null: g = x => p + x; p = null; print([1].map(g))` → ошибка компиляции о возможном `null`.

---

## Этап 5. Типы коллекций, множеств, встроенных функций, `Float`/`Grid` порядок и образцы `for`

**Закрываемые пункты:**
- `[P1]` результат операций `-- & | ^` над множествами нельзя сохранить в переменную (`E0308`), а `{1, 2} + {3, 4}` пропускается выводом типов;
- `[P2]` `solve([[2.0]], [4.0])` и `extrapolate([1.0, 4.0], 2)` падают с `E0425` (`solve_float` / `extrapolate_float`);
- `[P2]` `sorted`/`sort`/`min(key=)`/`max(key=)` падают на `Float`, а `cycle` — на `Grid` и `Float` (`E0277: Ord`);
- `[P2]` `mean`, `median`, `cumsum`, `diff`, `lcm`, `set()` и `Set.add` не проверяют типы элементов (`E0308`/`E0277`);
- `[P2]` `for (a, (b, c)) in …` и `for (k, (s, n)) in dict:` отвергаются выводом типов.

**Файлы:**
- `aoclang-core/src/infer/dataset.rs`
- `aoclang-core/src/codegen/dataset.rs`
- `aoclang-core/src/infer/collections.rs`
- `aoclang-core/src/codegen/data.rs`
- `aoclang/src/seq.rs`
- `aoclang/src/sim.rs`
- `aoclang/src/grid.rs`
- `aoclang-core/tests/cases/mod.rs` (уточнение ожидаемого вывода множеств в `datasets`: `{1}` вместо `[1]`), `aoclang-core/tests/cases/review.rs`

### Шаги реализации

1. **Множества в `infer/dataset.rs` и `codegen/dataset.rs`:**
   - В `infer/dataset.rs` (ветка поэлементной арифметики двух контейнеров): проверять `matches!(left, Type::List(_)) && matches!(right, Type::List(_))`; иначе возвращать ошибку `"арифметика определена для списков; у множества элементы не пронумерованы"`.
   - В `codegen/dataset.rs` (`dataset_text`, параметр `result: &Type`):
     - при `(Type::Set(_), Type::Set(_))` для `Exclude | Intersect | Union | SymDiff` вызывать `aoclang::seq::set_{exclude,intersect,union,symdiff}({}, {})` с `left.refer()`, `right.refer()`;
     - при `(Type::Set(_), Type::List(_))` оборачивать списковый результат в `aoclang::seq::to_set(&aoclang::seq::{helper}({a}, {b}))`.
   - Обновить строку ожидаемого вывода `print(a -- b, a & b, a | b, a ^ b)` в `aoclang-core/tests/cases/mod.rs:119` с квадратных скобок `[1] [2, 3] [1, 2, 3, 4] [1, 4]` на фигурные `{1} {2, 3} {1, 2, 3, 4} {1, 4}` (так как `a` и `b` — множества).

2. **Экспорт `solve_float` и `extrapolate_float` (`aoclang/src/sim.rs`):**
   - Добавить публичные синонимы `pub use solve as solve_float;` и `pub use extrapolate as extrapolate_float;` (сохранив прежние имена для совместимости с юнит-тестами).

3. **Тотальное сравнение `AocCmp` / `OrdKey<T>` и `Grid: Ord` (`grid.rs`, `seq.rs`, `sim.rs`, `codegen/data.rs`):**
   - В `aoclang/src/grid.rs`: добавить `Debug, PartialOrd, Ord, Hash` в `#[derive(...)]` у `Grid`.
   - В `aoclang/src/seq.rs`: определить публичный типаж `AocCmp { fn aoc_cmp(&self, other: &Self) -> Ordering; }` и обёртку `#[derive(Clone)] pub struct OrdKey<T>(pub T);` с реализациями `PartialEq`, `Eq`, `PartialOrd`, `Ord` через `AocCmp` для `i64`, `f64` (`total_cmp`), `bool`, `char`, `String`, `()`, `Grid`, `Option<T>`, `Vec<T>`, `BTreeSet<T>`, `BTreeMap<K, V>` и кортежей длины `1..=12`.
   - Перевести `seq::{sorted, sort, sorted_by, sort_by, min_by, max_by}` и `sim::cycle` на ограничение `AocCmp` (внутри используя `OrdKey`), а в `codegen/data.rs:934` для `xs.sort()` без `key` вызывать `aoclang::seq::sort(&mut {place}, {reverse})`.

4. **Проверка типов элементов во встроенных функциях (`infer/collections.rs`):**
   - `mean`: требовать `self.numeric_element(line, &item)`;
   - `median`, `cumsum`, `diff`: требовать `self.numeric_element(line, &item)`;
   - `lcm`: связывать `self.unify(line, &Type::Int, &item)`;
   - `set()` (0 аргументов) и `Set::add`: регистрировать `self.key_sites.push((line, item.clone()))`.

5. **Вложенные образцы со скобками в `for` (`infer/collections.rs:868`, `codegen/data.rs:70,425`):**
   - В `Infer::bind_pattern`, `pattern_parts` и `Gen::leaf_types` заменить условие деструктуризации кортежа на `items.len() == parts.len() && (plain || *paren || parts.len() != 2)`.
   - Проверить работу `for (a, (b, c)) in [(1, (2, 3))]:` и `for (k, (s, n)) in {"a": (1, 2)}:` (ветка `Part::ValuePath`).

6. **Тесты (RED → GREEN):**
   - `merged = {1, 2} | {2, 3}; merged.add(4); print(merged)` → `{1, 2, 3, 4}`; `{1, 2} + {3, 4}` → ошибка компиляции.
   - `print(solve([[2.0]], [4.0]), extrapolate([1.0, 4.0], 2))` → `[2.0] 7.0`.
   - `xs = [1.5, 0.5]; xs.sort(); print(xs, sorted([(1, 2.5), (1, 0.5)]), min([4, 9], key=x => sqrt(x)))` и `cycle(Grid("ab\ncd"), g => g.rotate())`.
   - Ошибки компиляции для `mean(["a"])`, `cumsum(["a"])`, `diff([true])`, `lcm([1.5])`, `s = set(); s.add(1.5)`, `s = set(); s.add([1])`.
   - `for (a, (b, c)) in [(1, (2, 3))]:` и `for (k, (s, n)) in {"k": (10, 20)}:` → `1 2 3` и `k 10 20`.

---

## Этап 6. Арифметика и алгоритмы рантайма (`crt`, `fdiv`, `fmod`, `dfs`, `lcm`, `toposort`)

**Закрываемые пункты:**
- `[P1]` `crt` зависает за $O(m_2)$ и переполняет `i64`;
- `[P2]` `1.0 / 0.0` (скалярно и поэлементно) печатает `inf` вместо остановки с номером строки;
- `[P2]` `fmod` теряет точность (`1e20 % 3.0 == 0.0`) и нарушает знак (`1e17 % 3.0 == -8.0`);
- `[P2]` `dfs` помечает соседей при помещении в стек, нарушая порядок обхода в глубину (в `aoclang` и в `kb/rust`);
- `[P2]` `lcm([0, 6])` возвращает `6` вместо `0`;
- `[P2]` `toposort` возвращает `None` при дубликатах в `nodes` или внешних рёбрах.

**Файлы:**
- `aoclang/src/sim.rs`
- `aoclang/src/rt.rs`
- `aoclang/src/algo.rs`
- `aoclang/src/seq.rs`
- `aoclang-core/src/codegen/mod.rs`
- `aoclang-core/src/codegen/dataset.rs`
- `kb/rust/src/graph.rs` + пересборка вставок `kb/algorithms.md` через `kb/tools/build.py`

### Шаги реализации

1. **`crt` за $O(\log m)$ на `i128` (`aoclang/src/sim.rs:52`):**
   - Заменить цикл `for candidate in 0..m2g` на расширенный алгоритм Евклида `mod_inverse(m1g, m2g)` в `i128` (аналогично `kb/rust/src/math.rs:41–69`), сохранив `m1 == 0 || m2 == 0 => return None` и `abs()`, с проверкой `i64::try_from(lcm).ok()?` на случай переполнения итогового модуля.

2. **Проверка деления на ноль в `fdiv` и точный `fmod` (`rt.rs`, `codegen/mod.rs:1791`, `codegen/dataset.rs:38`):**
   - Добавить в `aoclang/src/rt.rs`:
     ```rust
     pub fn fdiv(a: f64, b: f64, line: u32) -> f64 {
         if b == 0.0 {
             fail(line, "деление на ноль");
         }
         a / b
     }
     ```
     и вызывать `aoclang::rt::fdiv` для дробного `/` как в скалярном `binary_text`, так и в `codegen/dataset.rs`.
   - Переписать `rt::fmod` через точный IEEE-754 остаток с коррекцией знака (как в CPython `float_rem`):
     ```rust
     pub fn fmod(a: f64, b: f64, line: u32) -> f64 {
         if b == 0.0 {
             fail(line, "деление на ноль");
         }
         let mut r = a % b;
         if r != 0.0 && (r < 0.0) != (b < 0.0) {
             r += b;
             if r == b {
                 r = 0.0;
             }
         }
         r
     }
     ```

3. **Корректный preorder `dfs` (`aoclang/src/algo.rs:23`, `kb/rust/src/graph.rs:72`):**
   - Помечать вершину в `seen` в момент извлечения из стека (`if !seen.insert(v.clone()) { continue; }`), а при обходе `neighbors(&v).into_iter().rev()` класть в стек всех ещё не посещённых соседей (`if !seen.contains(&w) { stack.push(w); }`).
   - Обновить `dfs_preorder` в `kb/rust/src/graph.rs` по тому же принципу и запустить `python3 -I kb/tools/build.py --fix`, чтобы синхронизировать шаблон в `kb/algorithms.md`.

4. **Нулевой элемент в `lcm` (`aoclang/src/seq.rs:411`):**
   - Убрать `.filter(|x| **x != 0)` и обрабатывать нули явно: если `acc == 0 || *x == 0`, возвращать `0`, иначе `(acc / gcd(acc, *x) * *x).abs()` (для пустого списка `[]` результат по-прежнему `1`).

5. **Устойчивый `toposort` (`aoclang/src/algo.rs:121`):**
   - Собирать множество уникальных вершин `node_set: BTreeSet<T>` из `nodes`.
   - Инициализировать `degree` нулями по `node_set` и учитывать только рёбра `(u, w)` из `edges`, где и `u`, и `w` принадлежат `node_set`.
   - Сравнивать `order.len() == node_set.len()`.

6. **Тесты (RED → GREEN):**
   - `crt(3, 1_000_000_007, 5, 1_000_000_009)` завершается мгновенно и возвращает точный ответ.
   - `1.0 / 0.0` и `[1.0] / 0.0` останавливаются со строкой и текстом `"деление на ноль"`.
   - `100000000000000000000.0 % 3.0 == 1.0`, `1e17 % 3.0 == 1.0`.
   - `dfs(0, …)` на графе `0 → [1, 2, 3], 1 → [3]` возвращает `[0, 1, 3, 2]`.
   - `lcm([0, 6]) == 0`, `lcm([0]) == 0`, `lcm([]) == 1`.
   - `toposort(["a", "a", "b"], {"a": ["b"], "x": ["b"]})` → `["a", "b"]`.

---

## Этап 7. Граничные случаи лексера/парсера, `P3`-улучшения и полировка

**Закрываемые пункты:**
- `[P2]` `lexer.rs:83` зануляет отступ меньше базового уровня через `saturating_sub(base)`;
- `[P3]` литерал и `.nums()` отвергают `i64::MIN` (`-9223372036854775808`);
- `[P3]` `ipow` усекает большие показатели `b as u32`;
- `[P3]` `dijkstra` теряет ребро веса `i64::MAX`;
- `[P3]` квадратичная сложность `exclude`/`intersect`/`symdiff` и лишние аллокации `Grid::find`;
- `[P3]` `Show` до 12-кортежей, висящие запятые в вызовах/параметрах, `return a, b` без скобок, `Stmt::id` вместо индексации `loop_vars` по номеру строки.

**Файлы:**
- `aoclang-core/src/lexer.rs`
- `aoclang-core/src/ast.rs`
- `aoclang-core/src/parser.rs`
- `aoclang-core/src/infer/mod.rs`
- `aoclang-core/src/infer/collections.rs`
- `aoclang-core/src/codegen/data.rs`
- `aoclang/src/rt.rs`
- `aoclang/src/algo.rs`
- `aoclang/src/seq.rs`
- `aoclang/src/grid.rs`
- `aoclang/src/show.rs`

### Шаги реализации

1. **Лексер (`lexer.rs:83`):** заменить `width.saturating_sub(base)` на `width.checked_sub(base)` с ошибкой `"отступ не совпадает ни с одним из открытых блоков"`, если содержательная строка вне скобок ушла левее базового отступа первой строки блока.
2. **`i64::MIN` в парсере и `rt::nums` (`parser.rs`, `rt.rs`):**
   - В `Parser::factor`: если за унарным `-` идёт `Tok::Int(text)` и следующий токен **не** `**` (поскольку `-x ** 2` означает `-(x ** 2)`), разбирать `format!("-{}", text.replace('_', "")).parse::<i64>()` и возвращать `ExprKind::Int(i64::MIN)` напрямую.
   - В `rt::nums`: разбирать модуль в `u64`; при `negative && mag == 9_223_372_036_854_775_808` класть `i64::MIN`, при `negative && mag <= i64::MAX as u64` — `-(mag as i64)`, при `!negative && mag <= i64::MAX as u64` — `mag as i64`, иначе `fail(...)`.
3. **`rt::ipow` (`rt.rs:60`):** при `b >= 0` сначала обработать `a == 1 => 1`, `a == 0 => if b == 0 { 1 } else { 0 }`, `a == -1 => if b % 2 == 0 { 1 } else { -1 }`; для остальных проверять `u32::try_from(b)` (при переполнении — `fail(line, "переполнение при возведении в степень")`).
4. **`algo::dijkstra` (`algo.rs:84`):** заменить `candidate < dist.get(&w).copied().unwrap_or(i64::MAX)` на `dist.get(&w).is_none_or(|&cur| candidate < cur)` (и аналогично на строке 79 `dist.get(&v).is_some_and(|&cur| d > cur)`).
5. **Производительность `seq` и `Grid` (`seq.rs:276`, `grid.rs:99`):**
   - В `seq::{exclude, intersect, symdiff}` строить `BTreeSet<&T>` для проверки принадлежности за $O(\log N)$ вместо `Slice::contains`.
   - В `Grid::find` и `Grid::find_all` итерировать `self.cells.iter().enumerate()` без предварительного создания `Vec<(i64, i64)>` в `positions()`.
6. **Кортежи `Show` и мелкая эргономика парсера/AST:**
   - Расширить `impl_show_for_tuple!` в `aoclang/src/show.rs` до 12 элементов и выдавать ошибку компиляции в `infer/collections.rs:tuple_literal`, если длина кортежа превышает 12.
   - Разрешить завершающую запятую в `Parser::args` (`f(1, 2,)`) и `Parser::fn_def` (`fn f(x, y,):`), а также кортеж без скобок в `return a, b` (`self.statement_expr()?`).
   - Добавить `pub id: usize` в `ast::Stmt` и перевести `loop_vars` / `loop_elements` с `HashMap<u32, …>` на `HashMap<usize, …>`.

---

## Итоговая верификация после выполнения всех этапов

```bash
# 1. Все юнит-тесты, сквозные тесты языка, 9 примеров AoC и 53 теста kb/rust
cargo test --offline --workspace

# 2. Проверка штатного запуска из каталога базы знаний
(cd kb/rust && cargo test --offline)

# 3. Проверка отсутствия предупреждений компилятора и линтера во всех целях
cargo clippy --offline --workspace --all-targets -- -D warnings

# 4. Синхронизация и линтинг документации базы знаний
python3 -I kb/tools/build.py
python3 -I kb/tools/lint.py
```
