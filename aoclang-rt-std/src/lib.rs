//! Стандартный рантайм (`std`) для `aoclang`:
//! - маршрутизация вывода `print` / `dbg` через подключаемый `RuntimeSink`;
//! - исполнение `RuntimePolicy::{Exit101, Panic, TrapAbort, ReturnResult}` и `set_hook`-помощники;
//! - потокобезопасные мутабельные замыкания `SyncMutFuncN` (`Arc<Mutex<...>>`) для `Profile::Core`.

use std::cell::RefCell;
use std::fmt;
use std::io::Write as _;
use std::sync::{Arc, Mutex, OnceLock};

pub mod desktop_sink;
pub mod mobile_sink;
pub mod vis;
pub mod web;

pub use desktop_sink::{DesktopSink, dispatch_desktop_panic, install_desktop_panic_hook};
pub use mobile_sink::{
    AndroidLogPriority, AndroidLogSink, OsLogLevel, OsLogSink, render_os_log_c_shim,
};
pub use web::{
    DomClosure, EventListenerGuard, JS_SAFE_INT_MAX, JS_SAFE_INT_MIN, JsInt, PrecisionLossError,
    RpcFrameError, decode_rpc_frame, encode_rpc_frame, json_i64_from_string, json_i64_to_string,
    json_u64_from_string, json_u64_to_string,
};

pub use aoclang_rt_alloc::{
    LocalFunc0, LocalFunc1, LocalFunc2, LocalFunc3, LocalFunc4, LocalFunc5, LocalFunc6, LocalFunc7,
    LocalFunc8, LocalFunc9, LocalFunc10, LocalFunc11, LocalFunc12, MAX_NATIVE_ALLOC_BYTES, Show,
    SyncFunc0, SyncFunc1, SyncFunc2, SyncFunc3, SyncFunc4, SyncFunc5, SyncFunc6, SyncFunc7,
    SyncFunc8, SyncFunc9, SyncFunc10, SyncFunc11, SyncFunc12, max_single_alloc_bytes, quoted, rt,
    seq, set_max_single_alloc_bytes, to_str, try_check_alloc, try_vec_with_capacity,
};
pub use aoclang_rt_core::{RuntimeErrorKind, RuntimePolicy, ShowCore, try_resolve_index};

/// Назначение текстового вывода (`print`, `dbg`, диагностика ошибок).
pub trait RuntimeSink: Send + Sync {
    fn write_stdout(&self, text: &str);
    fn write_stderr(&self, text: &str);
}

/// Стандартный вывод в stdout/stderr процесса.
#[derive(Debug, Default)]
pub struct StdoutSink;

impl RuntimeSink for StdoutSink {
    fn write_stdout(&self, text: &str) {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(text.as_bytes());
        let _ = stdout.flush();
    }

    fn write_stderr(&self, text: &str) {
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(text.as_bytes());
        let _ = stderr.flush();
    }
}

/// Буферный приёмник для тестов, GUI и встроенных сред.
#[derive(Debug, Default, Clone)]
pub struct BufferSink {
    stdout: Arc<Mutex<String>>,
    stderr: Arc<Mutex<String>>,
}

impl BufferSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stdout_text(&self) -> String {
        self.stdout.lock().expect("stdout buffer lock").clone()
    }

    pub fn stderr_text(&self) -> String {
        self.stderr.lock().expect("stderr buffer lock").clone()
    }
}

impl RuntimeSink for BufferSink {
    fn write_stdout(&self, text: &str) {
        if let Ok(mut buf) = self.stdout.lock() {
            buf.push_str(text);
        }
    }

    fn write_stderr(&self, text: &str) {
        if let Ok(mut buf) = self.stderr.lock() {
            buf.push_str(text);
        }
    }
}

static GLOBAL_SINK: OnceLock<Arc<dyn RuntimeSink>> = OnceLock::new();
static DEFAULT_STDOUT_SINK: StdoutSink = StdoutSink;

thread_local! {
    static THREAD_SINK: RefCell<Option<Arc<dyn RuntimeSink>>> = const { RefCell::new(None) };
}

fn core_exit101_hook(line: u32, message: &str) -> ! {
    fail_with_policy(
        RuntimePolicy::Exit101,
        RuntimeErrorKind::UserFail,
        line,
        "core",
        message,
    )
}

/// Регистрирует обработчик `RuntimePolicy::Exit101` в `#![no_std]` ядре `aoclang_rt_core`.
pub fn init_core_runtime() {
    aoclang_rt_core::register_exit101_hook(core_exit101_hook);
}

/// Устанавливает глобальный приёмник вывода (используется десктопными/мобильными раннерами).
pub fn set_global_runtime_sink(sink: Arc<dyn RuntimeSink>) -> Result<(), Arc<dyn RuntimeSink>> {
    init_core_runtime();
    GLOBAL_SINK.set(sink)
}

/// Выполняет замыкание с потоко-локальным приёмником вывода (удобно для параллельных тестов).
pub fn with_runtime_sink<R>(sink: Arc<dyn RuntimeSink>, f: impl FnOnce() -> R) -> R {
    init_core_runtime();
    let prev = THREAD_SINK.with(|slot| slot.borrow_mut().replace(sink));
    struct Guard(Option<Arc<dyn RuntimeSink>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            let prev = self.0.take();
            THREAD_SINK.with(|slot| {
                *slot.borrow_mut() = prev;
            });
        }
    }
    let _guard = Guard(prev);
    f()
}

fn emit_stdout(text: &str) {
    let local = THREAD_SINK.with(|slot| slot.borrow().clone());
    if let Some(sink) = local {
        sink.write_stdout(text);
        return;
    }
    if let Some(sink) = GLOBAL_SINK.get() {
        sink.write_stdout(text);
    } else {
        DEFAULT_STDOUT_SINK.write_stdout(text);
    }
}

pub fn emit_stderr(text: &str) {
    let local = THREAD_SINK.with(|slot| slot.borrow().clone());
    if let Some(sink) = local {
        sink.write_stderr(text);
        return;
    }
    if let Some(sink) = GLOBAL_SINK.get() {
        sink.write_stderr(text);
    } else {
        DEFAULT_STDOUT_SINK.write_stderr(text);
    }
}

/// `print(a, b, …)`: значения через пробел, в конце перевод строки, через `RuntimeSink`.
pub fn print(args: &[&dyn Show]) {
    let mut out = String::new();
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        arg.show_top(&mut out);
    }
    out.push('\n');
    emit_stdout(&out);
}

/// `dbg(x)`: печатает значение без перевода строки через `RuntimeSink`.
pub fn dbg_write(value: &dyn Show) {
    let mut out = String::new();
    value.show_top(&mut out);
    emit_stdout(&out);
}

/// `dbg(a, b, …)`: склеивает строковые представления аргументов, печатает через `RuntimeSink` и возвращает строку.
pub fn dbg_concat_policy(args: &[&dyn Show], line: u32, policy: RuntimePolicy) -> String {
    let mut out = String::new();
    for arg in args {
        arg.show_top(&mut out);
        if let Err(err) = try_check_alloc::<u8>(out.len() as u128, 0, "dbg") {
            fail_with_policy(policy, RuntimeErrorKind::AllocLimit, line, "core", err);
        }
    }
    emit_stdout(&out);
    out
}

/// `dbg(a, b, …)`: склеивает строковые представления аргументов, печатает через `RuntimeSink` и возвращает строку.
pub fn dbg_concat(args: &[&dyn Show], line: u32) -> String {
    dbg_concat_policy(args, line, RuntimePolicy::Panic)
}

/// Останавливает выполнение согласно `RuntimePolicy`.
pub fn fail_with_policy(
    policy: RuntimePolicy,
    kind: RuntimeErrorKind,
    line: u32,
    program: &str,
    message: impl fmt::Display,
) -> ! {
    match policy {
        RuntimePolicy::Exit101 => {
            let line_msg = format!("aoc! {program}, строка {line}: {message}\n");
            emit_stderr(&line_msg);
            vis::flush();
            std::process::exit(101)
        }
        RuntimePolicy::Panic | RuntimePolicy::ReturnResult => {
            panic!("aoclang ({program}, строка {line}, {kind:?}): {message}")
        }
        RuntimePolicy::TrapAbort => {
            let line_msg =
                format!("aoclang trap ({program}, строка {line}, {kind:?}): {message}\n");
            emit_stderr(&line_msg);
            vis::flush();
            std::process::abort()
        }
    }
}

/// Устанавливает глобальный hook паник, перенаправляя текст паники в активный `RuntimeSink`.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        emit_stderr(&format!("{info}\n"));
        prev(info);
    }));
}

/// Умное сообщение об отсутствии возврата в `Profile::Core`.
pub fn no_return_policy(function: &str, line: u32, policy: RuntimePolicy) -> ! {
    fail_with_policy(
        policy,
        RuntimeErrorKind::NoReturn,
        line,
        "core",
        format!("функция «{function}» закончилась, не вернув значение"),
    )
}

pub fn no_return(function: &str, line: u32) -> ! {
    no_return_policy(function, line, RuntimePolicy::Panic)
}

pub fn unwrap_opt_policy<T>(opt: Option<T>, line: u32, policy: RuntimePolicy) -> T {
    opt.unwrap_or_else(|| {
        fail_with_policy(
            policy,
            RuntimeErrorKind::UnwrapNull,
            line,
            "core",
            "разыменование null через «!»",
        )
    })
}

pub fn unwrap_opt<T>(opt: Option<T>, line: u32) -> T {
    unwrap_opt_policy(opt, line, RuntimePolicy::Panic)
}

pub fn fail_policy(line: u32, policy: RuntimePolicy, message: impl fmt::Display) -> ! {
    fail_with_policy(policy, RuntimeErrorKind::UserFail, line, "core", message)
}

pub fn fail(line: u32, message: impl fmt::Display) -> ! {
    fail_policy(line, RuntimePolicy::Panic, message)
}

pub fn fail_kind_policy(
    kind: RuntimeErrorKind,
    line: u32,
    policy: RuntimePolicy,
    message: impl fmt::Display,
) -> ! {
    fail_with_policy(policy, kind, line, "core", message)
}

pub fn fail_kind(kind: RuntimeErrorKind, line: u32, message: impl fmt::Display) -> ! {
    fail_kind_policy(kind, line, RuntimePolicy::Panic, message)
}

pub fn assert_failed_policy(
    line: u32,
    policy: RuntimePolicy,
    detail: impl FnOnce() -> String,
) -> ! {
    let detail = detail();
    if detail.is_empty() {
        fail_kind_policy(
            RuntimeErrorKind::AssertFailed,
            line,
            policy,
            "assert не выполнено",
        )
    } else {
        fail_kind_policy(
            RuntimeErrorKind::AssertFailed,
            line,
            policy,
            format!("assert не выполнено: {detail}"),
        )
    }
}

pub fn assert_failed(line: u32, detail: impl FnOnce() -> String) -> ! {
    assert_failed_policy(line, RuntimePolicy::Panic, detail)
}

pub fn try_fdiv(a: f64, b: f64) -> Result<f64, &'static str> {
    if b == 0.0 {
        return Err("деление на ноль");
    }
    Ok(a / b)
}

pub fn fdiv_policy(a: f64, b: f64, line: u32, policy: RuntimePolicy) -> f64 {
    try_fdiv(a, b).unwrap_or_else(|message| {
        fail_kind_policy(RuntimeErrorKind::DivByZero, line, policy, message)
    })
}

pub fn fdiv(a: f64, b: f64, line: u32) -> f64 {
    fdiv_policy(a, b, line, RuntimePolicy::Panic)
}

pub fn try_fmod(a: f64, b: f64) -> Result<f64, &'static str> {
    if b == 0.0 {
        return Err("деление на ноль");
    }
    let mut r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r += b;
        if r == b {
            r = 0.0;
        }
    }
    Ok(r)
}

pub fn fmod_policy(a: f64, b: f64, line: u32, policy: RuntimePolicy) -> f64 {
    try_fmod(a, b).unwrap_or_else(|message| {
        fail_kind_policy(RuntimeErrorKind::DivByZero, line, policy, message)
    })
}

pub fn fmod(a: f64, b: f64, line: u32) -> f64 {
    fmod_policy(a, b, line, RuntimePolicy::Panic)
}

pub fn fpow(a: f64, b: f64) -> f64 {
    a.powf(b)
}

/// Верхняя граница исключается: i64::MAX при переходе к f64 округляется до 2^63.
pub fn rounded_int_policy(x: f64, line: u32, policy: RuntimePolicy) -> i64 {
    if !((i64::MIN as f64)..-(i64::MIN as f64)).contains(&x) {
        fail_kind_policy(
            RuntimeErrorKind::Overflow,
            line,
            policy,
            "результат округления не помещается в целое число",
        );
    }
    x as i64
}

pub fn rounded_int(x: f64, line: u32) -> i64 {
    rounded_int_policy(x, line, RuntimePolicy::Panic)
}

// ---------------------------------------------------------------- SyncMutFuncN (Arc<Mutex<...>>)

macro_rules! define_sync_mut_funcs {
    ($(($SyncMut:ident $(, ($arg:ident, $T:ident))*)),* $(,)?) => {
        $(
            /// Разделяемое между потоками мутабельное замыкание: `Arc<Mutex<Box<dyn FnMut(...) -> R + Send + 'a>>>`.
            pub struct $SyncMut<'a $(, $T: 'a)*, R: 'a>(
                Arc<Mutex<Box<dyn FnMut($(&$T),*) -> R + Send + 'a>>>,
            );

            impl<'a $(, $T: 'a)*, R: 'a> Clone for $SyncMut<'a $(, $T)*, R> {
                #[inline]
                fn clone(&self) -> Self {
                    Self(Arc::clone(&self.0))
                }
            }

            impl<'a $(, $T: 'a)*, R: 'a> core::fmt::Debug for $SyncMut<'a $(, $T)*, R> {
                fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                    f.write_str("<fn>")
                }
            }

            impl<'a $(, $T: 'a)*, R: 'a> ShowCore for $SyncMut<'a $(, $T)*, R> {
                fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
                    out.write_str("<fn>")
                }
            }

            impl<'a $(, $T: 'a)*, R: 'a> Show for $SyncMut<'a $(, $T)*, R> {
                fn show(&self, out: &mut String) {
                    out.push_str("<fn>");
                }
            }

            impl<'a $(, $T: 'a)*, R: 'a> $SyncMut<'a $(, $T)*, R> {
                #[inline]
                pub fn new<F>(f: F) -> Self
                where
                    F: FnMut($(&$T),*) -> R + Send + 'a,
                {
                    Self(Arc::new(Mutex::new(Box::new(f))))
                }

                #[allow(clippy::too_many_arguments)]
                pub fn call(&self $(, $arg: &$T)*) -> R {
                    let mut guard = self.0.lock().expect("блокировка SyncMutFunc отравлена");
                    guard($($arg),*)
                }
            }
        )*
    };
}

define_sync_mut_funcs! {
    (SyncMutFunc0),
    (SyncMutFunc1, (a0, T0)),
    (SyncMutFunc2, (a0, T0), (a1, T1)),
    (SyncMutFunc3, (a0, T0), (a1, T1), (a2, T2)),
    (SyncMutFunc4, (a0, T0), (a1, T1), (a2, T2), (a3, T3)),
    (SyncMutFunc5, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4)),
    (SyncMutFunc6, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5)),
    (SyncMutFunc7, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6)),
    (SyncMutFunc8, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7)),
    (SyncMutFunc9, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8)),
    (SyncMutFunc10, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9)),
    (SyncMutFunc11, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10)),
    (SyncMutFunc12, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10), (a11, T11)),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sink_reentrant_callbacks_restore_previous_sink() {
        struct Nested(Arc<BufferSink>);
        impl RuntimeSink for Nested {
            fn write_stdout(&self, text: &str) {
                with_runtime_sink(self.0.clone(), || emit_stdout(text));
            }
            fn write_stderr(&self, text: &str) {
                with_runtime_sink(self.0.clone(), || emit_stderr(text));
            }
        }
        let buf = Arc::new(BufferSink::new());
        with_runtime_sink(Arc::new(Nested(buf.clone())), || {
            emit_stdout("before");
            let other = Arc::new(BufferSink::new());
            std::thread::spawn(move || with_runtime_sink(other, || emit_stdout("other")))
                .join()
                .unwrap();
            assert!(
                std::panic::catch_unwind(|| with_runtime_sink(
                    Arc::new(BufferSink::new()),
                    || panic!("reset")
                ))
                .is_err()
            );
            emit_stderr("after");
        });
        assert_eq!(buf.stdout_text(), "before");
        assert_eq!(buf.stderr_text(), "after");
    }

    #[test]
    fn runtime_sink_captures_print_output() {
        let sink = Arc::new(BufferSink::new());
        with_runtime_sink(sink.clone(), || {
            let x = 42i64;
            print(&[&"ok", &x]);
        });
        assert_eq!(sink.stdout_text(), "ok 42\n");
    }

    #[test]
    fn sync_func_and_sync_mut_func_run_across_threads() {
        let fn_sync = SyncFunc1::new(|x: &i64| *x * 3);
        let h1 = std::thread::spawn({
            let f = fn_sync.clone();
            move || f.call(&7)
        });
        assert_eq!(h1.join().unwrap(), 21);

        let mut acc = 0i64;
        let fn_mut = SyncMutFunc1::new(move |x: &i64| {
            acc += *x;
            acc
        });
        let h2 = std::thread::spawn({
            let f = fn_mut.clone();
            move || f.call(&5) + f.call(&10)
        });
        assert_eq!(h2.join().unwrap(), 20);
    }

    #[test]
    fn runtime_policy_panic_is_catchable() {
        let res = std::panic::catch_unwind(|| {
            fail_with_policy(
                RuntimePolicy::Panic,
                RuntimeErrorKind::Overflow,
                12,
                "app",
                "overflow",
            );
        });
        assert!(res.is_err());
    }

    #[test]
    fn dbg_concat_and_float_helpers_use_panic_policy() {
        let sink = Arc::new(BufferSink::new());
        with_runtime_sink(sink.clone(), || {
            let out = dbg_concat(&[&"x=", &10i64], 1);
            assert_eq!(out, "x=10");
        });
        assert_eq!(sink.stdout_text(), "x=10");
        assert_eq!(fdiv(7.5, 2.0, 1), 3.75);
        assert_eq!(fmod(-7.5, 2.0, 1), 0.5);
        assert_eq!(fpow(2.0, 3.0), 8.0);
        assert_eq!(rounded_int(42.0, 1), 42);
        let div0 = std::panic::catch_unwind(|| fdiv(1.0, 0.0, 1));
        assert!(div0.is_err());
    }

    #[test]
    fn exit101_policy_flushes_vis_trace_before_exiting() {
        const CHILD_ENV: &str = "AOC_TEST_EXIT101_VIS_CHILD";
        if std::env::var_os(CHILD_ENV).is_some() {
            vis::set_section("part1");
            let sc = vis::scene("s", "plane", None, "auto", true, true, "");
            vis::point(
                Some(sc),
                (1i64, 2i64),
                "before",
                "",
                "",
                None,
                false,
                false,
                None,
                "",
                false,
                false,
            );
            vis::step(Some(sc), "кадр 1", None, None);
            fail_with_policy(
                RuntimePolicy::Exit101,
                RuntimeErrorKind::IndexOutOfBounds,
                8,
                "k22",
                "индекс 5 вне списка длины 1",
            );
        }
        let trace_path =
            std::env::temp_dir().join(format!("aoclang-k22-exit101-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&trace_path);
        let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args([
                "--exact",
                "tests::exit101_policy_flushes_vis_trace_before_exiting",
            ])
            .env(CHILD_ENV, "1")
            .env("AOC_VIS_OUT", &trace_path)
            .output()
            .expect("spawn child test");
        assert_eq!(output.status.code(), Some(101));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("индекс 5 вне списка длины 1"), "{stderr}");
        let json = std::fs::read_to_string(&trace_path).expect("vis trace written on Exit101");
        let _ = std::fs::remove_file(&trace_path);
        assert!(json.contains("\"label\":\"before\""), "{json}");
        assert!(json.contains("\"caption\":\"кадр 1\""), "{json}");
    }

    #[test]
    fn init_core_runtime_routes_exit101_through_sink_vis_and_exit_code() {
        const CHILD_ENV: &str = "AOC_TEST_CORE_EXIT101_CHILD";
        if std::env::var_os(CHILD_ENV).is_some() {
            init_core_runtime();
            vis::set_section("part1");
            let sc = vis::scene("s", "plane", None, "auto", true, true, "");
            vis::point(
                Some(sc),
                (3i64, 4i64),
                "core-pt",
                "",
                "",
                None,
                false,
                false,
                None,
                "",
                false,
                false,
            );
            vis::step(Some(sc), "core step", None, None);
            aoclang_rt_core::fail_core(
                RuntimePolicy::Exit101,
                RuntimeErrorKind::IndexOutOfBounds,
                9,
                "core fail",
            );
        }
        let trace_path =
            std::env::temp_dir().join(format!("aoclang-core-exit101-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&trace_path);
        let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args([
                "--exact",
                "tests::init_core_runtime_routes_exit101_through_sink_vis_and_exit_code",
            ])
            .env(CHILD_ENV, "1")
            .env("AOC_VIS_OUT", &trace_path)
            .output()
            .expect("spawn child test");
        assert_eq!(output.status.code(), Some(101));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("aoc! core, строка 9: core fail"),
            "{stderr}"
        );
        let json = std::fs::read_to_string(&trace_path).expect("vis trace written");
        let _ = std::fs::remove_file(&trace_path);
        assert!(json.contains("\"label\":\"core-pt\""), "{json}");
    }

    #[test]
    fn trap_abort_cannot_be_caught_by_catch_unwind() {
        const CHILD_ENV: &str = "AOC_TEST_TRAP_ABORT_CHILD";
        if std::env::var_os(CHILD_ENV).is_some() {
            let _ = std::panic::catch_unwind(|| aoclang_rt_core::trap_abort());
            std::process::exit(0);
        }
        let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args([
                "--exact",
                "tests::trap_abort_cannot_be_caught_by_catch_unwind",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .expect("spawn child test");
        assert!(
            !output.status.success(),
            "trap_abort не должен перехватываться catch_unwind: {:?}",
            output.status
        );
    }
}
