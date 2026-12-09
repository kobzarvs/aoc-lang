# Примеры `aoclang`

Эта директория содержит сквозные примеры на `aoclang`: от базового профиля `Core` и модульной системы до FFI с Rust/C, `#![no_std]`-драйвера, единого Full-Stack веб-проекта, встраивания в Rust через процедурные макросы и классических решений Advent of Code.

## Карта примеров

| Каталог | Профиль / способ запуска | Что демонстрирует |
|---|---|---|
| [`01_types_and_errors/`](./01_types_and_errors/) | `Core` (`aoclangc`) | `struct`, `enum`, `impl`, точные целые, `Bytes`, `Result<T, E>` + `?`, `do { ... }`, `dbg`, `test` |
| [`02_modules_and_generics/`](./02_modules_and_generics/) | `Core` (`aoclangc`) | Многофайловый `import`, `pub`-границы, владение `mut`, обобщения `<T: Ord + Clone>`, приватный HM-вывод без аннотаций |
| [`03_rust_serde_async/`](./03_rust_serde_async/) | `Core` + Rust (`aoclangc`) | `import rust::serde_json`, `import rust::tokio`, `@derive(Serialize, Deserialize)`, `serde_json::json!`, `@tokio::main` + `async`/`await`, `when target(...)`, `forbid_unsafe_in_app` |
| [`04_c_ffi_and_bitfields/`](./04_c_ffi_and_bitfields/) | `Core` + C FFI (`aoclangc`) | `[c-dependencies]` (`cc` + `bindgen`), `import c::...`, `unsafe:`, `@repr(C, packed)`, `bitfield`, паникобезопасный `@no_mangle pub extern "C" fn` |
| [`05_nostd_driver/`](./05_nostd_driver/) | `NoStd` (`aoclangc`) | `#![no_std]`, `alloc = false`, `fpu = "forbid"`, `forbid_implicit_panics`, `forbid_recursion`, `MmioReg`, `@isr`/`@irql`, `NonZeroU32`, автогенерация C-заголовка `include/uart_drv.h` |
| [`06_fullstack_web/`](./06_fullstack_web/) | Full-Stack (`aoclangc dev`) | Единый Full-Stack проект (`axum` сервер + `wasm32` `@wasm_bindgen` фронтенд), `json_i64 = "string"`, `when target(feature = "server")` + `@server_only` защита от утечки секретов |
| [`07_rust_macros_embed/`](./07_rust_macros_embed/) | Rust workspace (`cargo`) | Встраивание в Rust-крейт через `module!`, `program!`, `tests!`, локальный `import ./routing` и подключение алгоритмов AoC в Core через `import std::aoc::*` |
| [`aoc/`](./aoc/) | `AoC` (`cargo`, `aoc!`) | 9 классических решений Advent of Code (2015–2022) в профиле `AoC` (`aoc!`) |

---

## Как запускать `aoclangc`

Проекты `01`–`06` используют манифест `aoclang.toml` и запускаются через CLI-компилятор `aoclangc`:

1. **Из корня репозитория (без установки):**
   ```bash
   cargo run --offline -p aoclang-cli --bin aoclangc -- <команда>
   ```
2. **Или один раз установить в `$PATH`:**
   ```bash
   cargo install --path aoclang-cli
   ```
   После установки достаточно вызывать `aoclangc <команда>` напрямую из нужного каталога.

---

## Команды запуска

### Приложения `Core` и FFI (`01`–`04`)

Перейдите в каталог примера (или передайте путь к `src/main.aoc` из корня репозитория):

```bash
cd examples/01_types_and_errors
aoclangc check
aoclangc run
aoclangc test
```

То же самое для `02_modules_and_generics`, `03_rust_serde_async` и `04_c_ffi_and_bitfields` (либо без `cd`, напрямую из корня репозитория):

```bash
cargo run --offline -p aoclang-cli --bin aoclangc -- check examples/02_modules_and_generics/src/main.aoc
cargo run --offline -p aoclang-cli --bin aoclangc -- run examples/03_rust_serde_async/src/main.aoc
cargo run --offline -p aoclang-cli --bin aoclangc -- test examples/04_c_ffi_and_bitfields/src/main.aoc
```

### `#![no_std]`-драйвер (`05_nostd_driver`)

Это библиотека (`lib = "src/lib.aoc"`, `alloc = false`), которая проверяется и собирается с генерацией C-заголовка `include/uart_drv.h`:

```bash
cd examples/05_nostd_driver
aoclangc check
aoclangc build
```

### Full-Stack веб-проект (`06_fullstack_web`)

Запуск живого HTTP-сервера `axum` (по умолчанию `http://127.0.0.1:3000`, можно сменить через `--addr 127.0.0.1:8080`) вместе со сборкой клиентского `wasm32`-модуля:

```bash
cd examples/06_fullstack_web
aoclangc dev --fullstack
```

После запуска откройте `http://127.0.0.1:3000` в браузере:
- `GET /` — интерактивная панель (ползунки считают `shared::compute_sla_score` прямо в WebAssembly и сравнивают результат с сервером, плюс аудит `.wasm` на отсутствие утечки `@server_only` секрета);
- `GET /api/ticket` — JSON API с 64-битным ID (`json_i64 = "string"`) и серверной подписью `@server_only`;
- `GET /app.wasm` — скомпилированный фронтенд (`wasm32-unknown-unknown`).

Быстрая проверка обеих сторон без запуска сервера (работает и из корня репозитория):

```bash
aoclangc dev --fullstack --check-only examples/06_fullstack_web
```

### Встраивание в Rust через макросы (`07_rust_macros_embed`)

Крейт `aoclang-example-macros` входит в корневой Cargo workspace:

```bash
cargo run --offline -p aoclang-example-macros
cargo test --offline -p aoclang-example-macros
```

### Классические решения Advent of Code (`examples/aoc/`)

Крейт `aoclang-examples` содержит 9 бинарников: `y2015d01`, `y2015d02`, `y2020d03`, `y2020d10`, `y2021d01`, `y2021d02`, `y2021d06`, `y2022d01`, `y2022d12`. Запуск на тестовом входе из условия (например, день 12 за 2022 год):

```bash
cargo run --offline -p aoclang-examples --bin y2022d12
```

Сквозная проверка всех 9 решений сразу (сверка stdout и времени частей с эталонными ответами):

```bash
cargo test --offline -p aoclang-core --test examples
```
