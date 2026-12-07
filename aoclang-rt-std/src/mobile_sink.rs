//! Мобильные приёмники `RuntimeSink` (4C: iOS `os_log` и Android `logcat`):
//! - `OsLogSink`: буферизация и форматирование строк для Apple Unified Logging (`os_log` C-шим / fallback);
//! - `AndroidLogSink`: приёмник `adb logcat` с приоритетами и тегом, вызывающий `__android_log_write`
//!   на `#[cfg(target_os = "android")]` и буферный fallback на хосте для тестов.

use std::collections::VecDeque;
use std::ffi::CString;
use std::io::Write as _;
use std::sync::{Arc, Mutex};

use crate::RuntimeSink;

/// Приоритет сообщения Android `logcat` (совпадает с `android_LogPriority` из `<android/log.h>`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AndroidLogPriority {
    Verbose = 2,
    Debug = 3,
    Info = 4,
    Warn = 5,
    Error = 6,
}

impl AndroidLogPriority {
    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Verbose => "V",
            Self::Debug => "D",
            Self::Info => "I",
            Self::Warn => "W",
            Self::Error => "E",
        }
    }
}

#[cfg(target_os = "android")]
unsafe extern "C" {
    fn __android_log_write(
        prio: core::ffi::c_int,
        tag: *const core::ffi::c_char,
        text: *const core::ffi::c_char,
    ) -> core::ffi::c_int;
}

#[cfg(target_os = "android")]
fn emit_android_logcat(prio: AndroidLogPriority, tag: &str, msg: &str) {
    let clean_tag = tag.replace('\0', " ");
    let clean_msg = msg.replace('\0', " ");
    if let (Ok(c_tag), Ok(c_msg)) = (CString::new(clean_tag), CString::new(clean_msg)) {
        // SAFETY: `c_tag` и `c_msg` — валидные NUL-терминированные C-строки на время вызова.
        unsafe {
            let _ = __android_log_write(prio as core::ffi::c_int, c_tag.as_ptr(), c_msg.as_ptr());
        }
    }
}

#[cfg(not(target_os = "android"))]
fn emit_android_logcat(_prio: AndroidLogPriority, _tag: &str, _msg: &str) {}

/// Возвращает C-шим для маршрутизации в `<os/log.h>` на iOS/macOS.
pub fn render_os_log_c_shim() -> &'static str {
    "\
#include <os/log.h>
#include <stdint.h>

void aoclang_os_log_write(const char* subsystem, const char* category, uint8_t is_error, const char* msg) {
    os_log_t log = os_log_create(subsystem, category);
    os_log_type_t kind = is_error ? OS_LOG_TYPE_ERROR : OS_LOG_TYPE_INFO;
    os_log_with_type(log, kind, \"%{public}s\", msg);
}
"
}

/// Уровень приватности/типа сообщения Apple `os_log`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsLogLevel {
    Info,
    Error,
}

impl OsLogLevel {
    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Error => "error",
        }
    }
}

type OsLogShimFn = Arc<dyn Fn(&str, &str, OsLogLevel, &str) + Send + Sync>;

/// Приёмник логов для iOS/macOS (`os_log`), реализующий `RuntimeSink`.
#[derive(Clone)]
pub struct OsLogSink {
    subsystem: String,
    category: String,
    capacity: usize,
    ring: Arc<Mutex<VecDeque<String>>>,
    shim: Option<OsLogShimFn>,
    fallback_stderr: bool,
}

impl std::fmt::Debug for OsLogSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OsLogSink")
            .field("subsystem", &self.subsystem)
            .field("category", &self.category)
            .field("capacity", &self.capacity)
            .finish()
    }
}

impl OsLogSink {
    pub fn new(subsystem: impl Into<String>, category: impl Into<String>) -> Self {
        Self::with_capacity(subsystem, category, 256)
    }

    pub fn with_capacity(
        subsystem: impl Into<String>,
        category: impl Into<String>,
        capacity: usize,
    ) -> Self {
        Self {
            subsystem: subsystem.into(),
            category: category.into(),
            capacity: capacity.max(1),
            ring: Arc::new(Mutex::new(VecDeque::new())),
            shim: None,
            fallback_stderr: false,
        }
    }

    /// Подключает внешний C-шим / перехватчик `os_log` (и опциональный fallback в stderr).
    pub fn with_shim<F>(mut self, shim: F) -> Self
    where
        F: Fn(&str, &str, OsLogLevel, &str) + Send + Sync + 'static,
    {
        self.shim = Some(Arc::new(shim));
        self
    }

    pub fn with_fallback_stderr(mut self, enabled: bool) -> Self {
        self.fallback_stderr = enabled;
        self
    }

    pub fn subsystem(&self) -> &str {
        &self.subsystem
    }

    pub fn category(&self) -> &str {
        &self.category
    }

    pub fn recent_lines(&self) -> Vec<String> {
        self.ring
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.ring.lock() {
            g.clear();
        }
    }

    fn record(&self, level: OsLogLevel, text: &str) {
        let mut lines = Vec::new();
        for raw_line in text.split_inclusive('\n') {
            let cleaned = raw_line.trim_end_matches(['\r', '\n']);
            if cleaned.is_empty() && raw_line.is_empty() {
                continue;
            }
            lines.push(cleaned);
        }
        if lines.is_empty() && !text.is_empty() {
            lines.push(text);
        }

        for line in lines {
            // Защита от NUL-байтов перед передачей в C-шим `<os/log.h>`.
            let sanitized = line.replace('\0', " ");
            let c_safe = CString::new(sanitized.as_str()).ok();
            let msg_str = c_safe
                .as_ref()
                .and_then(|c| c.to_str().ok())
                .unwrap_or(sanitized.as_str());

            if let Some(ref shim) = self.shim {
                shim(&self.subsystem, &self.category, level, msg_str);
            } else if self.fallback_stderr {
                let mut err = std::io::stderr().lock();
                let _ = writeln!(
                    err,
                    "[os_log:{}/{}:{}] {msg_str}",
                    self.subsystem,
                    self.category,
                    level.as_label()
                );
            }

            let formatted = format!(
                "[os_log:{}/{}:{}] {msg_str}",
                self.subsystem,
                self.category,
                level.as_label()
            );
            if let Ok(mut g) = self.ring.lock() {
                if g.len() >= self.capacity {
                    g.pop_front();
                }
                g.push_back(formatted);
            }
        }
    }
}

impl RuntimeSink for OsLogSink {
    fn write_stdout(&self, text: &str) {
        self.record(OsLogLevel::Info, text);
    }

    fn write_stderr(&self, text: &str) {
        self.record(OsLogLevel::Error, text);
    }
}

/// Приёмник логов для Android (`adb logcat`), реализующий `RuntimeSink`.
#[derive(Clone, Debug)]
pub struct AndroidLogSink {
    tag: String,
    capacity: usize,
    ring: Arc<Mutex<VecDeque<String>>>,
}

impl AndroidLogSink {
    pub fn new(tag: impl Into<String>) -> Self {
        Self::with_capacity(tag, 256)
    }

    pub fn with_capacity(tag: impl Into<String>, capacity: usize) -> Self {
        Self {
            tag: tag.into(),
            capacity: capacity.max(1),
            ring: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn recent_lines(&self) -> Vec<String> {
        self.ring
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.ring.lock() {
            g.clear();
        }
    }

    /// Явная запись с указанным приоритетом `logcat`.
    pub fn write_with_priority(&self, prio: AndroidLogPriority, text: &str) {
        let mut lines = Vec::new();
        for raw_line in text.split_inclusive('\n') {
            let cleaned = raw_line.trim_end_matches(['\r', '\n']);
            if cleaned.is_empty() && raw_line.is_empty() {
                continue;
            }
            lines.push(cleaned);
        }
        if lines.is_empty() && !text.is_empty() {
            lines.push(text);
        }

        for line in lines {
            emit_android_logcat(prio, &self.tag, line);
            let formatted = format!("[logcat:{}:{}] {line}", self.tag, prio.as_label());
            if let Ok(mut g) = self.ring.lock() {
                if g.len() >= self.capacity {
                    g.pop_front();
                }
                g.push_back(formatted);
            }
        }
    }
}

impl RuntimeSink for AndroidLogSink {
    fn write_stdout(&self, text: &str) {
        self.write_with_priority(AndroidLogPriority::Info, text);
    }

    fn write_stderr(&self, text: &str) {
        self.write_with_priority(AndroidLogPriority::Error, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{print, with_runtime_sink};

    #[test]
    fn os_log_sink_formats_routes_and_buffers_lines() {
        let captured = Arc::new(Mutex::new(
            Vec::<(String, String, OsLogLevel, String)>::new(),
        ));
        let captured_clone = Arc::clone(&captured);
        let sink = Arc::new(
            OsLogSink::with_capacity("dev.aoclang.notes", "storage", 4).with_shim(
                move |sub, cat, lvl, msg| {
                    captured_clone.lock().unwrap().push((
                        sub.to_string(),
                        cat.to_string(),
                        lvl,
                        msg.to_string(),
                    ));
                },
            ),
        );

        with_runtime_sink(sink.clone(), || {
            let count = 7i64;
            print(&[&"notes", &count]);
        });
        sink.write_stderr("disk full\n");

        let shimmed = captured.lock().unwrap();
        assert_eq!(shimmed.len(), 2);
        assert_eq!(shimmed[0].0, "dev.aoclang.notes");
        assert_eq!(shimmed[0].1, "storage");
        assert_eq!(shimmed[0].2, OsLogLevel::Info);
        assert_eq!(shimmed[0].3, "notes 7");
        assert_eq!(shimmed[1].2, OsLogLevel::Error);
        assert_eq!(shimmed[1].3, "disk full");

        let lines = sink.recent_lines();
        assert_eq!(
            lines,
            vec![
                "[os_log:dev.aoclang.notes/storage:info] notes 7",
                "[os_log:dev.aoclang.notes/storage:error] disk full",
            ]
        );
        assert!(render_os_log_c_shim().contains("os_log_with_type"));
    }

    #[test]
    fn android_log_sink_tracks_tag_and_priorities() {
        let sink = Arc::new(AndroidLogSink::with_capacity("AocNotes", 3));
        with_runtime_sink(sink.clone(), || {
            print(&[&"init", &true]);
        });
        sink.write_with_priority(AndroidLogPriority::Warn, "low memory\n");
        sink.write_stderr("jni fault\n");

        let lines = sink.recent_lines();
        assert_eq!(
            lines,
            vec![
                "[logcat:AocNotes:I] init true",
                "[logcat:AocNotes:W] low memory",
                "[logcat:AocNotes:E] jni fault",
            ]
        );
    }
}
