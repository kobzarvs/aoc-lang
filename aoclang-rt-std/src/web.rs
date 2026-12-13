//! Веб-помощники рантайма (4D: Full-Stack Web):
//! - `JsInt` (безопасный 53-битный диапазон JS `Number`: `-(2^53 - 1) ..= (2^53 - 1)`);
//! - преобразования `json_i64_to_string` / `json_i64_from_string` для политики `json_i64 = "string"`;
//! - бинарные RPC-фреймы (`encode_rpc_frame` / `decode_rpc_frame`) без потери 64-битных целых;
//! - RAII-обёртки `DomClosure` и `EventListenerGuard` для безопасного освобождения обработчиков DOM.

use std::fmt;
use std::num::ParseIntError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Минимальное безопасное целое JS `Number` (`-(2^53 - 1)`).
pub const JS_SAFE_INT_MIN: i64 = -((1i64 << 53) - 1);
/// Максимальное безопасное целое JS `Number` (`2^53 - 1`).
pub const JS_SAFE_INT_MAX: i64 = (1i64 << 53) - 1;

/// Ошибка выхода `i64` за пределы точного представления `f64` в JavaScript (`i53`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrecisionLossError {
    pub value: i64,
}

impl fmt::Display for PrecisionLossError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "значение {} выходит за безопасный диапазон JS Number ({}..={})",
            self.value, JS_SAFE_INT_MIN, JS_SAFE_INT_MAX
        )
    }
}

impl std::error::Error for PrecisionLossError {}

/// Безопасное 53-битное целое для JSON/JS Number арифметики без тихой потери точности.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JsInt(i64);

impl JsInt {
    pub const MIN: i64 = JS_SAFE_INT_MIN;
    pub const MAX: i64 = JS_SAFE_INT_MAX;

    pub fn new(value: i64) -> Result<Self, PrecisionLossError> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(PrecisionLossError { value })
        }
    }

    pub const fn get(self) -> i64 {
        self.0
    }

    pub const fn as_f64(self) -> f64 {
        self.0 as f64
    }
}

impl fmt::Display for JsInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<i64> for JsInt {
    type Error = PrecisionLossError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

/// Сериализация `i64` в строку для политики `json_i64 = "string"` (защита `i64::MAX` / `BigInt`).
pub fn json_i64_to_string(value: i64) -> String {
    value.to_string()
}

/// Десериализация `i64` из десятичной строки.
pub fn json_i64_from_string(raw: &str) -> Result<i64, ParseIntError> {
    raw.trim().parse::<i64>()
}

/// Сериализация `u64` в строку для политики `json_i64 = "string"`.
pub fn json_u64_to_string(value: u64) -> String {
    value.to_string()
}

/// Десериализация `u64` из десятичной строки.
pub fn json_u64_from_string(raw: &str) -> Result<u64, ParseIntError> {
    raw.trim().parse::<u64>()
}

const RPC_MAGIC: &[u8; 4] = b"AOCR";
const RPC_VERSION: u8 = 1;

/// Ошибка кодирования/декодирования бинарного RPC-фрейма.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RpcFrameError {
    InvalidMagic,
    UnsupportedVersion(u8),
    Truncated,
    InvalidRouteUtf8,
    RouteTooLong,
    PayloadTooLarge,
}

impl fmt::Display for RpcFrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => f.write_str("некорректная сигнатура RPC-фрейма"),
            Self::UnsupportedVersion(v) => write!(f, "неподдерживаемая версия RPC-фрейма: {v}"),
            Self::Truncated => f.write_str("усечённый RPC-фрейм"),
            Self::InvalidRouteUtf8 => f.write_str("имя маршрута RPC не является UTF-8"),
            Self::RouteTooLong => f.write_str("имя маршрута RPC превышает u16::MAX"),
            Self::PayloadTooLarge => f.write_str("размер полезной нагрузки RPC превышает u32::MAX"),
        }
    }
}

impl std::error::Error for RpcFrameError {}

/// Кодирует бинарный RPC-фрейм (`AOCR`, `v1`, `route_len: u16 LE`, `route`, `payload_len: u32 LE`, `payload`).
pub fn encode_rpc_frame(route: &str, payload: &[u8]) -> Result<Vec<u8>, RpcFrameError> {
    let route_bytes = route.as_bytes();
    let route_len = u16::try_from(route_bytes.len()).map_err(|_| RpcFrameError::RouteTooLong)?;
    let payload_len = u32::try_from(payload.len()).map_err(|_| RpcFrameError::PayloadTooLarge)?;
    let mut out = Vec::with_capacity(4 + 1 + 2 + route_bytes.len() + 4 + payload.len());
    out.extend_from_slice(RPC_MAGIC);
    out.push(RPC_VERSION);
    out.extend_from_slice(&route_len.to_le_bytes());
    out.extend_from_slice(route_bytes);
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Декодирует бинарный RPC-фрейм без копирования данных.
pub fn decode_rpc_frame(frame: &[u8]) -> Result<(&str, &[u8]), RpcFrameError> {
    if frame.len() < 4 + 1 + 2 + 4 {
        return Err(RpcFrameError::Truncated);
    }
    if &frame[0..4] != RPC_MAGIC {
        return Err(RpcFrameError::InvalidMagic);
    }
    if frame[4] != RPC_VERSION {
        return Err(RpcFrameError::UnsupportedVersion(frame[4]));
    }
    let route_len = usize::from(u16::from_le_bytes([frame[5], frame[6]]));
    let route_start = 7usize;
    let route_end = route_start
        .checked_add(route_len)
        .ok_or(RpcFrameError::Truncated)?;
    if frame.len() < route_end + 4 {
        return Err(RpcFrameError::Truncated);
    }
    let route = std::str::from_utf8(&frame[route_start..route_end])
        .map_err(|_| RpcFrameError::InvalidRouteUtf8)?;
    let payload_len = usize::try_from(u32::from_le_bytes([
        frame[route_end],
        frame[route_end + 1],
        frame[route_end + 2],
        frame[route_end + 3],
    ]))
    .map_err(|_| RpcFrameError::PayloadTooLarge)?;
    let payload_start = route_end + 4;
    let payload_end = payload_start
        .checked_add(payload_len)
        .ok_or(RpcFrameError::Truncated)?;
    if frame.len() < payload_end {
        return Err(RpcFrameError::Truncated);
    }
    Ok((route, &frame[payload_start..payload_end]))
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub fn js_safe_int_to_js_value(value: i64) -> Result<wasm_bindgen::JsValue, PrecisionLossError> {
    let checked = JsInt::new(value)?;
    Ok(wasm_bindgen::JsValue::from_f64(checked.as_f64()))
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub fn js_i64_string_value(value: i64) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(&json_i64_to_string(value))
}

type HostDomCallback = Box<dyn FnMut(&str) + Send>;
type DetachFn = Box<dyn FnOnce(&str, &str) + Send>;

/// RAII-обёртка DOM-замыкания: освобождается автоматически при `Drop` (без `Closure::forget()`).
pub struct DomClosure {
    alive: Arc<AtomicBool>,
    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    _wasm_closure: Option<wasm_bindgen::closure::Closure<dyn FnMut(wasm_bindgen::JsValue)>>,
    host_cb: Option<HostDomCallback>,
}

impl DomClosure {
    /// Создаёт хост-совместимую/моковую RAII-обёртку замыкания для тестов и универсального кода.
    pub fn new_host<F>(cb: F) -> Self
    where
        F: FnMut(&str) + Send + 'static,
    {
        Self {
            alive: Arc::new(AtomicBool::new(true)),
            #[cfg(all(feature = "web", target_arch = "wasm32"))]
            _wasm_closure: None,
            host_cb: Some(Box::new(cb)),
        }
    }

    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    pub fn from_wasm_closure(
        closure: wasm_bindgen::closure::Closure<dyn FnMut(wasm_bindgen::JsValue)>,
    ) -> Self {
        Self {
            alive: Arc::new(AtomicBool::new(true)),
            _wasm_closure: Some(closure),
            host_cb: None,
        }
    }

    /// Возвращает флаг активности замыкания (становится `false` после `Drop`).
    pub fn alive_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.alive)
    }

    pub fn invoke_host(&mut self, event_payload: &str) {
        if let Some(cb) = self.host_cb.as_mut() {
            cb(event_payload);
        }
    }
}

impl Drop for DomClosure {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        #[cfg(all(feature = "web", target_arch = "wasm32"))]
        {
            self._wasm_closure = None;
        }
        self.host_cb = None;
    }
}

/// RAII-страж подписки на DOM-событие: автоматически отписывается (`detach`) и освобождает `DomClosure` при `Drop`.
pub struct EventListenerGuard {
    target_id: String,
    event_name: String,
    closure: Option<DomClosure>,
    detach: Option<DetachFn>,
}

impl EventListenerGuard {
    pub fn new<F>(
        target_id: impl Into<String>,
        event_name: impl Into<String>,
        closure: DomClosure,
        detach: F,
    ) -> Self
    where
        F: FnOnce(&str, &str) + Send + 'static,
    {
        Self {
            target_id: target_id.into(),
            event_name: event_name.into(),
            closure: Some(closure),
            detach: Some(Box::new(detach)),
        }
    }

    pub fn target_id(&self) -> &str {
        &self.target_id
    }

    pub fn event_name(&self) -> &str {
        &self.event_name
    }

    pub fn trigger_host(&mut self, payload: &str) {
        if let Some(c) = self.closure.as_mut() {
            c.invoke_host(payload);
        }
    }
}

impl Drop for EventListenerGuard {
    fn drop(&mut self) {
        if let Some(detach) = self.detach.take() {
            detach(&self.target_id, &self.event_name);
        }
        self.closure = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_int_rejects_precision_loss_beyond_i53() {
        assert_eq!(JsInt::new(JS_SAFE_INT_MAX).unwrap().get(), JS_SAFE_INT_MAX);
        assert_eq!(JsInt::new(JS_SAFE_INT_MIN).unwrap().get(), JS_SAFE_INT_MIN);
        assert!(JsInt::new(JS_SAFE_INT_MAX + 1).is_err());
        assert!(JsInt::new(JS_SAFE_INT_MIN - 1).is_err());
    }

    #[test]
    fn json_i64_string_roundtrips_i64_extrema() {
        for v in [i64::MIN, -1, 0, 9_007_199_254_740_993, i64::MAX] {
            let s = json_i64_to_string(v);
            assert_eq!(json_i64_from_string(&s).unwrap(), v);
        }
        assert_eq!(
            json_u64_from_string(&json_u64_to_string(u64::MAX)).unwrap(),
            u64::MAX
        );
    }

    #[test]
    fn binary_rpc_frame_roundtrips_cleanly() {
        let raw_id = i64::MAX.to_le_bytes();
        let frame = encode_rpc_frame("/api/orders", &raw_id).unwrap();
        let (route, payload) = decode_rpc_frame(&frame).unwrap();
        assert_eq!(route, "/api/orders");
        assert_eq!(payload, &raw_id);
        assert_eq!(i64::from_le_bytes(payload.try_into().unwrap()), i64::MAX);
    }

    #[test]
    fn raii_event_listener_guard_detaches_and_drops_closure_on_drop() {
        let detached = Arc::new(AtomicBool::new(false));
        let called = Arc::new(AtomicBool::new(false));
        let alive;
        {
            let called_c = Arc::clone(&called);
            let closure = DomClosure::new_host(move |msg| {
                if msg == "click" {
                    called_c.store(true, Ordering::SeqCst);
                }
            });
            alive = closure.alive_handle();
            assert!(alive.load(Ordering::SeqCst));

            let detached_c = Arc::clone(&detached);
            let mut guard = EventListenerGuard::new("btn-1", "click", closure, move |id, ev| {
                assert_eq!(id, "btn-1");
                assert_eq!(ev, "click");
                detached_c.store(true, Ordering::SeqCst);
            });
            guard.trigger_host("click");
            assert!(called.load(Ordering::SeqCst));
            assert!(!detached.load(Ordering::SeqCst));
        }
        assert!(detached.load(Ordering::SeqCst));
        assert!(!alive.load(Ordering::SeqCst));
    }
}
