#![recursion_limit = "512"]
//! Terrane editor: native window (winit + wgpu), orbit camera, live terrain
//! preview, node graph editor, mask, splat and colour/texture editing, brush
//! tools, river/road carving, mesh objects, undo/redo, render/export and
//! `.terrane` project schema v2 files. Also provides offscreen snapshot,
//! preview benchmark and headless render/export modes.

mod dialog;
mod editor;
mod font;
mod icons;
mod primitives;
mod spectrum_tokens;
mod theme;
mod ui;

use dialog::{DialogKind, DialogOutcome};
use editor::{
    cycle_generator, cycle_mask_generator, cycle_mask_op, cycle_op, palette_kind, Editor, Tool,
    ViewMode,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use terrane_core::erosion_extra::{
    CoastalParams, DebrisParams, FluvialParams, GlacialParams, ProcessParams, SnowParams,
    WindParams,
};
use terrane_core::generator::{Generator, Op};
use terrane_core::graph::{Endpoint, Node, NodeKind, PortType};
use terrane_core::mask::{MaskGenerator, MaskOp};
use terrane_render::{objects_from_meshes, LiveTerrain, RenderMode, RenderOptions};
use theme::{
    Density, Metrics, Theme, ThemeMode, BORDER_THIN, FONT_BODY, FONT_SMALL, FONT_TITLE_SMALL,
    RADIUS_LARGE, RADIUS_MEDIUM, RADIUS_SMALL, WEIGHT_REGULAR, WEIGHT_SEMIBOLD,
};
use ui::{col, col4, UiRenderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const MIN_W: f32 = 960.0;
const MIN_H: f32 = 640.0;
const DEFAULT_W: u32 = 1440;
const DEFAULT_H: u32 = 900;

#[derive(Clone, Copy, Debug, Default)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.w && y <= self.y + self.h
    }
    fn right(&self) -> f32 {
        self.x + self.w
    }
    fn bottom(&self) -> f32 {
        self.y + self.h
    }
    fn scaled(&self, s: f32) -> Rect {
        Rect {
            x: self.x * s,
            y: self.y * s,
            w: self.w * s,
            h: self.h * s,
        }
    }
}

struct Layout {
    w: f32,
    h: f32,
    top: Rect,
    left: Rect,
    right: Rect,
    viewport: Rect,
    graph_canvas: Rect,
}

fn layout(w: f32, h: f32) -> Layout {
    // Terrane mockup proportions: left column 1/5, centre viewport 1/2,
    // right node-graph column 3/10 of the width. The clamps keep the columns
    // usable at the 960px minimum window (270 / 290 / 400) and stop them from
    // growing past a readable measure on very wide windows.
    let top_h = 48.0;
    let left_w = (w * 0.20).clamp(270.0, 420.0);
    let right_w = (w * 0.30).clamp(400.0, 620.0);
    let top = Rect {
        x: 0.0,
        y: 0.0,
        w,
        h: top_h,
    };
    let left = Rect {
        x: 0.0,
        y: top_h,
        w: left_w,
        h: h - top_h,
    };
    let right = Rect {
        x: w - right_w,
        y: top_h,
        w: right_w,
        h: h - top_h,
    };
    let viewport = Rect {
        x: left_w,
        y: top_h,
        w: (w - left_w - right_w).max(1.0),
        h: h - top_h,
    };
    // The bottom 24 px of the right column is a reserved legend strip, so
    // graph nodes can never be drawn on top of the port legend.
    let graph_canvas = Rect {
        x: right.x,
        y: top_h + 28.0,
        w: right.w,
        h: right.h - 28.0 - 24.0,
    };
    Layout {
        w,
        h,
        top,
        left,
        right,
        viewport,
        graph_canvas,
    }
}

fn tool_rects(l: &Layout) -> Vec<Rect> {
    Tool::ALL
        .iter()
        .enumerate()
        .map(|(i, _)| Rect {
            x: l.left.x + 12.0,
            y: l.left.y + 30.0 + i as f32 * 18.0,
            w: l.left.w - 24.0,
            h: 17.0,
        })
        .collect()
}

fn slider_rects(l: &Layout) -> (Rect, Rect) {
    let w = l.left.w - 24.0;
    (
        Rect {
            x: l.left.x + 12.0,
            y: l.left.y + 250.0,
            w,
            h: 32.0,
        },
        Rect {
            x: l.left.x + 12.0,
            y: l.left.y + 286.0,
            w,
            h: 32.0,
        },
    )
}

const ADD_NAMES: [&str; 11] = [
    "generator",
    "operation",
    "erosion",
    "thermal",
    "process",
    "plugin",
    "tile",
    "output",
    "scalar",
    "mask",
    "evaluate",
];

fn add_rects(l: &Layout) -> Vec<(&'static str, Rect)> {
    let cell_w = (l.left.w - 24.0 - 6.0) / 2.0;
    let mut out = Vec::new();
    for (i, name) in ADD_NAMES.iter().enumerate() {
        let row = i / 2;
        let col = i % 2;
        out.push((
            *name,
            Rect {
                x: l.left.x + 12.0 + col as f32 * (cell_w + 6.0),
                y: l.left.y + 344.0 + row as f32 * 26.0,
                w: cell_w,
                h: 24.0,
            },
        ));
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CarveParam {
    RiverWidth,
    RiverDepth,
    RiverBedSlope,
    RiverMeander,
    RiverBankFalloff,
    RiverFlowDetail,
    RoadWidth,
    RoadShoulder,
    RoadMode,
    RoadMaxCutSlope,
    RoadMaxFillSlope,
    RoadCrown,
    RoadSmoothing,
}

struct CarveRow {
    label: &'static str,
    value: String,
    param: CarveParam,
    minus: Rect,
    plus: Rect,
}

fn carve_rows(editor: &Editor, l: &Layout) -> Vec<CarveRow> {
    let items: Vec<(&'static str, String, CarveParam)> = match editor.tool {
        Tool::River => vec![
            (
                "width m",
                format!("{:.0}", editor.river_width),
                CarveParam::RiverWidth,
            ),
            (
                "depth m",
                format!("{:.0}", editor.river_depth),
                CarveParam::RiverDepth,
            ),
            (
                "bed slope",
                format!("{:.3}", editor.river_bed_slope),
                CarveParam::RiverBedSlope,
            ),
            (
                "meander m",
                format!("{:.0}", editor.river_meander),
                CarveParam::RiverMeander,
            ),
            (
                "bank falloff",
                format!("{:.0}", editor.river_bank_falloff),
                CarveParam::RiverBankFalloff,
            ),
            (
                "flow detail",
                format!("{:.2}", editor.river_flow_detail),
                CarveParam::RiverFlowDetail,
            ),
        ],
        Tool::Road => vec![
            (
                "width m",
                format!("{:.0}", editor.road_width),
                CarveParam::RoadWidth,
            ),
            (
                "shoulder m",
                format!("{:.0}", editor.road_shoulder),
                CarveParam::RoadShoulder,
            ),
            (
                "mode",
                editor.road_mode.as_str().to_string(),
                CarveParam::RoadMode,
            ),
            (
                "max cut slope",
                format!("{:.2}", editor.road_max_cut_slope),
                CarveParam::RoadMaxCutSlope,
            ),
            (
                "max fill slope",
                format!("{:.2}", editor.road_max_fill_slope),
                CarveParam::RoadMaxFillSlope,
            ),
            (
                "crown m",
                format!("{:.2}", editor.road_crown),
                CarveParam::RoadCrown,
            ),
            (
                "smoothing m",
                format!("{:.0}", editor.road_smoothing),
                CarveParam::RoadSmoothing,
            ),
        ],
        _ => Vec::new(),
    };
    let start_y = l.left.y + 408.0;
    items
        .into_iter()
        .enumerate()
        .map(|(i, (label, value, param))| {
            let y = start_y + i as f32 * 24.0;
            CarveRow {
                label,
                value,
                param,
                minus: Rect {
                    x: l.left.x + l.left.w - 66.0,
                    y: y + 1.0,
                    w: 22.0,
                    h: 20.0,
                },
                plus: Rect {
                    x: l.left.x + l.left.w - 40.0,
                    y: y + 1.0,
                    w: 22.0,
                    h: 20.0,
                },
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CarveAction {
    Finish,
    UndoPoint,
    Cancel,
    ImportPath,
}

fn carve_action_rects(l: &Layout) -> Vec<(CarveAction, Rect)> {
    let cw = ((l.left.w - 24.0 - 6.0) / 2.0).max(1.0);
    [
        CarveAction::Finish,
        CarveAction::UndoPoint,
        CarveAction::Cancel,
        CarveAction::ImportPath,
    ]
    .iter()
    .enumerate()
    .map(|(i, action)| {
        let row = i / 2;
        let col = i % 2;
        (
            *action,
            Rect {
                x: l.left.x + 12.0 + col as f32 * (cw + 6.0),
                y: l.left.y + 352.0 + row as f32 * 27.0,
                w: cw,
                h: 23.0,
            },
        )
    })
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectsAction {
    AddBox,
    AddCylinder,
    AddCone,
    ImportObj,
    ImportStl,
    ImportGltf,
    ExportGltf,
    ExportGlb,
    Duplicate,
    Rename,
    Place,
    Remove,
    ToggleSnap,
    CsgCycleTarget,
    CsgUnion,
    CsgSubtract,
    CsgIntersect,
    Close,
}

/// Creation and object management buttons, laid out in two columns.
const OBJECT_ADD_ACTIONS: [ObjectsAction; 13] = [
    ObjectsAction::AddBox,
    ObjectsAction::AddCylinder,
    ObjectsAction::AddCone,
    ObjectsAction::ImportObj,
    ObjectsAction::ImportStl,
    ObjectsAction::ImportGltf,
    ObjectsAction::ExportGltf,
    ObjectsAction::ExportGlb,
    ObjectsAction::Duplicate,
    ObjectsAction::Rename,
    ObjectsAction::Place,
    ObjectsAction::Remove,
    ObjectsAction::ToggleSnap,
];

const OBJECT_CSG_ACTIONS: [ObjectsAction; 3] = [
    ObjectsAction::CsgUnion,
    ObjectsAction::CsgSubtract,
    ObjectsAction::CsgIntersect,
];

/// Panels switch to compact control metrics below 720 px window height so the
/// Objects panel fits the 640 px minimum height without overlap. Drawing and
/// hit testing both use this function.
fn panel_metrics(editor: &Editor, l: &Layout) -> Metrics {
    let m = Metrics::new(editor.density);
    if l.h < 720.0 && m.density == Density::Comfortable {
        Metrics::new(Density::Compact)
    } else {
        m
    }
}

/// Small detail line height (font-small x line-ui) used for field labels and
/// list card detail lines.
fn line_row(m: &Metrics) -> f32 {
    m.font_small * m.line_ui
}

/// Content inset of a docked sidebar panel (below the shared PanelHeader).
fn sidebar_rect(l: &Layout, m: &Metrics) -> Rect {
    let (x, y, w, h) = primitives::sidebar_content(l.left.x, l.left.y, l.left.w, l.left.h, m);
    Rect { x, y, w, h }
}

const OBJECT_LIST_ROWS: usize = 4;

/// Object list rows shown at the current window height: four on normal
/// windows, two on the 640 px minimum so CSG and Close never overlap.
fn object_list_rows(l: &Layout) -> usize {
    if l.h < 720.0 {
        2
    } else {
        OBJECT_LIST_ROWS
    }
}

fn object_row_pitch(m: &Metrics) -> f32 {
    m.control_height + m.gap_xs
}

fn objects_list_top(l: &Layout, m: &Metrics) -> f32 {
    sidebar_rect(l, m).y
}

fn object_add_rows() -> usize {
    OBJECT_ADD_ACTIONS.len().div_ceil(2)
}

fn objects_add_y(l: &Layout, m: &Metrics) -> f32 {
    objects_list_top(l, m) + object_list_rows(l) as f32 * object_row_pitch(m) + m.gap_l
}

fn objects_fields_title_y(l: &Layout, m: &Metrics) -> f32 {
    objects_add_y(l, m) + object_add_rows() as f32 * (m.control_height_small + m.gap_s) + m.gap_l
}

fn object_name_rect(l: &Layout, m: &Metrics) -> Rect {
    let c = sidebar_rect(l, m);
    Rect {
        x: c.x,
        y: objects_fields_title_y(l, m) + line_row(m) + m.gap_xs,
        w: c.w,
        h: m.control_height,
    }
}

fn objects_transform_title_y(l: &Layout, m: &Metrics) -> f32 {
    object_name_rect(l, m).bottom() + m.gap_l
}

/// Top of the first transform field cell (label row above the field box).
fn objects_fields_y(l: &Layout, m: &Metrics) -> f32 {
    objects_transform_title_y(l, m) + line_row(m) + m.gap_m
}

fn field_cell_h(m: &Metrics) -> f32 {
    line_row(m) + m.gap_xs + m.control_height
}

fn field_row_pitch(m: &Metrics) -> f32 {
    field_cell_h(m) + m.gap_m
}

fn objects_csg_title_y(l: &Layout, m: &Metrics) -> f32 {
    objects_fields_y(l, m) + 3.0 * field_row_pitch(m) + m.gap_s
}

fn objects_csg_target_rect(l: &Layout, m: &Metrics) -> Rect {
    let c = sidebar_rect(l, m);
    Rect {
        x: c.x,
        y: objects_csg_title_y(l, m) + line_row(m) + m.gap_xs,
        w: c.w,
        h: m.control_height_small,
    }
}

fn objects_csg_rects(l: &Layout, m: &Metrics) -> Vec<(ObjectsAction, Rect)> {
    let c = sidebar_rect(l, m);
    let cw = ((c.w - 2.0 * m.gap_m) / 3.0).max(1.0);
    let y = objects_csg_target_rect(l, m).bottom() + m.gap_m;
    OBJECT_CSG_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, action)| {
            (
                *action,
                Rect {
                    x: c.x + i as f32 * (cw + m.gap_m),
                    y,
                    w: cw,
                    h: m.control_height_small,
                },
            )
        })
        .collect()
}

/// Status row height at the bottom of a sidebar panel.
fn panel_status_h(m: &Metrics) -> f32 {
    line_row(m)
}

fn objects_status_y(l: &Layout, m: &Metrics) -> f32 {
    l.left.bottom() - m.pad_panel - panel_status_h(m)
}

fn objects_close_rect(l: &Layout, m: &Metrics) -> Rect {
    let c = sidebar_rect(l, m);
    Rect {
        x: c.x,
        y: objects_status_y(l, m) - m.gap_m - m.control_height,
        w: c.w,
        h: m.control_height,
    }
}

fn objects_add_action_rects(l: &Layout, m: &Metrics) -> Vec<(ObjectsAction, Rect)> {
    let c = sidebar_rect(l, m);
    let cw = ((c.w - m.gap_s) / 2.0).max(1.0);
    let y0 = objects_add_y(l, m);
    OBJECT_ADD_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let row = i / 2;
            let col = i % 2;
            (
                *action,
                Rect {
                    x: c.x + col as f32 * (cw + m.gap_s),
                    y: y0 + row as f32 * (m.control_height_small + m.gap_s),
                    w: cw,
                    h: m.control_height_small,
                },
            )
        })
        .collect()
}

fn objects_list_rects(editor: &Editor, l: &Layout, m: &Metrics) -> Vec<(String, Rect)> {
    let c = sidebar_rect(l, m);
    let start = objects_list_top(l, m);
    let total = editor.objects.len();
    let rows = object_list_rows(l);
    let first = if total <= rows {
        0
    } else {
        let selected = editor
            .selected_object
            .as_ref()
            .and_then(|sel| editor.objects.iter().position(|o| &o.name == sel))
            .unwrap_or(0);
        selected.saturating_sub(rows / 2).min(total - rows)
    };
    editor
        .objects
        .iter()
        .skip(first)
        .take(rows)
        .enumerate()
        .map(|(i, o)| {
            (
                o.name.clone(),
                Rect {
                    x: c.x,
                    y: start + i as f32 * object_row_pitch(m),
                    w: c.w,
                    h: m.control_height,
                },
            )
        })
        .collect()
}

/// Editable numeric transform boxes: 3 columns for position, rotation and
/// per-axis scale. Returns the field boxes (the label sits above each box).
fn object_field_rects(l: &Layout, m: &Metrics) -> Vec<(editor::ObjectField, Rect)> {
    let c = sidebar_rect(l, m);
    let cw = ((c.w - 2.0 * m.gap_m) / 3.0).max(1.0);
    let y0 = objects_fields_y(l, m);
    editor::ObjectField::ALL
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let row = i / 3;
            let col = i % 3;
            (
                *field,
                Rect {
                    x: c.x + col as f32 * (cw + m.gap_m),
                    y: y0 + row as f32 * field_row_pitch(m) + line_row(m) + m.gap_xs,
                    w: cw,
                    h: m.control_height,
                },
            )
        })
        .collect()
}

/// CSG target currently in effect: `None` means the terrain. A missing or
/// selected-itself object target falls back to terrain.
fn effective_csg_target(editor: &Editor) -> Option<String> {
    let target = editor.csg_target.as_ref()?;
    let selected = editor.selected_object.as_deref();
    if Some(target.as_str()) == selected || !editor.objects.iter().any(|o| &o.name == target) {
        return None;
    }
    Some(target.clone())
}

fn objects_action_label(action: ObjectsAction, editor: &Editor) -> String {
    let sel = editor
        .selected_object
        .as_ref()
        .and_then(|name| editor.objects.iter().find(|o| &o.name == name));
    match action {
        ObjectsAction::AddBox => "Add box".into(),
        ObjectsAction::AddCylinder => "Add cylinder".into(),
        ObjectsAction::AddCone => "Add cone".into(),
        ObjectsAction::ImportObj => "Import OBJ".into(),
        ObjectsAction::ImportStl => "Import STL".into(),
        ObjectsAction::ImportGltf => "Import glTF".into(),
        ObjectsAction::ExportGltf => "Export glTF".into(),
        ObjectsAction::ExportGlb => "Export GLB".into(),
        ObjectsAction::Duplicate => "Duplicate".into(),
        ObjectsAction::Rename => "Rename".into(),
        ObjectsAction::Place => "Place (click)".into(),
        ObjectsAction::Remove => "Remove".into(),
        ObjectsAction::ToggleSnap => match sel {
            Some(o) if o.snap_to_terrain => "Snap: on".into(),
            Some(_) => "Snap: off".into(),
            None => "Snap: -".into(),
        },
        ObjectsAction::CsgCycleTarget => match effective_csg_target(editor) {
            Some(name) => format!("Target: {name}"),
            None => "Target: Terrain".into(),
        },
        ObjectsAction::CsgUnion => "Union".into(),
        ObjectsAction::CsgSubtract => "Subtract".into(),
        ObjectsAction::CsgIntersect => "Intersect".into(),
        ObjectsAction::Close => "Close objects".into(),
    }
}

fn selected_y(l: &Layout) -> f32 {
    l.left.y + 536.0
}

const PROMPT_TEXT_Y: f32 = 24.0;
const PROMPT_TEXT_H: f32 = 48.0;
const PROMPT_SEED_Y: f32 = 78.0;
const PROMPT_HINT_Y: f32 = 100.0;
const PROMPT_BUTTONS_Y: f32 = 122.0;
const PROMPT_DETAILS_Y: f32 = 182.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptAction {
    Propose,
    Accept,
    Edit,
    Reject,
    SeedMinus,
    SeedPlus,
}

fn prompt_seed_rects(l: &Layout) -> (Rect, Rect) {
    let y = l.left.y + 326.0 + PROMPT_SEED_Y - 3.0;
    (
        Rect {
            x: l.left.x + l.left.w - 66.0,
            y,
            w: 22.0,
            h: 20.0,
        },
        Rect {
            x: l.left.x + l.left.w - 40.0,
            y,
            w: 22.0,
            h: 20.0,
        },
    )
}

fn prompt_action_rects(l: &Layout) -> Vec<(PromptAction, Rect)> {
    let cw = ((l.left.w - 24.0 - 6.0) / 2.0).max(1.0);
    let y0 = l.left.y + 326.0 + PROMPT_BUTTONS_Y;
    let grid = [
        PromptAction::Propose,
        PromptAction::Accept,
        PromptAction::Edit,
        PromptAction::Reject,
    ];
    let mut out: Vec<(PromptAction, Rect)> = grid
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let row = i / 2;
            let col = i % 2;
            (
                *action,
                Rect {
                    x: l.left.x + 12.0 + col as f32 * (cw + 6.0),
                    y: y0 + row as f32 * 27.0,
                    w: cw,
                    h: 23.0,
                },
            )
        })
        .collect();
    let (minus, plus) = prompt_seed_rects(l);
    out.push((PromptAction::SeedMinus, minus));
    out.push((PromptAction::SeedPlus, plus));
    out
}

fn wrap_prompt_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(4);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if word.chars().count() > max_chars {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                chunk.push(ch);
                if chunk.chars().count() >= max_chars {
                    lines.push(std::mem::take(&mut chunk));
                }
            }
            if !chunk.is_empty() {
                current = chunk;
            }
            continue;
        }
        let extra = if current.is_empty() { 0 } else { 1 };
        if current.chars().count() + extra + word.chars().count() > max_chars {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn prompt_action_label(action: PromptAction) -> &'static str {
    match action {
        PromptAction::Propose => "Propose (Enter)",
        PromptAction::Accept => "Accept",
        PromptAction::Edit => "Edit (new seed)",
        PromptAction::Reject => "Reject (Esc)",
        PromptAction::SeedMinus => "-",
        PromptAction::SeedPlus => "+",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MaskAction {
    CycleView,
    CycleMask,
    CycleMaterial,
    Assign,
    GenNoise,
    GenHeight,
    GenProtect,
    Invert,
    Blur,
    AddMaskNode,
    AddMaskOp,
}

const MASK_ACTIONS: [MaskAction; 11] = [
    MaskAction::CycleView,
    MaskAction::CycleMask,
    MaskAction::CycleMaterial,
    MaskAction::Assign,
    MaskAction::GenNoise,
    MaskAction::GenHeight,
    MaskAction::GenProtect,
    MaskAction::Invert,
    MaskAction::Blur,
    MaskAction::AddMaskNode,
    MaskAction::AddMaskOp,
];

/// Floating panel height for a grid of `count` small buttons in `cols`
/// columns: shared header row, reserved rows and panel padding.
fn floating_panel_h(count: usize, cols: usize, m: &Metrics) -> f32 {
    let rows = count.div_ceil(cols) as f32;
    m.pad_panel + m.control_height + 2.0 * m.gap_m + rows * (m.control_height_small + m.gap_s)
        - m.gap_s
        + m.pad_panel
}

/// Grid of action buttons inside a floating panel content rect.
fn floating_action_rects(
    panel: Rect,
    count: usize,
    cols: usize,
    m: &Metrics,
) -> Vec<(usize, Rect)> {
    let pad = m.pad_panel;
    let cw = ((panel.w - 2.0 * pad - (cols as f32 - 1.0) * m.gap_s) / cols as f32).max(1.0);
    let y0 = panel.y + pad + m.control_height + 2.0 * m.gap_m;
    (0..count)
        .map(|i| {
            let row = i / cols;
            let col = i % cols;
            (
                i,
                Rect {
                    x: panel.x + pad + col as f32 * (cw + m.gap_s),
                    y: y0 + row as f32 * (m.control_height_small + m.gap_s),
                    w: cw,
                    h: m.control_height_small,
                },
            )
        })
        .collect()
}

fn mask_panel_rect(l: &Layout, m: &Metrics) -> Rect {
    let pad = m.pad_panel;
    Rect {
        x: l.viewport.x + pad,
        y: l.viewport.y + pad,
        w: (l.viewport.w - 2.0 * pad).clamp(120.0, 420.0),
        h: floating_panel_h(MASK_ACTIONS.len(), 2, m),
    }
}

fn mask_action_rects(l: &Layout, m: &Metrics) -> Vec<(MaskAction, Rect)> {
    let p = mask_panel_rect(l, m);
    floating_action_rects(p, MASK_ACTIONS.len(), 2, m)
        .into_iter()
        .map(|(i, r)| (MASK_ACTIONS[i], r))
        .collect()
}

fn mask_action_label(action: MaskAction, editor: &Editor) -> String {
    match action {
        MaskAction::CycleView => format!("View: {}", editor.view_mode.label()),
        MaskAction::CycleMask => {
            if editor.active_mask.is_empty() {
                "Mask: none".into()
            } else {
                format!("Mask: {}", editor.active_mask)
            }
        }
        MaskAction::CycleMaterial => {
            if editor.active_material.is_empty() {
                "Mat: none".into()
            } else {
                format!("Mat: {}", editor.active_material)
            }
        }
        MaskAction::Assign => "Assign mat".into(),
        MaskAction::GenNoise => "New noise".into(),
        MaskAction::GenHeight => "New height".into(),
        MaskAction::GenProtect => "Protect roads/rivers".into(),
        MaskAction::Invert => "Invert mask".into(),
        MaskAction::Blur => "Blur mask".into(),
        MaskAction::AddMaskNode => "Mask gen node".into(),
        MaskAction::AddMaskOp => "Mask op node".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColourAction {
    Add,
    CycleLayer,
    CycleBlend,
    OpacityDown,
    OpacityUp,
    Toggle,
    Remove,
    AddTexture,
    CycleTexture,
    RoughDown,
    RoughUp,
}

const COLOUR_ACTIONS: [ColourAction; 11] = [
    ColourAction::Add,
    ColourAction::CycleLayer,
    ColourAction::CycleBlend,
    ColourAction::OpacityDown,
    ColourAction::OpacityUp,
    ColourAction::Toggle,
    ColourAction::Remove,
    ColourAction::AddTexture,
    ColourAction::CycleTexture,
    ColourAction::RoughDown,
    ColourAction::RoughUp,
];

fn colour_panel_rect(l: &Layout, m: &Metrics) -> Rect {
    let mp = mask_panel_rect(l, m);
    Rect {
        x: mp.x,
        y: mp.bottom() + m.gap_l,
        w: mp.w,
        h: floating_panel_h(COLOUR_ACTIONS.len(), 2, m),
    }
}

fn colour_action_rects(l: &Layout, m: &Metrics) -> Vec<(ColourAction, Rect)> {
    let p = colour_panel_rect(l, m);
    floating_action_rects(p, COLOUR_ACTIONS.len(), 2, m)
        .into_iter()
        .map(|(i, r)| (COLOUR_ACTIONS[i], r))
        .collect()
}

fn colour_action_label(action: ColourAction, editor: &Editor) -> String {
    let active = editor
        .albedo
        .layers
        .iter()
        .find(|l| l.name == editor.active_colour_layer);
    match action {
        ColourAction::Add => "Add colour".into(),
        ColourAction::CycleLayer => match active {
            Some(l) => format!("Layer: {}", l.name),
            None => "Layer: none".into(),
        },
        ColourAction::CycleBlend => match active {
            Some(l) => format!("Blend: {}", l.blend.as_str()),
            None => "Blend: -".into(),
        },
        ColourAction::OpacityDown => "Opacity -".into(),
        ColourAction::OpacityUp => "Opacity +".into(),
        ColourAction::Toggle => match active {
            Some(l) if l.enabled => "On (toggle)".into(),
            Some(_) => "Off (toggle)".into(),
            None => "Toggle".into(),
        },
        ColourAction::Remove => "Remove layer".into(),
        ColourAction::AddTexture => "Add texture".into(),
        ColourAction::CycleTexture => match active.map(|l| &l.kind) {
            Some(terrane_core::AlbedoKind::Texture { texture, .. }) => format!("Tex: {texture}"),
            _ => "Tex: -".into(),
        },
        ColourAction::RoughDown => "Rough -".into(),
        ColourAction::RoughUp => "Rough +".into(),
    }
}

fn delete_rect(l: &Layout) -> Rect {
    Rect {
        x: l.left.x + l.left.w - 88.0,
        y: selected_y(l) - 23.0,
        w: 76.0,
        h: 20.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TopAction {
    New,
    Open,
    Save,
    Clear,
    Undo,
    Redo,
    Mode,
    Eval,
    Prompt,
    Materials,
    MapPanel,
    Render,
    Export,
    Theme,
}

const TOP_ACTIONS: [TopAction; 14] = [
    TopAction::New,
    TopAction::Open,
    TopAction::Save,
    TopAction::Clear,
    TopAction::Undo,
    TopAction::Redo,
    TopAction::Mode,
    TopAction::Eval,
    TopAction::Prompt,
    TopAction::Materials,
    TopAction::MapPanel,
    TopAction::Render,
    TopAction::Export,
    TopAction::Theme,
];

/// Compact top bar uses icon-only buttons below this window width.
fn top_compact(width: f32) -> bool {
    width < 1360.0
}

fn top_rects(width: f32) -> Vec<(TopAction, Rect)> {
    // Compact widths keep all 12 actions clear of the file info at 960 px;
    // wider windows use the roomier icon-and-label set.
    let (widths, mut x) = if top_compact(width) {
        (
            vec![
                28.0, 28.0, 28.0, 28.0, 28.0, 28.0, 58.0, 28.0, 58.0, 28.0, 28.0, 58.0, 58.0, 28.0,
            ],
            112.0,
        )
    } else {
        (
            vec![
                68.0, 64.0, 62.0, 62.0, 62.0, 62.0, 74.0, 56.0, 78.0, 88.0, 72.0, 76.0, 74.0, 66.0,
            ],
            140.0,
        )
    };
    let mut out = Vec::new();
    for (action, w) in TOP_ACTIONS.iter().zip(widths) {
        out.push((
            *action,
            Rect {
                x,
                y: 8.0,
                w,
                h: 32.0,
            },
        ));
        x += w + 4.0;
    }
    out
}

/// Real Octicon used by each top bar action.
fn top_icon(action: TopAction, editor: &Editor) -> &'static str {
    match action {
        TopAction::New => "file",
        TopAction::Open => "file-directory",
        TopAction::Save => "download",
        TopAction::Clear => "trash",
        TopAction::Undo => "undo",
        TopAction::Redo => "redo",
        TopAction::Mode => "paintbrush",
        TopAction::Eval => "play",
        TopAction::Prompt => "light-bulb",
        TopAction::Materials => "list-unordered",
        TopAction::MapPanel => "image",
        TopAction::Render => "image",
        TopAction::Export => "upload",
        TopAction::Theme => {
            if editor.theme == ThemeMode::Dark {
                "sun"
            } else {
                "moon"
            }
        }
    }
}

fn top_label(action: TopAction, editor: &Editor) -> &'static str {
    match action {
        TopAction::New => "New",
        TopAction::Open => "Open",
        TopAction::Save => "Save",
        TopAction::Clear => "Clear",
        TopAction::Undo => "Undo",
        TopAction::Redo => "Redo",
        TopAction::Mode => {
            if editor.shaded {
                "Colour"
            } else {
                "Shade"
            }
        }
        TopAction::Eval => "Eval",
        TopAction::Prompt => "Prompt",
        TopAction::Materials => "Materials",
        TopAction::MapPanel => "Map",
        TopAction::Render => "Render",
        TopAction::Export => "Export",
        TopAction::Theme => {
            if editor.theme == ThemeMode::Dark {
                "Light"
            } else {
                "Dark"
            }
        }
    }
}

/// True when a top bar button shows only its icon in compact mode.
fn top_icon_only(_action: TopAction, width: f32) -> bool {
    // Compact top bar: every tool is icon-only, so no label is ever clipped;
    // the full label shows as a tooltip on hover.
    top_compact(width)
}

#[allow(dead_code)]
fn top_icon_only_legacy(action: TopAction, width: f32) -> bool {
    top_compact(width)
        && !matches!(
            action,
            TopAction::Mode
                | TopAction::Prompt
                | TopAction::Materials
                | TopAction::MapPanel
                | TopAction::Render
                | TopAction::Export
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MaterialAction {
    Add,
    Auto,
    Up,
    Down,
    Mute,
    Delete,
    Paint,
    Assign,
    ColourTex,
    RoughTex,
    Export,
    Close,
}

const MATERIAL_ACTIONS: [MaterialAction; 12] = [
    MaterialAction::Add,
    MaterialAction::Auto,
    MaterialAction::Up,
    MaterialAction::Down,
    MaterialAction::Mute,
    MaterialAction::Delete,
    MaterialAction::Paint,
    MaterialAction::Assign,
    MaterialAction::ColourTex,
    MaterialAction::RoughTex,
    MaterialAction::Export,
    MaterialAction::Close,
];

const MATERIAL_LIST_ROWS: usize = 6;

/// One material list card: title plus two detail lines at the small type
/// size, with card padding above and below.
fn material_row_h(m: &Metrics) -> f32 {
    3.0 * line_row(m) + 2.0 * m.gap_m
}

fn material_list_top(l: &Layout, m: &Metrics) -> f32 {
    sidebar_rect(l, m).y
}

fn material_list_rects(editor: &Editor, l: &Layout, m: &Metrics) -> Vec<(String, usize, Rect)> {
    let c = sidebar_rect(l, m);
    let total = editor.materials.len();
    let first = if total <= MATERIAL_LIST_ROWS {
        0
    } else {
        let selected = editor
            .materials
            .iter()
            .position(|m| m.name == editor.active_material)
            .unwrap_or(0);
        selected
            .saturating_sub(MATERIAL_LIST_ROWS / 2)
            .min(total - MATERIAL_LIST_ROWS)
    };
    editor
        .materials
        .iter()
        .enumerate()
        .skip(first)
        .take(MATERIAL_LIST_ROWS)
        .map(|(i, mtrl)| {
            (
                mtrl.name.clone(),
                i,
                Rect {
                    x: c.x,
                    y: material_list_top(l, m) + (i - first) as f32 * (material_row_h(m) + m.gap_s),
                    w: c.w,
                    h: material_row_h(m),
                },
            )
        })
        .collect()
}

fn material_action_rects(l: &Layout, m: &Metrics) -> Vec<(MaterialAction, Rect)> {
    let c = sidebar_rect(l, m);
    let cw = ((c.w - m.gap_s) / 2.0).max(1.0);
    let y0 = material_list_top(l, m)
        + MATERIAL_LIST_ROWS as f32 * (material_row_h(m) + m.gap_s)
        + m.gap_l;
    MATERIAL_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let row = i / 2;
            let col = i % 2;
            (
                *action,
                Rect {
                    x: c.x + col as f32 * (cw + m.gap_s),
                    y: y0 + row as f32 * (m.control_height + m.gap_s),
                    w: cw,
                    h: m.control_height,
                },
            )
        })
        .collect()
}

fn material_action_label(action: MaterialAction, editor: &Editor) -> String {
    let layer = editor
        .materials
        .iter()
        .find(|l| l.name == editor.active_material);
    match action {
        MaterialAction::Add => "Add layer".into(),
        MaterialAction::Auto => "Auto weights".into(),
        MaterialAction::Up => "Move up".into(),
        MaterialAction::Down => "Move down".into(),
        MaterialAction::Mute => match layer {
            Some(l) if l.muted => "Unmute".into(),
            _ => "Mute".into(),
        },
        MaterialAction::Delete => "Delete".into(),
        MaterialAction::Paint => "Paint (brush)".into(),
        MaterialAction::Assign => "Assign mask".into(),
        MaterialAction::ColourTex => "Cycle colour tex".into(),
        MaterialAction::RoughTex => "Cycle rough tex".into(),
        MaterialAction::Export => "Export maps".into(),
        MaterialAction::Close => "Close materials".into(),
    }
}

/// Thumbnail atlas layout: map preview at (0, 0) 320x320; material weight
/// thumbnails are 40x40 cells in 6 columns starting at y = 324.
const ATLAS_MAP_SIZE: f32 = 320.0;
const ATLAS_THUMB: f32 = 40.0;
const ATLAS_THUMB_COLS: usize = 6;
const ATLAS_THUMB_TOP: f32 = 324.0;

fn material_thumb_uv(index: usize) -> (f32, f32, f32, f32) {
    let col = index % ATLAS_THUMB_COLS;
    let row = index / ATLAS_THUMB_COLS;
    let x0 = col as f32 * ATLAS_THUMB;
    let y0 = ATLAS_THUMB_TOP + row as f32 * ATLAS_THUMB;
    let s = 512.0;
    (
        x0 / s,
        y0 / s,
        (x0 + ATLAS_THUMB) / s,
        (y0 + ATLAS_THUMB) / s,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapAction {
    Select(editor::MapView),
    ExportPng,
    ExportPng16,
    ExportExr,
    ImportHeight,
    Close,
}

const MAP_VIEW_COLS: usize = 4;
const MAP_EXPORT_ACTIONS: [MapAction; 4] = [
    MapAction::ExportPng,
    MapAction::ExportPng16,
    MapAction::ExportExr,
    MapAction::ImportHeight,
];

fn map_panel_rect(l: &Layout, m: &Metrics) -> Rect {
    let pad = m.pad_panel;
    let w = (l.viewport.w - 2.0 * pad).clamp(120.0, 344.0);
    let preview = (w - 2.0 * pad).min(320.0);
    let sel_rows = editor::MapView::ALL.len().div_ceil(MAP_VIEW_COLS) as f32;
    let h = pad
        + m.control_height
        + 2.0 * m.gap_m
        + preview
        + sel_rows * (m.control_height_small + m.gap_s)
        + m.gap_m
        + m.control_height
        + m.gap_s
        + m.control_height_small
        + m.pad_panel;
    Rect {
        x: l.viewport.x + pad,
        y: l.viewport.y + pad,
        w,
        h,
    }
}

fn map_preview_rect(l: &Layout, m: &Metrics) -> Rect {
    let p = map_panel_rect(l, m);
    let size = (p.w - 2.0 * m.pad_panel).min(320.0);
    Rect {
        x: p.x + (p.w - size) * 0.5,
        y: p.y + m.pad_panel + m.control_height + 2.0 * m.gap_m,
        w: size,
        h: size,
    }
}

fn map_action_rects(l: &Layout, m: &Metrics) -> Vec<(MapAction, Rect)> {
    let p = map_panel_rect(l, m);
    let pad = m.pad_panel;
    let cw = p.w - 2.0 * pad;
    let prev = map_preview_rect(l, m);
    let mut out = Vec::new();
    let col_w = ((cw - (MAP_VIEW_COLS as f32 - 1.0) * m.gap_s) / MAP_VIEW_COLS as f32).max(1.0);
    let y_sel = prev.bottom() + m.gap_m;
    for (i, view) in editor::MapView::ALL.iter().enumerate() {
        let row = i / MAP_VIEW_COLS;
        let col = i % MAP_VIEW_COLS;
        out.push((
            MapAction::Select(*view),
            Rect {
                x: p.x + pad + col as f32 * (col_w + m.gap_s),
                y: y_sel + row as f32 * (m.control_height_small + m.gap_s),
                w: col_w,
                h: m.control_height_small,
            },
        ));
    }
    let sel_rows = editor::MapView::ALL.len().div_ceil(MAP_VIEW_COLS) as f32;
    let y_exp = y_sel + sel_rows * (m.control_height_small + m.gap_s) + m.gap_m;
    let ew = ((cw - (MAP_EXPORT_ACTIONS.len() as f32 - 1.0) * m.gap_s)
        / MAP_EXPORT_ACTIONS.len() as f32)
        .max(1.0);
    for (i, action) in MAP_EXPORT_ACTIONS.iter().enumerate() {
        out.push((
            *action,
            Rect {
                x: p.x + pad + i as f32 * (ew + m.gap_s),
                y: y_exp,
                w: ew,
                h: m.control_height,
            },
        ));
    }
    out.push((
        MapAction::Close,
        Rect {
            x: p.x + pad,
            y: y_exp + m.control_height + m.gap_s,
            w: cw,
            h: m.control_height_small,
        },
    ));
    out
}

fn map_action_label(action: MapAction, editor: &Editor) -> String {
    match action {
        MapAction::Select(v) => v.label().to_string(),
        MapAction::ExportPng => "PNG".into(),
        MapAction::ExportPng16 => "PNG16".into(),
        MapAction::ExportExr => "EXR".into(),
        MapAction::ImportHeight => "Import".into(),
        MapAction::Close => format!("Close {}", editor.map_view.label()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProtectAction {
    AddPad,
    RemovePad,
    BuildMask,
}

fn protect_action_rects(l: &Layout) -> Vec<(ProtectAction, Rect)> {
    let y = l.left.y + 326.0 + 24.0;
    let w = l.left.w - 24.0;
    vec![
        (
            ProtectAction::AddPad,
            Rect {
                x: l.left.x + 12.0,
                y,
                w,
                h: 23.0,
            },
        ),
        (
            ProtectAction::RemovePad,
            Rect {
                x: l.left.x + 12.0,
                y: y + 27.0,
                w,
                h: 23.0,
            },
        ),
        (
            ProtectAction::BuildMask,
            Rect {
                x: l.left.x + 12.0,
                y: y + 54.0,
                w,
                h: 23.0,
            },
        ),
    ]
}

fn carve_action_label(action: CarveAction) -> &'static str {
    match action {
        CarveAction::Finish => "Finish (Enter)",
        CarveAction::UndoPoint => "Undo point",
        CarveAction::Cancel => "Cancel (Esc)",
        CarveAction::ImportPath => "Import path",
    }
}

/// Build the 512x512 RGBA thumbnail/map atlas for the material panel and the
/// map viewer. Map preview sits at the top-left 320x320; material weight
/// thumbnails are 40x40 cells starting at y = 324.
fn build_thumb_atlas(editor: &Editor) -> Vec<u8> {
    let mut atlas = vec![0u8; 512 * 512 * 4];
    // Neutral dark background so unused cells look like inset surfaces.
    for px in atlas.chunks_exact_mut(4) {
        px.copy_from_slice(&[32, 36, 42, 255]);
    }
    if editor.show_map_panel {
        let size = ATLAS_MAP_SIZE as usize;
        let image = editor.map_view_image().ok();
        if let Some((channels, data)) = image {
            let w = editor.heightfield.width.max(1);
            let h = editor.heightfield.height.max(1);
            let src = if channels == 1 {
                data
            } else {
                let mut g = Vec::with_capacity(w * h);
                for px in data.chunks_exact(3) {
                    let l = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32)
                        .round() as u8;
                    g.push(l);
                }
                g
            };
            for y in 0..size {
                let sy = (y * h / size).min(h - 1);
                for x in 0..size {
                    let sx = (x * w / size).min(w - 1);
                    let v = src.get(sy * w + sx).copied().unwrap_or(0);
                    let o = (y * 512 + x) * 4;
                    atlas[o] = v;
                    atlas[o + 1] = v;
                    atlas[o + 2] = v;
                    atlas[o + 3] = 255;
                }
            }
        }
    }
    if editor.show_materials_panel {
        if let Some(splat) = &editor.splat {
            let w = editor.heightfield.width.max(1);
            let h = editor.heightfield.height.max(1);
            let tsize = ATLAS_THUMB as usize;
            for (li, plane) in splat.weights.iter().enumerate() {
                if li >= 18 {
                    break;
                }
                let col = li % ATLAS_THUMB_COLS;
                let row = li / ATLAS_THUMB_COLS;
                let ox = col * tsize;
                let oy = ATLAS_THUMB_TOP as usize + row * tsize;
                let muted = editor.materials.get(li).map(|m| m.muted).unwrap_or(false);
                for y in 0..tsize {
                    let sy = (y * h / tsize).min(h - 1);
                    for x in 0..tsize {
                        let sx = (x * w / tsize).min(w - 1);
                        let v = plane
                            .get(sy * w + sx)
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(0.0, 1.0);
                        let mut g = (v * 255.0).round() as u8;
                        if muted {
                            g = (g as u16 * 70 / 100) as u8;
                        }
                        let o = ((oy + y) * 512 + ox + x) * 4;
                        atlas[o] = g;
                        atlas[o + 1] = g;
                        atlas[o + 2] = g;
                        atlas[o + 3] = 255;
                    }
                }
            }
        }
    }
    atlas
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SliderKind {
    Radius,
    Strength,
}

#[derive(Clone, Debug, PartialEq)]
enum ParamAction {
    CycleProcess,
    ProcessIterations,
    ProcessAmount,
    PluginStrength,
    PluginFrequency,
    PluginSeed,
    TileCols,
    TileRows,
    CycleGenerator,
    CycleOp,
    GenSeed,
    GenFrequency,
    GenOctaves,
    GenLacunarity,
    GenGain,
    GenOffset,
    GenWarpStrength,
    GenWarpFrequency,
    GenWarpOctaves,
    GenWarp,
    GenSteps,
    GenSharpness,
    GenWobble,
    GenAngle,
    GenStart,
    GenEnd,
    GenCurve,
    OpScale,
    OpAmount,
    OpClampMin,
    OpClampMax,
    OpInLow,
    OpInHigh,
    OpGamma,
    OpOutLow,
    OpOutHigh,
    OpLowPct,
    OpHighPct,
    EroDroplets,
    EroInertia,
    EroCapacity,
    EroErosionRate,
    EroDepositionRate,
    EroEvaporation,
    EroGravity,
    EroMinSlope,
    EroBrushRadius,
    EroSeed,
    EroMaxSteps,
    EroWaveSize,
    ThmTalus,
    ThmIterations,
    ThmRate,
    ThmStrata,
    MaskGenKind,
    MaskOpKind,
    Value,
}

struct ParamRow {
    label: String,
    value: String,
    action: Option<ParamAction>,
    minus: Rect,
    plus: Rect,
}

fn param_rows(editor: &Editor, l: &Layout) -> Vec<ParamRow> {
    let Some(id) = &editor.selected_node else {
        return Vec::new();
    };
    let Some(node) = editor.graph.node(id) else {
        return Vec::new();
    };
    let mut items: Vec<(String, String, Option<ParamAction>)> = Vec::new();
    match &node.kind {
        NodeKind::Generator { generator } => {
            items.push((
                "type".into(),
                generator.kind().to_string(),
                Some(ParamAction::CycleGenerator),
            ));
            match generator {
                Generator::Fbm(p) => {
                    items.push((
                        "seed".into(),
                        p.seed.to_string(),
                        Some(ParamAction::GenSeed),
                    ));
                    items.push((
                        "frequency".into(),
                        format!("{:.2}", p.frequency),
                        Some(ParamAction::GenFrequency),
                    ));
                    items.push((
                        "octaves".into(),
                        p.octaves.to_string(),
                        Some(ParamAction::GenOctaves),
                    ));
                    items.push((
                        "lacunarity".into(),
                        format!("{:.2}", p.lacunarity),
                        Some(ParamAction::GenLacunarity),
                    ));
                    items.push((
                        "gain".into(),
                        format!("{:.2}", p.gain),
                        Some(ParamAction::GenGain),
                    ));
                    items.push((
                        "offset".into(),
                        format!("{:.2}", p.offset),
                        Some(ParamAction::GenOffset),
                    ));
                }
                Generator::Ridged(p) => {
                    items.push((
                        "seed".into(),
                        p.seed.to_string(),
                        Some(ParamAction::GenSeed),
                    ));
                    items.push((
                        "frequency".into(),
                        format!("{:.2}", p.frequency),
                        Some(ParamAction::GenFrequency),
                    ));
                    items.push((
                        "octaves".into(),
                        p.octaves.to_string(),
                        Some(ParamAction::GenOctaves),
                    ));
                    items.push((
                        "lacunarity".into(),
                        format!("{:.2}", p.lacunarity),
                        Some(ParamAction::GenLacunarity),
                    ));
                    items.push((
                        "gain".into(),
                        format!("{:.2}", p.gain),
                        Some(ParamAction::GenGain),
                    ));
                    items.push((
                        "offset".into(),
                        format!("{:.2}", p.offset),
                        Some(ParamAction::GenOffset),
                    ));
                }
                Generator::Billow(p) => {
                    items.push((
                        "seed".into(),
                        p.seed.to_string(),
                        Some(ParamAction::GenSeed),
                    ));
                    items.push((
                        "frequency".into(),
                        format!("{:.2}", p.frequency),
                        Some(ParamAction::GenFrequency),
                    ));
                    items.push((
                        "octaves".into(),
                        p.octaves.to_string(),
                        Some(ParamAction::GenOctaves),
                    ));
                    items.push((
                        "lacunarity".into(),
                        format!("{:.2}", p.lacunarity),
                        Some(ParamAction::GenLacunarity),
                    ));
                    items.push((
                        "gain".into(),
                        format!("{:.2}", p.gain),
                        Some(ParamAction::GenGain),
                    ));
                    items.push((
                        "offset".into(),
                        format!("{:.2}", p.offset),
                        Some(ParamAction::GenOffset),
                    ));
                }
                Generator::DomainWarp(p) => {
                    items.push((
                        "seed".into(),
                        p.seed.to_string(),
                        Some(ParamAction::GenSeed),
                    ));
                    items.push((
                        "warp strength".into(),
                        format!("{:.2}", p.warp_strength),
                        Some(ParamAction::GenWarpStrength),
                    ));
                    items.push((
                        "warp freq".into(),
                        format!("{:.2}", p.warp_frequency),
                        Some(ParamAction::GenWarpFrequency),
                    ));
                    items.push((
                        "warp octaves".into(),
                        p.warp_octaves.to_string(),
                        Some(ParamAction::GenWarpOctaves),
                    ));
                }
                Generator::Island(p) => {
                    items.push((
                        "seed".into(),
                        p.seed.to_string(),
                        Some(ParamAction::GenSeed),
                    ));
                    items.push((
                        "frequency".into(),
                        format!("{:.2}", p.frequency),
                        Some(ParamAction::GenFrequency),
                    ));
                    items.push((
                        "octaves".into(),
                        p.octaves.to_string(),
                        Some(ParamAction::GenOctaves),
                    ));
                    items.push((
                        "warp".into(),
                        format!("{:.2}", p.warp),
                        Some(ParamAction::GenWarp),
                    ));
                }
                Generator::Terraces(p) => {
                    items.push((
                        "seed".into(),
                        p.seed.to_string(),
                        Some(ParamAction::GenSeed),
                    ));
                    items.push((
                        "steps".into(),
                        p.steps.to_string(),
                        Some(ParamAction::GenSteps),
                    ));
                    items.push((
                        "sharpness".into(),
                        format!("{:.2}", p.sharpness),
                        Some(ParamAction::GenSharpness),
                    ));
                    items.push((
                        "wobble".into(),
                        format!("{:.2}", p.wobble),
                        Some(ParamAction::GenWobble),
                    ));
                }
                Generator::Gradient(p) => {
                    items.push((
                        "angle".into(),
                        format!("{:.0}", p.angle_deg),
                        Some(ParamAction::GenAngle),
                    ));
                    items.push((
                        "start".into(),
                        format!("{:.2}", p.start),
                        Some(ParamAction::GenStart),
                    ));
                    items.push((
                        "end".into(),
                        format!("{:.2}", p.end),
                        Some(ParamAction::GenEnd),
                    ));
                    items.push((
                        "curve".into(),
                        format!("{:.2}", p.curve),
                        Some(ParamAction::GenCurve),
                    ));
                }
            }
        }
        NodeKind::Scalar { value } | NodeKind::Mask { value } => {
            items.push((
                "value".into(),
                format!("{value:.2}"),
                Some(ParamAction::Value),
            ));
        }
        NodeKind::Operation { op } => {
            let op_name = match op {
                Op::Add { .. } => "add",
                Op::Multiply { .. } => "multiply",
                Op::Blend { .. } => "blend",
                Op::Min { .. } => "min",
                Op::Max { .. } => "max",
                Op::Clamp { .. } => "clamp",
                Op::Curve { .. } => "curve",
                Op::Levels { .. } => "levels",
                Op::Invert => "invert",
                Op::AutoLevel { .. } => "autolevel",
            };
            items.push(("op".into(), op_name.to_string(), Some(ParamAction::CycleOp)));
            match op {
                Op::Add { scale, .. } | Op::Multiply { scale, .. } => items.push((
                    "scale".into(),
                    format!("{scale:.2}"),
                    Some(ParamAction::OpScale),
                )),
                Op::Blend { amount, .. } => items.push((
                    "amount".into(),
                    format!("{amount:.2}"),
                    Some(ParamAction::OpAmount),
                )),
                Op::Min { .. } | Op::Max { .. } => {}
                Op::Clamp { min, max } => {
                    items.push((
                        "min".into(),
                        format!("{min:.2}"),
                        Some(ParamAction::OpClampMin),
                    ));
                    items.push((
                        "max".into(),
                        format!("{max:.2}"),
                        Some(ParamAction::OpClampMax),
                    ));
                }
                Op::Curve { points } => {
                    items.push(("points".into(), points.len().to_string(), None));
                }
                Op::Levels {
                    in_low,
                    in_high,
                    gamma,
                    out_low,
                    out_high,
                } => {
                    items.push((
                        "in low".into(),
                        format!("{in_low:.2}"),
                        Some(ParamAction::OpInLow),
                    ));
                    items.push((
                        "in high".into(),
                        format!("{in_high:.2}"),
                        Some(ParamAction::OpInHigh),
                    ));
                    items.push((
                        "gamma".into(),
                        format!("{gamma:.2}"),
                        Some(ParamAction::OpGamma),
                    ));
                    items.push((
                        "out low".into(),
                        format!("{out_low:.2}"),
                        Some(ParamAction::OpOutLow),
                    ));
                    items.push((
                        "out high".into(),
                        format!("{out_high:.2}"),
                        Some(ParamAction::OpOutHigh),
                    ));
                }
                Op::Invert => {}
                Op::AutoLevel {
                    low_percentile,
                    high_percentile,
                } => {
                    items.push((
                        "low pct".into(),
                        format!("{low_percentile:.1}"),
                        Some(ParamAction::OpLowPct),
                    ));
                    items.push((
                        "high pct".into(),
                        format!("{high_percentile:.1}"),
                        Some(ParamAction::OpHighPct),
                    ));
                }
            }
        }
        NodeKind::Erosion { params } => {
            items.push((
                "droplets".into(),
                params.droplets.to_string(),
                Some(ParamAction::EroDroplets),
            ));
            items.push((
                "inertia".into(),
                format!("{:.2}", params.inertia),
                Some(ParamAction::EroInertia),
            ));
            items.push((
                "capacity".into(),
                format!("{:.2}", params.capacity),
                Some(ParamAction::EroCapacity),
            ));
            items.push((
                "erosion rate".into(),
                format!("{:.2}", params.erosion_rate),
                Some(ParamAction::EroErosionRate),
            ));
            items.push((
                "deposition".into(),
                format!("{:.2}", params.deposition_rate),
                Some(ParamAction::EroDepositionRate),
            ));
            items.push((
                "evaporation".into(),
                format!("{:.2}", params.evaporation),
                Some(ParamAction::EroEvaporation),
            ));
            items.push((
                "gravity".into(),
                format!("{:.2}", params.gravity),
                Some(ParamAction::EroGravity),
            ));
            items.push((
                "min slope".into(),
                format!("{:.4}", params.min_slope),
                Some(ParamAction::EroMinSlope),
            ));
            items.push((
                "brush radius".into(),
                format!("{:.1}", params.brush_radius),
                Some(ParamAction::EroBrushRadius),
            ));
            items.push((
                "seed".into(),
                params.seed.to_string(),
                Some(ParamAction::EroSeed),
            ));
            items.push((
                "max steps".into(),
                params.max_steps.to_string(),
                Some(ParamAction::EroMaxSteps),
            ));
            items.push((
                "wave size".into(),
                params.wave_size.to_string(),
                Some(ParamAction::EroWaveSize),
            ));
        }
        NodeKind::Thermal { params, strata } => {
            items.push((
                "talus".into(),
                format!("{:.0}", params.talus_angle_deg),
                Some(ParamAction::ThmTalus),
            ));
            items.push((
                "iterations".into(),
                params.iterations.to_string(),
                Some(ParamAction::ThmIterations),
            ));
            items.push((
                "rate".into(),
                format!("{:.2}", params.rate),
                Some(ParamAction::ThmRate),
            ));
            items.push((
                "strata".into(),
                strata
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "off".into()),
                Some(ParamAction::ThmStrata),
            ));
        }
        NodeKind::MaskGenerator { generator } => {
            items.push((
                "generator".into(),
                generator.kind().to_string(),
                Some(ParamAction::MaskGenKind),
            ));
            if generator.needs_height() {
                items.push(("input".into(), "height".into(), None));
            }
            if let MaskGenerator::Painted { name } = generator {
                items.push(("layer".into(), name.clone(), None));
            }
        }
        NodeKind::MaskOperation { op } => {
            items.push((
                "op".into(),
                op.kind().to_string(),
                Some(ParamAction::MaskOpKind),
            ));
            match op {
                MaskOp::Combine { mode, amount } => {
                    items.push(("mode".into(), format!("{mode:?}").to_lowercase(), None));
                    items.push(("amount".into(), format!("{amount:.2}"), None));
                }
                MaskOp::Blur { radius } | MaskOp::Erode { radius } | MaskOp::Dilate { radius } => {
                    items.push(("radius".into(), radius.to_string(), None));
                }
                MaskOp::Levels {
                    in_low,
                    in_high,
                    gamma,
                    out_low,
                    out_high,
                } => {
                    items.push(("in".into(), format!("{in_low:.2}..{in_high:.2}"), None));
                    items.push(("gamma".into(), format!("{gamma:.2}"), None));
                    items.push(("out".into(), format!("{out_low:.2}..{out_high:.2}"), None));
                }
                MaskOp::Invert => {}
            }
        }
        NodeKind::Process { params } => {
            items.push((
                "operator".into(),
                params.name().to_string(),
                Some(ParamAction::CycleProcess),
            ));
            items.push((
                "iterations".into(),
                process_iterations(params).to_string(),
                Some(ParamAction::ProcessIterations),
            ));
            items.push((
                "amount".into(),
                format!("{:.3}", process_amount(params)),
                Some(ParamAction::ProcessAmount),
            ));
        }
        NodeKind::Plugin { plugin, params } => {
            items.push(("plugin".into(), plugin.clone(), None));
            items.push((
                "seed".into(),
                params.seed.to_string(),
                Some(ParamAction::PluginSeed),
            ));
            items.push((
                "strength".into(),
                format!("{:.2}", params.strength),
                Some(ParamAction::PluginStrength),
            ));
            items.push((
                "frequency".into(),
                format!("{:.3}", params.frequency),
                Some(ParamAction::PluginFrequency),
            ));
        }
        NodeKind::Tile {
            generator,
            cols,
            rows,
        } => {
            items.push((
                "generator".into(),
                generator.kind().to_string(),
                Some(ParamAction::CycleGenerator),
            ));
            items.push(("cols".into(), cols.to_string(), Some(ParamAction::TileCols)));
            items.push(("rows".into(), rows.to_string(), Some(ParamAction::TileRows)));
        }
        NodeKind::Output => {}
    }
    let start_y = selected_y(l) + 24.0;
    let available = ((l.left.bottom() - 26.0 - start_y) / 24.0).floor().max(0.0) as usize;
    let mut rows = Vec::new();
    for (i, (label, value, action)) in items.into_iter().take(available).enumerate() {
        let y = start_y + i as f32 * 24.0;
        rows.push(ParamRow {
            label,
            value,
            action,
            minus: Rect {
                x: l.left.x + l.left.w - 66.0,
                y: y + 1.0,
                w: 22.0,
                h: 20.0,
            },
            plus: Rect {
                x: l.left.x + l.left.w - 40.0,
                y: y + 1.0,
                w: 22.0,
                h: 20.0,
            },
        });
    }
    rows
}

fn adjust_param(editor: &mut Editor, action: &ParamAction, dir: f32) {
    let Some(id) = editor.selected_node.clone() else {
        return;
    };
    let Some(node) = editor.graph.node(&id) else {
        return;
    };
    let mut kind = node.kind.clone();
    let step = dir.signum();
    match (&mut kind, action) {
        (NodeKind::Generator { generator }, ParamAction::CycleGenerator) => {
            if step < 0.0 {
                for _ in 0..6 {
                    *generator = cycle_generator(generator);
                }
            } else {
                *generator = cycle_generator(generator);
            }
        }
        (NodeKind::Operation { op }, ParamAction::CycleOp) => {
            if step < 0.0 {
                for _ in 0..9 {
                    *op = cycle_op(op);
                }
            } else {
                *op = cycle_op(op);
            }
        }
        (NodeKind::Generator { generator }, action) => match (generator, action) {
            (Generator::Fbm(p), ParamAction::GenSeed) => {
                p.seed = p.seed.wrapping_add_signed(step as i64);
            }
            (Generator::Ridged(p), ParamAction::GenSeed) => {
                p.seed = p.seed.wrapping_add_signed(step as i64);
            }
            (Generator::Billow(p), ParamAction::GenSeed) => {
                p.seed = p.seed.wrapping_add_signed(step as i64);
            }
            (Generator::Island(p), ParamAction::GenSeed) => {
                p.seed = p.seed.wrapping_add_signed(step as i64);
            }
            (Generator::Terraces(p), ParamAction::GenSeed) => {
                p.seed = p.seed.wrapping_add_signed(step as i64);
            }
            (Generator::DomainWarp(p), ParamAction::GenSeed) => {
                p.seed = p.seed.wrapping_add_signed(step as i64);
            }
            (Generator::Fbm(p), ParamAction::GenFrequency) => {
                p.frequency = (p.frequency + step * 0.1).clamp(0.1, 64.0);
            }
            (Generator::Ridged(p), ParamAction::GenFrequency) => {
                p.frequency = (p.frequency + step * 0.1).clamp(0.1, 64.0);
            }
            (Generator::Billow(p), ParamAction::GenFrequency) => {
                p.frequency = (p.frequency + step * 0.1).clamp(0.1, 64.0);
            }
            (Generator::Island(p), ParamAction::GenFrequency) => {
                p.frequency = (p.frequency + step * 0.1).clamp(0.1, 64.0);
            }
            (Generator::Fbm(p), ParamAction::GenOctaves) => {
                p.octaves = (p.octaves as i32 + step as i32).clamp(1, 24) as u32;
            }
            (Generator::Ridged(p), ParamAction::GenOctaves) => {
                p.octaves = (p.octaves as i32 + step as i32).clamp(1, 24) as u32;
            }
            (Generator::Billow(p), ParamAction::GenOctaves) => {
                p.octaves = (p.octaves as i32 + step as i32).clamp(1, 24) as u32;
            }
            (Generator::Island(p), ParamAction::GenOctaves) => {
                p.octaves = (p.octaves as i32 + step as i32).clamp(1, 24) as u32;
            }
            (Generator::Fbm(p), ParamAction::GenLacunarity) => {
                p.lacunarity = (p.lacunarity + step * 0.1).clamp(1.01, 8.0);
            }
            (Generator::Ridged(p), ParamAction::GenLacunarity) => {
                p.lacunarity = (p.lacunarity + step * 0.1).clamp(1.01, 8.0);
            }
            (Generator::Billow(p), ParamAction::GenLacunarity) => {
                p.lacunarity = (p.lacunarity + step * 0.1).clamp(1.01, 8.0);
            }
            (Generator::Fbm(p), ParamAction::GenGain) => {
                p.gain = (p.gain + step * 0.05).clamp(0.0, 1.0);
            }
            (Generator::Ridged(p), ParamAction::GenGain) => {
                p.gain = (p.gain + step * 0.05).clamp(0.0, 1.0);
            }
            (Generator::Billow(p), ParamAction::GenGain) => {
                p.gain = (p.gain + step * 0.05).clamp(0.0, 1.0);
            }
            (Generator::Fbm(p), ParamAction::GenOffset) => {
                p.offset = (p.offset + step * 0.05).clamp(-1.0, 1.0);
            }
            (Generator::Ridged(p), ParamAction::GenOffset) => {
                p.offset = (p.offset + step * 0.05).clamp(-1.0, 1.0);
            }
            (Generator::Billow(p), ParamAction::GenOffset) => {
                p.offset = (p.offset + step * 0.05).clamp(-1.0, 1.0);
            }
            (Generator::DomainWarp(p), ParamAction::GenWarpStrength) => {
                p.warp_strength = (p.warp_strength + step * 0.01).clamp(0.0, 1.0);
            }
            (Generator::DomainWarp(p), ParamAction::GenWarpFrequency) => {
                p.warp_frequency = (p.warp_frequency + step * 0.1).clamp(0.1, 32.0);
            }
            (Generator::DomainWarp(p), ParamAction::GenWarpOctaves) => {
                p.warp_octaves = (p.warp_octaves as i32 + step as i32).clamp(1, 12) as u32;
            }
            (Generator::Island(p), ParamAction::GenWarp) => {
                p.warp = (p.warp + step * 0.01).clamp(0.0, 1.0);
            }
            (Generator::Terraces(p), ParamAction::GenSteps) => {
                p.steps = (p.steps as i32 + step as i32).clamp(1, 512) as u32;
            }
            (Generator::Terraces(p), ParamAction::GenSharpness) => {
                p.sharpness = (p.sharpness + step * 0.05).clamp(0.0, 1.0);
            }
            (Generator::Terraces(p), ParamAction::GenWobble) => {
                p.wobble = (p.wobble + step * 0.02).clamp(0.0, 2.0);
            }
            (Generator::Gradient(p), ParamAction::GenAngle) => {
                p.angle_deg = (p.angle_deg + step * 5.0).rem_euclid(360.0);
            }
            (Generator::Gradient(p), ParamAction::GenStart) => {
                p.start = (p.start + step * 0.05).clamp(0.0, 1.0);
            }
            (Generator::Gradient(p), ParamAction::GenEnd) => {
                p.end = (p.end + step * 0.05).clamp(0.0, 1.0);
            }
            (Generator::Gradient(p), ParamAction::GenCurve) => {
                p.curve = (p.curve + step * 0.1).clamp(0.1, 8.0);
            }
            _ => {}
        },
        (NodeKind::Operation { op }, action) => match (op, action) {
            (Op::Add { scale, .. }, ParamAction::OpScale)
            | (Op::Multiply { scale, .. }, ParamAction::OpScale) => {
                *scale = (*scale + step * 0.05).clamp(-10.0, 10.0);
            }
            (Op::Blend { amount, .. }, ParamAction::OpAmount) => {
                *amount = (*amount + step * 0.05).clamp(0.0, 1.0);
            }
            (Op::Clamp { min, max }, ParamAction::OpClampMin) => {
                *min = (*min + step * 0.05).clamp(0.0, *max);
            }
            (Op::Clamp { min, max }, ParamAction::OpClampMax) => {
                *max = (*max + step * 0.05).clamp(*min, 1.0);
            }
            (
                Op::Levels {
                    in_low, in_high, ..
                },
                ParamAction::OpInLow,
            ) => {
                *in_low = (*in_low + step * 0.05).clamp(0.0, *in_high - 0.01);
            }
            (
                Op::Levels {
                    in_low, in_high, ..
                },
                ParamAction::OpInHigh,
            ) => {
                *in_high = (*in_high + step * 0.05).clamp(*in_low + 0.01, 1.0);
            }
            (Op::Levels { gamma, .. }, ParamAction::OpGamma) => {
                *gamma = (*gamma + step * 0.1).clamp(0.1, 5.0);
            }
            (Op::Levels { out_low, .. }, ParamAction::OpOutLow) => {
                *out_low = (*out_low + step * 0.05).clamp(0.0, 1.0);
            }
            (Op::Levels { out_high, .. }, ParamAction::OpOutHigh) => {
                *out_high = (*out_high + step * 0.05).clamp(0.0, 1.0);
            }
            (
                Op::AutoLevel {
                    low_percentile,
                    high_percentile,
                },
                ParamAction::OpLowPct,
            ) => {
                *low_percentile = (*low_percentile + step * 0.5).clamp(0.0, *high_percentile - 0.1);
            }
            (
                Op::AutoLevel {
                    low_percentile,
                    high_percentile,
                },
                ParamAction::OpHighPct,
            ) => {
                *high_percentile =
                    (*high_percentile + step * 0.5).clamp(*low_percentile + 0.1, 100.0);
            }
            _ => {}
        },
        (NodeKind::Erosion { params }, action) => match action {
            ParamAction::EroDroplets => {
                params.droplets =
                    (params.droplets as i64 + step as i64 * 5000).clamp(100, 50_000_000) as u32;
            }
            ParamAction::EroInertia => {
                params.inertia = (params.inertia + step * 0.02).clamp(0.0, 1.0);
            }
            ParamAction::EroCapacity => {
                params.capacity = (params.capacity + step * 0.25).clamp(0.05, 50.0);
            }
            ParamAction::EroErosionRate => {
                params.erosion_rate = (params.erosion_rate + step * 0.05).clamp(0.0, 1.0);
            }
            ParamAction::EroDepositionRate => {
                params.deposition_rate = (params.deposition_rate + step * 0.05).clamp(0.0, 1.0);
            }
            ParamAction::EroEvaporation => {
                params.evaporation = (params.evaporation + step * 0.01).clamp(0.0, 1.0);
            }
            ParamAction::EroGravity => {
                params.gravity = (params.gravity + step * 0.5).clamp(0.1, 50.0);
            }
            ParamAction::EroMinSlope => {
                params.min_slope = (params.min_slope + step * 0.0005).clamp(0.0, 1.0);
            }
            ParamAction::EroBrushRadius => {
                params.brush_radius = (params.brush_radius + step * 0.5).clamp(0.5, 32.0);
            }
            ParamAction::EroSeed => {
                params.seed = params.seed.wrapping_add_signed(step as i64);
            }
            ParamAction::EroMaxSteps => {
                params.max_steps =
                    (params.max_steps as i64 + step as i64 * 4).clamp(1, 4096) as u32;
            }
            ParamAction::EroWaveSize => {
                params.wave_size =
                    (params.wave_size as i64 + step as i64 * 128).clamp(1, 100_000) as u32;
            }
            _ => {}
        },
        (NodeKind::Thermal { params, strata }, action) => match action {
            ParamAction::ThmTalus => {
                params.talus_angle_deg = (params.talus_angle_deg + step).clamp(0.0, 89.0);
            }
            ParamAction::ThmIterations => {
                params.iterations =
                    (params.iterations as i64 + step as i64 * 4).clamp(0, 10_000) as u32;
            }
            ParamAction::ThmRate => {
                params.rate = (params.rate + step * 0.05).clamp(0.0, 1.0);
            }
            ParamAction::ThmStrata => {
                *strata = match (*strata, step > 0.0) {
                    (None, true) => Some(9),
                    (None, false) => None,
                    (Some(n), true) => Some((n + 1).min(512)),
                    (Some(n), false) => {
                        if n <= 1 {
                            None
                        } else {
                            Some(n - 1)
                        }
                    }
                };
            }
            _ => {}
        },
        (NodeKind::Scalar { value }, ParamAction::Value) => {
            *value = (*value + step * 0.05).clamp(-100.0, 100.0);
        }
        (NodeKind::Mask { value }, ParamAction::Value) => {
            *value = (*value + step * 0.05).clamp(0.0, 1.0);
        }
        (NodeKind::MaskGenerator { generator }, ParamAction::MaskGenKind) => {
            if step < 0.0 {
                for _ in 0..6 {
                    *generator = cycle_mask_generator(generator);
                }
            } else {
                *generator = cycle_mask_generator(generator);
            }
        }
        (NodeKind::MaskOperation { op }, ParamAction::MaskOpKind) => {
            if step < 0.0 {
                for _ in 0..5 {
                    *op = cycle_mask_op(op);
                }
            } else {
                *op = cycle_mask_op(op);
            }
        }
        (NodeKind::Tile { cols, .. }, ParamAction::TileCols) => {
            *cols = (*cols as i32 + step as i32).clamp(1, 16) as u32;
        }
        (NodeKind::Tile { rows, .. }, ParamAction::TileRows) => {
            *rows = (*rows as i32 + step as i32).clamp(1, 16) as u32;
        }
        (NodeKind::Process { params }, ParamAction::CycleProcess) => {
            if step < 0.0 {
                for _ in 0..6 {
                    *params = cycle_process(params);
                }
            } else {
                *params = cycle_process(params);
            }
        }
        (NodeKind::Process { params }, ParamAction::ProcessIterations) => {
            let n = process_iterations(params);
            let next = (n as i64 + step as i64 * 2).clamp(1, 200) as u32;
            set_process_iterations(params, next);
        }
        (NodeKind::Process { params }, ParamAction::ProcessAmount) => {
            adjust_process_amount(params, step);
        }
        (NodeKind::Plugin { params, .. }, ParamAction::PluginSeed) => {
            if step < 0.0 {
                params.seed = params.seed.saturating_sub(1);
            } else {
                params.seed = params.seed.wrapping_add(1);
            }
        }
        (NodeKind::Plugin { params, .. }, ParamAction::PluginStrength) => {
            params.strength = (params.strength + step * 0.05).clamp(0.0, 4.0);
        }
        (NodeKind::Plugin { params, .. }, ParamAction::PluginFrequency) => {
            params.frequency = (params.frequency + step * 0.01).clamp(0.001, 1.0);
        }
        _ => {}
    }
    let _ = editor.set_node_kind(&id, kind);
}

fn cycle_process(params: &ProcessParams) -> ProcessParams {
    match params {
        ProcessParams::Fluvial(_) => ProcessParams::Coastal(CoastalParams::default()),
        ProcessParams::Coastal(_) => ProcessParams::Wind(WindParams::default()),
        ProcessParams::Wind(_) => ProcessParams::Glacial(GlacialParams::default()),
        ProcessParams::Glacial(_) => ProcessParams::Snow(SnowParams::default()),
        ProcessParams::Snow(_) => ProcessParams::Debris(DebrisParams::default()),
        ProcessParams::Debris(_) => ProcessParams::Fluvial(FluvialParams::default()),
    }
}

fn process_iterations(params: &ProcessParams) -> u32 {
    match params {
        ProcessParams::Fluvial(p) => p.iterations,
        ProcessParams::Coastal(p) => p.iterations,
        ProcessParams::Wind(p) => p.iterations,
        ProcessParams::Glacial(p) => p.iterations,
        ProcessParams::Snow(p) => p.iterations,
        ProcessParams::Debris(p) => p.iterations,
    }
}

fn set_process_iterations(params: &mut ProcessParams, value: u32) {
    match params {
        ProcessParams::Fluvial(p) => p.iterations = value,
        ProcessParams::Coastal(p) => p.iterations = value,
        ProcessParams::Wind(p) => p.iterations = value,
        ProcessParams::Glacial(p) => p.iterations = value,
        ProcessParams::Snow(p) => p.iterations = value,
        ProcessParams::Debris(p) => p.iterations = value,
    }
}

fn process_amount(params: &ProcessParams) -> f32 {
    match params {
        ProcessParams::Fluvial(p) => p.precipitation,
        ProcessParams::Coastal(p) => p.wave_power,
        ProcessParams::Wind(p) => p.strength,
        ProcessParams::Glacial(p) => p.abrasion_rate,
        ProcessParams::Snow(p) => p.snowfall,
        ProcessParams::Debris(p) => p.entrainment,
    }
}

fn adjust_process_amount(params: &mut ProcessParams, step: f32) {
    let scale = match params {
        ProcessParams::Fluvial(_) | ProcessParams::Coastal(_) | ProcessParams::Wind(_) => 0.05,
        ProcessParams::Glacial(_) | ProcessParams::Snow(_) | ProcessParams::Debris(_) => 0.01,
    };
    match params {
        ProcessParams::Fluvial(p) => {
            p.precipitation = (p.precipitation + step * scale).clamp(0.05, 4.0)
        }
        ProcessParams::Coastal(p) => p.wave_power = (p.wave_power + step * scale).clamp(0.05, 4.0),
        ProcessParams::Wind(p) => p.strength = (p.strength + step * scale).clamp(0.01, 2.0),
        ProcessParams::Glacial(p) => {
            p.abrasion_rate = (p.abrasion_rate + step * scale).clamp(0.01, 4.0)
        }
        ProcessParams::Snow(p) => p.snowfall = (p.snowfall + step * scale).clamp(0.0, 0.5),
        ProcessParams::Debris(p) => p.entrainment = (p.entrainment + step * scale).clamp(0.0, 1.0),
    }
}

fn node_title(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Generator { .. } => "Generator",
        NodeKind::Tile { .. } => "Tile",
        NodeKind::Scalar { .. } => "Scalar",
        NodeKind::Mask { .. } => "Mask",
        NodeKind::Operation { .. } => "Operation",
        NodeKind::Erosion { .. } => "Erosion",
        NodeKind::Thermal { .. } => "Thermal",
        NodeKind::Process { .. } => "Process",
        NodeKind::Plugin { .. } => "Plugin",
        NodeKind::MaskGenerator { .. } => "Mask Gen",
        NodeKind::MaskOperation { .. } => "Mask Op",
        NodeKind::Output => "Output",
    }
}

fn node_height(node: &Node) -> f32 {
    let n = node
        .kind
        .inputs()
        .len()
        .max(node.kind.outputs().len())
        .max(1);
    primitives::node_card_height(n)
}

fn node_rect(node: &Node, canvas: Rect, pan: (f32, f32)) -> Rect {
    let w = 156.0;
    let h = node_height(node);
    // Keep every node inside the graph canvas: the bottom 24 px is the
    // reserved port-type legend strip, so a node can never cover it and a
    // node can never hang off the right edge of a narrow right column.
    let x = (canvas.x + 12.0 + node.x + pan.0)
        .min(canvas.right() - w - 8.0)
        .max(canvas.x + 2.0);
    let y = (canvas.y + 12.0 + node.y + pan.1)
        .min(canvas.bottom() - h - 2.0)
        .max(canvas.y + 2.0);
    Rect { x, y, w, h }
}

fn port_pos(
    node: &Node,
    canvas: Rect,
    pan: (f32, f32),
    is_output: bool,
    index: usize,
) -> (f32, f32) {
    let r = node_rect(node, canvas, pan);
    let y = r.y + primitives::node_port_offset(index);
    let x = if is_output { r.x + r.w } else { r.x };
    (x, y)
}

fn connection_points(
    editor: &Editor,
    canvas: Rect,
    pan: (f32, f32),
    conn: &terrane_core::graph::Connection,
) -> Option<Vec<(f32, f32)>> {
    let from = editor.graph.node(&conn.from.node)?;
    let to = editor.graph.node(&conn.to.node)?;
    let oi = from
        .kind
        .outputs()
        .iter()
        .position(|p| p.name == conn.from.port)?;
    let ii = to
        .kind
        .inputs()
        .iter()
        .position(|p| p.name == conn.to.port)?;
    let (x0, y0) = port_pos(from, canvas, pan, true, oi);
    let (x1, y1) = port_pos(to, canvas, pan, false, ii);
    let off = ((x1 - x0).abs() * 0.5).max(40.0);
    let c1 = (x0 + off, y0);
    let c2 = (x1 - off, y1);
    let mut pts = Vec::with_capacity(17);
    for i in 0..=16 {
        let t = i as f32 / 16.0;
        let u = 1.0 - t;
        let x = u * u * u * x0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * x1;
        let y = u * u * u * y0 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * y1;
        pts.push((x, y));
    }
    Some(pts)
}

fn dist_to_segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return ((px - a.0).powi(2) + (py - a.1).powi(2)).sqrt();
    }
    let t = (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0);
    let cx = a.0 + t * dx;
    let cy = a.1 + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

fn connection_hit(editor: &Editor, l: &Layout, pan: (f32, f32), x: f32, y: f32) -> Option<usize> {
    for (i, conn) in editor.graph.connections.iter().enumerate() {
        if let Some(pts) = connection_points(editor, l.graph_canvas, pan, conn) {
            for seg in pts.windows(2) {
                if dist_to_segment(x, y, seg[0], seg[1]) < 6.0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

#[derive(Clone, Debug)]
enum DragState {
    None,
    Orbit {
        last: (f32, f32),
    },
    Pan {
        last: (f32, f32),
    },
    Brush {
        last: (f32, f32),
    },
    NodeDrag {
        id: String,
        start_mouse: (f32, f32),
        start_node: (f32, f32),
    },
    Connect {
        from: Endpoint,
        from_is_output: bool,
        ty: PortType,
    },
    GraphPan {
        start_mouse: (f32, f32),
        start_pan: (f32, f32),
    },
    Slider(SliderKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModalKind {
    Open,
    Save,
    ImportObj,
    ImportStl,
    ImportGltf,
    ExportGltf,
    ExportGlb,
    ImportRiver,
    ExportMap,
    ExportMap16,
    ExportMapExr,
    ImportHeight,
    Render,
    Export,
}

#[derive(Clone, Debug)]
struct Modal {
    kind: ModalKind,
    text: String,
}

/// Suggested path text for a text-path modal. Used by both the interactive
/// fallback dialog and the `--modal` snapshot argument.
fn modal_for_kind(dk: DialogKind, current: Option<&Path>) -> Modal {
    let parent = current
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty());
    let in_dir = |name: &str| -> String {
        parent
            .map(|d| d.join(name).display().to_string())
            .unwrap_or_else(|| name.to_string())
    };
    let kind = dialog_kind_to_modal(dk);
    let text = match dk {
        DialogKind::OpenProject | DialogKind::SaveProject => current
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "project.terrane".to_string()),
        DialogKind::ImportObj => in_dir("model.obj"),
        DialogKind::ImportStl => in_dir("model.stl"),
        DialogKind::ImportGltf => in_dir("model.gltf"),
        DialogKind::ExportGltf => current
            .map(|p| p.with_extension("gltf").display().to_string())
            .unwrap_or_else(|| "scene.gltf".to_string()),
        DialogKind::ExportGlb => current
            .map(|p| p.with_extension("glb").display().to_string())
            .unwrap_or_else(|| "scene.glb".to_string()),
        DialogKind::ImportRiver => in_dir("river.json"),
        DialogKind::ImportHeight => in_dir("heightmap.png"),
        DialogKind::ExportMap => current
            .map(|p| p.with_extension("map.png").display().to_string())
            .unwrap_or_else(|| "map.png".to_string()),
        DialogKind::ExportMap16 => current
            .map(|p| p.with_extension("map16.png").display().to_string())
            .unwrap_or_else(|| "map16.png".to_string()),
        DialogKind::ExportMapExr => current
            .map(|p| p.with_extension("map.exr").display().to_string())
            .unwrap_or_else(|| "map.exr".to_string()),
        DialogKind::RenderPng => current
            .map(|p| p.with_extension("png").display().to_string())
            .unwrap_or_else(|| "render.png".to_string()),
        DialogKind::ExportObj => current
            .map(|p| p.with_extension("obj").display().to_string())
            .unwrap_or_else(|| "terrain.obj".to_string()),
    };
    Modal { kind, text }
}

/// Parse a `--modal NAME` snapshot/window argument into a dialog kind.
fn modal_dialog_kind(name: &str) -> Option<DialogKind> {
    match name.to_ascii_lowercase().as_str() {
        "open" => Some(DialogKind::OpenProject),
        "save" => Some(DialogKind::SaveProject),
        "import-obj" => Some(DialogKind::ImportObj),
        "import-stl" => Some(DialogKind::ImportStl),
        "import-gltf" => Some(DialogKind::ImportGltf),
        "export-gltf" => Some(DialogKind::ExportGltf),
        "export-glb" => Some(DialogKind::ExportGlb),
        "import-river" => Some(DialogKind::ImportRiver),
        "export-map" => Some(DialogKind::ExportMap),
        "export-map16" => Some(DialogKind::ExportMap16),
        "export-map-exr" => Some(DialogKind::ExportMapExr),
        "import-height" => Some(DialogKind::ImportHeight),
        "render" => Some(DialogKind::RenderPng),
        "export-obj" => Some(DialogKind::ExportObj),
        _ => None,
    }
}

fn dialog_kind_to_modal(dk: DialogKind) -> ModalKind {
    match dk {
        DialogKind::OpenProject => ModalKind::Open,
        DialogKind::SaveProject => ModalKind::Save,
        DialogKind::ImportObj => ModalKind::ImportObj,
        DialogKind::ImportStl => ModalKind::ImportStl,
        DialogKind::ImportGltf => ModalKind::ImportGltf,
        DialogKind::ExportGltf => ModalKind::ExportGltf,
        DialogKind::ExportGlb => ModalKind::ExportGlb,
        DialogKind::ImportRiver => ModalKind::ImportRiver,
        DialogKind::ExportMap => ModalKind::ExportMap,
        DialogKind::ExportMap16 => ModalKind::ExportMap16,
        DialogKind::ExportMapExr => ModalKind::ExportMapExr,
        DialogKind::ImportHeight => ModalKind::ImportHeight,
        DialogKind::RenderPng => ModalKind::Render,
        DialogKind::ExportObj => ModalKind::Export,
    }
}

/// Dialog title for a text-path modal (shared by the drawing and tests).
fn modal_title(kind: ModalKind) -> &'static str {
    match kind {
        ModalKind::Open => "Open project",
        ModalKind::Save => "Save project",
        ModalKind::ImportObj => "Import OBJ (path)",
        ModalKind::ImportStl => "Import STL (path)",
        ModalKind::ImportGltf => "Import glTF/GLB (path)",
        ModalKind::ExportGltf => "Export glTF (path)",
        ModalKind::ExportGlb => "Export GLB (path)",
        ModalKind::ImportRiver => "Import river path (file)",
        ModalKind::ExportMap => "Export map PNG (path)",
        ModalKind::ExportMap16 => "Export map PNG16 (path)",
        ModalKind::ExportMapExr => "Export map EXR (path)",
        ModalKind::ImportHeight => "Import heightfield (path)",
        ModalKind::Render => "Render PNG (path)",
        ModalKind::Export => "Export OBJ (path)",
    }
}

fn modal_kind_is_glb(kind: ModalKind) -> bool {
    matches!(kind, ModalKind::ExportGlb)
}

fn modal_kind_is_map16(kind: ModalKind) -> bool {
    matches!(kind, ModalKind::ExportMap16)
}

#[derive(Clone, Debug)]
enum Hit {
    None,
    Top(TopAction),
    Tool(usize),
    Slider(SliderKind),
    Add(usize),
    Delete,
    Param(usize, bool),
    GraphPort {
        node: String,
        port: String,
        is_output: bool,
        ty: PortType,
    },
    GraphNode(String),
    GraphConn(usize),
    GraphBg,
    Mask(MaskAction),
    Colour(ColourAction),
    CarveAction(CarveAction),
    CarveParam(usize, bool),
    ObjectList(String),
    ObjectsAction(ObjectsAction),
    ObjectName,
    ObjectField(editor::ObjectField),
    Prompt(PromptAction),
    MaterialList(String),
    MaterialAction(MaterialAction),
    MapAction(MapAction),
    ProtectAction(ProtectAction),
    Viewport,
}

fn hit_test(editor: &Editor, l: &Layout, pan: (f32, f32), x: f32, y: f32) -> Hit {
    let pm = panel_metrics(editor, l);
    for (action, r) in top_rects(l.w) {
        if r.contains(x, y) {
            return Hit::Top(action);
        }
    }
    if editor.show_map_panel {
        for (action, r) in map_action_rects(l, &pm) {
            if r.contains(x, y) {
                return Hit::MapAction(action);
            }
        }
    }
    if !editor.objects_panel_visible() && !editor.show_materials_panel && !editor.show_map_panel {
        for (action, r) in mask_action_rects(l, &pm) {
            if r.contains(x, y) {
                return Hit::Mask(action);
            }
        }
        for (action, r) in colour_action_rects(l, &pm) {
            if r.contains(x, y) {
                return Hit::Colour(action);
            }
        }
    }
    if l.left.contains(x, y) {
        if editor.prompt_panel_visible() {
            for (action, r) in prompt_action_rects(l) {
                if r.contains(x, y) {
                    return Hit::Prompt(action);
                }
            }
            return Hit::None;
        }
        if editor.objects_panel_visible() {
            for (name, r) in objects_list_rects(editor, l, &pm) {
                if r.contains(x, y) {
                    return Hit::ObjectList(name);
                }
            }
            for (action, r) in objects_add_action_rects(l, &pm) {
                if r.contains(x, y) {
                    return Hit::ObjectsAction(action);
                }
            }
            if object_name_rect(l, &pm).contains(x, y) {
                return Hit::ObjectName;
            }
            for (field, r) in object_field_rects(l, &pm) {
                if r.contains(x, y) {
                    return Hit::ObjectField(field);
                }
            }
            if objects_csg_target_rect(l, &pm).contains(x, y) {
                return Hit::ObjectsAction(ObjectsAction::CsgCycleTarget);
            }
            for (action, r) in objects_csg_rects(l, &pm) {
                if r.contains(x, y) {
                    return Hit::ObjectsAction(action);
                }
            }
            if objects_close_rect(l, &pm).contains(x, y) {
                return Hit::ObjectsAction(ObjectsAction::Close);
            }
            return Hit::None;
        }
        if editor.show_materials_panel {
            for (name, _, r) in material_list_rects(editor, l, &pm) {
                if r.contains(x, y) {
                    return Hit::MaterialList(name);
                }
            }
            for (action, r) in material_action_rects(l, &pm) {
                if r.contains(x, y) {
                    return Hit::MaterialAction(action);
                }
            }
            return Hit::None;
        }
        for (i, r) in tool_rects(l).iter().enumerate() {
            if r.contains(x, y) {
                return Hit::Tool(i);
            }
        }
        let (r_rad, r_str) = slider_rects(l);
        let rad_hit = Rect {
            y: r_rad.y - 10.0,
            h: 28.0,
            ..r_rad
        };
        if rad_hit.contains(x, y) {
            return Hit::Slider(SliderKind::Radius);
        }
        let str_hit = Rect {
            y: r_str.y - 10.0,
            h: 28.0,
            ..r_str
        };
        if str_hit.contains(x, y) {
            return Hit::Slider(SliderKind::Strength);
        }
        if editor.tool == Tool::Protect {
            for (action, r) in protect_action_rects(l) {
                if r.contains(x, y) {
                    return Hit::ProtectAction(action);
                }
            }
            return Hit::None;
        }
        if matches!(editor.tool, Tool::River | Tool::Road) {
            for (action, r) in carve_action_rects(l) {
                if r.contains(x, y) {
                    if action == CarveAction::ImportPath && editor.tool != Tool::River {
                        continue;
                    }
                    return Hit::CarveAction(action);
                }
            }
            for (i, row) in carve_rows(editor, l).iter().enumerate() {
                if row.minus.contains(x, y) {
                    return Hit::CarveParam(i, false);
                }
                if row.plus.contains(x, y) {
                    return Hit::CarveParam(i, true);
                }
            }
            return Hit::None;
        }
        for (i, (_, r)) in add_rects(l).iter().enumerate() {
            if r.contains(x, y) {
                return Hit::Add(i);
            }
        }
        if editor.selected_node.is_some() && delete_rect(l).contains(x, y) {
            return Hit::Delete;
        }
        for (i, row) in param_rows(editor, l).iter().enumerate() {
            if row.action.is_some() {
                if row.minus.contains(x, y) {
                    return Hit::Param(i, false);
                }
                if row.plus.contains(x, y) {
                    return Hit::Param(i, true);
                }
            }
        }
        return Hit::None;
    }
    if l.graph_canvas.contains(x, y) {
        for node in editor.graph.nodes.iter().rev() {
            let r = node_rect(node, l.graph_canvas, pan);
            for (i, port) in node.kind.outputs().iter().enumerate() {
                let (px, py) = port_pos(node, l.graph_canvas, pan, true, i);
                if (x - px).abs() <= 9.0 && (y - py).abs() <= 9.0 {
                    return Hit::GraphPort {
                        node: node.id.clone(),
                        port: port.name.clone(),
                        is_output: true,
                        ty: port.ty,
                    };
                }
            }
            for (i, port) in node.kind.inputs().iter().enumerate() {
                let (px, py) = port_pos(node, l.graph_canvas, pan, false, i);
                if (x - px).abs() <= 9.0 && (y - py).abs() <= 9.0 {
                    return Hit::GraphPort {
                        node: node.id.clone(),
                        port: port.name.clone(),
                        is_output: false,
                        ty: port.ty,
                    };
                }
            }
            if r.contains(x, y) {
                return Hit::GraphNode(node.id.clone());
            }
        }
        if let Some(idx) = connection_hit(editor, l, pan, x, y) {
            return Hit::GraphConn(idx);
        }
        return Hit::GraphBg;
    }
    if l.viewport.contains(x, y) {
        return Hit::Viewport;
    }
    Hit::None
}

fn render_options(editor: &Editor, width: u32, height: u32) -> RenderOptions {
    RenderOptions {
        width,
        height,
        mode: if editor.shaded {
            RenderMode::Shaded
        } else {
            RenderMode::Colour
        },
        azimuth: editor.camera.azimuth,
        elevation: editor.camera.elevation,
        zoom: editor.camera.zoom,
        target_x: editor.camera.target_x,
        target_z: editor.camera.target_z,
        target_height: editor.camera.target_height,
        fov_deg: 40.0,
        sun_azimuth: 295.0,
        sun_altitude: 28.0,
        exaggeration: 1.0,
        show_water: editor.view_mode == ViewMode::Terrain,
        wire_stride: None,
        exposure: 1.0,
        haze: 0.35,
        backend: terrane_render::RenderBackend::Auto,
        // LiveTerrain uses its uploaded material channels; offline renders
        // set RenderOptions::material directly.
        material: None,
        objects: objects_from_meshes(&editor.heightfield, &editor.objects).unwrap_or_default(),
        selected_object: editor.selected_object.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ui: &mut UiRenderer,
    terrain: &mut LiveTerrain,
    editor: &Editor,
    l: &Layout,
    scale: f32,
    preview_scale: f32,
    graph_pan: (f32, f32),
    pointer: Option<(f32, f32)>,
    drag: &DragState,
    modal: Option<&Modal>,
    uploaded_rev: &mut u64,
    thumb_key: &mut (u64, bool, bool, editor::MapView),
    encoder: &mut wgpu::CommandEncoder,
    target_view: &wgpu::TextureView,
    target_w: u32,
    target_h: u32,
) {
    let key = (
        editor.heightfield_rev,
        editor.show_materials_panel,
        editor.show_map_panel,
        editor.map_view,
    );
    if *thumb_key != key {
        let atlas = build_thumb_atlas(editor);
        ui.update_thumb(queue, &atlas);
        *thumb_key = key;
    }
    let material = editor.material_maps();
    if *uploaded_rev != editor.heightfield_rev {
        let _ = terrain.update(device, queue, &editor.heightfield);
        let _ = terrain.set_material(queue, material.as_ref());
        *uploaded_rev = editor.heightfield_rev;
    }
    let overlay = editor.overlay_rgb();
    let _ = terrain.set_overlay(queue, &editor.heightfield, overlay.as_deref());
    let vp = l.viewport.scaled(scale);
    let sw = ((vp.w * preview_scale).round() as u32).max(32);
    let sh = ((vp.h * preview_scale).round() as u32).max(32);
    {
        let scene_view = ui.ensure_scene(device, sw, sh);
        let opts = render_options(editor, sw, sh);
        terrain.render(
            device,
            queue,
            encoder,
            scene_view,
            sw,
            sh,
            &opts,
            &editor.heightfield,
        );
    }
    ui.begin_frame(target_w as f32, target_h as f32);
    draw_ui(ui, editor, l, scale, pointer, drag, graph_pan, modal);
    ui.render(device, queue, encoder, target_view);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Default,
    Primary,
    Danger,
    Selected,
}

/// Real Octicon used by each viewport tool.
fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Orbit => "telescope",
        Tool::Raise => "arrow-up",
        Tool::Lower => "arrow-down",
        Tool::Smooth => "iterations",
        Tool::Flatten => "horizontal-rule",
        Tool::Erode => "zap",
        Tool::PaintMask => "paintbrush",
        Tool::PaintSplat => "apps",
        Tool::River => "graph",
        Tool::Road => "milestone",
        Tool::Object => "package",
        Tool::Protect => "check",
    }
}

/// Real Octicon used by each node palette entry.
fn palette_icon(name: &str) -> &'static str {
    match name {
        "generator" => "zap",
        "operation" => "gear",
        "erosion" => "graph",
        "thermal" => "flame",
        "process" => "iterations",
        "plugin" => "plug",
        "tile" => "table",
        "output" => "arrow-right",
        "scalar" => "hash",
        "mask" => "paintbrush",
        _ => "play",
    }
}

/// Draw an S2 Button (medium radius 8px, 1px border, 12px semibold label).
#[allow(clippy::too_many_arguments)]
/// Draw a button through the Spectrum 2 Button primitive (pill radius, S2
/// states, measured label row and ellipsis with tooltip).
fn draw_button_m(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    r: Rect,
    s: f32,
    label: Option<&str>,
    icon: Option<&str>,
    kind: BtnKind,
    hovered: bool,
    enabled: bool,
) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let (pk, selected) = match kind {
        BtnKind::Primary => (primitives::ButtonKind::Primary, false),
        BtnKind::Danger => (primitives::ButtonKind::Negative, false),
        BtnKind::Selected => (primitives::ButtonKind::Secondary, true),
        BtnKind::Default => (primitives::ButtonKind::Secondary, false),
    };
    let ctl = primitives::Ctl {
        hovered,
        down: false,
        focused: false,
        enabled,
        selected,
    };
    primitives::button(ui, t, m, s, r.x, r.y, r.w, r.h, label, icon, pk, ctl);
}

/// Draw a button through the Spectrum 2 Button primitive with the default
/// density (top bar and prompt panel). Panels call `draw_button_m` with their
/// own panel metrics.
#[allow(clippy::too_many_arguments)]
fn draw_button(
    ui: &mut UiRenderer,
    t: &Theme,
    r: Rect,
    s: f32,
    label: Option<&str>,
    icon: Option<&str>,
    kind: BtnKind,
    hovered: bool,
    enabled: bool,
) {
    let m = Metrics::comfortable();
    draw_button_m(ui, t, &m, r, s, label, icon, kind, hovered, enabled);
}

fn draw_stepper(ui: &mut UiRenderer, t: &Theme, r: Rect, s: f32, icon: &str, hovered: bool) {
    draw_button(
        ui,
        t,
        r,
        s,
        None,
        Some(icon),
        BtnKind::Default,
        hovered,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
/// Full-height Material layers panel: weight thumbnails, layer list and
/// add/reorder/mute/delete/auto/paint/assign/texture/export actions.
fn draw_materials_panel(
    ui: &mut UiRenderer,
    editor: &Editor,
    l: &Layout,
    s: f32,
    pointer: Option<(f32, f32)>,
) {
    let t = Theme::for_mode(editor.theme);
    let m = panel_metrics(editor, l);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);

    let (cx, cy, cw, _ch) = primitives::sidebar_frame(
        ui,
        t,
        &m,
        s,
        l.left.x,
        l.left.y,
        l.left.w,
        l.left.h,
        "list-unordered",
        "Material layers",
        &format!("{} layers", editor.materials.len()),
    );
    if editor.materials.is_empty() {
        let _ = primitives::empty_state(
            ui,
            t,
            &m,
            s,
            cx,
            cy,
            cw,
            material_row_h(&m),
            "No material layers. Add a layer to begin.",
        );
    }
    for (name, idx, r) in material_list_rects(editor, l, &m) {
        let selected = name == editor.active_material;
        let ctl = primitives::Ctl::on();
        let ctl = if selected { ctl.selected() } else { ctl };
        let ctl = if hover(r) { ctl.hover() } else { ctl };
        let (d1, d2) = match editor.materials.get(idx) {
            Some(layer) => {
                let ctex = layer.colour_texture.as_deref().unwrap_or("flat");
                let rtex = layer.roughness_texture.as_deref().unwrap_or("flat");
                (
                    format!(
                        "rough {:.2} | colour {ctex} | roughness {rtex}{}",
                        layer.roughness,
                        if layer.muted { " | muted" } else { "" }
                    ),
                    format!(
                        "slope {:.0}..{:.0} deg | height {}..{}",
                        layer.slope_min_deg,
                        layer.slope_max_deg,
                        layer.height_min,
                        layer.height_max
                    ),
                )
            }
            None => (String::new(), String::new()),
        };
        let _ = primitives::thumb_card(
            ui,
            t,
            &m,
            s,
            r.x,
            r.y,
            r.w,
            r.h,
            Some(material_thumb_uv(idx)),
            "image",
            &name,
            &d1,
            &d2,
            ctl,
        );
    }
    for (action, r) in material_action_rects(l, &m) {
        let icon = match action {
            MaterialAction::Add => Some("plus"),
            MaterialAction::Auto => Some("sparkle-fill"),
            MaterialAction::Up => Some("arrow-up"),
            MaterialAction::Down => Some("arrow-down"),
            MaterialAction::Mute => Some("fold"),
            MaterialAction::Delete => Some("trash"),
            MaterialAction::Paint => Some("paintbrush"),
            MaterialAction::Assign => Some("check"),
            MaterialAction::ColourTex => Some("image"),
            MaterialAction::RoughTex => Some("image"),
            MaterialAction::Export => Some("download"),
            MaterialAction::Close => Some("x"),
        };
        let label = material_action_label(action, editor);
        let kind = if action == MaterialAction::Add {
            BtnKind::Primary
        } else if action == MaterialAction::Paint && editor.tool == Tool::PaintSplat {
            BtnKind::Selected
        } else {
            BtnKind::Default
        };
        let enabled = match action {
            MaterialAction::Delete
            | MaterialAction::Mute
            | MaterialAction::Up
            | MaterialAction::Down
            | MaterialAction::Paint
            | MaterialAction::Assign
            | MaterialAction::ColourTex
            | MaterialAction::RoughTex => !editor.active_material.is_empty(),
            MaterialAction::Export => !editor.materials.is_empty(),
            _ => true,
        };
        draw_button_m(ui, t, &m, r, s, Some(&label), icon, kind, hover(r), enabled);
    }
}

fn draw_map_panel(
    ui: &mut UiRenderer,
    editor: &Editor,
    l: &Layout,
    s: f32,
    pointer: Option<(f32, f32)>,
) {
    let t = Theme::for_mode(editor.theme);
    let m = panel_metrics(editor, l);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
    let p = map_panel_rect(l, &m);
    let _ = primitives::floating_frame(
        ui,
        t,
        &m,
        s,
        p.x,
        p.y,
        p.w,
        p.h,
        "image",
        "Map viewer",
        editor.map_view.label(),
    );
    let prev = map_preview_rect(l, &m);
    let pv = prev.scaled(s);
    let border = col4(t.border_default);
    let hair = m.border_hairline * s;
    let preview_r = RADIUS_LARGE * s;
    ui.rounded_rect(
        pv.x - hair,
        pv.y - hair,
        pv.w + 2.0 * hair,
        pv.h + 2.0 * hair,
        preview_r + hair,
        border,
    );
    let uv = ATLAS_MAP_SIZE / 512.0;
    ui.thumb_quad(pv.x, pv.y, pv.w, pv.h, 0.0, 0.0, uv, uv);
    ui.rounded_rect_outline(pv.x, pv.y, pv.w, pv.h, preview_r, hair, border);
    let missing = editor.map_view.needs_erosion() && editor.heightfield.maps.erosion.is_empty();
    if missing {
        let msg = "No erosion maps yet: run Erosion to fill this map.";
        let size = m.font_small * s;
        let tw = ui.text_width_px(msg, size, WEIGHT_SEMIBOLD);
        let pad = m.gap_l * s;
        let bw = (tw + 2.0 * pad).min(pv.w - 2.0 * pad);
        let bh = m.control_height_small * s;
        let bx = pv.x + (pv.w - bw) * 0.5;
        let by = pv.y + (pv.h - bh) * 0.5;
        ui.rounded_rect(bx, by, bw, bh, m.radius_pill * s, col4(t.panel_overlay));
        ui.text_in(
            bx + pad,
            by,
            bw - 2.0 * pad,
            bh,
            msg,
            size,
            WEIGHT_SEMIBOLD,
            col4(t.fg_default),
        );
    }
    for (action, r) in map_action_rects(l, &m) {
        let selected = matches!(action, MapAction::Select(v) if v == editor.map_view);
        let label = map_action_label(action, editor);
        let icon = match action {
            MapAction::ExportPng | MapAction::ExportPng16 | MapAction::ExportExr => {
                Some("download")
            }
            MapAction::ImportHeight => Some("upload"),
            MapAction::Close => Some("x"),
            _ => None,
        };
        let kind = if selected {
            BtnKind::Selected
        } else {
            BtnKind::Default
        };
        draw_button_m(ui, t, &m, r, s, Some(&label), icon, kind, hover(r), true);
    }
}

#[allow(clippy::too_many_arguments)]
/// Full-height Objects panel: object list, creation actions, editable
/// per-object transform fields, mesh/terrain CSG and close. Drawn from the
/// shared S2 primitives with metrics from the theme tokens.
fn draw_objects_panel(
    ui: &mut UiRenderer,
    editor: &Editor,
    l: &Layout,
    s: f32,
    pointer: Option<(f32, f32)>,
) {
    let t = Theme::for_mode(editor.theme);
    let m = panel_metrics(editor, l);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);

    let (cx, cy, cw, _ch) = primitives::sidebar_frame(
        ui,
        t,
        &m,
        s,
        l.left.x,
        l.left.y,
        l.left.w,
        l.left.h,
        "package",
        "Objects",
        &format!("{} total", editor.objects.len()),
    );

    // Object list: single-line ListItem rows or an EmptyState well.
    if editor.objects.is_empty() {
        let _ = primitives::empty_state(
            ui,
            t,
            &m,
            s,
            cx,
            cy,
            cw,
            m.control_height,
            "No objects yet. Add a box or import a mesh.",
        );
    }
    for (name, r) in objects_list_rects(editor, l, &m) {
        let selected = editor.selected_object.as_deref() == Some(name.as_str());
        let label = match editor.objects.iter().find(|o| o.name == name) {
            Some(o) => format!(
                "{}  |  {}  |  {:.2}, {:.2}",
                o.name,
                o.kind.as_str(),
                o.position[0],
                o.position[1]
            ),
            None => name,
        };
        let _ = primitives::list_item(ui, t, &m, s, r.x, r.y, r.w, r.h, &label, selected, hover(r));
    }

    // Creation and management actions.
    for (action, r) in objects_add_action_rects(l, &m) {
        let icon = match action {
            ObjectsAction::AddBox => Some("package"),
            ObjectsAction::AddCylinder => Some("database"),
            ObjectsAction::AddCone => Some("triangle-up"),
            ObjectsAction::ImportObj => Some("upload"),
            ObjectsAction::ImportStl => Some("upload"),
            ObjectsAction::ImportGltf => Some("upload"),
            ObjectsAction::ExportGltf => Some("download"),
            ObjectsAction::ExportGlb => Some("download"),
            ObjectsAction::Duplicate => Some("copy"),
            ObjectsAction::Rename => Some("pencil"),
            ObjectsAction::Remove => Some("trash"),
            ObjectsAction::Place => Some("screen-full"),
            ObjectsAction::ToggleSnap => Some("sync"),
            _ => None,
        };
        let kind = if action == ObjectsAction::Place && editor.tool == Tool::Object {
            BtnKind::Selected
        } else {
            BtnKind::Default
        };
        let enabled = match action {
            ObjectsAction::Duplicate
            | ObjectsAction::Rename
            | ObjectsAction::Remove
            | ObjectsAction::ToggleSnap
            | ObjectsAction::Place => editor.selected_object.is_some(),
            _ => true,
        };
        let label = objects_action_label(action, editor);
        draw_button_m(ui, t, &m, r, s, Some(&label), icon, kind, hover(r), enabled);
    }

    // Name field and transform fields.
    let selected_obj = editor
        .selected_object
        .as_ref()
        .and_then(|n| editor.objects.iter().find(|o| &o.name == n));
    let name_row = objects_fields_title_y(l, &m);
    let _ = primitives::field_label(ui, t, &m, s, cx, name_row, cw, "Name");
    let name_r = object_name_rect(l, &m);
    let name_editing = editor.object_name_edit.is_some();
    let name_text = match (&editor.object_name_edit, selected_obj) {
        (Some(txt), _) => format!("{txt}_"),
        (None, Some(o)) => o.name.clone(),
        (None, None) => "Select an object".to_string(),
    };
    let name_ctl = if name_editing {
        primitives::Ctl::on().focus()
    } else if hover(name_r) && selected_obj.is_some() {
        primitives::Ctl::on().hover()
    } else if selected_obj.is_some() {
        primitives::Ctl::on()
    } else {
        primitives::Ctl::off()
    };
    let _ = primitives::text_field(
        ui, t, &m, s, name_r.x, name_r.y, name_r.w, name_r.h, &name_text, name_ctl, false,
    );

    // Transform numbers.
    let _ = primitives::section(
        ui,
        t,
        &m,
        s,
        cx,
        objects_transform_title_y(l, &m),
        cw,
        "Transform",
        "",
    );
    if let Some(o) = selected_obj {
        for (field, r) in object_field_rects(l, &m) {
            let editing = editor
                .object_field_edit
                .as_ref()
                .map(|(f, _, _)| *f == field)
                .unwrap_or(false);
            let _ = primitives::field_label(
                ui,
                t,
                &m,
                s,
                r.x,
                r.y - line_row(&m) - m.gap_xs,
                r.w,
                field.label(),
            );
            let text = match &editor.object_field_edit {
                Some((f, txt, _)) if *f == field => format!("{txt}_"),
                _ => field.format(field.value(o)),
            };
            let ctl = if editing {
                primitives::Ctl::on().focus()
            } else if hover(r) {
                primitives::Ctl::on().hover()
            } else {
                primitives::Ctl::on()
            };
            let _ = primitives::text_field(ui, t, &m, s, r.x, r.y, r.w, r.h, &text, ctl, false);
        }
    } else {
        let r = primitives::field_label(
            ui,
            t,
            &m,
            s,
            cx,
            objects_fields_y(l, &m),
            cw,
            "Select an object to edit its transform.",
        );
        let _ = r;
    }

    // CSG section.
    let csg_y = primitives::section(
        ui,
        t,
        &m,
        s,
        cx,
        objects_csg_title_y(l, &m),
        cw,
        "CSG",
        "A = selected, B = target",
    );
    let _ = csg_y;
    let target_rect = objects_csg_target_rect(l, &m);
    let target_label = objects_action_label(ObjectsAction::CsgCycleTarget, editor);
    let has_target = effective_csg_target(editor).is_some();
    draw_button_m(
        ui,
        t,
        &m,
        target_rect,
        s,
        Some(&target_label),
        Some("arrow-switch"),
        if has_target {
            BtnKind::Selected
        } else {
            BtnKind::Default
        },
        hover(target_rect),
        editor.selected_object.is_some(),
    );
    for (action, r) in objects_csg_rects(l, &m) {
        draw_button_m(
            ui,
            t,
            &m,
            r,
            s,
            Some(&objects_action_label(action, editor)),
            None,
            BtnKind::Default,
            hover(r),
            editor.selected_object.is_some(),
        );
    }

    let close = objects_close_rect(l, &m);
    draw_button_m(
        ui,
        t,
        &m,
        close,
        s,
        Some("Close objects"),
        Some("x"),
        BtnKind::Default,
        hover(close),
        true,
    );

    // Status line.
    primitives::status_item(
        ui,
        t,
        &m,
        s,
        cx,
        objects_status_y(l, &m),
        cw,
        panel_status_h(&m),
        &editor.status,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_ui(
    ui: &mut UiRenderer,
    editor: &Editor,
    l: &Layout,
    s: f32,
    pointer: Option<(f32, f32)>,
    drag: &DragState,
    graph_pan: (f32, f32),
    modal: Option<&Modal>,
) {
    let t = Theme::for_mode(editor.theme);
    let fg = col4(t.fg_default);
    let muted = col4(t.fg_muted);
    let accent = col4(t.fg_accent);
    let on_emphasis = col4(t.fg_on_emphasis);
    let border = col4(t.border_default);
    let bg_default = col4(t.bg_default);
    let bg_muted = col4(t.bg_muted);
    let bg_inset = col4(t.bg_inset);
    let bg_accent_muted = col4(t.bg_accent_muted);
    let bg_neutral_muted = col4(t.bg_neutral_muted);
    let success = col4(t.fg_success);
    let attention = col4(t.fg_attention);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
    ui.set_clear(bg_default);

    // Viewport image (terrain keeps its data colours in both themes).
    let vp = l.viewport.scaled(s);
    ui.image(vp.x, vp.y, vp.w, vp.h);
    ui.rect_outline(vp.x, vp.y, vp.w, vp.h, BORDER_THIN * s, border);

    // Viewport hints and brush cursor.
    let hint = if vp.w >= 560.0 * s {
        "Right-drag orbit  Wheel zoom  Shift+drag pan  1-0 tools  V view  Ctrl+Shift+T theme"
    } else {
        "Drag orbit  Wheel zoom  Shift+drag pan"
    };
    let hint_size = FONT_SMALL * s;
    let hint_w = ui.text_width_px(hint, hint_size, WEIGHT_REGULAR);
    let hx = vp.x + 8.0 * s;
    let hy = vp.y + vp.h - 28.0 * s;
    ui.rounded_rect(
        hx,
        hy,
        (hint_w + 16.0 * s).min(vp.w - 16.0 * s),
        22.0 * s,
        RADIUS_SMALL * s,
        col4(t.hint_backdrop),
    );
    ui.text_px_clipped(
        hx + 8.0 * s,
        hy + 3.0 * s,
        vp.w - 32.0 * s,
        hint,
        hint_size,
        WEIGHT_REGULAR,
        muted,
    );
    if let Some((px, py)) = pointer {
        if l.viewport.contains(px, py) && editor.tool != Tool::Orbit {
            let brush_tool = !matches!(editor.tool, Tool::River | Tool::Road | Tool::Object);
            if brush_tool {
                let r = editor.brush_radius * l.viewport.w * 0.55;
                ui.circle_outline(px * s, py * s, r * s, 1.5 * s, accent, 28);
            }
            ui.rect(px * s - 3.0 * s, py * s - 0.5 * s, 6.0 * s, 1.0 * s, fg);
            ui.rect(px * s - 0.5 * s, py * s - 3.0 * s, 1.0 * s, 6.0 * s, fg);
        }
    }
    // Draft river/road polylines drawn over the viewport.
    if matches!(editor.tool, Tool::River | Tool::Road) {
        let (draft, rgb) = if editor.tool == Tool::River {
            (&editor.river_points, [0.2, 0.55, 0.92, 1.0])
        } else {
            (&editor.road_points, [0.92, 0.68, 0.2, 1.0])
        };
        let mut pts: Vec<(f32, f32)> = draft
            .iter()
            .map(|p| {
                (
                    (l.viewport.x + p[0] * l.viewport.w) * s,
                    (l.viewport.y + p[1] * l.viewport.h) * s,
                )
            })
            .collect();
        if let Some((px, py)) = pointer {
            if l.viewport.contains(px, py) {
                pts.push((px * s, py * s));
            }
        }
        for seg in pts.windows(2) {
            ui.line(seg[0].0, seg[0].1, seg[1].0, seg[1].1, 2.0 * s, rgb);
        }
        for (x, y) in &pts {
            ui.disc(*x, *y, 3.0 * s, rgb);
        }
    }

    // Floating mask and colour panels step aside while the Objects panel
    // is open so objects, selection outline and gizmo stay visible.
    if editor.show_map_panel {
        draw_map_panel(ui, editor, l, s, pointer);
    }
    if !editor.objects_panel_visible() && !editor.show_materials_panel && !editor.show_map_panel {
        let pm = panel_metrics(editor, l);
        // S2 floating panel: Masks / Splats.
        let mp = mask_panel_rect(l, &pm);
        let _ = primitives::floating_frame(
            ui,
            t,
            &pm,
            s,
            mp.x,
            mp.y,
            mp.w,
            mp.h,
            "paintbrush",
            "Masks and splats",
            "",
        );
        for (action, r) in mask_action_rects(l, &pm) {
            let active = matches!(
                action,
                MaskAction::CycleView | MaskAction::CycleMask | MaskAction::CycleMaterial
            );
            let label = mask_action_label(action, editor);
            draw_button_m(
                ui,
                t,
                &pm,
                r,
                s,
                Some(&label),
                None,
                if active {
                    BtnKind::Selected
                } else {
                    BtnKind::Default
                },
                hover(r),
                true,
            );
        }

        // S2 floating panel: Colour / Texture.
        let cp = colour_panel_rect(l, &pm);
        let colour_note = format!(
            "rough {:.2} | {} layers",
            editor.albedo.roughness.base,
            editor.albedo.layers.len()
        );
        let _ = primitives::floating_frame(
            ui,
            t,
            &pm,
            s,
            cp.x,
            cp.y,
            cp.w,
            cp.h,
            "image",
            "Colour and texture",
            &colour_note,
        );
        for (action, r) in colour_action_rects(l, &pm) {
            let active = matches!(
                action,
                ColourAction::CycleLayer | ColourAction::CycleBlend | ColourAction::CycleTexture
            );
            let label = colour_action_label(action, editor);
            draw_button_m(
                ui,
                t,
                &pm,
                r,
                s,
                Some(&label),
                None,
                if active {
                    BtnKind::Selected
                } else {
                    BtnKind::Default
                },
                hover(r),
                true,
            );
        }
    }

    // Top bar.
    let top = l.top.scaled(s);
    ui.rect(top.x, top.y, top.w, top.h, bg_muted);
    ui.rect(top.x, top.bottom() - s, top.w, s, border);
    ui.rounded_rect(
        12.0 * s,
        11.0 * s,
        26.0 * s,
        26.0 * s,
        RADIUS_MEDIUM * s,
        col4(t.bg_accent_emphasis),
    );
    ui.icon_centered("telescope", 25.0 * s, 24.0 * s, 16.0 * s, on_emphasis);
    ui.text_px(
        46.0 * s,
        6.0 * s,
        "Terrane",
        FONT_TITLE_SMALL * s,
        WEIGHT_SEMIBOLD,
        fg,
    );
    ui.text_px(
        46.0 * s,
        28.0 * s,
        &format!("v{APP_VERSION}"),
        FONT_SMALL * s,
        WEIGHT_REGULAR,
        muted,
    );
    let m = Metrics::new(editor.density);
    for (action, r) in top_rects(l.w) {
        let active = (matches!(action, TopAction::Mode) && editor.shaded)
            || (matches!(action, TopAction::Prompt) && editor.prompt_panel_visible())
            || (matches!(action, TopAction::Materials) && editor.show_materials_panel)
            || (matches!(action, TopAction::MapPanel) && editor.show_map_panel);
        let kind = if active {
            BtnKind::Selected
        } else {
            BtnKind::Default
        };
        let icon = top_icon(action, editor);
        let icon_only = top_icon_only(action, l.w);
        let label = if icon_only {
            None
        } else {
            Some(top_label(action, editor))
        };
        draw_button(ui, t, r, s, label, Some(icon), kind, hover(r), true);
        if icon_only && hover(r) {
            primitives::tooltip(
                ui,
                t,
                &m,
                s,
                r.x + r.w * 0.5,
                r.y + r.h + 6.0,
                top_label(action, editor),
            );
        }
    }
    // Project block (mockup): file name over grid, version and history.
    let file_name = editor
        .file_path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("untitled.terrane");
    let info_x = l.w - 250.0;
    let project_detail = format!(
        "{}x{}  v{}  undo {}  redo {}",
        editor.heightfield.width,
        editor.heightfield.height,
        APP_VERSION,
        editor.undo_depth(),
        editor.redo_depth()
    );
    primitives::project_block(
        ui,
        t,
        &m,
        s,
        info_x + 8.0,
        5.0,
        234.0,
        l.top.h - 10.0,
        file_name,
        &project_detail,
    );

    // Left panel. The Objects and Material layers panels take the full left
    // column when open.
    if editor.objects_panel_visible() {
        draw_objects_panel(ui, editor, l, s, pointer);
    } else if editor.show_materials_panel {
        draw_materials_panel(ui, editor, l, s, pointer);
    } else {
        let left = l.left.scaled(s);
        ui.rect(left.x, left.y, left.w, left.h, bg_default);
        ui.rect(left.right() - s, left.y, s, left.h, border);
        ui.text_px(
            12.0 * s,
            (l.left.y + 10.0) * s,
            "Tools",
            FONT_SMALL * s,
            WEIGHT_SEMIBOLD,
            muted,
        );
        for (i, r) in tool_rects(l).iter().enumerate() {
            let tool = Tool::ALL[i];
            let rr = r.scaled(s);
            let active = editor.tool == tool;
            let hov = hover(*r);
            let (bg, outline, icon_c, label_c) = if active {
                (bg_accent_muted, col4(t.border_accent_muted), accent, accent)
            } else if hov {
                (bg_neutral_muted, [0.0; 4], fg, fg)
            } else {
                ([0.0; 4], [0.0; 4], muted, fg)
            };
            if bg[3] > 0.0 {
                ui.rounded_rect(rr.x, rr.y, rr.w, rr.h, RADIUS_SMALL * s, bg);
                if outline[3] > 0.0 {
                    ui.rounded_rect_outline(
                        rr.x,
                        rr.y,
                        rr.w,
                        rr.h,
                        RADIUS_SMALL * s,
                        BORDER_THIN * s,
                        outline,
                    );
                }
            }
            ui.icon(
                tool_icon(tool),
                (r.x + 8.0) * s,
                (r.y + 1.0) * s,
                16.0 * s,
                icon_c,
            );
            ui.text_left_in(
                (r.x + 30.0) * s,
                (r.y - 0.5) * s,
                r.h + 1.0 * s,
                tool.label(),
                FONT_BODY * s,
                if active {
                    WEIGHT_SEMIBOLD
                } else {
                    WEIGHT_REGULAR
                },
                label_c,
            );
            ui.text_right_in(
                (r.right() - 6.0) * s,
                r.y,
                r.h,
                tool.shortcut(),
                FONT_SMALL * s,
                WEIGHT_REGULAR,
                muted,
            );
        }
        // Sliders.
        let (r_rad, r_str) = slider_rects(l);
        draw_slider(ui, t, l, s, "Radius", editor.brush_radius, 0.02, 0.5, r_rad);
        draw_slider(
            ui,
            t,
            l,
            s,
            "Strength",
            editor.brush_strength,
            0.01,
            1.0,
            r_str,
        );
        let section_y = l.left.y + 326.0;
        if editor.tool == Tool::Protect {
            ui.icon("check", 12.0 * s, (section_y + 4.0) * s, 14.0 * s, muted);
            ui.text_px(
                30.0 * s,
                (section_y + 2.0) * s,
                "Protect tool  paint mask 'protect'",
                FONT_SMALL * s,
                WEIGHT_SEMIBOLD,
                muted,
            );
            let labels = ["Add flat pad here", "Remove last pad", "Build protect mask"];
            let icons = ["plus", "trash", "check"];
            for (i, (_, r)) in protect_action_rects(l).iter().enumerate() {
                draw_button(
                    ui,
                    t,
                    *r,
                    s,
                    Some(labels[i]),
                    Some(icons[i]),
                    if i == 0 {
                        BtnKind::Primary
                    } else {
                        BtnKind::Default
                    },
                    hover(*r),
                    true,
                );
            }
        } else if editor.prompt_panel_visible() {
            draw_prompt_panel(ui, editor, l, s, pointer);
        } else if matches!(editor.tool, Tool::River | Tool::Road) {
            let label = if editor.tool == Tool::River {
                format!("River tool  {} points", editor.river_points.len())
            } else {
                format!("Road tool  {} points", editor.road_points.len())
            };
            let icon = if editor.tool == Tool::River {
                "graph"
            } else {
                "milestone"
            };
            ui.icon(icon, 12.0 * s, (section_y + 4.0) * s, 14.0 * s, muted);
            ui.text_px(
                30.0 * s,
                (section_y + 2.0) * s,
                &label,
                FONT_SMALL * s,
                WEIGHT_SEMIBOLD,
                muted,
            );
            for (action, r) in carve_action_rects(l) {
                if action == CarveAction::ImportPath && editor.tool != Tool::River {
                    continue;
                }
                let (kind, icon) = match action {
                    CarveAction::Finish => (BtnKind::Primary, "check"),
                    CarveAction::UndoPoint => (BtnKind::Default, "undo"),
                    CarveAction::Cancel => (BtnKind::Danger, "x"),
                    CarveAction::ImportPath => (BtnKind::Default, "upload"),
                };
                let label = carve_action_label(action);
                draw_button(ui, t, r, s, Some(label), Some(icon), kind, hover(r), true);
            }
            for row in carve_rows(editor, l) {
                ui.text_left_clipped_in(
                    12.0 * s,
                    (row.minus.y - 3.0) * s,
                    (l.left.w - 160.0) * s,
                    22.0 * s,
                    row.label,
                    FONT_SMALL * s,
                    WEIGHT_REGULAR,
                    muted,
                );
                ui.text_right_in(
                    (row.minus.x - 6.0) * s,
                    (row.minus.y - 3.0) * s,
                    22.0 * s,
                    &row.value,
                    FONT_SMALL * s,
                    WEIGHT_SEMIBOLD,
                    fg,
                );
                draw_stepper(ui, t, row.minus, s, "dash", hover(row.minus));
                draw_stepper(ui, t, row.plus, s, "plus", hover(row.plus));
            }
        } else {
            ui.icon("workflow", 12.0 * s, (section_y + 4.0) * s, 14.0 * s, muted);
            ui.text_px(
                30.0 * s,
                (section_y + 2.0) * s,
                "Node graph",
                FONT_SMALL * s,
                WEIGHT_SEMIBOLD,
                muted,
            );
            for (name, r) in add_rects(l) {
                let rr = r.scaled(s);
                let evaluate = name == "evaluate";
                let hov = hover(r);
                let (bg, outline, fg_c, ic_c) = if evaluate {
                    (
                        col4(t.btn_primary_bg),
                        col4(t.btn_primary_bg),
                        on_emphasis,
                        on_emphasis,
                    )
                } else if hov {
                    (
                        col4(t.btn_default_hover),
                        col4(t.btn_default_border),
                        fg,
                        fg,
                    )
                } else {
                    (
                        col4(t.btn_default_bg),
                        col4(t.btn_default_border),
                        fg,
                        muted,
                    )
                };
                ui.rounded_rect(rr.x, rr.y, rr.w, rr.h, RADIUS_MEDIUM * s, bg);
                if outline[3] > 0.0 {
                    ui.rounded_rect_outline(
                        rr.x,
                        rr.y,
                        rr.w,
                        rr.h,
                        RADIUS_MEDIUM * s,
                        BORDER_THIN * s,
                        outline,
                    );
                }
                let label = match name {
                    "generator" => "Generator",
                    "operation" => "Operation",
                    "erosion" => "Erosion",
                    "thermal" => "Thermal",
                    "process" => "Process",
                    "plugin" => "Plugin",
                    "tile" => "Tile",
                    "output" => "Output",
                    "scalar" => "Scalar",
                    "mask" => "Mask",
                    _ => "Evaluate",
                };
                ui.icon(
                    palette_icon(name),
                    (r.x + 8.0) * s,
                    (r.y + 5.0) * s,
                    14.0 * s,
                    ic_c,
                );
                ui.text_left_clipped_in(
                    (r.x + 28.0) * s,
                    r.y,
                    (r.w - 32.0) * s,
                    r.h,
                    label,
                    FONT_SMALL * s,
                    if evaluate {
                        WEIGHT_SEMIBOLD
                    } else {
                        WEIGHT_REGULAR
                    },
                    fg_c,
                );
            }
            let sel_y = selected_y(l);
            ui.text_px(
                12.0 * s,
                (sel_y - 20.0) * s,
                "Selected node",
                FONT_SMALL * s,
                WEIGHT_SEMIBOLD,
                muted,
            );
            if editor.selected_node.is_some() {
                draw_button(
                    ui,
                    t,
                    delete_rect(l),
                    s,
                    Some("Delete"),
                    Some("trash"),
                    BtnKind::Danger,
                    hover(delete_rect(l)),
                    true,
                );
            }
            if let Some(id) = &editor.selected_node {
                if let Some(node) = editor.graph.node(id) {
                    let title = format!("{id}  {}", node_title(&node.kind));
                    ui.text_px_clipped(
                        12.0 * s,
                        sel_y * s,
                        (l.left.w - 24.0) * s,
                        &title,
                        FONT_BODY * s,
                        WEIGHT_SEMIBOLD,
                        fg,
                    );
                    let rows = param_rows(editor, l);
                    for row in &rows {
                        ui.text_left_clipped_in(
                            12.0 * s,
                            (row.minus.y - 3.0) * s,
                            (l.left.w - 160.0) * s,
                            22.0 * s,
                            &row.label,
                            FONT_SMALL * s,
                            WEIGHT_REGULAR,
                            muted,
                        );
                        ui.text_right_in(
                            (row.minus.x - 6.0) * s,
                            (row.minus.y - 3.0) * s,
                            22.0 * s,
                            &row.value,
                            FONT_SMALL * s,
                            WEIGHT_SEMIBOLD,
                            fg,
                        );
                        if row.action.is_some() {
                            draw_stepper(ui, t, row.minus, s, "dash", hover(row.minus));
                            draw_stepper(ui, t, row.plus, s, "plus", hover(row.plus));
                        }
                    }
                }
            } else {
                ui.text_px(
                    12.0 * s,
                    (sel_y + 6.0) * s,
                    "Click a node to edit it.",
                    FONT_SMALL * s,
                    WEIGHT_REGULAR,
                    muted,
                );
            }
        }
        // Status line.
        ui.disc(
            14.0 * s,
            (l.left.bottom() - 16.0) * s,
            3.0 * s,
            if editor.dirty { attention } else { success },
        );
        ui.text_left_clipped_in(
            22.0 * s,
            (l.left.bottom() - 26.0) * s,
            (l.left.w - 34.0) * s,
            20.0 * s,
            &editor.status,
            FONT_SMALL * s,
            WEIGHT_REGULAR,
            muted,
        );
    }

    // Right panel: node graph with an S2 PanelHeader primitive.
    let right = l.right.scaled(s);
    ui.rect(right.x, right.y, right.w, right.h, bg_inset);
    ui.rect(right.x, right.y, right.w, 28.0 * s, bg_muted);
    ui.rect(right.x, right.y + 28.0 * s - s, right.w, s, border);
    let counts = format!(
        "{} nodes  {} links",
        editor.graph.nodes.len(),
        editor.graph.connections.len()
    );
    primitives::panel_header(
        ui,
        t,
        &m,
        s,
        l.right.x + 10.0,
        l.right.y + 2.0,
        l.right.w - 22.0,
        24.0,
        Some("workflow"),
        "Node graph",
        &counts,
    );
    let canvas = l.graph_canvas;
    // Subtle grid dots.
    let mut gx = canvas.x + 20.0;
    while gx < canvas.right() {
        let mut gy = canvas.y + 20.0;
        while gy < canvas.bottom() {
            ui.rect(gx * s, gy * s, 2.0 * s, 2.0 * s, col4(t.bg_neutral_muted));
            gy += 40.0;
        }
        gx += 40.0;
    }
    // Connections.
    for conn in &editor.graph.connections {
        if let Some(pts) = connection_points(editor, canvas, graph_pan, conn) {
            let ty = editor
                .graph
                .node(&conn.from.node)
                .and_then(|n| {
                    n.kind
                        .outputs()
                        .into_iter()
                        .find(|p| p.name == conn.from.port)
                })
                .map(|p| p.ty)
                .unwrap_or(PortType::Heightfield);
            let c = col(editor::port_colour(ty));
            for seg in pts.windows(2) {
                ui.line(
                    seg[0].0 * s,
                    seg[0].1 * s,
                    seg[1].0 * s,
                    seg[1].1 * s,
                    2.0 * s,
                    c,
                );
            }
        }
    }
    // Connection being dragged.
    if let DragState::Connect {
        from,
        from_is_output,
        ty,
    } = drag
    {
        if let (Some(node), Some((px, py))) = (editor.graph.node(&from.node), pointer) {
            let idx = if *from_is_output {
                node.kind.outputs().iter().position(|p| p.name == from.port)
            } else {
                node.kind.inputs().iter().position(|p| p.name == from.port)
            };
            if let Some(i) = idx {
                let (sx, sy) = port_pos(node, canvas, graph_pan, *from_is_output, i);
                ui.line(
                    sx * s,
                    sy * s,
                    px * s,
                    py * s,
                    2.0 * s,
                    col(editor::port_colour(*ty)),
                );
            }
        }
    }
    // Nodes: rebuilt on the S2 NodeCard primitive. The title row, port rows
    // and identifier slot are reserved and measured, so a title can never be
    // printed over a port label and a clipped label never pushes the layout.
    for node in &editor.graph.nodes {
        let r = node_rect(node, canvas, graph_pan);
        if r.bottom() < canvas.y || r.y > canvas.bottom() {
            continue;
        }
        let selected = editor.selected_node.as_deref() == Some(node.id.as_str());
        let ins = node.kind.inputs();
        let outs = node.kind.outputs();
        let inputs: Vec<&str> = ins.iter().map(|p| p.name.as_str()).collect();
        let outputs: Vec<&str> = outs.iter().map(|p| p.name.as_str()).collect();
        let ctl = primitives::Ctl {
            hovered: false,
            down: false,
            focused: false,
            enabled: true,
            selected,
        };
        primitives::node_card(
            ui,
            t,
            &m,
            s,
            r.x,
            r.y,
            r.w,
            r.h,
            node_title(&node.kind),
            &node.id,
            &inputs,
            &outputs,
            ctl,
        );
        for i in 0..node.kind.inputs().len() {
            let port = &node.kind.inputs()[i];
            let (px, py) = port_pos(node, canvas, graph_pan, false, i);
            let c = col(editor::port_colour(port.ty));
            ui.disc(px * s, py * s, 5.0 * s, bg_default);
            ui.disc(px * s, py * s, 3.5 * s, c);
        }
        for i in 0..node.kind.outputs().len() {
            let port = &node.kind.outputs()[i];
            let (px, py) = port_pos(node, canvas, graph_pan, true, i);
            let c = col(editor::port_colour(port.ty));
            ui.disc(px * s, py * s, 5.0 * s, bg_default);
            ui.disc(px * s, py * s, 3.5 * s, c);
        }
    }
    // Port type legend at bottom of graph canvas.
    let legend_items = [
        ("heightfield", PortType::Heightfield),
        ("scalar", PortType::Scalar),
        ("mask", PortType::Mask),
        ("mask field", PortType::MaskField),
    ];
    let mut lx = (canvas.x + 10.0) * s;
    let ly = (canvas.bottom() + 3.0) * s;
    let legend_size = FONT_SMALL * s;
    for (label, ty) in legend_items {
        ui.disc(
            lx + 4.0 * s,
            ly + 8.0 * s,
            4.0 * s,
            col(editor::port_colour(ty)),
        );
        let tw = ui.text_left_in(
            lx + 12.0 * s,
            ly,
            16.0 * s,
            label,
            legend_size,
            WEIGHT_REGULAR,
            muted,
        );
        lx += 12.0 * s + tw + 14.0 * s;
    }

    // Modal dialog: shared path_dialog primitive (DialogFrame + TextField).
    if let Some(mdl) = modal {
        let dm = Metrics::comfortable();
        let _ = primitives::path_dialog(ui, t, &dm, s, l.w, l.h, modal_title(mdl.kind), &mdl.text);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_prompt_panel(
    ui: &mut UiRenderer,
    editor: &Editor,
    l: &Layout,
    s: f32,
    pointer: Option<(f32, f32)>,
) {
    let t = Theme::for_mode(editor.theme);
    let fg = col4(t.fg_default);
    let muted = col4(t.fg_muted);
    let accent = col4(t.fg_accent);
    let border = col4(t.border_default);
    let bg_inset = col4(t.bg_inset);
    let attention = col4(t.fg_attention);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
    let top = l.left.y + 326.0;
    let x = l.left.x + 12.0;
    let w = l.left.w - 24.0;

    ui.icon("light-bulb", x * s, (top + 4.0) * s, 14.0 * s, muted);
    ui.text_left_in(
        (x + 20.0) * s,
        (top + 1.0) * s,
        20.0 * s,
        "Prompt to heightmap",
        FONT_SMALL * s,
        WEIGHT_SEMIBOLD,
        muted,
    );

    // Description field.
    let text_box = Rect {
        x,
        y: top + PROMPT_TEXT_Y,
        w,
        h: PROMPT_TEXT_H,
    };
    let tbr = text_box.scaled(s);
    ui.rounded_rect(tbr.x, tbr.y, tbr.w, tbr.h, RADIUS_MEDIUM * s, bg_inset);
    ui.rounded_rect_outline(
        tbr.x,
        tbr.y,
        tbr.w,
        tbr.h,
        RADIUS_MEDIUM * s,
        BORDER_THIN * s,
        border,
    );
    let text_chars = ((w - 16.0) / font::text_width_px("n", FONT_SMALL, WEIGHT_REGULAR).max(1.0))
        .floor()
        .max(8.0) as usize;
    let shown = if editor.prompt_text.is_empty() {
        "Type a description..._".to_string()
    } else {
        format!("{}_", editor.prompt_text)
    };
    let text_colour = if editor.prompt_text.is_empty() {
        muted
    } else {
        fg
    };
    for (i, line) in wrap_prompt_text(&shown, text_chars)
        .into_iter()
        .take(3)
        .enumerate()
    {
        ui.text_px_clipped(
            (text_box.x + 8.0) * s,
            (text_box.y + 6.0 + i as f32 * 13.0) * s,
            (w - 16.0) * s,
            &line,
            FONT_SMALL * s,
            WEIGHT_REGULAR,
            text_colour,
        );
    }

    // Seed row with Octicon +/- steppers.
    ui.text_left_in(
        x * s,
        (top + PROMPT_SEED_Y - 2.0) * s,
        20.0 * s,
        &format!("Seed  {}", editor.prompt_seed),
        FONT_SMALL * s,
        WEIGHT_REGULAR,
        muted,
    );
    ui.text_right_in(
        (l.left.x + l.left.w - 76.0) * s,
        (top + PROMPT_SEED_Y - 2.0) * s,
        20.0 * s,
        "Edit",
        FONT_SMALL * s,
        WEIGHT_REGULAR,
        muted,
    );
    for (action, r) in prompt_action_rects(l) {
        if matches!(action, PromptAction::SeedMinus | PromptAction::SeedPlus) {
            let icon = if action == PromptAction::SeedMinus {
                "dash"
            } else {
                "plus"
            };
            draw_stepper(ui, t, r, s, icon, hover(r));
        }
    }
    ui.text_px_clipped(
        x * s,
        (top + PROMPT_HINT_Y - 2.0) * s,
        w * s,
        "Type to edit text. Enter: propose or accept.",
        FONT_SMALL * s,
        WEIGHT_REGULAR,
        muted,
    );

    // Action buttons.
    let has_plan = editor.prompt_plan.is_some();
    let has_text = !editor.prompt_text.trim().is_empty();
    for (action, r) in prompt_action_rects(l) {
        if matches!(action, PromptAction::SeedMinus | PromptAction::SeedPlus) {
            continue;
        }
        let enabled = match action {
            PromptAction::Propose => has_text,
            PromptAction::Accept => has_plan,
            PromptAction::Edit => has_text,
            PromptAction::Reject => has_plan,
            _ => true,
        };
        let (kind, icon) = match action {
            PromptAction::Propose => (BtnKind::Primary, "play"),
            PromptAction::Accept => (BtnKind::Primary, "check"),
            PromptAction::Edit => (BtnKind::Default, "pencil"),
            PromptAction::Reject => (BtnKind::Danger, "x"),
            _ => (BtnKind::Default, "dot"),
        };
        let label = prompt_action_label(action);
        draw_button(
            ui,
            t,
            r,
            s,
            Some(label),
            Some(icon),
            kind,
            hover(r),
            enabled,
        );
    }

    // Proposal details: disclosure, parameters, graph summary and steps.
    let detail_x = x;
    let bottom = l.left.bottom() - 28.0;
    let max_chars = ((w / font::text_width_px("n", FONT_SMALL, WEIGHT_REGULAR).max(1.0)).floor()
        as usize)
        .max(8);
    let line_h = 14.5;
    let mut y = top + PROMPT_DETAILS_Y;
    let put = |ui: &mut UiRenderer, text: &str, colour: [f32; 4], y: &mut f32| {
        for line in wrap_prompt_text(text, max_chars) {
            if *y + line_h > bottom {
                break;
            }
            ui.text_px_clipped(
                detail_x * s,
                *y * s,
                w * s,
                &line,
                FONT_SMALL * s,
                WEIGHT_REGULAR,
                colour,
            );
            *y += line_h;
        }
    };
    if let Some(plan) = &editor.prompt_plan {
        let source = if plan.source == "model" {
            format!(
                "SOURCE: LOCAL MODEL '{}' at {} (enabled by you)",
                plan.model.as_deref().unwrap_or("unknown"),
                plan.endpoint.as_deref().unwrap_or("unknown")
            )
        } else {
            "SOURCE: OFFLINE KEYWORD RULES (NO MODEL, NO NETWORK)".to_string()
        };
        let origin = if plan.source == "model" {
            attention
        } else {
            accent
        };
        put(ui, &source, origin, &mut y);
        put(ui, &plan.disclosure, fg, &mut y);
        put(
            ui,
            &format!("preset: {}  seed: {}", plan.preset, plan.seed),
            fg,
            &mut y,
        );
        if plan.keywords.is_empty() {
            put(ui, "keywords: (from model)", muted, &mut y);
        } else {
            put(
                ui,
                &format!("keywords: {}", plan.keywords.join(", ")),
                muted,
                &mut y,
            );
        }
        put(
            ui,
            &format!(
                "graph: {} nodes, {} links, {} steps",
                plan.graph.nodes.len(),
                plan.graph.connections.len(),
                plan.steps.len()
            ),
            fg,
            &mut y,
        );
        put(
            ui,
            &format!(
                "rivers {}  roads {}  objects {}  materials {}",
                plan.rivers.len(),
                plan.roads.len(),
                plan.objects.len(),
                plan.materials.len()
            ),
            muted,
            &mut y,
        );
        y += 4.0;
        put(ui, "PROPOSED STEPS (not applied yet):", attention, &mut y);
        for (i, step) in plan.steps.iter().enumerate() {
            put(ui, &format!("{}. {}", i + 1, step), fg, &mut y);
        }
    } else {
        put(ui, "No proposal yet.", attention, &mut y);
        put(
            ui,
            "Describe a terrain, then press Propose. Examples:",
            muted,
            &mut y,
        );
        for example in [
            "snowy mountain ridge with a river valley",
            "desert dunes",
            "coastal cliffs with beach",
            "rolling hills with a road over the pass",
            "volcanic crater lake",
        ] {
            put(ui, &format!("- {example}"), fg, &mut y);
        }
        y += 4.0;
        put(
            ui,
            "Nothing changes until you press Accept. Reject or editing text discards the proposal.",
            muted,
            &mut y,
        );
    }
    let _ = (bg_inset, border);
}

#[allow(clippy::too_many_arguments)]
/// Draw a slider through the S2 Slider primitive (label row, measured value,
/// S2 track and handle, 32px hit row).
fn draw_slider(
    ui: &mut UiRenderer,
    t: &Theme,
    l: &Layout,
    s: f32,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    track: Rect,
) {
    let m = Metrics::comfortable();
    let ratio = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let text = format!("{value:.2}");
    primitives::slider(
        ui,
        t,
        &m,
        s,
        l.left.x + 12.0,
        track.y,
        l.left.w - 24.0,
        track.h,
        label,
        &text,
        ratio,
        primitives::Ctl::on(),
    );
}

fn create_device(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'static>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface,
        force_fallback_adapter: false,
    }))
    .or_else(|| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface,
            force_fallback_adapter: true,
        }))
    })
    .ok_or_else(|| {
        "no usable graphics adapter found. On headless Linux install Mesa Vulkan drivers (lavapipe) and set VK_ICD_FILENAMES".to_string()
    })?;
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("terrane-app"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        },
        None,
    ))
    .map_err(|e| format!("cannot create device: {e}"))?;
    Ok((adapter, device, queue))
}

fn instance_for(backends: wgpu::Backends) -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..Default::default()
    })
}

fn save_png_rgb(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Default);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    for px in rgba.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
    }
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(())
}

fn read_texture_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = bytes_per_row.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("snapshot readback"),
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("snapshot copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|e| format!("readback channel closed: {e}"))?
        .map_err(|e| format!("buffer map failed: {e}"))?;
    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        out.extend_from_slice(&mapped[start..start + bytes_per_row as usize]);
    }
    drop(mapped);
    buffer.unmap();
    Ok(out)
}

fn create_offscreen_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    create_offscreen_target_with_format(device, width, height, wgpu::TextureFormat::Rgba8UnormSrgb)
}

fn create_offscreen_target_with_format(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

#[derive(Clone, Debug)]
struct Args {
    open: Option<PathBuf>,
    width: u32,
    height: u32,
    snapshot: Option<PathBuf>,
    render_out: Option<PathBuf>,
    export_obj: Option<PathBuf>,
    max_vertices: usize,
    bench_preview: bool,
    frames: u32,
    smoke: bool,
    pixel_snapshot: Option<PathBuf>,
    select: Option<String>,
    tool: Option<String>,
    view: Option<String>,
    mask_name: Option<String>,
    material: Option<String>,
    colour_layer: Option<String>,
    select_object: Option<String>,
    objects_panel: bool,
    materials_panel: bool,
    map_panel: bool,
    map_view: Option<String>,
    modal: Option<String>,
    select_material: Option<String>,
    prompt_panel: bool,
    prompt: Option<String>,
    prompt_seed: Option<u64>,
    prompt_model_endpoint: Option<String>,
    prompt_model: Option<String>,
    theme: ThemeMode,
    density: Density,
    workbench: bool,
    backend: String,
    version: bool,
    help: bool,
}

fn parse_args() -> Result<Args, String> {
    parse_args_from(&std::env::args().skip(1).collect::<Vec<_>>())
}

fn parse_args_from(argv: &[String]) -> Result<Args, String> {
    let mut args = Args {
        open: None,
        width: DEFAULT_W,
        height: DEFAULT_H,
        snapshot: None,
        render_out: None,
        export_obj: None,
        max_vertices: 750_000,
        bench_preview: false,
        frames: 6,
        smoke: false,
        pixel_snapshot: None,
        select: None,
        tool: None,
        view: None,
        mask_name: None,
        material: None,
        colour_layer: None,
        select_object: None,
        objects_panel: false,
        materials_panel: false,
        map_panel: false,
        map_view: None,
        modal: None,
        select_material: None,
        prompt_panel: false,
        prompt: None,
        prompt_seed: None,
        prompt_model_endpoint: None,
        prompt_model: None,
        theme: ThemeMode::Dark,
        density: Density::Comfortable,
        workbench: false,
        backend: "auto".to_string(),
        version: false,
        help: false,
    };
    let mut it = argv.iter().cloned();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--version" | "-V" => args.version = true,
            "--help" | "-h" => args.help = true,
            "--open" => args.open = Some(PathBuf::from(it.next().ok_or("--open needs a path")?)),
            "--width" => {
                args.width = it
                    .next()
                    .ok_or("--width needs a number")?
                    .parse()
                    .map_err(|_| "--width must be a positive integer")?
            }
            "--height" => {
                args.height = it
                    .next()
                    .ok_or("--height needs a number")?
                    .parse()
                    .map_err(|_| "--height must be a positive integer")?
            }
            "--snapshot" => {
                args.snapshot = Some(PathBuf::from(it.next().ok_or("--snapshot needs a path")?))
            }
            "--render-out" => {
                args.render_out = Some(PathBuf::from(it.next().ok_or("--render-out needs a path")?))
            }
            "--export-obj" => {
                args.export_obj = Some(PathBuf::from(it.next().ok_or("--export-obj needs a path")?))
            }
            "--max-vertices" => {
                args.max_vertices = it
                    .next()
                    .ok_or("--max-vertices needs a number")?
                    .parse()
                    .map_err(|_| "--max-vertices must be a positive integer")?
            }
            "--bench-preview" => args.bench_preview = true,
            "--frames" => {
                args.frames = it
                    .next()
                    .ok_or("--frames needs a number")?
                    .parse()
                    .map_err(|_| "--frames must be a positive integer")?
            }
            "--smoke" => args.smoke = true,
            "--pixel-snapshot" => {
                args.pixel_snapshot = Some(PathBuf::from(
                    it.next().ok_or("--pixel-snapshot needs a path")?,
                ))
            }
            "--workbench" => args.workbench = true,
            "--density" => {
                let v = it.next().ok_or("--density needs comfortable or compact")?;
                args.density =
                    Density::parse(&v).ok_or("--density must be comfortable or compact")?;
            }
            "--select" => args.select = Some(it.next().ok_or("--select needs a node id")?),
            "--tool" => args.tool = Some(it.next().ok_or("--tool needs a name")?),
            "--view" => args.view = Some(it.next().ok_or("--view needs a value")?),
            "--mask-name" => args.mask_name = Some(it.next().ok_or("--mask-name needs a name")?),
            "--material" => args.material = Some(it.next().ok_or("--material needs a name")?),
            "--colour-layer" => {
                args.colour_layer = Some(it.next().ok_or("--colour-layer needs a name")?)
            }
            "--select-object" => {
                args.select_object = Some(it.next().ok_or("--select-object needs a name")?)
            }
            "--objects-panel" => args.objects_panel = true,
            "--materials-panel" => args.materials_panel = true,
            "--map-panel" => args.map_panel = true,
            "--map-view" => args.map_view = Some(it.next().ok_or("--map-view needs a name")?),
            "--modal" => args.modal = Some(it.next().ok_or("--modal needs a dialog name")?),
            "--select-material" => {
                args.select_material = Some(it.next().ok_or("--select-material needs a name")?)
            }
            "--prompt-panel" => args.prompt_panel = true,
            "--prompt" => args.prompt = Some(it.next().ok_or("--prompt needs a description")?),
            "--prompt-seed" => {
                args.prompt_seed = Some(
                    it.next()
                        .ok_or("--prompt-seed needs a number")?
                        .parse()
                        .map_err(|_| "--prompt-seed must be a non-negative integer")?,
                )
            }
            "--prompt-model-endpoint" => {
                args.prompt_model_endpoint =
                    Some(it.next().ok_or("--prompt-model-endpoint needs a URL")?)
            }
            "--prompt-model" => {
                args.prompt_model = Some(it.next().ok_or("--prompt-model needs a name")?)
            }
            "--theme" => {
                let value = it.next().ok_or("--theme needs light or dark")?;
                args.theme = ThemeMode::parse(&value)
                    .ok_or_else(|| format!("unknown theme '{value}' (choose light or dark)"))?;
            }
            "--backend" => args.backend = it.next().ok_or("--backend needs a value")?,
            other => return Err(format!("unknown argument '{other}' (try --help)")),
        }
    }
    if args.width < 16 || args.height < 16 {
        return Err("width and height must be at least 16".to_string());
    }
    Ok(args)
}

fn backends_for(name: &str) -> Result<wgpu::Backends, String> {
    match name.to_ascii_lowercase().as_str() {
        "auto" => Ok(wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::DX12),
        "vulkan" | "vk" => Ok(wgpu::Backends::VULKAN),
        "gl" | "opengl" => Ok(wgpu::Backends::GL),
        other => Err(format!(
            "unknown backend '{other}' (choose auto, vulkan, gl)"
        )),
    }
}

fn load_editor_for(args: &Args) -> Result<Editor, String> {
    let mut editor = if let Some(path) = &args.open {
        let project = terrane_core::format::load_project(path).map_err(|e| e.to_string())?;
        let had_graph = project.graph.is_some();
        let mut ed = Editor::from_project(project, Some(path.clone()));
        if had_graph {
            let _ = ed.evaluate();
        }
        ed
    } else {
        Editor::new_default()
    };
    editor.theme = args.theme;
    editor.density = args.density;
    if let Some(sel) = &args.select {
        if editor.graph.node(sel).is_none() {
            return Err(format!("no node '{sel}' in the graph"));
        }
        editor.selected_node = Some(sel.clone());
    }
    if let Some(tool) = &args.tool {
        editor.tool = Tool::parse(tool).ok_or_else(|| {
            format!(
                "unknown tool '{tool}' (choose orbit, raise, lower, smooth, flatten, mask, splat, river, road, object)"
            )
        })?;
    }
    if let Some(view) = &args.view {
        editor.view_mode = ViewMode::parse(view).ok_or_else(|| {
            format!("unknown view '{view}' (choose terrain, mask, splat, texture, river, road, objects)")
        })?;
    }
    if let Some(name) = &args.mask_name {
        if !editor.masks.iter().any(|m| &m.name == name) {
            return Err(format!("no mask '{name}' in the project"));
        }
        editor.active_mask = name.clone();
    }
    if let Some(mat) = &args.material {
        let ok = editor
            .splat
            .as_ref()
            .map(|s| s.materials.iter().any(|m| m == mat))
            .unwrap_or(false);
        if !ok {
            return Err(format!("no splat material '{mat}' in the project"));
        }
        editor.active_material = mat.clone();
    }
    if let Some(name) = &args.colour_layer {
        editor
            .select_colour_layer(name)
            .map_err(|e| format!("{e} (use --colour-layer with a stored albedo layer)"))?;
    }
    if let Some(name) = &args.select_object {
        if !editor.select_object(name) {
            return Err(format!("no object '{name}' in the project"));
        }
    }
    if args.objects_panel {
        editor.show_objects_panel = true;
    }
    if args.materials_panel {
        editor.show_materials_panel = true;
    }
    if let Some(view) = &args.map_view {
        let view = editor::MapView::parse(view).ok_or_else(|| {
            format!(
                "unknown map view '{view}' (choose flow, sediment, erosion, deposition, wetness, normal, height, shaded)"
            )
        })?;
        editor.map_view = view;
    }
    if args.map_panel || args.map_view.is_some() {
        editor.show_map_panel = true;
    }
    if let Some(name) = &args.select_material {
        if !editor.select_material(name) {
            return Err(format!("no material '{name}' in the project"));
        }
    }
    if let Some(seed) = args.prompt_seed {
        editor.prompt_seed = seed;
    }
    if let Some(endpoint) = &args.prompt_model_endpoint {
        terrane_core::prompt::validate_local_endpoint(endpoint).map_err(|e| e.to_string())?;
        editor.prompt_model_endpoint = Some(endpoint.clone());
    }
    if let Some(model) = &args.prompt_model {
        editor.prompt_model = Some(model.clone());
    }
    if let Some(prompt) = &args.prompt {
        editor.set_prompt_text(prompt);
        editor.show_prompt_panel = true;
        editor
            .propose_prompt()
            .map_err(|e| format!("prompt snapshot setup failed: {e}"))?;
    } else if args.prompt_panel
        || args.prompt_model_endpoint.is_some()
        || args.prompt_model.is_some()
    {
        editor.show_prompt_panel = true;
    }
    Ok(editor)
}

/// Headless editor render/export: loads the project (and evaluates its graph),
/// writes a PNG with the editor render path and/or a bounded OBJ mesh, prints a
/// JSON summary and exits without opening a window.
fn run_headless_io(args: &Args) -> Result<(), String> {
    let editor = load_editor_for(args)?;
    let mut out = json!({
        "mode": "headless-io",
        "nodes": editor.graph.nodes.len(),
        "connections": editor.graph.connections.len(),
        "grid": [editor.heightfield.width, editor.heightfield.height],
    });
    if let Some(path) = &args.render_out {
        let started = Instant::now();
        editor.render_png(path, args.width, args.height)?;
        out["render"] = json!({
            "output": path.display().to_string(),
            "width": args.width,
            "height": args.height,
            "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0,
        });
    }
    if let Some(path) = &args.export_obj {
        let started = Instant::now();
        editor.export_obj_file(path, args.max_vertices)?;
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        out["export"] = json!({
            "output": path.display().to_string(),
            "max_vertices": args.max_vertices,
            "bytes": bytes,
            "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0,
        });
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
    );
    Ok(())
}

/// Render the Spectrum 2 workbench specimen for the active theme and density
/// (one PNG, no editor state). Used by `--workbench OUT.png` and the snapshot
/// tests in `crates/terrane-app/tests/workbench_snapshot.rs`.
fn run_workbench_snapshot(args: &Args, out: &Path) -> Result<(), String> {
    let started = Instant::now();
    let backends = backends_for(&args.backend)?;
    let instance = instance_for(backends);
    let (adapter, device, queue) = create_device(&instance, None)?;
    let info = adapter.get_info();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut ui = UiRenderer::new(&device, &queue, format);
    let t = Theme::for_mode(args.theme);
    let m = Metrics::new(args.density);
    let (target_tex, target_view) = create_offscreen_target(&device, args.width, args.height);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("workbench encoder"),
    });
    ui.begin_frame(args.width as f32, args.height as f32);
    primitives::workbench(&mut ui, t, &m, 1.0, args.width as f32, args.height as f32);
    ui.render(&device, &queue, &mut encoder, &target_view);
    queue.submit(Some(encoder.finish()));
    let rgba = read_texture_rgba(&device, &queue, &target_tex, args.width, args.height)?;
    save_png_rgb(out, args.width, args.height, &rgba)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "mode": "workbench",
            "theme": args.theme.as_str(),
            "density": args.density.as_str(),
            "output": out.display().to_string(),
            "width": args.width,
            "height": args.height,
            "adapter": info.name,
            "backend": format!("{:?}", info.backend),
            "tier2Colours": spectrum_tokens::TIER2_COLOUR_COUNT,
            "tier2Sizes": spectrum_tokens::TIER2_SIZE_COUNT,
            "tier3": spectrum_tokens::TIER3_COUNT,
            "ms": started.elapsed().as_secs_f64() * 1000.0,
        }))
        .unwrap()
    );
    Ok(())
}

fn run_snapshot(args: &Args, out: &Path) -> Result<(), String> {
    let started = Instant::now();
    if args.workbench {
        return run_workbench_snapshot(args, out);
    }
    let editor = load_editor_for(args)?;
    let backends = backends_for(&args.backend)?;
    let instance = instance_for(backends);
    let (adapter, device, queue) = create_device(&instance, None)?;
    let info = adapter.get_info();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut terrain = LiveTerrain::new(&device, &queue, &editor.heightfield, format)
        .map_err(|e| e.to_string())?;
    let mut ui = UiRenderer::new(&device, &queue, format);
    let l = layout(args.width as f32, args.height as f32);
    let modal = match &args.modal {
        Some(name) => match modal_dialog_kind(name) {
            Some(dk) => Some(modal_for_kind(dk, editor.file_path.as_deref())),
            None => return Err(format!("unknown --modal dialog '{name}'")),
        },
        None => None,
    };
    let (target_tex, target_view) = create_offscreen_target(&device, args.width, args.height);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("snapshot encoder"),
    });
    let mut uploaded_rev = u64::MAX;
    let mut thumb_key = (u64::MAX, false, false, editor::MapView::Flow);
    render_frame(
        &device,
        &queue,
        &mut ui,
        &mut terrain,
        &editor,
        &l,
        1.0,
        1.0,
        (0.0, 0.0),
        None,
        &DragState::None,
        modal.as_ref(),
        &mut uploaded_rev,
        &mut thumb_key,
        &mut encoder,
        &target_view,
        args.width,
        args.height,
    );
    queue.submit(Some(encoder.finish()));
    let rgba = read_texture_rgba(&device, &queue, &target_tex, args.width, args.height)?;
    save_png_rgb(out, args.width, args.height, &rgba)?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "mode": "snapshot",
            "theme": editor.theme.as_str(),
            "output": out.display().to_string(),
            "width": args.width,
            "height": args.height,
            "adapter": info.name,
            "backend": format!("{:?}", info.backend),
            "nodes": editor.graph.nodes.len(),
            "connections": editor.graph.connections.len(),
            "selected": editor.selected_node,
            "tool": editor.tool.label().to_lowercase(),
            "view": editor.view_mode.label().to_lowercase(),
            "mask": editor.active_mask,
            "material": editor.active_material,
            "colour_layer": editor.active_colour_layer,
            "colour_layers": editor
                .albedo
                .layers
                .iter()
                .map(|l| l.name.clone())
                .collect::<Vec<_>>(),
            "textures": editor.textures.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
            "masks": editor.masks.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
            "rivers": editor.rivers.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
            "roads": editor.roads.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
            "objects": editor.objects.iter().map(|o| o.name.clone()).collect::<Vec<_>>(),
            "materials": editor.materials.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
            "muted_materials": editor
                .materials
                .iter()
                .filter(|m| m.muted)
                .map(|m| m.name.clone())
                .collect::<Vec<_>>(),
            "pads": editor.pads.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
            "show_materials_panel": editor.show_materials_panel,
            "show_map_panel": editor.show_map_panel,
            "map_view": editor.map_view.label().to_lowercase(),
            "show_objects_panel": editor.objects_panel_visible(),
            "show_prompt_panel": editor.prompt_panel_visible(),
            "prompt_seed": editor.prompt_seed,
            "prompt_plan": match &editor.prompt_plan {
                Some(p) => json!({
                    "source": p.source,
                    "model": p.model,
                    "endpoint": p.endpoint,
                    "disclosure": p.disclosure,
                    "preset": p.preset,
                    "seed": p.seed,
                    "keywords": p.keywords,
                    "nodes": p.graph.nodes.len(),
                    "connections": p.graph.connections.len(),
                    "rivers": p.rivers.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
                    "roads": p.roads.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
                    "objects": p.objects.iter().map(|o| o.name.clone()).collect::<Vec<_>>(),
                    "steps": p.steps,
                }),
                None => serde_json::Value::Null,
            },
            "river_points": editor.river_points.len(),
            "road_points": editor.road_points.len(),
            "splat_materials": editor
                .splat
                .as_ref()
                .map(|s| s.materials.clone())
                .unwrap_or_default(),
            "elapsed_ms": elapsed,
        }))
        .unwrap()
    );
    Ok(())
}

fn run_bench(args: &Args) -> Result<(), String> {
    let mut editor = Editor::new_default();
    let eval_started = Instant::now();
    editor.evaluate()?;
    let eval_ms = eval_started.elapsed().as_secs_f64() * 1000.0;
    let paint_started = Instant::now();
    for i in 0..10 {
        let t = i as f32 / 10.0;
        editor.paint_mask_at(0.2 + 0.6 * t, 0.3 + 0.4 * t);
    }
    let mask_paint_ms = paint_started.elapsed().as_secs_f64() * 1000.0;
    let splat_started = Instant::now();
    for i in 0..10 {
        let t = i as f32 / 10.0;
        editor.splat_paint_at(0.2 + 0.6 * t, 0.3 + 0.4 * t);
    }
    let splat_paint_ms = splat_started.elapsed().as_secs_f64() * 1000.0;
    let backends = backends_for(&args.backend)?;
    let instance = instance_for(backends);
    let (adapter, device, queue) = create_device(&instance, None)?;
    let info = adapter.get_info();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut terrain = LiveTerrain::new(&device, &queue, &editor.heightfield, format)
        .map_err(|e| e.to_string())?;
    let mut ui = UiRenderer::new(&device, &queue, format);
    let l = layout(args.width as f32, args.height as f32);
    let (target_tex, target_view) = create_offscreen_target(&device, args.width, args.height);
    let mut uploaded_rev = u64::MAX;
    let mut thumb_key = (u64::MAX, false, false, editor::MapView::Flow);
    let interactive_frames = args.frames.max(1);
    let mut frames = Vec::new();
    let mut run_one = |editor: &mut Editor,
                       terrain: &mut LiveTerrain,
                       ui: &mut UiRenderer,
                       uploaded_rev: &mut u64,
                       scale: f32,
                       label: &str|
     -> Result<f64, String> {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("bench encoder"),
        });
        let started = Instant::now();
        render_frame(
            &device,
            &queue,
            ui,
            terrain,
            editor,
            &l,
            1.0,
            scale,
            (0.0, 0.0),
            None,
            &DragState::None,
            None,
            uploaded_rev,
            &mut thumb_key,
            &mut encoder,
            &target_view,
            args.width,
            args.height,
        );
        queue.submit(Some(encoder.finish()));
        device.poll(wgpu::Maintain::Wait);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        frames.push(json!({"stage": label, "scale": scale, "ms": ms}));
        Ok(ms)
    };
    let mut interactive = Vec::new();
    for i in 0..interactive_frames {
        editor.camera.orbit(6.0, 0.0);
        let ms = run_one(
            &mut editor,
            &mut terrain,
            &mut ui,
            &mut uploaded_rev,
            0.4,
            &format!("interactive-{i}"),
        )?;
        interactive.push(ms);
    }
    let refine_mid = run_one(
        &mut editor,
        &mut terrain,
        &mut ui,
        &mut uploaded_rev,
        0.65,
        "refine-0.65",
    )?;
    let refine_full = run_one(
        &mut editor,
        &mut terrain,
        &mut ui,
        &mut uploaded_rev,
        1.0,
        "refine-1.0",
    )?;
    let avg_interactive = interactive.iter().sum::<f64>() / interactive.len() as f64;
    let vp = l.viewport;
    let _ = target_tex;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "mode": "bench-preview",
            "adapter": info.name,
            "backend": format!("{:?}", info.backend),
            "window": [args.width, args.height],
            "viewport": [vp.w, vp.h],
            "graph_eval_ms": eval_ms,
            "mask_paint_10_ms": mask_paint_ms,
            "mask_paint_avg_ms": mask_paint_ms / 10.0,
            "splat_paint_10_ms": splat_paint_ms,
            "splat_paint_avg_ms": splat_paint_ms / 10.0,
            "interactive_frames": interactive_frames,
            "interactive_avg_ms": avg_interactive,
            "refine_065_ms": refine_mid,
            "refine_100_ms": refine_full,
            "frames": frames,
        }))
        .unwrap()
    );
    Ok(())
}

struct SmokeState {
    frames: u32,
    target: u32,
    brush_ok: bool,
    undo_ok: bool,
    done: bool,
}

struct PixelState {
    frames: u32,
    target: u32,
    path: PathBuf,
}

struct WindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    ui: UiRenderer,
    terrain: LiveTerrain,
    editor: Editor,
    graph_pan: (f32, f32),
    pointer: Option<(f32, f32)>,
    drag: DragState,
    modal: Option<Modal>,
    last_uploaded_rev: u64,
    thumb_key: (u64, bool, bool, editor::MapView),
    preview_scale: f32,
    refine_stage: u8,
    last_interaction: Instant,
    modifiers: ModifiersState,
    adapter_name: String,
    backend_name: String,
    smoke: Option<SmokeState>,
    pixel: Option<PixelState>,
    pixel_result: Option<serde_json::Value>,
    scale: f32,
    logical_size: (f32, f32),
}

impl WindowState {
    fn mark_interacting(&mut self) {
        self.preview_scale = 0.4;
        self.refine_stage = 0;
        self.last_interaction = Instant::now();
        self.window.request_redraw();
    }

    fn set_slider(&mut self, kind: SliderKind, x: f32) {
        let l = layout(self.logical_size.0, self.logical_size.1);
        let (r_rad, r_str) = slider_rects(&l);
        let (r, min, max) = match kind {
            SliderKind::Radius => (r_rad, 0.02, 0.5),
            SliderKind::Strength => (r_str, 0.01, 1.0),
        };
        let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let v = min + (max - min) * t;
        match kind {
            SliderKind::Radius => self.editor.brush_radius = v,
            SliderKind::Strength => self.editor.brush_strength = v,
        }
    }

    fn apply_brush_pointer(&mut self, px: f32, py: f32) {
        let l = layout(self.logical_size.0, self.logical_size.1);
        if l.viewport.contains(px, py) {
            let u = (px - l.viewport.x) / l.viewport.w;
            let v = (py - l.viewport.y) / l.viewport.h;
            match self.editor.tool {
                Tool::PaintMask => {
                    self.editor.paint_mask_at(u, v);
                }
                Tool::PaintSplat => {
                    self.editor.splat_paint_at(u, v);
                }
                Tool::Protect => {
                    self.editor.paint_protect_at(u, v);
                }
                Tool::River => {
                    self.editor.river_click(u, v);
                }
                Tool::Road => {
                    self.editor.road_click(u, v);
                }
                Tool::Object => {
                    if let Err(e) = self.editor.place_object_click(u, v) {
                        self.editor.status = format!("Object: {e}");
                    }
                }
                _ => {
                    self.editor.brush_at(u, v);
                }
            }
        }
    }

    fn mask_action(&mut self, action: MaskAction) {
        match action {
            MaskAction::CycleView => self.editor.cycle_view_mode(),
            MaskAction::CycleMask => self.editor.cycle_active_mask(),
            MaskAction::CycleMaterial => self.editor.cycle_active_material(),
            MaskAction::Assign => {
                if let Err(e) = self.editor.assign_material_from_active_mask(0.8) {
                    self.editor.status = format!("Assign failed: {e}");
                } else {
                    self.editor.view_mode = ViewMode::Splat;
                }
            }
            MaskAction::GenNoise => {
                let seed = self.editor.heightfield.meta.seed;
                if let Err(e) = self.editor.generate_mask(
                    MaskGenerator::Noise {
                        seed,
                        frequency: 4.0,
                        octaves: 5,
                        lacunarity: 2.0,
                        gain: 0.5,
                        offset: 0.0,
                    },
                    None,
                ) {
                    self.editor.status = format!("Mask error: {e}");
                } else {
                    self.editor.view_mode = ViewMode::Mask;
                }
            }
            MaskAction::GenHeight => {
                if let Err(e) = self.editor.generate_mask(
                    MaskGenerator::Height {
                        low: 0.25,
                        high: 0.85,
                    },
                    None,
                ) {
                    self.editor.status = format!("Mask error: {e}");
                } else {
                    self.editor.view_mode = ViewMode::Mask;
                }
            }
            MaskAction::GenProtect => {
                if let Err(e) = self.editor.generate_protect_mask(Some("protect")) {
                    self.editor.status = format!("Mask error: {e}");
                } else {
                    self.editor.view_mode = ViewMode::Mask;
                }
            }
            MaskAction::Invert => {
                if let Err(e) = self.editor.invert_active_mask() {
                    self.editor.status = format!("Mask error: {e}");
                }
            }
            MaskAction::Blur => {
                let name = self.editor.active_mask.clone();
                if let Err(e) = self
                    .editor
                    .run_mask_op(&name, MaskOp::Blur { radius: 2 }, None)
                {
                    self.editor.status = format!("Mask error: {e}");
                }
            }
            MaskAction::AddMaskNode => {
                let seed = self.editor.heightfield.meta.seed;
                self.editor.add_node(NodeKind::MaskGenerator {
                    generator: MaskGenerator::Noise {
                        seed,
                        frequency: 4.0,
                        octaves: 5,
                        lacunarity: 2.0,
                        gain: 0.5,
                        offset: 0.0,
                    },
                });
            }
            MaskAction::AddMaskOp => {
                let n = self
                    .editor
                    .graph
                    .nodes
                    .iter()
                    .filter(|n| matches!(n.kind, NodeKind::MaskOperation { .. }))
                    .count();
                let mut op = MaskOp::Invert;
                for _ in 0..n {
                    op = cycle_mask_op(&op);
                }
                self.editor.add_node(NodeKind::MaskOperation { op });
            }
        }
        self.heightfield_rev_guard();
        self.mark_interacting();
    }

    fn heightfield_rev_guard(&mut self) {
        // Editor methods bump the revision; this ensures view switches redraw.
        self.editor.heightfield_rev = self.editor.heightfield_rev.wrapping_add(1);
    }

    fn confirm_modal(&mut self) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let path = PathBuf::from(modal.text.trim());
        if path.as_os_str().is_empty() {
            self.editor.status = "No path given".to_string();
            return;
        }
        self.apply_path_action(modal.kind, &path);
        self.mark_interacting();
    }

    /// Run the file action for a path chosen in a native dialog or the
    /// text-path fallback modal.
    fn apply_path_action(&mut self, kind: ModalKind, path: &Path) {
        match kind {
            ModalKind::Save => {
                if let Err(e) = self.editor.save(path) {
                    self.editor.status = format!("Save failed: {e}");
                }
            }
            ModalKind::Open => {
                if let Err(e) = self.editor.open(path) {
                    self.editor.status = format!("Open failed: {e}");
                }
            }
            ModalKind::ImportObj => {
                if let Err(e) = self.editor.import_obj(path) {
                    self.editor.status = format!("Import failed: {e}");
                }
            }
            ModalKind::ImportStl => {
                if let Err(e) = self.editor.import_stl(path) {
                    self.editor.status = format!("Import failed: {e}");
                }
            }
            ModalKind::ImportGltf => {
                if let Err(e) = self.editor.import_gltf(path) {
                    self.editor.status = format!("Import failed: {e}");
                }
            }
            ModalKind::ExportGltf | ModalKind::ExportGlb => {
                let glb = modal_kind_is_glb(kind);
                match self.editor.export_gltf_file(path, glb) {
                    Ok(msg) => self.editor.status = msg,
                    Err(e) => self.editor.status = format!("Export failed: {e}"),
                }
            }
            ModalKind::ImportRiver => match self.editor.import_river_path_file(path) {
                Ok(n) => {
                    self.editor.status = format!("River path imported: {n} points, Enter to carve")
                }
                Err(e) => self.editor.status = format!("Import failed: {e}"),
            },
            ModalKind::ExportMap | ModalKind::ExportMap16 => {
                let bits16 = modal_kind_is_map16(kind);
                match self.editor.export_map_png(path, bits16) {
                    Ok(()) => {
                        self.editor.status = format!(
                            "Exported {} {}-bit PNG to {}",
                            self.editor.map_view.label(),
                            if bits16 { 16 } else { 8 },
                            path.display()
                        )
                    }
                    Err(e) => self.editor.status = format!("Export failed: {e}"),
                }
            }
            ModalKind::ExportMapExr => match self.editor.export_map_exr(path) {
                Ok(summary) => self.editor.status = summary,
                Err(e) => self.editor.status = format!("Export failed: {e}"),
            },
            ModalKind::ImportHeight => match self.editor.import_heightfield_file(path) {
                Ok((w, h)) => {
                    self.editor.status =
                        format!("Imported heightfield {w}x{h} from {}", path.display())
                }
                Err(e) => self.editor.status = format!("Import failed: {e}"),
            },
            ModalKind::Render => match self.editor.render_png(path, 1280, 800) {
                Ok(()) => self.editor.status = format!("Rendered {}", path.display()),
                Err(e) => self.editor.status = format!("Render failed: {e}"),
            },
            ModalKind::Export => match self.editor.export_obj_file(path, 750_000) {
                Ok(()) => self.editor.status = format!("Exported {}", path.display()),
                Err(e) => self.editor.status = format!("Export failed: {e}"),
            },
        }
    }

    /// Fallback text-path modal state for a file action (Shift-click or
    /// `TERRANE_FILE_DIALOG=text`).
    fn modal_for(&self, dk: DialogKind) -> Modal {
        modal_for_kind(dk, self.editor.file_path.as_deref())
    }

    /// Open a native OS dialog for `dk`, or the text-path fallback when Shift
    /// is held or native dialogs are disabled.
    fn begin_file_dialog(&mut self, dk: DialogKind) {
        if self.modifiers.shift_key() || dialog::native_dialogs_disabled() {
            self.modal = Some(self.modal_for(dk));
            self.window.request_redraw();
            return;
        }
        let current = self.editor.file_path.clone();
        match dialog::pick_path(dk, current.as_deref(), None) {
            DialogOutcome::Picked(path) => {
                self.apply_path_action(dialog_kind_to_modal(dk), &path);
                self.mark_interacting();
            }
            DialogOutcome::Cancelled => {
                self.editor.status = "File dialog cancelled".to_string();
                self.window.request_redraw();
            }
            DialogOutcome::Fallback => {
                self.modal = Some(self.modal_for(dk));
                self.window.request_redraw();
            }
        }
    }

    /// Start editing the selected object's name in the Objects panel.
    fn begin_object_name(&mut self) {
        if let Some(name) = self.editor.selected_object.clone() {
            self.editor.object_field_edit = None;
            self.editor.object_name_edit = Some(String::new());
            self.editor.status = format!("Type a new name for {name} and press Enter");
            self.window.request_redraw();
        }
    }

    /// Commit the active rename; an invalid name keeps the edit open.
    fn commit_object_name(&mut self) {
        let Some(text) = self.editor.object_name_edit.clone() else {
            return;
        };
        let Some(name) = self.editor.selected_object.clone() else {
            self.editor.object_name_edit = None;
            return;
        };
        match self.editor.rename_object(&name, &text) {
            Ok(_) => {
                self.editor.object_name_edit = None;
            }
            Err(e) => {
                self.editor.status = format!("Rename: {e}");
                self.editor.object_name_edit = Some(text);
            }
        }
        self.mark_interacting();
    }

    fn begin_object_field(&mut self, field: editor::ObjectField) {
        let Some(name) = self.editor.selected_object.clone() else {
            return;
        };
        let Some(obj) = self.editor.objects.iter().find(|o| o.name == name) else {
            return;
        };
        let text = field.format(field.value(obj));
        self.editor.object_field_edit = Some((field, text, true));
        self.window.request_redraw();
    }

    /// Commit the active transform number field; an untouched field keeps the
    /// old value.
    fn commit_object_field(&mut self) {
        let Some((field, text, fresh)) = self.editor.object_field_edit.take() else {
            return;
        };
        if fresh {
            return;
        }
        let Some(name) = self.editor.selected_object.clone() else {
            return;
        };
        match text.trim().parse::<f32>() {
            Ok(v) => {
                if let Err(e) = self.editor.set_object_field(&name, field, v) {
                    self.editor.status = format!("Transform: {e}");
                }
            }
            Err(_) => {
                self.editor.status =
                    format!("Invalid number '{}' for {}", text.trim(), field.label());
            }
        }
        self.mark_interacting();
    }

    fn top_action(&mut self, action: TopAction) {
        match action {
            TopAction::New => {
                self.editor.new_project();
                self.mark_interacting();
            }
            TopAction::Open => self.begin_file_dialog(DialogKind::OpenProject),
            TopAction::Save => {
                if self.modifiers.shift_key() || dialog::native_dialogs_disabled() {
                    self.modal = Some(self.modal_for(DialogKind::SaveProject));
                } else if let Some(path) = self.editor.file_path.clone() {
                    if let Err(e) = self.editor.save(&path) {
                        self.editor.status = format!("Save failed: {e}");
                    }
                    self.mark_interacting();
                } else {
                    self.begin_file_dialog(DialogKind::SaveProject);
                }
            }
            TopAction::Clear => {
                self.editor.clear();
                self.mark_interacting();
            }
            TopAction::Undo => {
                self.editor.undo();
                self.mark_interacting();
            }
            TopAction::Redo => {
                self.editor.redo();
                self.mark_interacting();
            }
            TopAction::Mode => {
                self.editor.shaded = !self.editor.shaded;
                self.mark_interacting();
            }
            TopAction::Eval => {
                if let Err(e) = self.editor.evaluate() {
                    self.editor.status = format!("Graph error: {e}");
                }
                self.mark_interacting();
            }
            TopAction::Prompt => {
                self.editor.toggle_prompt_panel();
                if self.editor.prompt_panel_visible() {
                    self.editor.status = if self.editor.prompt_plan.is_some() {
                        "Prompt panel: Accept, Edit or Reject the proposal".to_string()
                    } else {
                        "Prompt panel: type a description, then Propose".to_string()
                    };
                } else {
                    self.editor.status = "Prompt panel closed".to_string();
                }
                self.mark_interacting();
            }
            TopAction::Materials => {
                self.editor.show_materials_panel = !self.editor.show_materials_panel;
                if self.editor.show_materials_panel {
                    self.editor.show_objects_panel = false;
                    self.editor.status = format!(
                        "Material layers: {} layer(s), active {}",
                        self.editor.materials.len(),
                        self.editor.active_material
                    );
                } else {
                    self.editor.status = "Material layers panel closed".to_string();
                }
                self.mark_interacting();
            }
            TopAction::MapPanel => {
                self.editor.show_map_panel = !self.editor.show_map_panel;
                self.editor.status = if self.editor.show_map_panel {
                    format!("Map viewer: {}", self.editor.map_view.label())
                } else {
                    "Map viewer closed".to_string()
                };
                self.mark_interacting();
            }
            TopAction::Render => self.begin_file_dialog(DialogKind::RenderPng),
            TopAction::Export => self.begin_file_dialog(DialogKind::ExportObj),
            TopAction::Theme => {
                self.editor.theme = self.editor.theme.toggled();
                self.editor.status = format!("Theme: {} (Spectrum 2)", self.editor.theme.as_str());
                self.mark_interacting();
            }
        }
    }

    fn prompt_action(&mut self, action: PromptAction) {
        let result: Result<(), String> = match action {
            PromptAction::Propose => self.editor.propose_prompt(),
            PromptAction::Accept => self.editor.accept_prompt(),
            PromptAction::Edit => self.editor.edit_prompt(),
            PromptAction::Reject => {
                self.editor.reject_prompt();
                Ok(())
            }
            PromptAction::SeedMinus => {
                let seed = self.editor.prompt_seed.saturating_sub(1);
                self.editor.set_prompt_seed(seed);
                self.editor.prompt_plan = None;
                self.editor.status = format!("Prompt seed {seed} - propose again");
                Ok(())
            }
            PromptAction::SeedPlus => {
                let seed = self.editor.prompt_seed.wrapping_add(1);
                self.editor.set_prompt_seed(seed);
                self.editor.prompt_plan = None;
                self.editor.status = format!("Prompt seed {seed} - propose again");
                Ok(())
            }
        };
        if let Err(e) = result {
            self.editor.status = e;
        }
        self.mark_interacting();
    }

    fn handle_left_press(&mut self, px: f32, py: f32) {
        let l = layout(self.logical_size.0, self.logical_size.1);
        let hit = hit_test(&self.editor, &l, self.graph_pan, px, py);
        if self.editor.object_name_edit.is_some() && !matches!(hit, Hit::ObjectName) {
            self.commit_object_name();
        }
        if self.editor.object_field_edit.is_some() && !matches!(hit, Hit::ObjectField(_)) {
            self.commit_object_field();
        }
        match hit {
            Hit::Top(action) => self.top_action(action),
            Hit::Tool(i) => {
                self.editor.tool = Tool::ALL[i];
                self.editor.status = format!("Tool: {}", Tool::ALL[i].label());
                self.mark_interacting();
            }
            Hit::Slider(kind) => {
                self.drag = DragState::Slider(kind);
                self.set_slider(kind, px);
                self.mark_interacting();
            }
            Hit::Add(i) => {
                let name = ADD_NAMES[i];
                if name == "evaluate" {
                    if let Err(e) = self.editor.evaluate() {
                        self.editor.status = format!("Graph error: {e}");
                    }
                } else {
                    let kind = palette_kind(name, self.editor.heightfield.meta.seed);
                    self.editor.add_node(kind);
                }
                self.mark_interacting();
            }
            Hit::Delete => {
                if let Some(id) = self.editor.selected_node.clone() {
                    if let Err(e) = self.editor.delete_node(&id) {
                        self.editor.status = e;
                    }
                }
                self.mark_interacting();
            }
            Hit::Param(i, plus) => {
                let rows = param_rows(&self.editor, &l);
                if let Some(row) = rows.get(i) {
                    if let Some(action) = row.action.clone() {
                        adjust_param(&mut self.editor, &action, if plus { 1.0 } else { -1.0 });
                        self.mark_interacting();
                    }
                }
            }
            Hit::Mask(action) => self.mask_action(action),
            Hit::Colour(action) => self.colour_action(action),
            Hit::CarveAction(action) => self.carve_action(action),
            Hit::CarveParam(i, plus) => {
                let rows = carve_rows(&self.editor, &l);
                if let Some(row) = rows.get(i) {
                    let param = row.param;
                    self.adjust_carve_param(param, if plus { 1.0 } else { -1.0 });
                }
            }
            Hit::ObjectName => {
                if self.editor.object_name_edit.is_some() {
                    self.commit_object_name();
                } else {
                    self.begin_object_name();
                }
            }
            Hit::ObjectList(name) => {
                self.editor.object_field_edit = None;
                self.editor.object_name_edit = None;
                self.editor.select_object(&name);
                self.editor.status = format!("Selected object {name}");
                self.mark_interacting();
            }
            Hit::ObjectsAction(action) => self.objects_action(action),
            Hit::ObjectField(field) => {
                if self
                    .editor
                    .object_field_edit
                    .as_ref()
                    .map(|(f, _, _)| *f == field)
                    .unwrap_or(false)
                {
                    self.commit_object_field();
                } else {
                    self.begin_object_field(field);
                }
            }
            Hit::Prompt(action) => self.prompt_action(action),
            Hit::MaterialList(name) => {
                self.editor.object_field_edit = None;
                self.editor.object_name_edit = None;
                if self.editor.select_material(&name) {
                    self.editor.status = format!(
                        "Material '{name}': paint with Splat (7) or edit with the layer actions"
                    );
                }
                self.mark_interacting();
            }
            Hit::MaterialAction(action) => self.material_action(action),
            Hit::MapAction(action) => self.map_action(action),
            Hit::ProtectAction(action) => self.protect_action(action),
            Hit::GraphPort {
                node,
                port,
                is_output,
                ty,
            } => {
                self.drag = DragState::Connect {
                    from: Endpoint::new(node, port),
                    from_is_output: is_output,
                    ty,
                };
                self.window.request_redraw();
            }
            Hit::GraphNode(id) => {
                self.editor.selected_node = Some(id.clone());
                if let Some(node) = self.editor.graph.node(&id) {
                    let start_node = (node.x, node.y);
                    self.editor.begin_drag();
                    self.drag = DragState::NodeDrag {
                        id,
                        start_mouse: (px, py),
                        start_node,
                    };
                }
                self.window.request_redraw();
            }
            Hit::GraphConn(_) => {}
            Hit::GraphBg => {
                self.drag = DragState::GraphPan {
                    start_mouse: (px, py),
                    start_pan: self.graph_pan,
                };
            }
            Hit::Viewport => {
                match self.editor.tool {
                    Tool::Orbit => {
                        self.drag = DragState::Orbit { last: (px, py) };
                    }
                    Tool::River | Tool::Road | Tool::Object => {
                        self.apply_brush_pointer(px, py);
                        self.drag = DragState::None;
                    }
                    _ => {
                        self.editor.begin_drag();
                        self.drag = DragState::Brush { last: (px, py) };
                        self.apply_brush_pointer(px, py);
                    }
                }
                self.mark_interacting();
            }
            Hit::None => {}
        }
    }

    fn material_action(&mut self, action: MaterialAction) {
        let name = self.editor.active_material.clone();
        let result: Result<(), String> = match action {
            MaterialAction::Add => self.editor.add_material_layer().map(|_| ()),
            MaterialAction::Auto => self.editor.auto_weight_materials(),
            MaterialAction::Up => self.editor.move_material_layer(&name, -1),
            MaterialAction::Down => self.editor.move_material_layer(&name, 1),
            MaterialAction::Mute => self.editor.toggle_material_muted(&name).map(|_| ()),
            MaterialAction::Delete => self.editor.remove_material_layer(&name),
            MaterialAction::Paint => {
                if name.is_empty() {
                    Err("select a material layer first".to_string())
                } else {
                    self.editor.tool = Tool::PaintSplat;
                    self.editor.view_mode = ViewMode::Splat;
                    self.editor.status = format!(
                        "Paint tool: brush paints material '{name}' weights in the viewport"
                    );
                    self.editor.heightfield_rev += 1;
                    Ok(())
                }
            }
            MaterialAction::Assign => self.editor.assign_material_from_active_mask(0.8),
            MaterialAction::ColourTex => self
                .editor
                .cycle_material_texture(&name, terrane_core::TextureKind::Albedo)
                .map(|_| ()),
            MaterialAction::RoughTex => self
                .editor
                .cycle_material_texture(&name, terrane_core::TextureKind::Roughness)
                .map(|_| ()),
            MaterialAction::Export => {
                let dir = self.editor.default_material_export_dir();
                let prefix = self
                    .editor
                    .file_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("terrain")
                    .to_string();
                match self.editor.export_material_maps_to(&dir, &prefix) {
                    Ok(paths) => {
                        self.editor.status = format!(
                            "Exported {} material maps (weights, packed splat, albedo, roughness, combined normal) to {}",
                            paths.len(),
                            dir.display()
                        );
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            MaterialAction::Close => {
                self.editor.show_materials_panel = false;
                self.editor.status = "Material layers panel closed".to_string();
                Ok(())
            }
        };
        if let Err(e) = result {
            self.editor.status = format!("Materials: {e}");
        }
        self.mark_interacting();
    }

    fn map_action(&mut self, action: MapAction) {
        match action {
            MapAction::Select(view) => self.editor.set_map_view(view),
            MapAction::ExportPng => {
                self.begin_file_dialog(DialogKind::ExportMap);
                return;
            }
            MapAction::ExportPng16 => {
                self.begin_file_dialog(DialogKind::ExportMap16);
                return;
            }
            MapAction::ExportExr => {
                self.begin_file_dialog(DialogKind::ExportMapExr);
                return;
            }
            MapAction::ImportHeight => {
                self.begin_file_dialog(DialogKind::ImportHeight);
                return;
            }
            MapAction::Close => {
                self.editor.show_map_panel = false;
                self.editor.status = "Map viewer closed".to_string();
            }
        }
        self.mark_interacting();
    }

    fn protect_action(&mut self, action: ProtectAction) {
        match action {
            ProtectAction::AddPad => {
                let world = self.editor.heightfield.meta.world_size_m.max(1.0);
                let radius = (self.editor.brush_radius * world * 0.25).clamp(20.0, 500.0);
                match self.editor.add_pad_at(0.5, 0.5, radius, radius * 0.5) {
                    Ok(name) => {
                        self.editor.status = format!(
                            "Pad '{name}' flattened at centre ({radius:.0} m radius) and protected"
                        );
                    }
                    Err(e) => self.editor.status = format!("Pad: {e}"),
                }
            }
            ProtectAction::RemovePad => {
                let last = self.editor.pads.last().map(|p| p.name.clone());
                match last {
                    Some(name) => match self.editor.remove_pad(&name) {
                        Ok(()) => {
                            self.editor.status =
                                format!("Pad '{name}' removed (terrain shape kept)")
                        }
                        Err(e) => self.editor.status = format!("Pad: {e}"),
                    },
                    None => self.editor.status = "No pads to remove".to_string(),
                }
            }
            ProtectAction::BuildMask => match self.editor.generate_protect_mask(None) {
                Ok(name) => {
                    self.editor.view_mode = ViewMode::Mask;
                    self.editor.status = format!(
                        "Protect mask '{name}' built from roads, rivers, pads and painted mask"
                    );
                }
                Err(e) => self.editor.status = format!("Mask error: {e}"),
            },
        }
        self.heightfield_rev_guard();
        self.mark_interacting();
    }

    fn carve_action(&mut self, action: CarveAction) {
        let river = self.editor.tool == Tool::River;
        match action {
            CarveAction::ImportPath => {
                if river {
                    self.begin_file_dialog(DialogKind::ImportRiver);
                }
                self.mark_interacting();
                return;
            }
            CarveAction::Finish => {
                let result = if river {
                    self.editor.finish_river().map(|r| {
                        format!(
                            "River carved: {} cells, max cut {:.1} m",
                            r.carved_cells, r.max_cut_m
                        )
                    })
                } else {
                    self.editor.finish_road().map(|r| {
                        format!(
                            "Road carved: {} cells ({} cut, {} fill)",
                            r.changed_cells, r.cut_cells, r.fill_cells
                        )
                    })
                };
                if let Err(e) = result {
                    self.editor.status = format!("Carve error: {e}");
                }
            }
            CarveAction::UndoPoint => {
                let removed = if river {
                    self.editor.undo_river_point()
                } else {
                    self.editor.undo_road_point()
                };
                if !removed {
                    self.editor.status = "No path point to undo".to_string();
                }
            }
            CarveAction::Cancel => {
                if river {
                    self.editor.cancel_river();
                } else {
                    self.editor.cancel_road();
                }
            }
        }
        self.heightfield_rev_guard();
        self.mark_interacting();
    }

    fn adjust_carve_param(&mut self, param: CarveParam, dir: f32) {
        let e = &mut self.editor;
        let step = dir.signum();
        match param {
            CarveParam::RiverWidth => {
                e.river_width = (e.river_width + step * 5.0).clamp(1.0, 2000.0)
            }
            CarveParam::RiverDepth => {
                e.river_depth = (e.river_depth + step * 2.0).clamp(0.5, 500.0)
            }
            CarveParam::RiverBedSlope => {
                e.river_bed_slope = (e.river_bed_slope + step * 0.005).clamp(0.0, 0.5)
            }
            CarveParam::RiverMeander => {
                e.river_meander = (e.river_meander + step * 2.0).clamp(0.0, 300.0)
            }
            CarveParam::RiverBankFalloff => {
                e.river_bank_falloff = (e.river_bank_falloff + step * 5.0).clamp(0.0, 1000.0)
            }
            CarveParam::RiverFlowDetail => {
                e.river_flow_detail = (e.river_flow_detail + step * 0.1).clamp(0.0, 1.0)
            }
            CarveParam::RoadWidth => e.road_width = (e.road_width + step * 2.0).clamp(1.0, 500.0),
            CarveParam::RoadShoulder => {
                e.road_shoulder = (e.road_shoulder + step * 1.0).clamp(0.0, 200.0)
            }
            CarveParam::RoadMode => e.cycle_road_mode(),
            CarveParam::RoadMaxCutSlope => {
                e.road_max_cut_slope = (e.road_max_cut_slope + step * 0.1).clamp(0.05, 10.0)
            }
            CarveParam::RoadMaxFillSlope => {
                e.road_max_fill_slope = (e.road_max_fill_slope + step * 0.1).clamp(0.05, 10.0)
            }
            CarveParam::RoadCrown => e.road_crown = (e.road_crown + step * 0.02).clamp(0.0, 5.0),
            CarveParam::RoadSmoothing => {
                e.road_smoothing = (e.road_smoothing + step * 10.0).clamp(0.0, 1000.0)
            }
        }
        self.editor.status = "Carve settings updated".to_string();
        self.mark_interacting();
    }

    fn objects_action(&mut self, action: ObjectsAction) {
        let selected = self.editor.selected_object.clone();
        let selected_obj = selected
            .as_ref()
            .and_then(|n| self.editor.objects.iter().find(|o| &o.name == n))
            .cloned();
        let result: Result<(), String> = match action {
            ObjectsAction::AddBox => self.editor.add_primitive("box").map(|_| ()),
            ObjectsAction::AddCylinder => self.editor.add_primitive("cylinder").map(|_| ()),
            ObjectsAction::AddCone => self.editor.add_primitive("cone").map(|_| ()),
            ObjectsAction::ImportObj => {
                self.begin_file_dialog(DialogKind::ImportObj);
                Ok(())
            }
            ObjectsAction::ImportStl => {
                self.begin_file_dialog(DialogKind::ImportStl);
                Ok(())
            }
            ObjectsAction::ImportGltf => {
                self.begin_file_dialog(DialogKind::ImportGltf);
                Ok(())
            }
            ObjectsAction::ExportGltf => {
                self.begin_file_dialog(DialogKind::ExportGltf);
                Ok(())
            }
            ObjectsAction::ExportGlb => {
                self.begin_file_dialog(DialogKind::ExportGlb);
                Ok(())
            }
            ObjectsAction::Duplicate => match selected.as_deref() {
                Some(name) => self.editor.duplicate_object(name).map(|_| ()),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::Rename => match selected.as_deref() {
                Some(name) => {
                    self.editor.object_field_edit = None;
                    self.editor.object_name_edit = Some(String::new());
                    self.editor.status = format!("Type a new name for {name} and press Enter");
                    Ok(())
                }
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::Place => {
                if self.editor.objects.is_empty() {
                    let _ = self.editor.add_primitive("box");
                }
                self.editor.tool = Tool::Object;
                self.editor.show_objects_panel = true;
                self.editor.status = "Click the terrain to place the selected object".to_string();
                Ok(())
            }
            ObjectsAction::Remove => match selected.as_deref() {
                Some(name) => self.editor.remove_object(name),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::ToggleSnap => match &selected_obj {
                Some(o) => self.editor.move_object(
                    &o.name,
                    None,
                    None,
                    None,
                    None,
                    Some(!o.snap_to_terrain),
                ),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::CsgCycleTarget => {
                let selected = selected.unwrap_or_default();
                let others: Vec<String> = self
                    .editor
                    .objects
                    .iter()
                    .filter(|o| o.name != selected)
                    .map(|o| o.name.clone())
                    .collect();
                if others.is_empty() {
                    self.editor.csg_target = None;
                    self.editor.status = "CSG target: Terrain".to_string();
                } else {
                    let current = effective_csg_target(&self.editor);
                    let next = match current {
                        None => Some(others[0].clone()),
                        Some(cur) => {
                            let idx = others.iter().position(|o| o == &cur);
                            idx.and_then(|i| others.get(i + 1).cloned())
                        }
                    };
                    self.editor.status = format!(
                        "CSG target: {}",
                        next.clone().unwrap_or_else(|| "Terrain".to_string())
                    );
                    self.editor.csg_target = next;
                }
                Ok(())
            }
            ObjectsAction::CsgUnion | ObjectsAction::CsgSubtract | ObjectsAction::CsgIntersect => {
                let op = match action {
                    ObjectsAction::CsgUnion => terrane_core::CsgOp::Union,
                    ObjectsAction::CsgSubtract => terrane_core::CsgOp::Subtract,
                    _ => terrane_core::CsgOp::Intersect,
                };
                match selected.as_deref() {
                    Some(a) => match effective_csg_target(&self.editor) {
                        Some(b) => self.editor.csg_mesh_objects(a, &b, op, None).map(|_| ()),
                        None => self.editor.csg_terrain(a, op).map(|_| ()),
                    },
                    None => Err("no object selected".to_string()),
                }
            }
            ObjectsAction::Close => {
                self.editor.object_field_edit = None;
                self.editor.object_name_edit = None;
                self.editor.show_objects_panel = false;
                self.editor.status = "Objects panel closed".to_string();
                Ok(())
            }
        };
        if let Err(e) = result {
            self.editor.status = format!("Objects: {e}");
        }
        self.heightfield_rev_guard();
        self.mark_interacting();
    }

    fn colour_action(&mut self, action: ColourAction) {
        let result = match action {
            ColourAction::Add => {
                self.editor.add_colour_layer();
                Ok(())
            }
            ColourAction::CycleLayer => {
                self.editor.cycle_colour_layer();
                Ok(())
            }
            ColourAction::CycleBlend => self.editor.cycle_layer_blend(),
            ColourAction::OpacityDown => self.editor.adjust_layer_opacity(-0.1),
            ColourAction::OpacityUp => self.editor.adjust_layer_opacity(0.1),
            ColourAction::Toggle => self.editor.toggle_colour_layer(),
            ColourAction::Remove => self.editor.remove_colour_layer().map(|_| ()),
            ColourAction::AddTexture => self.editor.add_texture_layer().map(|_| ()),
            ColourAction::CycleTexture => self.editor.cycle_layer_texture(),
            ColourAction::RoughDown => {
                self.editor.adjust_roughness(-0.05);
                Ok(())
            }
            ColourAction::RoughUp => {
                self.editor.adjust_roughness(0.05);
                Ok(())
            }
        };
        if let Err(e) = result {
            self.editor.status = format!("Colour: {e}");
        }
        self.mark_interacting();
    }

    fn handle_right_press(&mut self, px: f32, py: f32, shift: bool) {
        let l = layout(self.logical_size.0, self.logical_size.1);
        if shift && l.viewport.contains(px, py) {
            self.drag = DragState::Pan { last: (px, py) };
            self.mark_interacting();
            return;
        }
        let hit = hit_test(&self.editor, &l, self.graph_pan, px, py);
        match hit {
            Hit::GraphConn(idx) => {
                if let Err(e) = self.editor.disconnect_index(idx) {
                    self.editor.status = e;
                }
                self.mark_interacting();
            }
            Hit::GraphBg | Hit::GraphNode(_) | Hit::GraphPort { .. } => {
                self.drag = DragState::GraphPan {
                    start_mouse: (px, py),
                    start_pan: self.graph_pan,
                };
            }
            _ => {
                if l.viewport.contains(px, py) {
                    self.drag = DragState::Orbit { last: (px, py) };
                    self.mark_interacting();
                }
            }
        }
    }

    fn handle_middle_press(&mut self, px: f32, py: f32) {
        let l = layout(self.logical_size.0, self.logical_size.1);
        if l.viewport.contains(px, py) {
            self.drag = DragState::Pan { last: (px, py) };
            self.mark_interacting();
        } else if l.graph_canvas.contains(px, py) {
            self.drag = DragState::GraphPan {
                start_mouse: (px, py),
                start_pan: self.graph_pan,
            };
        }
    }

    fn handle_release(&mut self, button: MouseButton) {
        match button {
            MouseButton::Left => {
                let drag = std::mem::replace(&mut self.drag, DragState::None);
                match drag {
                    DragState::Brush { .. } | DragState::NodeDrag { .. } => {
                        self.editor.end_drag();
                        self.mark_interacting();
                    }
                    DragState::Connect {
                        from,
                        from_is_output,
                        ty,
                    } => {
                        if let Some((px, py)) = self.pointer {
                            let l = layout(self.logical_size.0, self.logical_size.1);
                            if let Hit::GraphPort {
                                node,
                                port,
                                is_output,
                                ty: target_ty,
                            } = hit_test(&self.editor, &l, self.graph_pan, px, py)
                            {
                                if target_ty == ty && is_output != from_is_output {
                                    let result = if from_is_output {
                                        self.editor.connect(&from.node, &from.port, &node, &port)
                                    } else {
                                        self.editor.connect(&node, &port, &from.node, &from.port)
                                    };
                                    if let Err(e) = result {
                                        self.editor.status = e;
                                    }
                                } else if target_ty != ty {
                                    self.editor.status = format!(
                                        "Type mismatch: {} cannot connect to {}",
                                        ty.name(),
                                        target_ty.name()
                                    );
                                }
                            }
                        }
                        self.mark_interacting();
                    }
                    DragState::Slider(_) => self.mark_interacting(),
                    _ => {}
                }
            }
            MouseButton::Right | MouseButton::Middle => {
                self.drag = DragState::None;
            }
            _ => {}
        }
    }

    fn handle_cursor_moved(&mut self, px: f32, py: f32) {
        self.pointer = Some((px, py));
        let l = layout(self.logical_size.0, self.logical_size.1);
        match &mut self.drag {
            DragState::Orbit { last } => {
                let (dx, dy) = (px - last.0, py - last.1);
                *last = (px, py);
                self.editor.camera.orbit(dx, dy);
                self.mark_interacting();
            }
            DragState::Pan { last } => {
                let (dx, dy) = (px - last.0, py - last.1);
                *last = (px, py);
                self.editor.camera.pan(-dx, -dy);
                self.mark_interacting();
            }
            DragState::Brush { last } => {
                *last = (px, py);
                self.apply_brush_pointer(px, py);
                self.mark_interacting();
            }
            DragState::NodeDrag {
                id,
                start_mouse,
                start_node,
            } => {
                let id = id.clone();
                let nx = start_node.0 + (px - start_mouse.0);
                let ny = start_node.1 + (py - start_mouse.1);
                self.editor.move_node(&id, nx, ny);
                self.mark_interacting();
            }
            DragState::GraphPan {
                start_mouse,
                start_pan,
            } => {
                let nx = (start_pan.0 + (px - start_mouse.0)).clamp(-200.0, 120.0);
                let ny = (start_pan.1 + (py - start_mouse.1)).clamp(-420.0, 120.0);
                self.graph_pan = (nx, ny);
                self.mark_interacting();
            }
            DragState::Slider(kind) => {
                let kind = *kind;
                self.set_slider(kind, px);
                self.mark_interacting();
            }
            DragState::Connect { .. } => {
                self.window.request_redraw();
            }
            DragState::None => {
                if l.viewport.contains(px, py) && self.editor.tool != Tool::Orbit {
                    self.window.request_redraw();
                }
            }
        }
    }

    fn handle_key(&mut self, event: &KeyEvent, is_pressed: bool) {
        if !is_pressed {
            return;
        }
        if self.editor.object_name_edit.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.editor.object_name_edit = None;
                    self.editor.status = "Rename cancelled".to_string();
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Tab) => {
                    self.commit_object_name();
                }
                Key::Named(NamedKey::Backspace) => {
                    if let Some(text) = &mut self.editor.object_name_edit {
                        text.pop();
                    }
                }
                Key::Character(chars) => {
                    if let Some(text) = &mut self.editor.object_name_edit {
                        for ch in chars.chars() {
                            if !ch.is_control() && ch != ':' {
                                text.push(ch);
                            }
                        }
                    }
                }
                _ => {}
            }
            self.window.request_redraw();
            return;
        }
        if self.editor.object_field_edit.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.editor.object_field_edit = None;
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Tab) => {
                    self.commit_object_field();
                }
                Key::Named(NamedKey::Backspace) => {
                    if let Some((_, text, fresh)) = &mut self.editor.object_field_edit {
                        if *fresh {
                            text.clear();
                            *fresh = false;
                        } else {
                            text.pop();
                        }
                    }
                }
                Key::Character(chars) => {
                    if chars
                        .chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
                    {
                        if let Some((_, text, fresh)) = &mut self.editor.object_field_edit {
                            if *fresh {
                                text.clear();
                                *fresh = false;
                            }
                            text.push_str(chars);
                        }
                    }
                }
                _ => {}
            }
            self.window.request_redraw();
            return;
        }
        if let Some(modal) = &mut self.modal {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.modal = None;
                    self.window.request_redraw();
                }
                Key::Named(NamedKey::Enter) => self.confirm_modal(),
                Key::Named(NamedKey::Backspace) => {
                    modal.text.pop();
                    self.window.request_redraw();
                }
                _ => {
                    if let Some(text) = &event.text {
                        for ch in text.chars() {
                            if !ch.is_control() {
                                modal.text.push(ch);
                            }
                        }
                    }
                    self.window.request_redraw();
                }
            }
            return;
        }
        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        if ctrl {
            match &event.logical_key {
                Key::Character(s) if s.eq_ignore_ascii_case("s") => {
                    self.top_action(TopAction::Save);
                    return;
                }
                Key::Character(s) if s.eq_ignore_ascii_case("o") => {
                    self.top_action(TopAction::Open);
                    return;
                }
                Key::Character(s) if s.eq_ignore_ascii_case("n") => {
                    self.top_action(TopAction::New);
                    return;
                }
                Key::Character(s) if s.eq_ignore_ascii_case("z") => {
                    if shift {
                        self.top_action(TopAction::Redo);
                    } else {
                        self.top_action(TopAction::Undo);
                    }
                    return;
                }
                Key::Character(s) if s.eq_ignore_ascii_case("y") => {
                    self.top_action(TopAction::Redo);
                    return;
                }
                Key::Character(s) if shift && s.eq_ignore_ascii_case("t") => {
                    self.top_action(TopAction::Theme);
                    return;
                }
                _ => {}
            }
        }
        if self.editor.prompt_panel_visible() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if self.editor.prompt_plan.is_some() {
                        self.editor.reject_prompt();
                    } else {
                        self.editor.show_prompt_panel = false;
                        self.editor.status = "Prompt panel closed".to_string();
                    }
                    self.window.request_redraw();
                }
                Key::Named(NamedKey::Enter) => {
                    let result = if self.editor.prompt_plan.is_some() {
                        self.editor.accept_prompt()
                    } else {
                        self.editor.propose_prompt()
                    };
                    if let Err(e) = result {
                        self.editor.status = e;
                    }
                    self.mark_interacting();
                }
                Key::Named(NamedKey::Backspace) => {
                    self.editor.prompt_text.pop();
                    self.editor.prompt_plan = None;
                    self.editor.status = "Prompt text edited - propose again".to_string();
                    self.window.request_redraw();
                }
                _ => {
                    if let Some(text) = &event.text {
                        let mut changed = false;
                        for ch in text.chars() {
                            if !ch.is_control() {
                                self.editor.prompt_text.push(ch);
                                changed = true;
                            }
                        }
                        if changed {
                            self.editor.prompt_plan = None;
                            self.editor.status = "Prompt text edited - propose again".to_string();
                        }
                    }
                    self.window.request_redraw();
                }
            }
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Delete) | Key::Named(NamedKey::Backspace) => {
                if self.editor.objects_panel_visible() {
                    if let Some(name) = self.editor.selected_object.clone() {
                        if let Err(e) = self.editor.remove_object(&name) {
                            self.editor.status = e;
                        }
                        self.mark_interacting();
                    }
                } else if let Some(id) = self.editor.selected_node.clone() {
                    if let Err(e) = self.editor.delete_node(&id) {
                        self.editor.status = e;
                    }
                    self.mark_interacting();
                }
            }
            Key::Named(NamedKey::Enter) if self.editor.tool == Tool::River => {
                self.carve_action(CarveAction::Finish);
            }
            Key::Named(NamedKey::Enter) if self.editor.tool == Tool::Road => {
                self.carve_action(CarveAction::Finish);
            }
            Key::Named(NamedKey::Escape) => {
                self.drag = DragState::None;
                if self.editor.tool == Tool::River {
                    self.editor.cancel_river();
                } else if self.editor.tool == Tool::Road {
                    self.editor.cancel_road();
                }
                self.window.request_redraw();
            }
            Key::Character(s) => match s.as_str() {
                "1" => self.editor.tool = Tool::Orbit,
                "2" => self.editor.tool = Tool::Raise,
                "3" => self.editor.tool = Tool::Lower,
                "4" => self.editor.tool = Tool::Smooth,
                "5" => self.editor.tool = Tool::Flatten,
                "e" | "E" => self.editor.tool = Tool::Erode,
                "6" => self.editor.tool = Tool::PaintMask,
                "7" => self.editor.tool = Tool::PaintSplat,
                "8" => self.editor.tool = Tool::River,
                "9" => self.editor.tool = Tool::Road,
                "0" => {
                    self.editor.tool = Tool::Object;
                    self.editor.show_objects_panel = true;
                }
                "n" | "N" => {
                    self.editor.map_view = self.editor.map_view.next();
                    self.editor.show_map_panel = true;
                    self.editor.status = format!("Map viewer: {}", self.editor.map_view.label());
                    self.mark_interacting();
                }
                "p" | "P" => {
                    self.editor.tool = Tool::Protect;
                    self.editor.status =
                        "Protect tool: paint the protect mask, Enter-free; pads in the left panel"
                            .to_string();
                    self.window.request_redraw();
                }
                "b" | "B" => {
                    self.editor.toggle_objects_panel();
                    self.mark_interacting();
                }
                "v" | "V" => {
                    self.editor.cycle_view_mode();
                    self.mark_interacting();
                }
                "g" | "G" => self.top_action(TopAction::Eval),
                "r" | "R" => {
                    self.editor.camera.reset();
                    self.mark_interacting();
                }
                "m" | "M" => self.top_action(TopAction::Mode),
                "+" | "=" => {
                    self.editor.camera.zoom_by(1.12);
                    self.mark_interacting();
                }
                "-" => {
                    self.editor.camera.zoom_by(1.0 / 1.12);
                    self.mark_interacting();
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn render(&mut self) {
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let l = layout(self.logical_size.0, self.logical_size.1);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("app encoder"),
            });
        render_frame(
            &self.device,
            &self.queue,
            &mut self.ui,
            &mut self.terrain,
            &self.editor,
            &l,
            self.scale,
            self.preview_scale,
            self.graph_pan,
            self.pointer,
            &self.drag,
            self.modal.as_ref(),
            &mut self.last_uploaded_rev,
            &mut self.thumb_key,
            &mut encoder,
            &view,
            self.config.width,
            self.config.height,
        );
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        if self.pixel.is_some() {
            self.capture_window_frame();
        }
    }

    /// Window pixel baseline: after the real winit surface presented a frame,
    /// render the same UI frame (same editor, layout, theme and window size)
    /// into an offscreen target in the surface format and read it back, because the
    /// wgpu 0.20 swapchain texture is present-only and cannot be copied.
    fn capture_window_frame(&mut self) {
        let Some(pixel) = &mut self.pixel else {
            return;
        };
        pixel.frames += 1;
        if pixel.frames < pixel.target {
            self.window.request_redraw();
            return;
        }
        let path = pixel.path.clone();
        let frames = pixel.frames;
        let result = (|| -> Result<serde_json::Value, String> {
            let width = self.config.width;
            let height = self.config.height;
            // The UI pipeline is built for the window surface format (Bgra8UnormSrgb
            // on X11/Vulkan), so the offscreen target must use that same format.
            let format = self.config.format;
            let (target_tex, target_view) =
                create_offscreen_target_with_format(&self.device, width, height, format);
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("window pixel encoder"),
                });
            let l = layout(self.logical_size.0, self.logical_size.1);
            render_frame(
                &self.device,
                &self.queue,
                &mut self.ui,
                &mut self.terrain,
                &self.editor,
                &l,
                self.scale,
                1.0,
                self.graph_pan,
                None,
                &DragState::None,
                self.modal.as_ref(),
                &mut self.last_uploaded_rev,
                &mut self.thumb_key,
                &mut encoder,
                &target_view,
                width,
                height,
            );
            self.queue.submit(Some(encoder.finish()));
            let mut rgba =
                read_texture_rgba(&self.device, &self.queue, &target_tex, width, height)?;
            if format == wgpu::TextureFormat::Bgra8UnormSrgb
                || format == wgpu::TextureFormat::Bgra8Unorm
            {
                for px in rgba.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }
            }
            save_png_rgb(&path, width, height, &rgba)?;
            Ok(json!({
                "mode": "window-pixel",
                "format": format!("{:?}", format),
                "frames": frames,
                "output": path.display().to_string(),
                "width": width,
                "height": height,
                "logical_width": self.logical_size.0,
                "logical_height": self.logical_size.1,
                "scale": self.scale,
                "theme": self.editor.theme.as_str(),
                "adapter": self.adapter_name,
                "backend": self.backend_name,
                "ok": true,
            }))
        })();
        let result = match result {
            Ok(v) => v,
            Err(e) => json!({ "mode": "window-pixel", "ok": false, "error": e }),
        };
        self.pixel_result = Some(result);
        self.window.request_redraw();
    }
}

struct App {
    state: Option<WindowState>,
    args: Args,
    smoke_result: Option<serde_json::Value>,
    pixel_result: Option<serde_json::Value>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Terrane - Masks and splat maps editor")
            .with_inner_size(LogicalSize::new(
                self.args.width as f64,
                self.args.height as f64,
            ))
            .with_min_inner_size(LogicalSize::new(MIN_W as f64, MIN_H as f64));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("error: cannot create window: {e}");
                event_loop.exit();
                return;
            }
        };
        let backends = match backends_for(&self.args.backend) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        let instance = instance_for(backends);
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: cannot create surface: {e}");
                event_loop.exit();
                return;
            }
        };
        let (adapter, device, queue) = match create_device(&instance, Some(&surface)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        let info = adapter.get_info();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: caps
                .present_modes
                .iter()
                .copied()
                .find(|m| *m == wgpu::PresentMode::Fifo)
                .unwrap_or(caps.present_modes[0]),
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let editor = match load_editor_for(&self.args) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        // The terrain always renders into the UI scene texture, which is Rgba8UnormSrgb
        // even when the swapchain surface format is Bgra8UnormSrgb (common on X11/Vulkan).
        let scene_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let terrain = match LiveTerrain::new(&device, &queue, &editor.heightfield, scene_format) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        let ui = UiRenderer::new(&device, &queue, format);
        let scale = window.scale_factor() as f32;
        let logical_size = (config.width as f32 / scale, config.height as f32 / scale);
        let smoke = if self.args.smoke {
            Some(SmokeState {
                frames: 0,
                target: self.args.frames.max(2),
                brush_ok: false,
                undo_ok: false,
                done: false,
            })
        } else {
            None
        };
        let pixel = self.args.pixel_snapshot.as_ref().map(|path| PixelState {
            frames: 0,
            target: self.args.frames.max(3),
            path: path.clone(),
        });
        let preview_scale = if self.args.smoke { 0.5 } else { 1.0 };
        let refine_stage = 2;
        let initial_modal = match &self.args.modal {
            Some(name) => match modal_dialog_kind(name) {
                Some(dk) => Some(modal_for_kind(dk, editor.file_path.as_deref())),
                None => {
                    eprintln!("error: unknown --modal dialog '{name}'");
                    event_loop.exit();
                    return;
                }
            },
            None => None,
        };
        self.state = Some(WindowState {
            window: window.clone(),
            surface,
            config,
            device,
            queue,
            ui,
            terrain,
            editor,
            graph_pan: (0.0, 0.0),
            pointer: None,
            drag: DragState::None,
            modal: initial_modal,
            last_uploaded_rev: u64::MAX,
            thumb_key: (u64::MAX, false, false, editor::MapView::Flow),
            preview_scale,
            refine_stage,
            last_interaction: Instant::now(),
            modifiers: ModifiersState::empty(),
            adapter_name: info.name.clone(),
            backend_name: format!("{:?}", info.backend),
            smoke,
            pixel,
            pixel_result: None,
            scale,
            logical_size,
        });
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(state) = &mut self.state else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    state.config.width = size.width;
                    state.config.height = size.height;
                    state.surface.configure(&state.device, &state.config);
                    state.scale = state.window.scale_factor() as f32;
                    state.logical_size = (
                        size.width as f32 / state.scale,
                        size.height as f32 / state.scale,
                    );
                    state.mark_interacting();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = state.window.inner_size();
                state.scale = state.window.scale_factor() as f32;
                state.logical_size = (
                    size.width as f32 / state.scale,
                    size.height as f32 / state.scale,
                );
                state.mark_interacting();
            }
            WindowEvent::RedrawRequested => {
                state.render();
                if let Some(result) = state.pixel_result.take() {
                    self.pixel_result = Some(result);
                    event_loop.exit();
                    return;
                }
                if let Some(smoke) = &mut state.smoke {
                    smoke.frames += 1;
                    if smoke.frames == 1 {
                        let before = state.editor.heightfield.data.clone();
                        let changed = state
                            .editor
                            .brush_click(0.5, 0.5)
                            .map(|r| r.changed_cells > 0)
                            .unwrap_or(false);
                        smoke.brush_ok = changed && state.editor.heightfield.data != before;
                        state.editor.undo();
                        smoke.undo_ok = state.editor.heightfield.data == before;
                    }
                    if smoke.frames >= smoke.target {
                        smoke.done = true;
                        self.smoke_result = Some(json!({
                            "mode": "smoke",
                            "frames": smoke.frames,
                            "width": state.config.width,
                            "height": state.config.height,
                            "adapter": state.adapter_name,
                            "backend": state.backend_name,
                            "brush_ok": smoke.brush_ok,
                            "undo_ok": smoke.undo_ok,
                            "ok": smoke.brush_ok && smoke.undo_ok,
                        }));
                        event_loop.exit();
                    } else {
                        state.window.request_redraw();
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = state.scale;
                let px = position.x as f32 / scale;
                let py = position.y as f32 / scale;
                state.handle_cursor_moved(px, py);
            }
            WindowEvent::CursorLeft { .. } => {
                state.pointer = None;
                state.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: el_state,
                button,
                ..
            } => {
                let Some((px, py)) = state.pointer else {
                    return;
                };
                if state.modal.is_some() {
                    return;
                }
                if el_state == ElementState::Pressed {
                    let shift = state.modifiers.shift_key();
                    match button {
                        MouseButton::Left => state.handle_left_press(px, py),
                        MouseButton::Right => state.handle_right_press(px, py, shift),
                        MouseButton::Middle => state.handle_middle_press(px, py),
                        _ => {}
                    }
                } else {
                    state.handle_release(button);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let Some((px, py)) = state.pointer else {
                    return;
                };
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                let l = layout(state.logical_size.0, state.logical_size.1);
                if l.viewport.contains(px, py) {
                    state
                        .editor
                        .camera
                        .zoom_by(if dy > 0.0 { 1.12 } else { 1.0 / 1.12 });
                    state.mark_interacting();
                } else if l.graph_canvas.contains(px, py) {
                    state.graph_pan.1 = (state.graph_pan.1 + dy * 40.0).clamp(-420.0, 120.0);
                    state.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                state.modifiers = m.state();
            }
            WindowEvent::KeyboardInput {
                event: key_event,
                is_synthetic: _,
                ..
            } => {
                let pressed = key_event.state == ElementState::Pressed;
                state.handle_key(&key_event, pressed);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &mut self.state else {
            return;
        };
        if state.smoke.is_some() || state.pixel.is_some() {
            return;
        }
        if state.refine_stage < 2 {
            let wait = Duration::from_millis(120);
            let elapsed = state.last_interaction.elapsed();
            if elapsed >= wait {
                state.refine_stage += 1;
                state.preview_scale = if state.refine_stage == 1 { 0.65 } else { 1.0 };
                state.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait));
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(state.last_interaction + wait));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

fn print_help() {
    println!(
        "terrane-app {APP_VERSION} - Terrane interactive editor and node graph\n\n\
Usage:\n  terrane-app [options]\n\n\
Options:\n  --open PATH          Open a .terrane project at startup\n  --width N            Window or snapshot width (default {DEFAULT_W})\n  --height N           Window or snapshot height (default {DEFAULT_H})\n  --backend NAME       auto, vulkan or gl (default auto)\n  --theme NAME         light or dark Spectrum 2 UI theme (default dark)\n  --snapshot PATH      Render the editor UI offscreen to a PNG and exit
  --render-out PATH    Headless: render the project terrain to a PNG and exit (size from --width/--height)
  --export-obj PATH    Headless: export the project terrain (and objects) as OBJ and exit
  --max-vertices N     Vertex budget for --export-obj (default 750000)\n  --select ID          Select a graph node in snapshot mode\n  --tool NAME          orbit, raise, lower, smooth, flatten, mask, splat, river, road, object or protect\n  --view NAME          terrain, mask, splat, texture, river, road or objects viewport view\n  --mask-name NAME     Active mask layer for mask view and painting\n  --material NAME      Active splat material for assignment and painting\n  --colour-layer NAME  Active albedo layer in the Colour panel (Texture view)\n  --select-object NAME Select a mesh object and show its viewport outline\n  --objects-panel      Show the Objects panel in the left panel (snapshot or window)\n  --materials-panel    Show the Material layers panel in the left panel\n  --select-material NAME Select a material layer for the Material layers panel\n  --map-panel          Show the Map viewer panel (flow, sediment, erosion, deposition, wetness, normal, height, shaded)\n  --map-view NAME      Map shown in the Map viewer (default flow)\n  --modal NAME         Open a path dialog in snapshot or window mode: open, save, import-obj, import-stl, import-gltf, export-gltf, export-glb, import-river, export-map, export-map16, export-map-exr, render or export-obj\n  --prompt-panel       Show the Prompt panel in the left panel (snapshot or window)\n  --prompt TEXT        Type TEXT in the Prompt panel and propose a plan (offline by default)\n  --prompt-seed N      Seed for the Prompt proposal (default 7)\n  --prompt-model-endpoint URL  Explicit loopback OpenAI-compatible endpoint for the Prompt panel\n  --prompt-model NAME  Model name sent to the Prompt endpoint (default local-model)\n  --bench-preview      Benchmark the offscreen preview path and exit\n  --frames N           Frame count for --smoke or --bench-preview\n  --smoke              Open the window, render a few frames, test brush/undo, exit\n  --pixel-snapshot PATH  Open the real window at --width x --height, take one frame into PATH, exit\n  --version            Print the version\n  --help               Print this help\n\n\
Controls:\n  Right-drag orbit, Shift+right-drag pan, wheel zoom, 1-7 tools, V cycles view\n  Left-drag paints height, mask or splat with the active brush, or orbits with Orbit\n  Graph: drag nodes, drag from a port to a port to connect, right-click a link to delete\n  Ctrl+Z undo, Ctrl+Shift+Z / Ctrl+Y redo, Ctrl+S save, Ctrl+O open, Ctrl+N new\n  G evaluate graph, M colour/shaded, R reset camera, Delete removes selected node\n  Ctrl+Shift+T toggles the Spectrum 2 light/dark theme"
    );
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    if args.version {
        println!("terrane-app {APP_VERSION}");
        return;
    }
    if args.help {
        print_help();
        return;
    }
    if args.render_out.is_some() || args.export_obj.is_some() {
        if let Err(e) = run_headless_io(&args) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(out) = &args.snapshot {
        if let Err(e) = run_snapshot(&args, out) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.bench_preview {
        if let Err(e) = run_bench(&args) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    let event_loop = match EventLoop::new() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("error: cannot create event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App {
        state: None,
        args,
        smoke_result: None,
        pixel_result: None,
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("error: event loop failed: {e}");
        std::process::exit(1);
    }
    if let Some(result) = app.smoke_result {
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
        if result["ok"] != json!(true) {
            std::process::exit(1);
        }
    }
    if let Some(result) = app.pixel_result {
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
        if result["ok"] != json!(true) {
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_panels_do_not_overlap_at_min_and_default_sizes() {
        for (w, h) in [
            (MIN_W, MIN_H),
            (DEFAULT_W as f32, DEFAULT_H as f32),
            (1920.0, 1080.0),
        ] {
            let l = layout(w, h);
            assert_eq!(l.top.x, 0.0);
            assert_eq!(l.top.y, 0.0);
            assert_eq!(l.top.w, w);
            assert_eq!(l.top.h, 48.0);
            assert_eq!(l.left.bottom(), h);
            assert_eq!(l.left.right(), l.viewport.x);
            assert_eq!(l.viewport.right(), l.right.x);
            assert_eq!(l.right.right(), w);
            assert_eq!(l.left.y, l.top.bottom());
            assert_eq!(l.right.y, l.top.bottom());
            assert_eq!(l.viewport.y, l.top.bottom());
            assert!(
                l.viewport.w >= 240.0,
                "viewport too narrow at {w}x{h}: {}",
                l.viewport.w
            );
            assert!(l.viewport.h > 400.0);
            assert!(l.left.w >= 270.0);
            assert!(l.right.w >= 320.0);
            assert!(l.graph_canvas.x == l.right.x);
            assert!(l.graph_canvas.bottom() <= h);
            for r in tool_rects(&l) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
            let tm = Metrics::comfortable();
            let mp = mask_panel_rect(&l, &tm);
            assert!(mp.x >= l.viewport.x && mp.right() <= l.viewport.right());
            assert!(mp.y >= l.viewport.y && mp.bottom() <= l.viewport.bottom());
            for (_, r) in mask_action_rects(&l, &tm) {
                assert!(r.x >= mp.x && r.right() <= mp.right());
                assert!(r.y >= mp.y && r.bottom() <= mp.bottom());
            }
            let cp = colour_panel_rect(&l, &tm);
            assert!(cp.x >= l.viewport.x && cp.right() <= l.viewport.right());
            assert!(cp.y >= mp.bottom());
            assert!(cp.y >= l.viewport.y && cp.bottom() <= l.viewport.bottom());
            for (_, r) in colour_action_rects(&l, &tm) {
                assert!(r.x >= cp.x && r.right() <= cp.right());
                assert!(r.y >= cp.y && r.bottom() <= cp.bottom());
            }
            for (_, r) in carve_action_rects(&l) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
            let ed = Editor::new_default();
            let mut ed = ed;
            ed.tool = Tool::Road;
            // The objects panel uses compact metrics below 720 px height.
            let om = panel_metrics(&ed, &l);
            for row in carve_rows(&ed, &l) {
                assert!(row.minus.y >= l.left.y && row.minus.bottom() <= l.left.bottom());
                assert!(row.plus.y >= l.left.y && row.plus.bottom() <= l.left.bottom());
            }
            for (_, r) in objects_add_action_rects(&l, &om)
                .into_iter()
                .chain(objects_csg_rects(&l, &om))
                .chain(
                    object_field_rects(&l, &om)
                        .into_iter()
                        .map(|(_, r)| (ObjectsAction::Close, r)),
                )
                .chain(std::iter::once((
                    ObjectsAction::Close,
                    objects_close_rect(&l, &om),
                )))
                .chain(std::iter::once((
                    ObjectsAction::CsgCycleTarget,
                    objects_csg_target_rect(&l, &om),
                )))
            {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
            ed.add_primitive("box").unwrap();
            for (_, r) in objects_list_rects(&ed, &l, &om) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
        }
    }

    #[test]
    fn modal_flag_opens_export_dialogs_and_exr_kind_maps_to_a_path_dialog() {
        let args = parse_args_from(&["--modal".into(), "export-map-exr".into()]).unwrap();
        assert_eq!(args.modal.as_deref(), Some("export-map-exr"));
        assert_eq!(
            modal_dialog_kind("export-map-exr"),
            Some(DialogKind::ExportMapExr)
        );
        assert_eq!(
            modal_dialog_kind("export-map16"),
            Some(DialogKind::ExportMap16)
        );
        assert_eq!(modal_dialog_kind("export-map"), Some(DialogKind::ExportMap));
        assert_eq!(modal_dialog_kind("bogus"), None);
        let m = modal_for_kind(DialogKind::ExportMapExr, None);
        assert_eq!(m.kind, ModalKind::ExportMapExr);
        assert_eq!(m.text, "map.exr");
        assert_eq!(
            modal_title(ModalKind::ExportMapExr),
            "Export map EXR (path)"
        );
        let m = modal_for_kind(
            DialogKind::ExportMapExr,
            Some(Path::new("/work/valley.terrane")),
        );
        assert_eq!(m.text, "/work/valley.map.exr");
        assert_eq!(
            dialog::suggested_name(
                DialogKind::ExportMapExr,
                Some(Path::new("/work/valley.terrane"))
            ),
            "valley-map.exr"
        );
        assert_eq!(
            dialog::suggested_name(DialogKind::ExportMapExr, None),
            "map.exr"
        );
    }

    #[test]
    fn panels_fit_without_overlap_at_min_and_default_sizes() {
        let ed = Editor::new_default();
        for (w, h) in [(MIN_W, MIN_H), (DEFAULT_W as f32, DEFAULT_H as f32)] {
            let l = layout(w, h);
            for density in [Density::Comfortable, Density::Compact] {
                let mut e = Editor::new_default();
                e.density = density;
                let tm = panel_metrics(&e, &l);
                // Docked objects panel: every control inside the panel and the
                // CSG row never collides with the close button or status row.
                let mut rects: Vec<Rect> = Vec::new();
                for (_, r) in objects_add_action_rects(&l, &tm) {
                    rects.push(r);
                }
                for (_, r) in objects_csg_rects(&l, &tm) {
                    rects.push(r);
                }
                rects.push(objects_close_rect(&l, &tm));
                rects.push(objects_csg_target_rect(&l, &tm));
                rects.push(object_name_rect(&l, &tm));
                for (_, r) in object_field_rects(&l, &tm) {
                    rects.push(r);
                }
                for (i, a) in rects.iter().enumerate() {
                    assert!(
                        a.x >= l.left.x && a.right() <= l.left.right(),
                        "{w}x{h} {density:?}: rect {i} leaves the left panel"
                    );
                    assert!(
                        a.y >= l.left.y && a.bottom() <= l.left.bottom(),
                        "{w}x{h} {density:?}: rect {i} leaves the left panel vertically"
                    );
                    for b in rects.iter().skip(i + 1) {
                        let overlap = a.x < b.right()
                            && b.x < a.right()
                            && a.y < b.bottom()
                            && b.y < a.bottom();
                        assert!(
                            !overlap,
                            "{w}x{h} {density:?}: objects panel controls overlap: {a:?} {b:?}"
                        );
                    }
                }
                // Material rows never overlap each other or the action grid.
                let mut mats: Vec<Rect> = material_list_rects(&ed, &l, &tm)
                    .into_iter()
                    .map(|(_, _, r)| r)
                    .collect();
                for (_, r) in material_action_rects(&l, &tm) {
                    mats.push(r);
                }
                for (i, a) in mats.iter().enumerate() {
                    assert!(
                        a.y >= l.left.y && a.bottom() <= l.left.bottom(),
                        "{w}x{h} {density:?}: material rect {i} leaves the panel"
                    );
                    for b in mats.iter().skip(i + 1) {
                        let overlap = a.x < b.right()
                            && b.x < a.right()
                            && a.y < b.bottom()
                            && b.y < a.bottom();
                        assert!(
                            !overlap,
                            "{w}x{h} {density:?}: material rows overlap: {a:?} {b:?}"
                        );
                    }
                }
                // Floating mask, colour and map panels stay inside the viewport
                // and never overlap each other.
                let mp = mask_panel_rect(&l, &tm);
                let cp = colour_panel_rect(&l, &tm);
                let map = map_panel_rect(&l, &tm);
                for r in [mp, cp, map] {
                    assert!(
                        r.x >= l.viewport.x && r.right() <= l.viewport.right(),
                        "{w}x{h} {density:?}: floating panel outside viewport"
                    );
                    assert!(
                        r.y >= l.viewport.y && r.bottom() <= l.viewport.bottom(),
                        "{w}x{h} {density:?}: floating panel outside viewport vertically"
                    );
                }
                assert!(
                    cp.y >= mp.bottom(),
                    "{w}x{h} {density:?}: colour overlaps mask"
                );
                let floating: Vec<Rect> = mask_action_rects(&l, &tm)
                    .into_iter()
                    .map(|(_, r)| r)
                    .chain(colour_action_rects(&l, &tm).into_iter().map(|(_, r)| r))
                    .chain(map_action_rects(&l, &tm).into_iter().map(|(_, r)| r))
                    .collect();
                for r in floating {
                    assert!(r.w > 0.0 && r.h > 0.0);
                }
            }
        }
    }

    #[test]
    fn snapshot_args_support_river_road_object_views_and_objects_panel() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default();
        ed.add_primitive("box").unwrap();
        ed.tool = Tool::River;
        ed.river_click(0.1, 0.5);
        ed.river_click(0.9, 0.5);
        ed.finish_river().unwrap();
        ed.tool = Tool::Road;
        ed.road_click(0.1, 0.2);
        ed.road_click(0.9, 0.2);
        ed.finish_road().unwrap();
        let path = dir.path().join("v5.terrane");
        ed.save(&path).unwrap();
        let base = Args {
            open: Some(path),
            width: 960,
            height: 640,
            snapshot: None,
            render_out: None,
            export_obj: None,
            max_vertices: 750_000,
            bench_preview: false,
            frames: 1,
            smoke: false,
            pixel_snapshot: None,
            select: None,
            tool: Some("river".into()),
            view: Some("objects".into()),
            mask_name: None,
            material: None,
            colour_layer: None,
            select_object: Some("box1".into()),
            objects_panel: true,
            materials_panel: false,
            map_panel: false,
            map_view: None,
            modal: None,
            select_material: None,
            prompt_panel: false,
            prompt: None,
            prompt_seed: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            theme: ThemeMode::Dark,
            version: false,
            help: false,
            workbench: false,
            density: Density::Comfortable,
        };
        let loaded = load_editor_for(&base).unwrap();
        assert_eq!(loaded.tool, Tool::River);
        assert_eq!(loaded.view_mode, ViewMode::Objects);
        assert!(loaded.objects_panel_visible());
        assert_eq!(loaded.rivers.len(), 1);
        assert_eq!(loaded.roads.len(), 1);
        assert_eq!(loaded.objects.len(), 1);
        assert_eq!(loaded.selected_object.as_deref(), Some("box1"));
        assert!(loaded.overlay_rgb().is_some());
        for (tool, view) in [("road", "river"), ("object", "road"), ("orbit", "terrain")] {
            let args = Args {
                tool: Some(tool.into()),
                view: Some(view.into()),
                select_object: None,
                objects_panel: false,
                ..base.clone()
            };
            let loaded = load_editor_for(&args).unwrap();
            assert_eq!(loaded.tool, Tool::parse(tool).unwrap());
            assert_eq!(loaded.view_mode, ViewMode::parse(view).unwrap());
            assert!(loaded.overlay_rgb().is_some() || loaded.view_mode == ViewMode::Terrain);
        }
        let mut bad = base;
        bad.view = Some("nope".into());
        assert!(load_editor_for(&bad).is_err());
        bad.view = Some("objects".into());
        bad.tool = Some("nope".into());
        assert!(load_editor_for(&bad).is_err());
    }

    #[test]
    fn snapshot_args_select_texture_view_and_colour_layer() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default();
        ed.add_colour_layer();
        let second = ed.add_colour_layer();
        let path = dir.path().join("textured.terrane");
        ed.save(&path).unwrap();
        let args = Args {
            open: Some(path),
            width: 960,
            height: 640,
            snapshot: None,
            render_out: None,
            export_obj: None,
            max_vertices: 750_000,
            bench_preview: false,
            frames: 1,
            smoke: false,
            pixel_snapshot: None,
            select: None,
            tool: None,
            view: Some("texture".into()),
            mask_name: None,
            material: None,
            colour_layer: Some(second.clone()),
            select_object: None,
            objects_panel: false,
            materials_panel: false,
            map_panel: false,
            map_view: None,
            modal: None,
            select_material: None,
            prompt_panel: false,
            prompt: None,
            prompt_seed: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            theme: ThemeMode::Dark,
            version: false,
            help: false,
            workbench: false,
            density: Density::Comfortable,
        };
        let loaded = load_editor_for(&args).unwrap();
        assert_eq!(loaded.view_mode, ViewMode::Texture);
        assert_eq!(loaded.active_colour_layer, second);
        assert_eq!(loaded.albedo.layers.len(), 2);
        assert!(loaded.overlay_rgb().is_some());
        let bad = Args {
            colour_layer: Some("missing".into()),
            ..args
        };
        assert!(load_editor_for(&bad).is_err());
    }

    #[test]
    fn snapshot_args_support_prompt_panel_and_offline_proposal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("flat.terrane");
        let hf =
            terrane_core::Heightfield::new(64, 64, 0.5, terrane_core::Meta::default()).unwrap();
        terrane_core::format::save(&path, &hf).unwrap();
        let args = Args {
            open: Some(path),
            width: 1440,
            height: 900,
            snapshot: None,
            render_out: None,
            export_obj: None,
            max_vertices: 750_000,
            bench_preview: false,
            frames: 1,
            smoke: false,
            pixel_snapshot: None,
            select: None,
            tool: None,
            view: None,
            mask_name: None,
            material: None,
            colour_layer: None,
            select_object: None,
            objects_panel: false,
            materials_panel: false,
            map_panel: false,
            map_view: None,
            modal: None,
            select_material: None,
            prompt_panel: false,
            prompt: Some("snowy mountain ridge with a river valley".into()),
            prompt_seed: Some(9),
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            theme: ThemeMode::Dark,
            version: false,
            help: false,
            workbench: false,
            density: Density::Comfortable,
        };
        let loaded = load_editor_for(&args).unwrap();
        assert!(loaded.prompt_panel_visible());
        let plan = loaded.prompt_plan.as_ref().expect("prompt proposal");
        assert_eq!(plan.source, "offline");
        assert_eq!(plan.seed, 9);
        assert_eq!(plan.preset, "mountain-river");
        assert!(plan.disclosure.contains("Offline keyword rules"));
        assert!(loaded.rivers.is_empty(), "proposal must not be applied");
        assert!(loaded.roads.is_empty());
        assert!(loaded.objects.is_empty());
        assert_eq!(loaded.undo_depth(), 0);
        assert!(!loaded.dirty);

        // Flag only opens the panel without a proposal.
        let open_only = Args {
            prompt: None,
            prompt_panel: true,
            ..args.clone()
        };
        let loaded = load_editor_for(&open_only).unwrap();
        assert!(loaded.prompt_panel_visible());
        assert!(loaded.prompt_plan.is_none());

        // Remote endpoints are rejected before any connection attempt.
        let bad = Args {
            prompt_model_endpoint: Some("http://example.com/v1/chat/completions".into()),
            ..args.clone()
        };
        assert!(load_editor_for(&bad).is_err());

        // Empty text fails clearly.
        let empty = Args {
            prompt: Some("   ".into()),
            ..args
        };
        assert!(load_editor_for(&empty).is_err());
    }

    #[test]
    fn prompt_panel_rects_fit_and_do_not_cover_top_bar() {
        for (w, h) in [(MIN_W, MIN_H), (DEFAULT_W as f32, DEFAULT_H as f32)] {
            let l = layout(w, h);
            let info_x = w - 250.0;
            for (action, r) in top_rects(w) {
                assert!(
                    r.x >= l.top.x && r.right() <= l.top.right(),
                    "top action {action:?} out of top bar"
                );
                assert!(
                    r.right() <= info_x,
                    "top action {action:?} overlaps file info at {w}x{h}: {} > {info_x}",
                    r.right()
                );
                assert!(r.bottom() <= l.top.bottom());
            }
            for (action, r) in prompt_action_rects(&l) {
                assert!(
                    r.x >= l.left.x && r.right() <= l.left.right(),
                    "prompt action {action:?} x out of left panel: {r:?}"
                );
                assert!(
                    r.y >= l.left.y && r.bottom() <= l.left.bottom(),
                    "prompt action {action:?} y out of left panel: {r:?}"
                );
            }
            let seed_y = l.left.y + 326.0 + PROMPT_DETAILS_Y;
            assert!(seed_y < l.left.bottom());
            assert!(
                wrap_prompt_text("snowy mountain ridge with a river valley", 20)
                    .iter()
                    .all(|line| line.chars().count() <= 20)
            );
            assert_eq!(wrap_prompt_text("", 20), vec![String::new()]);
        }
    }

    #[test]
    fn default_graph_nodes_fit_the_graph_canvas_at_min_size() {
        let g = crate::editor::default_graph(7);
        let l = layout(MIN_W, MIN_H);
        for node in &g.nodes {
            let r = node_rect(node, l.graph_canvas, (0.0, 0.0));
            assert!(
                r.x >= l.graph_canvas.x && r.right() <= l.graph_canvas.right(),
                "{} x overflow: {r:?} in {:?}",
                node.id,
                l.graph_canvas
            );
            assert!(
                r.y >= l.graph_canvas.y && r.bottom() <= l.graph_canvas.bottom(),
                "{} y overflow: {r:?} in {:?}",
                node.id,
                l.graph_canvas
            );
        }
        // Nodes in the default layout do not overlap each other.
        let rects: Vec<Rect> = g
            .nodes
            .iter()
            .map(|n| node_rect(n, l.graph_canvas, (0.0, 0.0)))
            .collect();
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                let a = rects[i];
                let b = rects[j];
                let overlap =
                    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
                assert!(!overlap, "nodes {i} and {j} overlap at min size");
            }
        }
    }

    #[test]
    fn full_node_palette_fits_at_min_width_and_above_selection_panel() {
        let l = layout(MIN_W, MIN_H);
        let tm = Metrics::comfortable();
        // Objects panel controls must not overlap at the minimum height.
        let mut all: Vec<Rect> = Vec::new();
        for (_, r) in objects_add_action_rects(&l, &tm) {
            all.push(r);
        }
        for (_, r) in objects_csg_rects(&l, &tm) {
            all.push(r);
        }
        all.push(objects_close_rect(&l, &tm));
        all.push(objects_csg_target_rect(&l, &tm));
        all.push(object_name_rect(&l, &tm));
        for pair in all.iter().enumerate() {
            for other in all.iter().skip(pair.0 + 1) {
                let overlap = pair.1.x < other.right()
                    && other.x < pair.1.right()
                    && pair.1.y < other.bottom()
                    && other.y < pair.1.bottom();
                assert!(
                    !overlap,
                    "objects panel controls overlap: {:?} / {:?}",
                    pair.1, other
                );
            }
        }
        let adds = add_rects(&l);
        assert_eq!(adds.len(), 11);
        for (name, r) in &adds {
            assert!(r.right() <= l.left.right() - 6.0 + 0.01, "{name}");
            assert!(r.bottom() < selected_y(&l) - 20.0, "{name}");
            assert!(l.left.contains(r.x, r.y), "{name}");
        }
        for expected in ["process", "plugin", "tile"] {
            assert!(adds.iter().any(|(n, _)| *n == expected), "{expected}");
        }
        let tops = top_rects(MIN_W);
        assert_eq!(tops.len(), 14);
        let last = tops.last().unwrap().1;
        assert!(
            last.right() <= MIN_W - 250.0,
            "last top button ends at {} and would overlap file info",
            last.right()
        );
        assert!(tops.iter().any(|(a, _)| *a == TopAction::Render));
        assert!(tops.iter().any(|(a, _)| *a == TopAction::Export));
        assert!(tops.iter().any(|(a, _)| *a == TopAction::Materials));
        assert!(tops.iter().any(|(a, _)| *a == TopAction::MapPanel));
        // No top-bar button overlaps the next one at any width.
        for w in [MIN_W, DEFAULT_W as f32, 1920.0] {
            let tops = top_rects(w);
            for pair in tops.windows(2) {
                assert!(
                    pair[0].1.right() <= pair[1].1.x,
                    "top buttons overlap at width {w}: {:?} / {:?}",
                    pair[0].0,
                    pair[1].0
                );
            }
            let last = tops.last().unwrap().1;
            assert!(
                last.right() <= w - 250.0,
                "top bar overlaps file info at {w}"
            );
        }
        assert_eq!(
            top_label(TopAction::Render, &Editor::new_default()),
            "Render"
        );
        assert_eq!(
            top_label(TopAction::Export, &Editor::new_default()),
            "Export"
        );
    }

    #[test]
    fn process_plugin_and_tile_params_are_editable_from_the_panel() {
        let mut ed = Editor::new_default();
        let l = layout(1440.0, 900.0);
        let pid = ed.add_node(palette_kind("process", 7));
        ed.selected_node = Some(pid.clone());
        let labels: Vec<String> = param_rows(&ed, &l).into_iter().map(|r| r.label).collect();
        assert_eq!(labels, vec!["operator", "iterations", "amount"]);
        adjust_param(&mut ed, &ParamAction::CycleProcess, 1.0);
        match &ed.graph.node(&pid).unwrap().kind {
            NodeKind::Process { params } => assert_eq!(params.name(), "coastal"),
            _ => panic!("process node"),
        }
        let before = process_iterations(match &ed.graph.node(&pid).unwrap().kind {
            NodeKind::Process { params } => params,
            _ => unreachable!(),
        });
        adjust_param(&mut ed, &ParamAction::ProcessIterations, 1.0);
        let after = process_iterations(match &ed.graph.node(&pid).unwrap().kind {
            NodeKind::Process { params } => params,
            _ => unreachable!(),
        });
        assert_eq!(after, before + 2);
        let before = process_amount(match &ed.graph.node(&pid).unwrap().kind {
            NodeKind::Process { params } => params,
            _ => unreachable!(),
        });
        adjust_param(&mut ed, &ParamAction::ProcessAmount, 1.0);
        let after = process_amount(match &ed.graph.node(&pid).unwrap().kind {
            NodeKind::Process { params } => params,
            _ => unreachable!(),
        });
        assert!(after > before);

        let plug = ed.add_node(palette_kind("plugin", 7));
        ed.selected_node = Some(plug.clone());
        let labels: Vec<String> = param_rows(&ed, &l).into_iter().map(|r| r.label).collect();
        assert_eq!(labels, vec!["plugin", "seed", "strength", "frequency"]);
        adjust_param(&mut ed, &ParamAction::PluginStrength, 1.0);
        adjust_param(&mut ed, &ParamAction::PluginFrequency, -1.0);
        adjust_param(&mut ed, &ParamAction::PluginSeed, 1.0);
        match &ed.graph.node(&plug).unwrap().kind {
            NodeKind::Plugin { params, .. } => {
                assert!(params.strength > 1.0);
                assert!(params.frequency < 0.05);
                assert_eq!(params.seed, 8);
            }
            _ => unreachable!(),
        }

        let tile = ed.add_node(palette_kind("tile", 7));
        ed.selected_node = Some(tile.clone());
        let labels: Vec<String> = param_rows(&ed, &l).into_iter().map(|r| r.label).collect();
        assert_eq!(labels, vec!["generator", "cols", "rows"]);
        adjust_param(&mut ed, &ParamAction::TileCols, 1.0);
        adjust_param(&mut ed, &ParamAction::TileRows, -1.0);
        match &ed.graph.node(&tile).unwrap().kind {
            NodeKind::Tile { cols, rows, .. } => assert_eq!((*cols, *rows), (3, 1)),
            _ => unreachable!(),
        }
    }

    #[test]
    fn embedded_font_covers_printable_ascii() {
        let a = crate::font::atlas();
        assert!(a.width > 0 && a.height > 0);
        assert!(a.covers_printable_ascii());
        for c in ' '..='~' {
            let g = a.glyph(crate::font::REGULAR, 14, c).unwrap();
            assert!(g.uv[0] >= 0.0 && g.uv[2] <= 1.0 && g.uv[3] <= 1.0, "{c}");
        }
        assert!(crate::font::text_width_px("Terrane", 16.0, crate::font::SEMIBOLD) > 0.0);
    }

    #[test]
    fn theme_flag_and_toggle_switch_spectrum2_roles() {
        let args = parse_args_from(&["--theme".into(), "light".into()]).unwrap();
        assert_eq!(args.theme, ThemeMode::Light);
        let bad = parse_args_from(&["--theme".into(), "sepia".into()]);
        assert!(bad.is_err());
        let mut ed = Editor::new_default();
        assert_eq!(ed.theme, ThemeMode::Dark);
        ed.theme = ed.theme.toggled();
        assert_eq!(ed.theme, ThemeMode::Light);
        assert_eq!(Theme::for_mode(ed.theme).mode, ThemeMode::Light);
        // The theme button is present and fits clear of the file info.
        for w in [MIN_W, DEFAULT_W as f32, 1920.0] {
            let tops = top_rects(w);
            assert!(tops.iter().any(|(a, _)| *a == TopAction::Theme));
            let info_x = w - 250.0;
            for (a, r) in tops {
                assert!(r.right() <= info_x, "{a:?} overlaps file info at {w}");
                assert!(r.bottom() <= 48.0);
            }
        }
        assert_eq!(top_icon(TopAction::Theme, &ed), "moon");
        ed.theme = ThemeMode::Dark;
        assert_eq!(top_icon(TopAction::Theme, &ed), "sun");
        assert_eq!(top_label(TopAction::Theme, &ed), "Light");
    }
    #[test]
    fn snapshot_args_support_materials_and_map_panel() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default();
        let added = ed.add_material_layer().unwrap();
        assert_eq!(ed.materials.len(), 6);
        let path = dir.path().join("v13.terrane");
        ed.save(&path).unwrap();
        let args = Args {
            open: Some(path),
            width: 1440,
            height: 900,
            snapshot: None,
            render_out: None,
            export_obj: None,
            max_vertices: 750_000,
            bench_preview: false,
            frames: 1,
            smoke: false,
            pixel_snapshot: None,
            select: None,
            tool: Some("protect".into()),
            view: None,
            mask_name: None,
            material: None,
            colour_layer: None,
            select_object: None,
            objects_panel: false,
            materials_panel: true,
            map_panel: true,
            map_view: Some("sediment".into()),
            modal: None,
            select_material: Some(added.clone()),
            prompt_panel: false,
            prompt: None,
            prompt_seed: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            theme: ThemeMode::Dark,
            version: false,
            help: false,
            workbench: false,
            density: Density::Comfortable,
        };
        let loaded = load_editor_for(&args).unwrap();
        assert!(loaded.show_materials_panel);
        assert!(loaded.show_map_panel);
        assert_eq!(loaded.map_view, editor::MapView::Sediment);
        assert_eq!(loaded.active_material, added);
        assert_eq!(loaded.tool, Tool::Protect);
        assert_eq!(loaded.materials.len(), 6);
        assert_eq!(loaded.pads.len(), 0);
        // Bad map view and material names are errors.
        let mut bad = args.clone();
        bad.map_view = Some("bogus".into());
        assert!(load_editor_for(&bad).is_err());
        let mut bad = args.clone();
        bad.select_material = Some("nope".into());
        assert!(load_editor_for(&bad).is_err());
        // Panel geometry stays inside the frame at the minimum and default sizes.
        for (w, h) in [(MIN_W, MIN_H), (DEFAULT_W as f32, DEFAULT_H as f32)] {
            let l = layout(w, h);
            let ed = &loaded;
            let tm = panel_metrics(ed, &l);
            for (_, _, r) in material_list_rects(ed, &l, &tm) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
            for (_, r) in material_action_rects(&l, &tm) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
            let mp = map_panel_rect(&l, &tm);
            assert!(mp.x >= l.viewport.x && mp.right() <= l.viewport.right());
            assert!(mp.y >= l.viewport.y && mp.bottom() <= l.viewport.bottom());
            let prev = map_preview_rect(&l, &tm);
            assert!(prev.x >= mp.x && prev.right() <= mp.right());
            assert!(prev.y >= mp.y && prev.bottom() <= mp.bottom());
            for (_, r) in map_action_rects(&l, &tm) {
                assert!(r.x >= mp.x && r.right() <= mp.right());
                assert!(r.y >= mp.y && r.bottom() <= mp.bottom());
            }
        }
        // The thumbnail atlas contains the map preview and layer weight cells.
        let atlas = build_thumb_atlas(&loaded);
        assert_eq!(atlas.len(), 512 * 512 * 4);
        assert!(atlas
            .chunks_exact(4)
            .any(|p| p[0] != 32 || p[1] != 36 || p[2] != 42));
        // Material toggles and map toggles are reflected in the top bar.
        assert!(!top_icon(TopAction::Materials, &loaded).is_empty());
        assert_eq!(top_label(TopAction::MapPanel, &loaded), "Map");
        assert_eq!(top_label(TopAction::Materials, &loaded), "Materials");
    }

    /// Spectrum 2 rebuild: the desktop layout follows 25tonsna's mockup
    /// (left column 1/5, centre viewport 1/2, right node-graph column 3/10,
    /// 48px top bar) and the theme uses the generated S2 tokens.
    #[test]
    fn spectrum2_layout_matches_mockup_proportions() {
        let l = layout(1440.0, 900.0);
        assert_eq!(l.top.h, 48.0);
        assert!((l.left.w - 288.0).abs() < 0.5, "left {}", l.left.w);
        assert!(
            (l.viewport.w - 720.0).abs() < 0.5,
            "viewport {}",
            l.viewport.w
        );
        assert!((l.right.w - 432.0).abs() < 0.5, "right {}", l.right.w);
        assert_eq!(l.left.right(), l.viewport.x);
        assert_eq!(l.viewport.right(), l.right.x);
        assert_eq!(l.right.right(), 1440.0);
        // Minimum window: columns clamp and never overlap.
        let m = layout(MIN_W, MIN_H);
        assert!(m.left.w >= 270.0 && m.right.w >= 400.0 && m.viewport.w >= 280.0);
        assert!(m.left.right() <= m.viewport.x + 0.01 && m.viewport.right() <= m.right.x + 0.01);
        // Wide window keeps the 20/50/30 split.
        let wide = layout(1920.0, 1080.0);
        assert!((wide.left.w - 384.0).abs() < 0.5);
        assert!((wide.right.w - 576.0).abs() < 0.5);
        // Theme constants are the S2 desktop scale.
        assert_eq!(theme::FONT_BODY, 14.0);
        assert_eq!(theme::FONT_TITLE_SMALL, 18.0);
        assert_eq!(theme::RADIUS_MEDIUM, 8.0);
        assert_eq!(theme::SPACE_2, 8.0);
    }
}
