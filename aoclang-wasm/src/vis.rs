//! In-browser visualization collector and `VisTrace` v1 serde IR for `aoclang-wasm`.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

pub const MAX_VIS_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_VIS_ITEMS: usize = 100_000;
pub const MAX_VIS_STEPS: usize = 10_000;
pub const MAX_VIS_SCENES: usize = 32;

const DEFAULT_GROUP_COLORS: [&str; 7] = [
    "blue", "amber", "emerald", "purple", "cyan", "orange", "pink",
];

#[inline]
pub fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() {
        if v == 0.0 { 0.0 } else { v }
    } else {
        0.0
    }
}

#[inline]
pub fn sanitize_pt(p: [f64; 2]) -> [f64; 2] {
    [sanitize_f64(p[0]), sanitize_f64(p[1])]
}

pub fn focus_pt(p: [f64; 2]) -> [f64; 4] {
    let [x, y] = sanitize_pt(p);
    [x, y, x, y]
}

pub fn focus_pts(pts: &[[f64; 2]]) -> Option<[f64; 4]> {
    let mut iter = pts.iter().copied().map(sanitize_pt);
    let [first_x, first_y] = iter.next()?;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (first_x, first_y, first_x, first_y);
    for [x, y] in iter {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    Some([min_x, min_y, max_x, max_y])
}

pub fn focus_box(empty: bool, lo: [i64; 2], hi: [i64; 2]) -> Option<[f64; 4]> {
    if empty {
        return None;
    }
    Some([lo[0] as f64, lo[1] as f64, hi[0] as f64, hi[1] as f64])
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisTrace {
    pub version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    pub scenes: Vec<VisSceneIR>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisSceneIR {
    pub id: u32,
    pub name: String,
    pub section: String,
    pub kind: String,
    pub scale: String,
    pub y_axis: String,
    pub show_grid: bool,
    pub accumulate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    pub groups: Vec<VisGroupIR>,
    pub steps: Vec<VisStepIR>,
    pub items: Vec<VisItemIR>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisGroupIR {
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisStepIR {
    pub index: u32,
    pub caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<[f64; 4]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisItemBase {
    pub born_step: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_step: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum VisItemKind {
    Point {
        x: f64,
        y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        coords: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axes: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f64>,
    },
    Points {
        coords: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f64>,
    },
    Segment {
        a: [f64; 2],
        b: [f64; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dashed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delta: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        curve: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dashed: Option<bool>,
    },
    Measure {
        a: [f64; 2],
        b: [f64; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Poly {
        coords: Vec<f64>,
        closed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dashed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Rect {
        min: [f64; 2],
        max: [f64; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dashed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Grid {
        w: usize,
        h: usize,
        rows: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        palette: Option<VisPalette>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chars: Option<bool>,
    },
    Cells {
        coords: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<bool>,
    },
    Path {
        coords: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arrows: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dashed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Graph {
        directed: bool,
        layout: String,
        nodes: Vec<String>,
        edges: Vec<(String, String, Option<String>)>,
    },
    Node {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pos: Option<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<bool>,
    },
    Edge {
        u: String,
        v: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dashed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        curve: Option<f64>,
    },
    Chart {
        #[serde(rename = "chartKind")]
        chart_kind: String,
        values: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Intervals {
        spans: Vec<[f64; 2]>,
        track: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisItemIR {
    #[serde(flatten)]
    pub base: VisItemBase,
    #[serde(flatten)]
    pub kind: VisItemKind,
}

#[derive(Clone, Debug)]
struct VisGroupEntry {
    name: String,
    color: String,
    explicit_color: bool,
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
pub struct VisCollector {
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

pub fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

pub fn opt_true(b: bool) -> Option<bool> {
    b.then_some(true)
}

pub fn normalize_scene_kind(kind: &str) -> &'static str {
    match kind {
        "grid" => "grid",
        "graph" => "graph",
        "chart" => "chart",
        _ => "plane",
    }
}

pub fn normalize_scale(scale: Option<&str>, kind: &'static str) -> &'static str {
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

pub fn normalize_y_axis(y_axis: &str, kind: &'static str) -> (&'static str, bool) {
    match y_axis {
        "up" => ("up", true),
        "down" => ("down", true),
        _ => (if kind == "grid" { "down" } else { "up" }, false),
    }
}

pub fn normalize_graph_layout(layout: &str) -> &'static str {
    match layout {
        "layered" => "layered",
        "force" => "force",
        "circle" => "circle",
        _ => "auto",
    }
}

pub fn normalize_chart_kind(kind: &str) -> &'static str {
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
    #[inline]
    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    #[inline]
    pub fn mark_truncated(&mut self) {
        self.truncated = true;
    }

    fn try_charge_bytes(&mut self, bytes: usize) -> Option<usize> {
        let next = self.used_bytes.saturating_add(bytes);
        if next > MAX_VIS_BYTES {
            self.truncated = true;
            return None;
        }
        self.used_bytes = next;
        Some(bytes)
    }

    pub fn set_title(&mut self, text: &str) -> usize {
        let Some(added) = self.try_charge_bytes(text.len()) else {
            return 0;
        };
        self.title = non_empty(text);
        added
    }

    #[inline]
    fn alloc_explicit_scene_id(&mut self) -> u32 {
        self.next_scene_id = self.next_scene_id.saturating_add(1);
        self.next_scene_id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_scene(
        &mut self,
        section: &'static str,
        name: &str,
        kind_raw: &str,
        scale_raw: Option<&str>,
        y_axis_raw: &str,
        accumulate: bool,
        show_grid: bool,
        caption_raw: &str,
    ) -> (u32, usize) {
        let id = self.alloc_explicit_scene_id();
        if self.scenes.len() >= MAX_VIS_SCENES {
            self.truncated = true;
            self.active_scene = Some(id);
            return (id, 0);
        }
        let est = 128usize
            .saturating_add(name.len())
            .saturating_add(caption_raw.len());
        let Some(added) = self.try_charge_bytes(est) else {
            self.active_scene = Some(id);
            return (id, 0);
        };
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
        (id, added)
    }

    fn create_implicit_scene(&mut self, section: &'static str) -> usize {
        self.active_scene = Some(0);
        if self.scenes.len() >= MAX_VIS_SCENES {
            self.truncated = true;
            return 0;
        }
        let name = default_scene_name(section);
        let est = 128usize.saturating_add(name.len());
        let Some(added) = self.try_charge_bytes(est) else {
            return 0;
        };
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
        added
    }

    fn resolve_target_scene_idx(
        &mut self,
        target: Option<u32>,
        section: &'static str,
    ) -> (Option<usize>, usize) {
        match target {
            Some(0) => (None, 0),
            Some(id) => (self.scenes.iter().position(|s| s.id == id), 0),
            None => {
                let mut auto_added = 0usize;
                let active_id = match self.active_scene {
                    Some(id) => id,
                    None => {
                        auto_added = self.create_implicit_scene(section);
                        0
                    }
                };
                (
                    self.scenes.iter().position(|s| s.id == active_id),
                    auto_added,
                )
            }
        }
    }

    pub fn add_step(
        &mut self,
        target: Option<u32>,
        section: &'static str,
        caption: &str,
        focus: Option<[f64; 4]>,
        ms: Option<i64>,
    ) -> usize {
        let (Some(idx), auto_added) = self.resolve_target_scene_idx(target, section) else {
            return 0;
        };
        if self.total_steps >= MAX_VIS_STEPS {
            self.truncated = true;
            return auto_added;
        }
        let Some(added) = self.try_charge_bytes(64usize.saturating_add(caption.len())) else {
            return auto_added;
        };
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
        auto_added.saturating_add(added)
    }

    pub fn set_caption(&mut self, target: Option<u32>, section: &'static str, text: &str) -> usize {
        let (Some(idx), auto_added) = self.resolve_target_scene_idx(target, section) else {
            return 0;
        };
        let Some(added) = self.try_charge_bytes(text.len()) else {
            return auto_added;
        };
        self.scenes[idx].caption = non_empty(text);
        auto_added.saturating_add(added)
    }

    pub fn clear_scene(&mut self, target: Option<u32>, section: &'static str) -> usize {
        let (Some(idx), auto_added) = self.resolve_target_scene_idx(target, section) else {
            return 0;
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
        auto_added
    }

    pub fn push_item(
        &mut self,
        target: Option<u32>,
        section: &'static str,
        opts: BaseOpts<'_>,
        payload_bytes: usize,
        is_grid_op: bool,
        kind: VisItemKind,
    ) -> usize {
        let (Some(idx), auto_added) = self.resolve_target_scene_idx(target, section) else {
            return 0;
        };
        if self.total_items >= MAX_VIS_ITEMS {
            self.truncated = true;
            return auto_added;
        }
        let meta_bytes = 64usize
            .saturating_add(opts.id.len())
            .saturating_add(opts.group.len())
            .saturating_add(opts.color.len())
            .saturating_add(payload_bytes);
        let Some(added) = self.try_charge_bytes(meta_bytes) else {
            return auto_added;
        };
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
            kind,
        });
        auto_added.saturating_add(added)
    }

    pub fn finalize(mut self) -> VisTrace {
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
        VisTrace {
            version: 1,
            title: self.title,
            truncated: self.truncated.then_some(true),
            scenes: self
                .scenes
                .into_iter()
                .map(|sc| VisSceneIR {
                    id: sc.id,
                    name: sc.name,
                    section: sc.section.to_string(),
                    kind: sc.kind.to_string(),
                    scale: sc.scale.to_string(),
                    y_axis: sc.y_axis.to_string(),
                    show_grid: sc.show_grid,
                    accumulate: sc.accumulate,
                    caption: sc.caption,
                    groups: sc
                        .groups
                        .into_iter()
                        .map(|g| VisGroupIR {
                            name: g.name,
                            color: g.color,
                        })
                        .collect(),
                    steps: sc.steps,
                    items: sc.items,
                })
                .collect(),
        }
    }
}
