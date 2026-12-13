//! Модуль подключаемой визуализации и пошаговой анимации (`vis`) для нативного рантайма `aoclang`.
//!
//! * По умолчанию (когда переменная окружения `AOC_VIS_OUT` не задана) все вызовы `vis::*`
//!   коротко замыкаются через `#[inline]` проверку `enabled()` за ~0 нс без аллокаций и блокировок.
//! * При установленной `AOC_VIS_OUT=path/to/trace.json` события записываются в `VisCollector`
//!   и сериализуются в формат `VisTrace` v1 (camelCase JSON) при вызове `flush()`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use aoclang_rt_alloc::{Show, to_str};
use aoclang_rt_core::ShowCore;

pub const MAX_VIS_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_VIS_ITEMS: usize = 100_000;
pub const MAX_VIS_STEPS: usize = 10_000;
pub const MAX_VIS_SCENES: usize = 32;

const DEFAULT_GROUP_COLORS: [&str; 7] = [
    "blue", "amber", "emerald", "purple", "cyan", "orange", "pink",
];

/// Копируемый 4-байтовый дескриптор сцены визуализации (`VisScene`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VisScene(pub u32);

impl ShowCore for VisScene {
    fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(out, "VisScene({})", self.0)
    }
}

impl Show for VisScene {
    fn show(&self, out: &mut String) {
        let _ = write!(out, "VisScene({})", self.0);
    }
}

impl aoclang_rt_alloc::seq::AocCmp for VisScene {
    fn aoc_cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}

/// Приведение числовых координат (`int`, `float` и размерных целых) к `f64`.
pub trait VisNum: Copy {
    fn to_vis_f64(self) -> f64;
}

macro_rules! impl_vis_num {
    ($($t:ty),* $(,)?) => {
        $(
            impl VisNum for $t {
                #[inline]
                fn to_vis_f64(self) -> f64 {
                    self as f64
                }
            }
        )*
    };
}

impl_vis_num!(
    i64, i8, i16, i32, i128, isize, u8, u16, u32, u64, u128, usize, f64, f32
);

/// Двумерная числовая точка `(Num, Num)`.
pub trait VisPt: Copy {
    fn to_vis_pt(self) -> [f64; 2];
}

impl<X: VisNum, Y: VisNum> VisPt for (X, Y) {
    #[inline]
    fn to_vis_pt(self) -> [f64; 2] {
        [
            sanitize_f64(self.0.to_vis_f64()),
            sanitize_f64(self.1.to_vis_f64()),
        ]
    }
}

impl VisPt for [f64; 2] {
    #[inline]
    fn to_vis_pt(self) -> [f64; 2] {
        [sanitize_f64(self[0]), sanitize_f64(self[1])]
    }
}

#[inline]
pub fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() {
        if v == 0.0 { 0.0 } else { v }
    } else {
        0.0
    }
}

static VIS_ENV_ENABLED: OnceLock<bool> = OnceLock::new();
static VIS_TEST_CAPTURE_COUNT: AtomicUsize = AtomicUsize::new(0);
static DISABLED_SCENE_COUNTER: AtomicU32 = AtomicU32::new(0);
static GLOBAL_COLLECTOR: OnceLock<Mutex<VisState>> = OnceLock::new();

#[inline]
fn next_disabled_scene_id() -> VisScene {
    let prev = DISABLED_SCENE_COUNTER
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
            Some(cur.saturating_add(1))
        })
        .unwrap_or(u32::MAX);
    VisScene(prev.saturating_add(1))
}

thread_local! {
    static THREAD_COLLECTOR: RefCell<Option<VisState>> = const { RefCell::new(None) };
}

struct VisState {
    current_section: &'static str,
    collector: Option<VisCollector>,
}

impl Default for VisState {
    fn default() -> Self {
        Self {
            current_section: "main",
            collector: None,
        }
    }
}

/// Быстрая проверка активности записи визуализации (`~0 нс`, когда `AOC_VIS_OUT` не задана).
#[inline]
pub fn enabled() -> bool {
    *VIS_ENV_ENABLED
        .get_or_init(|| std::env::var_os("AOC_VIS_OUT").is_some_and(|val| !val.is_empty()))
        || (VIS_TEST_CAPTURE_COUNT.load(Ordering::Relaxed) > 0
            && THREAD_COLLECTOR.with(|slot| slot.borrow().is_some()))
}

fn with_state<R>(f: impl FnOnce(&mut VisState) -> R) -> Option<R> {
    let mut f_opt = Some(f);
    if VIS_TEST_CAPTURE_COUNT.load(Ordering::Relaxed) > 0 {
        let mut opt_res = None;
        let handled = THREAD_COLLECTOR.with(|slot| {
            let mut borrow = slot.borrow_mut();
            if let Some(state) = borrow.as_mut()
                && let Some(cb) = f_opt.take()
            {
                opt_res = Some(cb(state));
                true
            } else {
                false
            }
        });
        if handled {
            return opt_res;
        }
    }
    if !*VIS_ENV_ENABLED
        .get_or_init(|| std::env::var_os("AOC_VIS_OUT").is_some_and(|val| !val.is_empty()))
    {
        return None;
    }
    let mtx = GLOBAL_COLLECTOR.get_or_init(|| Mutex::new(VisState::default()));
    let mut guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
    f_opt.take().map(|cb| cb(&mut guard))
}

/// Запускает замыкание с потоко-локальным перехватом `VisTrace` JSON (для модульных тестов без `set_var`).
pub fn with_captured_trace<R>(f: impl FnOnce() -> R) -> (R, Option<String>) {
    VIS_TEST_CAPTURE_COUNT.fetch_add(1, Ordering::SeqCst);
    let prev = THREAD_COLLECTOR.with(|slot| slot.borrow_mut().replace(VisState::default()));
    struct Guard(Option<VisState>);
    impl Drop for Guard {
        fn drop(&mut self) {
            let prev = self.0.take();
            THREAD_COLLECTOR.with(|slot| {
                *slot.borrow_mut() = prev;
            });
            VIS_TEST_CAPTURE_COUNT.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let _guard = Guard(prev);
    let result = f();
    let json = THREAD_COLLECTOR.with(|slot| {
        let mut borrow = slot.borrow_mut();
        borrow
            .as_mut()
            .and_then(|st| st.collector.take())
            .map(|mut col| {
                col.finalize();
                col.to_json()
            })
    });
    (result, json)
}

/// Устанавливает текущую секцию выполнения (`"common"`, `"part1"`, `"part2"`, `"main"`).
#[inline]
pub fn set_section(section: &'static str) {
    if !enabled() {
        return;
    }
    let _ = with_state(|st| {
        st.current_section = match section {
            "common" => "common",
            "part1" => "part1",
            "part2" => "part2",
            _ => "main",
        };
    });
}

/// RAII-страж сброса трассы `vis` при нормальном выходе или раскрутке паники.
pub struct FlushGuard;

impl Drop for FlushGuard {
    fn drop(&mut self) {
        flush();
    }
}

/// Сбрасывает накопленный `VisTrace` JSON в путь из `AOC_VIS_OUT` (если были вызовы `vis`).
pub fn flush() {
    if !enabled() {
        return;
    }
    // Если активен потоко-локальный захват `with_captured_trace`, не перехватываем его раньше времени.
    if VIS_TEST_CAPTURE_COUNT.load(Ordering::Relaxed) > 0
        && THREAD_COLLECTOR.with(|slot| slot.borrow().is_some())
    {
        return;
    }
    let Some(out_path) = std::env::var_os("AOC_VIS_OUT").filter(|v| !v.is_empty()) else {
        return;
    };
    let Some(mtx) = GLOBAL_COLLECTOR.get() else {
        return;
    };
    let mut guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut collector) = guard.collector.take() else {
        return;
    };
    collector.finalize();
    let json = collector.to_json();
    drop(guard);
    if let Some(parent) = std::path::Path::new(&out_path).parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(out_path, json);
}

// =========================================================================
// Внутреннее представление VisTrace v1 и VisCollector
// =========================================================================

#[derive(Clone, Debug)]
pub enum VisPalette {
    Named(String),
    Map(BTreeMap<String, String>),
}

impl VisPalette {
    pub fn estimated_bytes(&self) -> usize {
        match self {
            Self::Named(s) => s.len(),
            Self::Map(m) => m.iter().fold(0usize, |bytes, (key, value)| {
                bytes
                    .saturating_add(48)
                    .saturating_add(key.len())
                    .saturating_add(value.len())
            }),
        }
    }
}

#[derive(Clone, Debug)]
struct VisGroupEntry {
    name: String,
    color: String,
    explicit_color: bool,
}

#[derive(Clone, Debug)]
struct VisStepIR {
    index: u32,
    caption: String,
    ms: Option<u32>,
    focus: Option<[f64; 4]>,
}

#[derive(Clone, Debug)]
struct VisItemBase {
    born_step: u32,
    until_step: Option<u32>,
    bg: Option<bool>,
    id: Option<String>,
    group: Option<String>,
    color: Option<String>,
}

#[derive(Clone, Debug)]
enum VisItemPayload {
    Point {
        x: f64,
        y: f64,
        label: Option<String>,
        coords: Option<bool>,
        target: Option<bool>,
        axes: Option<bool>,
        size: Option<f64>,
    },
    Points {
        coords: Vec<f64>,
        size: Option<f64>,
    },
    Segment {
        a: [f64; 2],
        b: [f64; 2],
        label: Option<String>,
        dashed: Option<bool>,
        width: Option<f64>,
    },
    Midpoint {
        a: [f64; 2],
        b: [f64; 2],
        mid: [f64; 2],
        label: String,
    },
    Arrow {
        from: [f64; 2],
        to: [f64; 2],
        label: Option<String>,
        delta: Option<bool>,
        curve: Option<f64>,
        dashed: Option<bool>,
    },
    Measure {
        a: [f64; 2],
        b: [f64; 2],
        label: Option<String>,
    },
    Poly {
        coords: Vec<f64>,
        closed: bool,
        fill: Option<bool>,
        dashed: Option<bool>,
        label: Option<String>,
    },
    Rect {
        min: [f64; 2],
        max: [f64; 2],
        fill: Option<bool>,
        dashed: Option<bool>,
        label: Option<String>,
    },
    Grid {
        w: usize,
        h: usize,
        rows: Vec<String>,
        palette: Option<VisPalette>,
        chars: Option<bool>,
    },
    Cells {
        coords: Vec<f64>,
        label: Option<String>,
        target: Option<bool>,
    },
    Path {
        coords: Vec<f64>,
        arrows: Option<bool>,
        dashed: Option<bool>,
        label: Option<String>,
    },
    Graph {
        directed: bool,
        layout: &'static str,
        nodes: Vec<String>,
        edges: Vec<(String, String, Option<String>)>,
    },
    Node {
        key: String,
        label: Option<String>,
        pos: Option<[f64; 2]>,
        target: Option<bool>,
    },
    Edge {
        u: String,
        v: String,
        label: Option<String>,
        directed: Option<bool>,
        dashed: Option<bool>,
        curve: Option<f64>,
    },
    Chart {
        chart_kind: &'static str,
        values: Vec<f64>,
        labels: Option<Vec<String>>,
        label: Option<String>,
    },
    Intervals {
        spans: Vec<[f64; 2]>,
        track: i64,
        label: Option<String>,
    },
}

#[derive(Clone, Debug)]
struct VisItemIR {
    base: VisItemBase,
    payload: VisItemPayload,
}

#[derive(Clone, Debug)]
struct VisSceneState {
    id: u32,
    name: String,
    section: &'static str,
    kind: &'static str,
    scale: &'static str,
    y_axis: &'static str,
    y_axis_explicit: bool,
    show_grid: bool,
    accumulate: bool,
    caption: Option<String>,
    committed_steps: u32,
    groups: Vec<VisGroupEntry>,
    group_indices: HashMap<String, usize>,
    steps: Vec<VisStepIR>,
    items: Vec<VisItemIR>,
}

#[derive(Clone, Debug, Default)]
struct VisCollector {
    title: Option<String>,
    truncated: bool,
    scenes: Vec<VisSceneState>,
    active_scene: Option<u32>,
    next_scene_id: u32,
    total_items: usize,
    total_steps: usize,
    used_bytes: usize,
}

#[derive(Clone, Copy, Default)]
pub struct BaseOpts<'a> {
    pub bg: bool,
    pub once: bool,
    pub id: &'a str,
    pub group: &'a str,
    pub color: &'a str,
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn opt_true(b: bool) -> Option<bool> {
    b.then_some(true)
}

fn normalize_scene_kind(kind: &str) -> &'static str {
    match kind {
        "grid" => "grid",
        "graph" => "graph",
        "chart" => "chart",
        _ => "plane",
    }
}

fn normalize_scale(scale: Option<&str>, kind: &'static str) -> &'static str {
    match scale {
        Some("auto") => "auto",
        Some("1:1") => "1:1",
        Some(_) => {
            if kind == "chart" {
                "auto"
            } else {
                "1:1"
            }
        }
        None => {
            if kind == "chart" {
                "auto"
            } else {
                "1:1"
            }
        }
    }
}

fn normalize_y_axis(y_axis: &str, kind: &'static str) -> (&'static str, bool) {
    match y_axis {
        "up" => ("up", true),
        "down" => ("down", true),
        _ => (if kind == "grid" { "down" } else { "up" }, false),
    }
}

fn normalize_graph_layout(layout: &str) -> &'static str {
    match layout {
        "layered" => "layered",
        "force" => "force",
        "circle" => "circle",
        _ => "auto",
    }
}

fn normalize_chart_kind(kind: &str) -> &'static str {
    match kind {
        "line" => "line",
        "area" => "area",
        _ => "bar",
    }
}

fn default_scene_name(section: &'static str) -> &'static str {
    match section {
        "common" => "Common",
        "part1" => "Part 1",
        "part2" => "Part 2",
        _ => "Main",
    }
}

impl VisCollector {
    fn try_charge_bytes(&mut self, bytes: usize) -> bool {
        let next = self.used_bytes.saturating_add(bytes);
        if next > MAX_VIS_BYTES {
            self.truncated = true;
            return false;
        }
        self.used_bytes = next;
        true
    }

    fn set_title(&mut self, text: &str) {
        if !self.try_charge_bytes(text.len()) {
            return;
        }
        self.title = non_empty(text);
    }

    #[inline]
    fn alloc_explicit_scene_id(&mut self) -> u32 {
        self.next_scene_id = self.next_scene_id.saturating_add(1);
        self.next_scene_id
    }

    #[allow(clippy::too_many_arguments)]
    fn create_scene(
        &mut self,
        section: &'static str,
        name: &str,
        kind_raw: &str,
        scale_raw: Option<&str>,
        y_axis_raw: &str,
        accumulate: bool,
        show_grid: bool,
        caption_raw: &str,
    ) -> VisScene {
        let id = self.alloc_explicit_scene_id();
        if self.scenes.len() >= MAX_VIS_SCENES {
            self.truncated = true;
            self.active_scene = Some(id);
            return VisScene(id);
        }
        let est = 128usize
            .saturating_add(name.len())
            .saturating_add(caption_raw.len());
        if !self.try_charge_bytes(est) {
            self.active_scene = Some(id);
            return VisScene(id);
        }
        let kind = normalize_scene_kind(kind_raw);
        let scale = normalize_scale(scale_raw, kind);
        let (y_axis, y_axis_explicit) = normalize_y_axis(y_axis_raw, kind);
        self.scenes.push(VisSceneState {
            id,
            name: name.to_string(),
            section,
            kind,
            scale,
            y_axis,
            y_axis_explicit,
            show_grid,
            accumulate,
            caption: non_empty(caption_raw),
            committed_steps: 0,
            groups: Vec::new(),
            group_indices: HashMap::new(),
            steps: Vec::new(),
            items: Vec::new(),
        });
        self.active_scene = Some(id);
        VisScene(id)
    }

    fn create_implicit_scene(&mut self, section: &'static str) {
        self.active_scene = Some(0);
        if self.scenes.len() >= MAX_VIS_SCENES {
            self.truncated = true;
            return;
        }
        let name = default_scene_name(section);
        let est = 128usize.saturating_add(name.len());
        if !self.try_charge_bytes(est) {
            return;
        }
        let kind = normalize_scene_kind("plane");
        let scale = normalize_scale(None, kind);
        let (y_axis, y_axis_explicit) = normalize_y_axis("auto", kind);
        self.scenes.push(VisSceneState {
            id: 0,
            name: name.to_string(),
            section,
            kind,
            scale,
            y_axis,
            y_axis_explicit,
            show_grid: true,
            accumulate: true,
            caption: None,
            committed_steps: 0,
            groups: Vec::new(),
            group_indices: HashMap::new(),
            steps: Vec::new(),
            items: Vec::new(),
        });
    }

    fn resolve_target_scene_idx(
        &mut self,
        target: Option<VisScene>,
        section: &'static str,
    ) -> Option<usize> {
        match target {
            Some(VisScene(0)) => None,
            Some(VisScene(id)) => self.scenes.iter().position(|s| s.id == id),
            None => {
                let active_id = match self.active_scene {
                    Some(id) => id,
                    None => {
                        self.create_implicit_scene(section);
                        0
                    }
                };
                self.scenes.iter().position(|s| s.id == active_id)
            }
        }
    }

    fn add_step(
        &mut self,
        target: Option<VisScene>,
        section: &'static str,
        caption: &str,
        focus: Option<[f64; 4]>,
        ms: Option<i64>,
    ) {
        let Some(idx) = self.resolve_target_scene_idx(target, section) else {
            return;
        };
        if self.total_steps >= MAX_VIS_STEPS {
            self.truncated = true;
            return;
        }
        if !self.try_charge_bytes(64usize.saturating_add(caption.len())) {
            return;
        }
        self.total_steps += 1;
        let scene = &mut self.scenes[idx];
        scene.committed_steps += 1;
        let clamped_ms = ms.map(|m| m.clamp(10, 60_000) as u32);
        scene.steps.push(VisStepIR {
            index: scene.committed_steps,
            caption: caption.to_string(),
            ms: clamped_ms,
            focus,
        });
    }

    fn set_caption(&mut self, target: Option<VisScene>, section: &'static str, text: &str) {
        let Some(idx) = self.resolve_target_scene_idx(target, section) else {
            return;
        };
        if !self.try_charge_bytes(text.len()) {
            return;
        }
        self.scenes[idx].caption = non_empty(text);
    }

    fn clear_scene(&mut self, target: Option<VisScene>, section: &'static str) {
        let Some(idx) = self.resolve_target_scene_idx(target, section) else {
            return;
        };
        let scene = &mut self.scenes[idx];
        let committed = scene.committed_steps;
        let before = scene.items.len();
        scene
            .items
            .retain(|it| it.base.bg == Some(true) || it.base.born_step <= committed);
        let removed = before.saturating_sub(scene.items.len());
        self.total_items = self.total_items.saturating_sub(removed);
        if committed > 0 {
            for item in &mut scene.items {
                if item.base.bg != Some(true)
                    && item.base.until_step.is_none()
                    && item.base.born_step <= committed
                {
                    item.base.until_step = Some(committed);
                }
            }
        }
    }

    fn push_item(
        &mut self,
        target: Option<VisScene>,
        section: &'static str,
        opts: BaseOpts<'_>,
        payload_bytes: usize,
        is_grid_op: bool,
        payload: VisItemPayload,
    ) {
        let Some(idx) = self.resolve_target_scene_idx(target, section) else {
            return;
        };
        if self.total_items >= MAX_VIS_ITEMS {
            self.truncated = true;
            return;
        }
        let meta_bytes = 64usize
            .saturating_add(opts.id.len())
            .saturating_add(opts.group.len())
            .saturating_add(opts.color.len())
            .saturating_add(payload_bytes);
        if !self.try_charge_bytes(meta_bytes) {
            return;
        }
        self.total_items += 1;
        let scene = &mut self.scenes[idx];
        if is_grid_op && !scene.y_axis_explicit {
            scene.y_axis = "down";
        }
        if !opts.group.is_empty() {
            if let Some(&group_idx) = scene.group_indices.get(opts.group) {
                let existing = &mut scene.groups[group_idx];
                if !opts.color.is_empty() && !existing.explicit_color {
                    existing.color = opts.color.to_string();
                    existing.explicit_color = true;
                }
            } else {
                let (color, explicit_color) = if !opts.color.is_empty() {
                    (opts.color.to_string(), true)
                } else {
                    let default_c =
                        DEFAULT_GROUP_COLORS[scene.groups.len() % DEFAULT_GROUP_COLORS.len()];
                    (default_c.to_string(), false)
                };
                scene
                    .group_indices
                    .insert(opts.group.to_string(), scene.groups.len());
                scene.groups.push(VisGroupEntry {
                    name: opts.group.to_string(),
                    color,
                    explicit_color,
                });
            }
        }
        let born_step = if opts.bg {
            0
        } else {
            scene.committed_steps + 1
        };
        let until_step = if opts.once && !opts.bg {
            Some(scene.committed_steps + 1)
        } else {
            None
        };
        scene.items.push(VisItemIR {
            base: VisItemBase {
                born_step,
                until_step,
                bg: opt_true(opts.bg),
                id: non_empty(opts.id),
                group: non_empty(opts.group),
                color: non_empty(opts.color),
            },
            payload,
        });
    }

    fn finalize(&mut self) {
        for scene in &mut self.scenes {
            if scene.committed_steps > 0
                && scene
                    .items
                    .iter()
                    .any(|it| it.base.bg != Some(true) && it.base.born_step > scene.committed_steps)
            {
                let step_bytes =
                    64usize.saturating_add(scene.caption.as_ref().map_or(0, String::len));
                if self.total_steps >= MAX_VIS_STEPS
                    || self.used_bytes.saturating_add(step_bytes) > MAX_VIS_BYTES
                {
                    self.truncated = true;
                    let last_step = scene.committed_steps;
                    for it in &mut scene.items {
                        if it.base.born_step > last_step {
                            it.base.born_step = last_step;
                        }
                        if let Some(until) = it.base.until_step
                            && until > last_step
                        {
                            it.base.until_step = Some(last_step);
                        }
                    }
                    continue;
                }
                self.total_steps += 1;
                self.used_bytes += step_bytes;
                let next_idx = scene.committed_steps + 1;
                scene.committed_steps = next_idx;
                scene.steps.push(VisStepIR {
                    index: next_idx,
                    caption: scene.caption.clone().unwrap_or_default(),
                    ms: None,
                    focus: None,
                });
            }
        }
    }

    fn to_json(&self) -> String {
        let mut out = String::with_capacity(self.used_bytes.clamp(256, 4 * 1024 * 1024));
        out.push_str("{\"version\":1");
        if let Some(title) = &self.title {
            out.push_str(",\"title\":");
            push_json_str(&mut out, title);
        }
        if self.truncated {
            out.push_str(",\"truncated\":true");
        }
        out.push_str(",\"scenes\":[");
        for (si, sc) in self.scenes.iter().enumerate() {
            if si > 0 {
                out.push(',');
            }
            sc.write_json(&mut out);
        }
        out.push_str("]}");
        out
    }
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_json_f64(out: &mut String, v: f64) {
    let clean = sanitize_f64(v);
    if clean.fract() == 0.0 && clean.abs() < 9_007_199_254_740_992.0 {
        let _ = write!(out, "{}", clean as i64);
    } else if clean != 0.0 && (clean.abs() >= 1e16 || clean.abs() < 1e-6) {
        let _ = write!(out, "{clean:e}");
    } else {
        let _ = write!(out, "{clean}");
    }
}

fn push_json_pair(out: &mut String, p: [f64; 2]) {
    out.push('[');
    push_json_f64(out, p[0]);
    out.push(',');
    push_json_f64(out, p[1]);
    out.push(']');
}

fn push_json_f64_slice(out: &mut String, xs: &[f64]) {
    out.push('[');
    for (i, &x) in xs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_f64(out, x);
    }
    out.push(']');
}

impl VisSceneState {
    fn write_json(&self, out: &mut String) {
        let _ = write!(out, "{{\"id\":{},\"name\":", self.id);
        push_json_str(out, &self.name);
        out.push_str(",\"section\":");
        push_json_str(out, self.section);
        out.push_str(",\"kind\":");
        push_json_str(out, self.kind);
        out.push_str(",\"scale\":");
        push_json_str(out, self.scale);
        out.push_str(",\"yAxis\":");
        push_json_str(out, self.y_axis);
        let _ = write!(
            out,
            ",\"showGrid\":{},\"accumulate\":{}",
            self.show_grid, self.accumulate
        );
        if let Some(cap) = &self.caption {
            out.push_str(",\"caption\":");
            push_json_str(out, cap);
        }
        out.push_str(",\"groups\":[");
        for (gi, g) in self.groups.iter().enumerate() {
            if gi > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(out, &g.name);
            out.push_str(",\"color\":");
            push_json_str(out, &g.color);
            out.push('}');
        }
        out.push_str("],\"steps\":[");
        for (ti, st) in self.steps.iter().enumerate() {
            if ti > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"index\":{},\"caption\":", st.index);
            push_json_str(out, &st.caption);
            if let Some(ms) = st.ms {
                let _ = write!(out, ",\"ms\":{ms}");
            }
            if let Some(f) = st.focus {
                out.push_str(",\"focus\":[");
                push_json_f64(out, f[0]);
                out.push(',');
                push_json_f64(out, f[1]);
                out.push(',');
                push_json_f64(out, f[2]);
                out.push(',');
                push_json_f64(out, f[3]);
                out.push(']');
            }
            out.push('}');
        }
        out.push_str("],\"items\":[");
        for (ii, it) in self.items.iter().enumerate() {
            if ii > 0 {
                out.push(',');
            }
            it.write_json(out);
        }
        out.push_str("]}");
    }
}

impl VisItemIR {
    fn write_json(&self, out: &mut String) {
        let _ = write!(out, "{{\"bornStep\":{}", self.base.born_step);
        if let Some(u) = self.base.until_step {
            let _ = write!(out, ",\"untilStep\":{u}");
        }
        if let Some(bg) = self.base.bg {
            let _ = write!(out, ",\"bg\":{bg}");
        }
        if let Some(id) = &self.base.id {
            out.push_str(",\"id\":");
            push_json_str(out, id);
        }
        if let Some(group) = &self.base.group {
            out.push_str(",\"group\":");
            push_json_str(out, group);
        }
        if let Some(color) = &self.base.color {
            out.push_str(",\"color\":");
            push_json_str(out, color);
        }
        match &self.payload {
            VisItemPayload::Point {
                x,
                y,
                label,
                coords,
                target,
                axes,
                size,
            } => {
                out.push_str(",\"op\":\"point\",\"x\":");
                push_json_f64(out, *x);
                out.push_str(",\"y\":");
                push_json_f64(out, *y);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
                if let Some(c) = coords {
                    let _ = write!(out, ",\"coords\":{c}");
                }
                if let Some(t) = target {
                    let _ = write!(out, ",\"target\":{t}");
                }
                if let Some(a) = axes {
                    let _ = write!(out, ",\"axes\":{a}");
                }
                if let Some(sz) = size {
                    out.push_str(",\"size\":");
                    push_json_f64(out, *sz);
                }
            }
            VisItemPayload::Points { coords, size } => {
                out.push_str(",\"op\":\"points\",\"coords\":");
                push_json_f64_slice(out, coords);
                if let Some(sz) = size {
                    out.push_str(",\"size\":");
                    push_json_f64(out, *sz);
                }
            }
            VisItemPayload::Segment {
                a,
                b,
                label,
                dashed,
                width,
            } => {
                out.push_str(",\"op\":\"segment\",\"a\":");
                push_json_pair(out, *a);
                out.push_str(",\"b\":");
                push_json_pair(out, *b);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
                if let Some(d) = dashed {
                    let _ = write!(out, ",\"dashed\":{d}");
                }
                if let Some(w) = width {
                    out.push_str(",\"width\":");
                    push_json_f64(out, *w);
                }
            }
            VisItemPayload::Midpoint { a, b, mid, label } => {
                out.push_str(",\"op\":\"midpoint\",\"a\":");
                push_json_pair(out, *a);
                out.push_str(",\"b\":");
                push_json_pair(out, *b);
                out.push_str(",\"mid\":");
                push_json_pair(out, *mid);
                out.push_str(",\"label\":");
                push_json_str(out, label);
            }
            VisItemPayload::Arrow {
                from,
                to,
                label,
                delta,
                curve,
                dashed,
            } => {
                out.push_str(",\"op\":\"arrow\",\"from\":");
                push_json_pair(out, *from);
                out.push_str(",\"to\":");
                push_json_pair(out, *to);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
                if let Some(dl) = delta {
                    let _ = write!(out, ",\"delta\":{dl}");
                }
                if let Some(cv) = curve {
                    out.push_str(",\"curve\":");
                    push_json_f64(out, *cv);
                }
                if let Some(d) = dashed {
                    let _ = write!(out, ",\"dashed\":{d}");
                }
            }
            VisItemPayload::Measure { a, b, label } => {
                out.push_str(",\"op\":\"measure\",\"a\":");
                push_json_pair(out, *a);
                out.push_str(",\"b\":");
                push_json_pair(out, *b);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
            }
            VisItemPayload::Poly {
                coords,
                closed,
                fill,
                dashed,
                label,
            } => {
                out.push_str(",\"op\":\"poly\",\"coords\":");
                push_json_f64_slice(out, coords);
                let _ = write!(out, ",\"closed\":{closed}");
                if let Some(fl) = fill {
                    let _ = write!(out, ",\"fill\":{fl}");
                }
                if let Some(d) = dashed {
                    let _ = write!(out, ",\"dashed\":{d}");
                }
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
            }
            VisItemPayload::Rect {
                min,
                max,
                fill,
                dashed,
                label,
            } => {
                out.push_str(",\"op\":\"rect\",\"min\":");
                push_json_pair(out, *min);
                out.push_str(",\"max\":");
                push_json_pair(out, *max);
                if let Some(fl) = fill {
                    let _ = write!(out, ",\"fill\":{fl}");
                }
                if let Some(d) = dashed {
                    let _ = write!(out, ",\"dashed\":{d}");
                }
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
            }
            VisItemPayload::Grid {
                w,
                h,
                rows,
                palette,
                chars,
            } => {
                let _ = write!(out, ",\"op\":\"grid\",\"w\":{w},\"h\":{h},\"rows\":[");
                for (ri, r) in rows.iter().enumerate() {
                    if ri > 0 {
                        out.push(',');
                    }
                    push_json_str(out, r);
                }
                out.push(']');
                if let Some(pal) = palette {
                    out.push_str(",\"palette\":");
                    match pal {
                        VisPalette::Named(s) => push_json_str(out, s),
                        VisPalette::Map(m) => {
                            out.push('{');
                            for (mi, (k, v)) in m.iter().enumerate() {
                                if mi > 0 {
                                    out.push(',');
                                }
                                push_json_str(out, k);
                                out.push(':');
                                push_json_str(out, v);
                            }
                            out.push('}');
                        }
                    }
                }
                if let Some(ch) = chars {
                    let _ = write!(out, ",\"chars\":{ch}");
                }
            }
            VisItemPayload::Cells {
                coords,
                label,
                target,
            } => {
                out.push_str(",\"op\":\"cells\",\"coords\":");
                push_json_f64_slice(out, coords);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
                if let Some(t) = target {
                    let _ = write!(out, ",\"target\":{t}");
                }
            }
            VisItemPayload::Path {
                coords,
                arrows,
                dashed,
                label,
            } => {
                out.push_str(",\"op\":\"path\",\"coords\":");
                push_json_f64_slice(out, coords);
                if let Some(ar) = arrows {
                    let _ = write!(out, ",\"arrows\":{ar}");
                }
                if let Some(d) = dashed {
                    let _ = write!(out, ",\"dashed\":{d}");
                }
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
            }
            VisItemPayload::Graph {
                directed,
                layout,
                nodes,
                edges,
            } => {
                let _ = write!(out, ",\"op\":\"graph\",\"directed\":{directed},\"layout\":");
                push_json_str(out, layout);
                out.push_str(",\"nodes\":[");
                for (ni, n) in nodes.iter().enumerate() {
                    if ni > 0 {
                        out.push(',');
                    }
                    push_json_str(out, n);
                }
                out.push_str("],\"edges\":[");
                for (ei, (u, v, w)) in edges.iter().enumerate() {
                    if ei > 0 {
                        out.push(',');
                    }
                    out.push('[');
                    push_json_str(out, u);
                    out.push(',');
                    push_json_str(out, v);
                    out.push(',');
                    match w {
                        Some(ws) => push_json_str(out, ws),
                        None => out.push_str("null"),
                    }
                    out.push(']');
                }
                out.push(']');
            }
            VisItemPayload::Node {
                key,
                label,
                pos,
                target,
            } => {
                out.push_str(",\"op\":\"node\",\"key\":");
                push_json_str(out, key);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
                if let Some(p) = pos {
                    out.push_str(",\"pos\":");
                    push_json_pair(out, *p);
                }
                if let Some(t) = target {
                    let _ = write!(out, ",\"target\":{t}");
                }
            }
            VisItemPayload::Edge {
                u,
                v,
                label,
                directed,
                dashed,
                curve,
            } => {
                out.push_str(",\"op\":\"edge\",\"u\":");
                push_json_str(out, u);
                out.push_str(",\"v\":");
                push_json_str(out, v);
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
                if let Some(dir) = directed {
                    let _ = write!(out, ",\"directed\":{dir}");
                }
                if let Some(d) = dashed {
                    let _ = write!(out, ",\"dashed\":{d}");
                }
                if let Some(cv) = curve {
                    out.push_str(",\"curve\":");
                    push_json_f64(out, *cv);
                }
            }
            VisItemPayload::Chart {
                chart_kind,
                values,
                labels,
                label,
            } => {
                out.push_str(",\"op\":\"chart\",\"chartKind\":");
                push_json_str(out, chart_kind);
                out.push_str(",\"values\":");
                push_json_f64_slice(out, values);
                if let Some(lbls) = labels {
                    out.push_str(",\"labels\":[");
                    for (li, l) in lbls.iter().enumerate() {
                        if li > 0 {
                            out.push(',');
                        }
                        push_json_str(out, l);
                    }
                    out.push(']');
                }
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
            }
            VisItemPayload::Intervals {
                spans,
                track,
                label,
            } => {
                out.push_str(",\"op\":\"intervals\",\"spans\":[");
                for (si, sp) in spans.iter().enumerate() {
                    if si > 0 {
                        out.push(',');
                    }
                    push_json_pair(out, *sp);
                }
                let _ = write!(out, "],\"track\":{track}");
                if let Some(lbl) = label {
                    out.push_str(",\"label\":");
                    push_json_str(out, lbl);
                }
            }
        }
        out.push('}');
    }
}

// =========================================================================
// Публичный API для сгенерированного Rust-кода (все функции #[inline])
// =========================================================================

fn ensure_collector(st: &mut VisState) -> &mut VisCollector {
    st.collector.get_or_insert_with(VisCollector::default)
}

#[inline]
pub fn focus_pt<P: VisPt>(p: P) -> Option<[f64; 4]> {
    if !enabled() {
        return None;
    }
    let [x, y] = p.to_vis_pt();
    Some([x, y, x, y])
}

#[inline]
pub fn focus_pts<P: VisPt>(pts: &[P]) -> Option<[f64; 4]> {
    if !enabled() || pts.is_empty() {
        return None;
    }
    let first = pts[0].to_vis_pt();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (first[0], first[1], first[0], first[1]);
    for item in &pts[1..] {
        let [x, y] = item.to_vis_pt();
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    Some([min_x, min_y, max_x, max_y])
}

#[inline]
pub fn focus_box(empty: bool, lo: [i64; 2], hi: [i64; 2]) -> Option<[f64; 4]> {
    if !enabled() || empty {
        return None;
    }
    let min_x = (lo[0] as f64).min(hi[0] as f64);
    let min_y = (lo[1] as f64).min(hi[1] as f64);
    let max_x = (lo[0] as f64).max(hi[0] as f64);
    let max_y = (lo[1] as f64).max(hi[1] as f64);
    Some([min_x, min_y, max_x, max_y])
}

#[inline]
pub fn palette_str(s: &str) -> Option<VisPalette> {
    if !enabled() || s.is_empty() {
        return None;
    }
    Some(VisPalette::Named(s.to_string()))
}

#[inline]
pub fn palette_map<K: Show>(m: &BTreeMap<K, String>) -> Option<VisPalette> {
    if !enabled() {
        return None;
    }
    let mut out = BTreeMap::new();
    for (k, v) in m {
        out.insert(to_str(k), v.clone());
    }
    Some(VisPalette::Map(out))
}

#[inline]
pub fn title(text: &str) {
    if !enabled() {
        return;
    }
    let _ = with_state(|st| {
        ensure_collector(st).set_title(text);
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn scene(
    name: &str,
    kind: &str,
    scale: Option<&str>,
    y_axis: &str,
    accumulate: bool,
    grid: bool,
    caption: &str,
) -> VisScene {
    if !enabled() {
        return next_disabled_scene_id();
    }
    with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).create_scene(sec, name, kind, scale, y_axis, accumulate, grid, caption)
    })
    .unwrap_or_else(next_disabled_scene_id)
}

#[inline]
pub fn step(target: Option<VisScene>, caption: &str, focus: Option<[f64; 4]>, ms: Option<i64>) {
    if !enabled() {
        return;
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).add_step(target, sec, caption, focus, ms);
    });
}

#[inline]
pub fn caption(target: Option<VisScene>, text: &str) {
    if !enabled() {
        return;
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).set_caption(target, sec, text);
    });
}

#[inline]
pub fn clear(target: Option<VisScene>) {
    if !enabled() {
        return;
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).clear_scene(target, sec);
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn point<P: VisPt>(
    target_scene: Option<VisScene>,
    p: P,
    label: &str,
    group: &str,
    color: &str,
    coords: Option<bool>,
    target: bool,
    axes: bool,
    size: Option<f64>,
    id: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let [x, y] = p.to_vis_pt();
    let clean_size = size.map(sanitize_f64);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id,
                group,
                color,
            },
            label.len() + 32,
            false,
            VisItemPayload::Point {
                x,
                y,
                label: non_empty(label),
                coords,
                target: opt_true(target),
                axes: opt_true(axes),
                size: clean_size,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn points_slice<P: VisPt>(
    target_scene: Option<VisScene>,
    pts: &[P],
    group: &str,
    color: &str,
    size: Option<f64>,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = pts.len().saturating_mul(16);
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let mut coords = Vec::with_capacity(pts.len().saturating_mul(2));
    for item in pts {
        let [x, y] = item.to_vis_pt();
        coords.push(x);
        coords.push(y);
    }
    let clean_size = size.map(sanitize_f64);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Points {
                coords,
                size: clean_size,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn points_set<P: VisPt>(
    target_scene: Option<VisScene>,
    pts: &BTreeSet<P>,
    group: &str,
    color: &str,
    size: Option<f64>,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = pts.len().saturating_mul(16);
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let mut coords = Vec::with_capacity(pts.len().saturating_mul(2));
    for item in pts {
        let [x, y] = item.to_vis_pt();
        coords.push(x);
        coords.push(y);
    }
    let clean_size = size.map(sanitize_f64);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Points {
                coords,
                size: clean_size,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn segment<A: VisPt, B: VisPt>(
    target_scene: Option<VisScene>,
    a: A,
    b: B,
    label: &str,
    color: &str,
    dashed: bool,
    width: Option<f64>,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let pa = a.to_vis_pt();
    let pb = b.to_vis_pt();
    let clean_w = width.map(sanitize_f64);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            label.len() + 32,
            false,
            VisItemPayload::Segment {
                a: pa,
                b: pb,
                label: non_empty(label),
                dashed: opt_true(dashed),
                width: clean_w,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn midpoint<A: VisPt, B: VisPt>(
    target_scene: Option<VisScene>,
    a: A,
    b: B,
    mid: Option<[f64; 2]>,
    label: &str,
    color: &str,
    group: &str,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let pa = a.to_vis_pt();
    let pb = b.to_vis_pt();
    let pm = mid.map(VisPt::to_vis_pt).unwrap_or([
        sanitize_f64((pa[0] + pb[0]) * 0.5),
        sanitize_f64((pa[1] + pb[1]) * 0.5),
    ]);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            label.len() + 48,
            false,
            VisItemPayload::Midpoint {
                a: pa,
                b: pb,
                mid: pm,
                label: label.to_string(),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn arrow<A: VisPt, B: VisPt>(
    target_scene: Option<VisScene>,
    from: A,
    to: B,
    label: &str,
    delta: bool,
    color: &str,
    curve: Option<f64>,
    dashed: bool,
    group: &str,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let pfrom = from.to_vis_pt();
    let pto = to.to_vis_pt();
    let clean_curve = curve.map(sanitize_f64).filter(|&c| c != 0.0);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            label.len() + 40,
            false,
            VisItemPayload::Arrow {
                from: pfrom,
                to: pto,
                label: non_empty(label),
                delta: opt_true(delta),
                curve: clean_curve,
                dashed: opt_true(dashed),
            },
        );
    });
}

#[inline]
pub fn measure<A: VisPt, B: VisPt>(
    target_scene: Option<VisScene>,
    a: A,
    b: B,
    label: &str,
    color: &str,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let pa = a.to_vis_pt();
    let pb = b.to_vis_pt();
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group: "",
                color,
            },
            label.len() + 32,
            false,
            VisItemPayload::Measure {
                a: pa,
                b: pb,
                label: non_empty(label),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn poly<P: VisPt>(
    target_scene: Option<VisScene>,
    pts: &[P],
    label: &str,
    color: &str,
    closed: bool,
    fill: bool,
    dashed: bool,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = pts.len().saturating_mul(16).saturating_add(label.len());
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let mut coords = Vec::with_capacity(pts.len().saturating_mul(2));
    for item in pts {
        let [x, y] = item.to_vis_pt();
        coords.push(x);
        coords.push(y);
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Poly {
                coords,
                closed,
                fill: Some(fill),
                dashed: opt_true(dashed),
                label: non_empty(label),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn rect_pts<A: VisPt, B: VisPt>(
    target_scene: Option<VisScene>,
    a: A,
    b: B,
    label: &str,
    color: &str,
    fill: bool,
    dashed: bool,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let pa = a.to_vis_pt();
    let pb = b.to_vis_pt();
    let min = [pa[0].min(pb[0]), pa[1].min(pb[1])];
    let max = [pa[0].max(pb[0]), pa[1].max(pb[1])];
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            label.len() + 32,
            false,
            VisItemPayload::Rect {
                min,
                max,
                fill: Some(fill),
                dashed: opt_true(dashed),
                label: non_empty(label),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn rect_box(
    target_scene: Option<VisScene>,
    empty: bool,
    lo: [i64; 2],
    hi: [i64; 2],
    label: &str,
    color: &str,
    fill: bool,
    dashed: bool,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() || empty {
        return;
    }
    rect_pts(
        target_scene,
        (lo[0], lo[1]),
        (hi[0], hi[1]),
        label,
        color,
        fill,
        dashed,
        group,
        bg,
        once,
    );
}

#[inline]
pub fn grid(
    target_scene: Option<VisScene>,
    extract: impl FnOnce() -> (usize, usize, Vec<String>),
    palette: Option<VisPalette>,
    chars: bool,
    bg: bool,
) {
    if !enabled() {
        return;
    }
    let (w, h, rows) = extract();
    let rows_bytes = rows.iter().fold(
        palette.as_ref().map_or(0, VisPalette::estimated_bytes),
        |bytes, row| bytes.saturating_add(24).saturating_add(row.len()),
    );
    if rows_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once: false,
                id: "",
                group: "",
                color: "",
            },
            rows_bytes,
            true,
            VisItemPayload::Grid {
                w,
                h,
                rows,
                palette,
                chars: Some(chars),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn cell<P: VisPt>(
    target_scene: Option<VisScene>,
    p: P,
    label: &str,
    color: &str,
    group: &str,
    target: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let [x, y] = p.to_vis_pt();
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            label.len() + 24,
            false,
            VisItemPayload::Cells {
                coords: vec![x, y],
                label: non_empty(label),
                target: opt_true(target),
            },
        );
    });
}

#[inline]
pub fn cells_slice<P: VisPt>(
    target_scene: Option<VisScene>,
    pts: &[P],
    color: &str,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = pts.len().saturating_mul(16);
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let mut coords = Vec::with_capacity(pts.len().saturating_mul(2));
    for item in pts {
        let [x, y] = item.to_vis_pt();
        coords.push(x);
        coords.push(y);
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Cells {
                coords,
                label: None,
                target: None,
            },
        );
    });
}

#[inline]
pub fn cells_set<P: VisPt>(
    target_scene: Option<VisScene>,
    pts: &BTreeSet<P>,
    color: &str,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = pts.len().saturating_mul(16);
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let mut coords = Vec::with_capacity(pts.len().saturating_mul(2));
    for item in pts {
        let [x, y] = item.to_vis_pt();
        coords.push(x);
        coords.push(y);
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Cells {
                coords,
                label: None,
                target: None,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn cells_box(
    target_scene: Option<VisScene>,
    empty: bool,
    lo: [i64; 2],
    hi: [i64; 2],
    color: &str,
    group: &str,
    bg: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    if empty || lo[0] > hi[0] || lo[1] > hi[1] {
        let _ = with_state(|st| {
            let sec = st.current_section;
            ensure_collector(st).push_item(
                target_scene,
                sec,
                BaseOpts {
                    bg,
                    once,
                    id: "",
                    group,
                    color,
                },
                0,
                false,
                VisItemPayload::Cells {
                    coords: Vec::new(),
                    label: None,
                    target: None,
                },
            );
        });
        return;
    }
    let w = (i128::from(hi[0]) - i128::from(lo[0]) + 1) as u128;
    let h = (i128::from(hi[1]) - i128::from(lo[1]) + 1) as u128;
    let total = w.saturating_mul(h);
    let payload_bytes = total.saturating_mul(16);
    if payload_bytes > MAX_VIS_BYTES as u128 {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let count = total as usize;
    let mut coords = Vec::with_capacity(count * 2);
    for y in lo[1]..=hi[1] {
        for x in lo[0]..=hi[0] {
            coords.push(x as f64);
            coords.push(y as f64);
        }
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes as usize,
            false,
            VisItemPayload::Cells {
                coords,
                label: None,
                target: None,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn path<P: VisPt>(
    target_scene: Option<VisScene>,
    pts: &[P],
    label: &str,
    color: &str,
    group: &str,
    arrows: bool,
    dashed: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = pts.len().saturating_mul(16).saturating_add(label.len());
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let mut coords = Vec::with_capacity(pts.len().saturating_mul(2));
    for item in pts {
        let [x, y] = item.to_vis_pt();
        coords.push(x);
        coords.push(y);
    }
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Path {
                coords,
                arrows: opt_true(arrows),
                dashed: opt_true(dashed),
                label: non_empty(label),
            },
        );
    });
}

fn finish_graph_item(
    target_scene: Option<VisScene>,
    directed: bool,
    layout: &str,
    nodes: Vec<String>,
    edges: Vec<(String, String, Option<String>)>,
    est_bytes: usize,
) {
    if est_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let layout_norm = normalize_graph_layout(layout);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts::default(),
            est_bytes,
            false,
            VisItemPayload::Graph {
                directed,
                layout: layout_norm,
                nodes,
                edges,
            },
        );
    });
}

#[inline]
pub fn graph_adj_unweighted<K: Show>(
    target_scene: Option<VisScene>,
    adj: &BTreeMap<K, Vec<K>>,
    directed: bool,
    layout: &str,
) {
    if !enabled() {
        return;
    }
    let mut seen = HashSet::new();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut bytes = 0usize;
    for k in adj.keys() {
        let ks = to_str(k);
        if seen.insert(ks.clone()) {
            bytes = bytes.saturating_add(ks.len() + 24);
            if bytes > MAX_VIS_BYTES {
                let _ = with_state(|st| ensure_collector(st).truncated = true);
                return;
            }
            nodes.push(ks);
        }
    }
    for (u, nbrs) in adj {
        let us = to_str(u);
        for v in nbrs {
            let vs = to_str(v);
            if seen.insert(vs.clone()) {
                bytes = bytes.saturating_add(vs.len() + 24);
                nodes.push(vs.clone());
            }
            bytes = bytes.saturating_add(us.len() + vs.len() + 48);
            if bytes > MAX_VIS_BYTES {
                break;
            }
            edges.push((us.clone(), vs, None));
        }
        if bytes > MAX_VIS_BYTES {
            break;
        }
    }
    finish_graph_item(target_scene, directed, layout, nodes, edges, bytes);
}

#[inline]
pub fn graph_adj_weighted<K: Show, W: Show>(
    target_scene: Option<VisScene>,
    adj: &BTreeMap<K, Vec<(K, W)>>,
    directed: bool,
    layout: &str,
) {
    if !enabled() {
        return;
    }
    let mut seen = HashSet::new();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut bytes = 0usize;
    for k in adj.keys() {
        let ks = to_str(k);
        if seen.insert(ks.clone()) {
            bytes = bytes.saturating_add(ks.len() + 24);
            if bytes > MAX_VIS_BYTES {
                let _ = with_state(|st| ensure_collector(st).truncated = true);
                return;
            }
            nodes.push(ks);
        }
    }
    for (u, nbrs) in adj {
        let us = to_str(u);
        for (v, w) in nbrs {
            let vs = to_str(v);
            let ws = to_str(w);
            if seen.insert(vs.clone()) {
                bytes = bytes.saturating_add(vs.len() + 24);
                nodes.push(vs.clone());
            }
            bytes = bytes.saturating_add(us.len() + vs.len() + ws.len() + 56);
            if bytes > MAX_VIS_BYTES {
                break;
            }
            edges.push((us.clone(), vs, Some(ws)));
        }
        if bytes > MAX_VIS_BYTES {
            break;
        }
    }
    finish_graph_item(target_scene, directed, layout, nodes, edges, bytes);
}

#[inline]
pub fn graph_edges_unweighted<U: Show, V: Show>(
    target_scene: Option<VisScene>,
    edge_list: &[(U, V)],
    directed: bool,
    layout: &str,
) {
    if !enabled() {
        return;
    }
    let mut seen = HashSet::new();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut bytes = 0usize;
    for (u, v) in edge_list {
        let us = to_str(u);
        let vs = to_str(v);
        if seen.insert(us.clone()) {
            bytes = bytes.saturating_add(us.len() + 24);
            nodes.push(us.clone());
        }
        if seen.insert(vs.clone()) {
            bytes = bytes.saturating_add(vs.len() + 24);
            nodes.push(vs.clone());
        }
        bytes = bytes.saturating_add(us.len() + vs.len() + 48);
        if bytes > MAX_VIS_BYTES {
            break;
        }
        edges.push((us, vs, None));
    }
    finish_graph_item(target_scene, directed, layout, nodes, edges, bytes);
}

#[inline]
pub fn graph_edges_weighted<U: Show, V: Show, W: Show>(
    target_scene: Option<VisScene>,
    edge_list: &[(U, V, W)],
    directed: bool,
    layout: &str,
) {
    if !enabled() {
        return;
    }
    let mut seen = HashSet::new();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut bytes = 0usize;
    for (u, v, w) in edge_list {
        let us = to_str(u);
        let vs = to_str(v);
        let ws = to_str(w);
        if seen.insert(us.clone()) {
            bytes = bytes.saturating_add(us.len() + 24);
            nodes.push(us.clone());
        }
        if seen.insert(vs.clone()) {
            bytes = bytes.saturating_add(vs.len() + 24);
            nodes.push(vs.clone());
        }
        bytes = bytes.saturating_add(us.len() + vs.len() + ws.len() + 56);
        if bytes > MAX_VIS_BYTES {
            break;
        }
        edges.push((us, vs, Some(ws)));
    }
    finish_graph_item(target_scene, directed, layout, nodes, edges, bytes);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn node<K: Show>(
    target_scene: Option<VisScene>,
    key: &K,
    label: &str,
    color: &str,
    group: &str,
    pos: Option<[f64; 2]>,
    target: bool,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let ks = to_str(key);
    let clean_pos = pos.map(VisPt::to_vis_pt);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            ks.len() + label.len() + 32,
            false,
            VisItemPayload::Node {
                key: ks,
                label: non_empty(label),
                pos: clean_pos,
                target: opt_true(target),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn edge<U: Show, V: Show>(
    target_scene: Option<VisScene>,
    u: &U,
    v: &V,
    label: &str,
    color: &str,
    directed: Option<bool>,
    dashed: bool,
    curve: Option<f64>,
    group: &str,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let us = to_str(u);
    let vs = to_str(v);
    let clean_curve = curve.map(sanitize_f64).filter(|&c| c != 0.0);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            us.len() + vs.len() + label.len() + 32,
            false,
            VisItemPayload::Edge {
                u: us,
                v: vs,
                label: non_empty(label),
                directed,
                dashed: opt_true(dashed),
                curve: clean_curve,
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn chart_values<N: VisNum>(
    target_scene: Option<VisScene>,
    data: &[N],
    kind: &str,
    label: &str,
    color: &str,
    group: &str,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = data.len().saturating_mul(8).saturating_add(label.len());
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let values: Vec<f64> = data.iter().map(|v| sanitize_f64(v.to_vis_f64())).collect();
    let chart_kind = normalize_chart_kind(kind);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Chart {
                chart_kind,
                values,
                labels: None,
                label: non_empty(label),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn chart_labeled<K: Show, N: VisNum>(
    target_scene: Option<VisScene>,
    data: &[(K, N)],
    kind: &str,
    label: &str,
    color: &str,
    group: &str,
    once: bool,
) {
    if !enabled() {
        return;
    }
    if data.len().saturating_mul(32).saturating_add(label.len()) > MAX_VIS_BYTES {
        let _ = with_state(|st| ensure_collector(st).truncated = true);
        return;
    }
    let mut values = Vec::with_capacity(data.len());
    let mut labels = Vec::with_capacity(data.len());
    let mut payload_bytes = label.len();
    for (k, n) in data {
        let ks = to_str(k);
        payload_bytes = payload_bytes.saturating_add(ks.len() + 32);
        if payload_bytes > MAX_VIS_BYTES {
            let _ = with_state(|st| {
                ensure_collector(st).truncated = true;
            });
            return;
        }
        labels.push(ks);
        values.push(sanitize_f64(n.to_vis_f64()));
    }
    let chart_kind = normalize_chart_kind(kind);
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Chart {
                chart_kind,
                values,
                labels: Some(labels),
                label: non_empty(label),
            },
        );
    });
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn intervals<P: VisPt>(
    target_scene: Option<VisScene>,
    ivs: &[P],
    label: &str,
    color: &str,
    group: &str,
    track: i64,
    once: bool,
) {
    if !enabled() {
        return;
    }
    let payload_bytes = ivs.len().saturating_mul(16).saturating_add(label.len());
    if payload_bytes > MAX_VIS_BYTES {
        let _ = with_state(|st| {
            ensure_collector(st).truncated = true;
        });
        return;
    }
    let spans: Vec<[f64; 2]> = ivs
        .iter()
        .map(|p| {
            let [a, b] = p.to_vis_pt();
            [a.min(b), a.max(b)]
        })
        .collect();
    let _ = with_state(|st| {
        let sec = st.current_section;
        ensure_collector(st).push_item(
            target_scene,
            sec,
            BaseOpts {
                bg: false,
                once,
                id: "",
                group,
                color,
            },
            payload_bytes,
            false,
            VisItemPayload::Intervals {
                spans,
                track,
                label: non_empty(label),
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_mode_short_circuits_cleanly() {
        // Without capture or AOC_VIS_OUT, explicit scenes still receive unique monotonic IDs
        // so user-observable equality, ordering, dict keys, and sorting match enabled/WASM runs.
        if std::env::var_os("AOC_VIS_OUT").is_none() {
            assert!(!enabled());
            point(
                None,
                (1i64, 2i64),
                "",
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
            let a = scene("A", "plane", None, "auto", true, true, "");
            let b = scene("B", "plane", None, "auto", true, true, "");
            assert!(a.0 >= 1);
            assert!(b.0 > a.0);
            assert_ne!(a, b);
            assert!(a < b);
            assert_eq!(aoclang_rt_alloc::seq::sorted(&[b, a], false), vec![a, b]);
            assert_eq!(aoclang_rt_alloc::seq::min_by(&[b, a], 1, |s| *s), a);
            assert_eq!(aoclang_rt_alloc::seq::max_by(&[b, a], 1, |s| *s), b);
            let mut map = BTreeMap::new();
            map.insert(a, 1i64);
            map.insert(b, 2i64);
            assert_eq!(map.len(), 2);
            assert_eq!(map[&a], 1);
            assert_eq!(map[&b], 2);
            let _guard = FlushGuard;
        }
    }

    #[test]
    fn implicit_auto_scene_and_caps_preserve_explicit_scene_ids() {
        let (ids, json) = with_captured_trace(|| {
            set_section("part1");
            // Implicit draw before any explicit `scene()` creates reserved auto-scene `id = 0`.
            point(
                None,
                (1i64, 2i64),
                "auto",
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
            // Uninitialized `VisScene::default()` (`VisScene(0)`) must NOT draw onto the auto-scene.
            point(
                Some(VisScene::default()),
                (99i64, 99i64),
                "ignored_default",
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
            let mut created = Vec::new();
            for i in 0..35 {
                let sc = scene(&format!("S{i}"), "plane", None, "auto", true, true, "");
                created.push(sc);
            }
            created
        });
        // Explicit scenes ALWAYS start at 1 even after a preceding implicit draw and >32 cap.
        assert_eq!(ids.len(), 35);
        for (idx, sc) in ids.iter().enumerate() {
            assert_eq!(*sc, VisScene((idx + 1) as u32));
        }
        let trace = json.expect("captured trace");
        assert!(trace.contains("\"truncated\":true"), "{trace}");
        assert!(trace.contains("\"id\":0,\"name\":\"Part 1\""), "{trace}");
        assert!(trace.contains("\"label\":\"auto\""), "{trace}");
        assert!(!trace.contains("ignored_default"), "{trace}");
        assert!(trace.contains("\"id\":1,\"name\":\"S0\""), "{trace}");
        // 1 implicit scene + 31 explicit scenes fill the 32-scene cap; S31..S34 are dropped.
        assert!(trace.contains("\"id\":31,\"name\":\"S30\""), "{trace}");
        assert!(!trace.contains("\"name\":\"S31\""), "{trace}");

        // Exceeding `MAX_VIS_BYTES` still assigns distinct monotonic IDs.
        let mut col = VisCollector {
            used_bytes: MAX_VIS_BYTES - 16,
            ..VisCollector::default()
        };
        let s1 = col.create_scene("part1", "Overflow1", "plane", None, "auto", true, true, "");
        let s2 = col.create_scene("part1", "Overflow2", "plane", None, "auto", true, true, "");
        assert_eq!(s1, VisScene(1));
        assert_eq!(s2, VisScene(2));
        assert!(col.truncated);
        assert!(col.scenes.is_empty());
    }

    #[test]
    fn finalize_preserves_trailing_items_when_auto_step_hits_caps() {
        // 1. Byte-budget boundary (mirrors `p_fin_ok.aoc`: 60 bytes left < 64 needed for auto-step).
        let mut col = VisCollector::default();
        let sc = col.create_scene("part1", "s", "plane", None, "auto", true, true, "");
        col.add_step(Some(sc), "part1", "", None, None);
        let lbl73 = "x".repeat(73);
        let lbl141 = "y".repeat(141);
        for _ in 0..99_270 {
            col.push_item(
                Some(sc),
                "part1",
                BaseOpts::default(),
                lbl73.len() + 32,
                false,
                VisItemPayload::Point {
                    x: 0.0,
                    y: 0.0,
                    label: Some(lbl73.clone()),
                    coords: None,
                    target: None,
                    axes: None,
                    size: None,
                },
            );
        }
        col.push_item(
            Some(sc),
            "part1",
            BaseOpts::default(),
            lbl141.len() + 32,
            false,
            VisItemPayload::Point {
                x: 0.0,
                y: 0.0,
                label: Some(lbl141),
                coords: None,
                target: None,
                axes: None,
                size: None,
            },
        );
        col.push_item(
            Some(sc),
            "part1",
            BaseOpts {
                once: true,
                ..BaseOpts::default()
            },
            32,
            false,
            VisItemPayload::Point {
                x: 1.0,
                y: 1.0,
                label: None,
                coords: None,
                target: None,
                axes: None,
                size: None,
            },
        );
        assert_eq!(col.used_bytes, MAX_VIS_BYTES - 60);
        assert!(!col.truncated);
        col.finalize();
        assert!(col.truncated);
        assert!(col.used_bytes <= MAX_VIS_BYTES);
        assert_eq!(col.scenes[0].steps.len(), 1);
        assert_eq!(col.scenes[0].items.len(), 99_272);
        assert!(col.scenes[0].items.iter().all(|it| it.base.born_step == 1));
        assert_eq!(col.scenes[0].items.last().unwrap().base.until_step, Some(1));

        // 2. Step-count cap (`MAX_VIS_STEPS`).
        let mut col2 = VisCollector::default();
        let sc2 = col2.create_scene("part1", "Steps", "plane", None, "auto", true, true, "");
        for _ in 0..MAX_VIS_STEPS {
            col2.add_step(Some(sc2), "part1", "s", None, None);
        }
        col2.push_item(
            Some(sc2),
            "part1",
            BaseOpts {
                once: true,
                ..BaseOpts::default()
            },
            32,
            false,
            VisItemPayload::Point {
                x: 0.0,
                y: 0.0,
                label: None,
                coords: None,
                target: None,
                axes: None,
                size: None,
            },
        );
        col2.finalize();
        assert!(col2.truncated);
        assert_eq!(col2.scenes[0].steps.len(), MAX_VIS_STEPS);
        assert_eq!(col2.scenes[0].items.len(), 1);
        assert_eq!(col2.scenes[0].items[0].base.born_step, MAX_VIS_STEPS as u32);
        assert_eq!(
            col2.scenes[0].items[0].base.until_step,
            Some(MAX_VIS_STEPS as u32)
        );
    }

    #[test]
    fn poisoned_global_collector_mutex_recovers_cleanly() {
        let mtx = GLOBAL_COLLECTOR.get_or_init(|| Mutex::new(VisState::default()));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
            guard.current_section = "part1";
            panic!("simulated poison");
        }));
        assert!(mtx.lock().is_err());
        let mut recovered = mtx.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(recovered.current_section, "part1");
        recovered.current_section = "main";
        recovered.collector = None;
        drop(recovered);
        mtx.clear_poison();
    }

    #[test]
    fn captured_trace_follows_step_lifecycle_and_json_contract() {
        let (_, json) = with_captured_trace(|| {
            set_section("common");
            title("X Location");
            let sc = scene(
                "Цепочка \"X\"",
                "plane",
                Some("1:1"),
                "auto",
                true,
                true,
                "",
            );
            assert_eq!(sc, VisScene(1));
            points_slice(
                None,
                &[(0i64, 0i64), (10, 20)],
                "",
                "muted",
                None,
                true,
                false,
            );
            point(
                Some(sc),
                (1.5f64, 2.5f64),
                "A",
                "Anchors",
                "orange",
                Some(true),
                false,
                false,
                None,
                "pt_a",
                false,
                false,
            );
            step(Some(sc), "Step 1", focus_pt((1.5f64, 2.5f64)), Some(500));
            clear(Some(sc));
            point(
                None,
                (100i64, 200i64),
                "X",
                "Target",
                "",
                None,
                true,
                true,
                None,
                "",
                false,
                false,
            );
        });
        let trace = json.expect("captured trace");
        assert!(trace.contains("\"version\":1"), "{trace}");
        assert!(trace.contains("\"title\":\"X Location\""), "{trace}");
        assert!(trace.contains("\"name\":\"Цепочка \\\"X\\\"\""), "{trace}");
        assert!(trace.contains("\"yAxis\":\"up\""), "{trace}");
        assert!(trace.contains("\"bornStep\":0"), "{trace}");
        assert!(trace.contains("\"untilStep\":1"), "{trace}");
        // Uncommitted item after step 1 triggers auto-finalized step 2:
        assert!(trace.contains("\"index\":2"), "{trace}");
        // Group without explicit color gets second cycling token ("amber"):
        assert!(
            trace.contains("{\"name\":\"Target\",\"color\":\"amber\"}"),
            "{trace}"
        );
    }

    #[test]
    fn push_json_f64_uses_scientific_notation_for_extreme_floats() {
        let mut out = String::new();
        push_json_f64(&mut out, f64::MAX);
        assert!(out.contains('e') && out.len() < 32, "{out}");
        out.clear();
        push_json_f64(&mut out, f64::MIN_POSITIVE);
        assert!(out.contains('e') && out.len() < 32, "{out}");
        out.clear();
        push_json_f64(&mut out, 0.0);
        assert_eq!(out, "0");
        out.clear();
        push_json_f64(&mut out, -0.0);
        assert_eq!(out, "0");
        out.clear();
        push_json_f64(&mut out, 1.5);
        assert_eq!(out, "1.5");
    }
}
