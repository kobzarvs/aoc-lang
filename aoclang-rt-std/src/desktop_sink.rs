//! Десктопный `RuntimeSink` (4B):
//! - потокобезопасный кольцевой буфер последних строк лога;
//! - опциональная запись в ротируемый/файловый лог;
//! - вывод в `OutputDebugStringW` на Windows (`#[cfg(windows)]`);
//! - установка panic hook с записью крэш-лога и вызовом коллбэка диалога.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::RuntimeSink;

#[cfg(windows)]
unsafe extern "system" {
    fn OutputDebugStringW(lpOutputString: *const u16);
}

#[cfg(windows)]
fn emit_windows_debug_string(text: &str) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    // SAFETY: `wide` — корректно NUL-терминированный UTF-16 буфер в памяти текущего вызова.
    unsafe {
        OutputDebugStringW(wide.as_ptr());
    }
}

#[cfg(not(windows))]
fn emit_windows_debug_string(_text: &str) {}

/// Десктопный приёмник логов для приложений с `windows_subsystem = "windows"` и GUI.
#[derive(Debug)]
pub struct DesktopSink {
    capacity: usize,
    ring: Mutex<VecDeque<String>>,
    log_path: Option<PathBuf>,
    log_file: Mutex<Option<BufWriter<File>>>,
}

impl DesktopSink {
    /// Создаёт `DesktopSink` с кольцевым буфером на `capacity` строк в памяти.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            ring: Mutex::new(VecDeque::new()),
            log_path: None,
            log_file: Mutex::new(None),
        }
    }

    /// Создаёт `DesktopSink` с кольцевым буфером и дублированием вывода в файл.
    pub fn with_log_file(capacity: usize, path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path_buf = path.as_ref().to_path_buf();
        if let Some(parent) = path_buf.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path_buf)?;
        Ok(Self {
            capacity: capacity.max(1),
            ring: Mutex::new(VecDeque::new()),
            log_path: Some(path_buf),
            log_file: Mutex::new(Some(BufWriter::new(file))),
        })
    }

    pub fn log_path(&self) -> Option<&Path> {
        self.log_path.as_deref()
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

    fn record(&self, stream: &str, text: &str) {
        emit_windows_debug_string(text);

        if let Ok(mut g) = self.ring.lock() {
            for raw_line in text.split_inclusive('\n') {
                let cleaned = raw_line.trim_end_matches(['\r', '\n']);
                if g.len() >= self.capacity {
                    g.pop_front();
                }
                g.push_back(format!("[{stream}] {cleaned}"));
            }
        }

        if let Ok(mut f_guard) = self.log_file.lock()
            && let Some(writer) = f_guard.as_mut()
        {
            let _ = writer.write_all(text.as_bytes());
            let _ = writer.flush();
        }
    }
}

impl RuntimeSink for DesktopSink {
    fn write_stdout(&self, text: &str) {
        self.record("stdout", text);
    }

    fn write_stderr(&self, text: &str) {
        self.record("stderr", text);
    }
}

/// Обрабатывает сообщение паники: записывает в `DesktopSink` и вызывает callback диалога/репорта.
pub fn dispatch_desktop_panic(sink: &DesktopSink, message: &str, on_panic: &dyn Fn(&str)) {
    sink.write_stderr(&format!("PANIC: {message}\n"));
    on_panic(message);
}

/// Регистрирует глобальный panic hook, записывающий панику в `DesktopSink` и вызывающий `on_panic`
/// (например, нативный модальный диалог об ошибке).
pub fn install_desktop_panic_hook<F>(sink: Arc<DesktopSink>, on_panic: F)
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info.to_string();
        dispatch_desktop_panic(&sink, &msg, &on_panic);
        prev(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn desktop_sink_ring_buffer_caps_and_records_file() {
        let tmp = std::env::temp_dir().join(format!(
            "aoclang_desktop_sink_test_{}.log",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&tmp);

        let sink = DesktopSink::with_log_file(3, &tmp).expect("log file open");
        sink.write_stdout("line1\nline2\n");
        sink.write_stderr("err1\n");
        sink.write_stdout("line3\n");

        let lines = sink.recent_lines();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "[stdout] line2");
        assert_eq!(lines[1], "[stderr] err1");
        assert_eq!(lines[2], "[stdout] line3");

        let file_text = std::fs::read_to_string(&tmp).expect("read log file");
        assert!(file_text.contains("line1\nline2\n"), "{file_text}");
        assert!(file_text.contains("err1\n"), "{file_text}");
        assert!(file_text.contains("line3\n"), "{file_text}");

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn desktop_panic_hook_captures_message_and_invokes_callback() {
        let sink = Arc::new(DesktopSink::new(16));
        let called = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(Mutex::new(String::new()));

        let called_clone = Arc::clone(&called);
        let captured_clone = Arc::clone(&captured);
        dispatch_desktop_panic(&sink, "ui panic test", &move |msg| {
            called_clone.fetch_add(1, Ordering::SeqCst);
            *captured_clone.lock().unwrap() = msg.to_string();
        });

        assert_eq!(called.load(Ordering::SeqCst), 1);
        assert_eq!(*captured.lock().unwrap(), "ui panic test");
        assert!(
            sink.recent_lines()
                .iter()
                .any(|l| l.contains("PANIC: ui panic test"))
        );
    }
}
