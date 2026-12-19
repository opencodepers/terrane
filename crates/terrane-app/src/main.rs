//! Terrane editor: native window (winit + wgpu), orbit camera, live terrain
//! preview, node graph editor, mask, splat and colour/texture editing, brush
//! tools, river/road carving, mesh objects, undo/redo, render/export and
//! `.terrane` project schema v2 files. Also provides offscreen snapshot,
//! preview benchmark and headless render/export modes.

mod editor;
mod font;
mod ui;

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
use ui::{col, col_a, colours, UiRenderer};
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
    let top_h = 48.0;
    let left_w = 292.0_f32.min(w * 0.30);
    let right_w = 420.0_f32.min(w * 0.42);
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
    let graph_canvas = Rect {
        x: right.x,
        y: top_h + 28.0,
        w: right.w,
        h: right.h - 28.0,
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
            y: l.left.y + 30.0 + i as f32 * 21.0,
            w: l.left.w - 24.0,
            h: 19.0,
        })
        .collect()
}

fn slider_rects(l: &Layout) -> (Rect, Rect) {
    let w = l.left.w - 24.0;
    (
        Rect {
            x: l.left.x + 12.0,
            y: l.left.y + 268.0,
            w,
            h: 8.0,
        },
        Rect {
            x: l.left.x + 12.0,
            y: l.left.y + 304.0,
            w,
            h: 8.0,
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
}

fn carve_action_rects(l: &Layout) -> Vec<(CarveAction, Rect)> {
    let cw = ((l.left.w - 24.0 - 6.0) / 2.0).max(1.0);
    [
        CarveAction::Finish,
        CarveAction::UndoPoint,
        CarveAction::Cancel,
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
    Place,
    Remove,
    ToggleSnap,
    RotMinus,
    RotPlus,
    ScaleMinus,
    ScalePlus,
    OffsetMinus,
    OffsetPlus,
}

const OBJECTS_ACTIONS: [ObjectsAction; 13] = [
    ObjectsAction::AddBox,
    ObjectsAction::AddCylinder,
    ObjectsAction::AddCone,
    ObjectsAction::ImportObj,
    ObjectsAction::Place,
    ObjectsAction::Remove,
    ObjectsAction::ToggleSnap,
    ObjectsAction::RotMinus,
    ObjectsAction::RotPlus,
    ObjectsAction::ScaleMinus,
    ObjectsAction::ScalePlus,
    ObjectsAction::OffsetMinus,
    ObjectsAction::OffsetPlus,
];

fn objects_action_y(l: &Layout) -> f32 {
    l.left.bottom() - 24.0 - 7.0 * 24.0
}

fn objects_action_rects(l: &Layout) -> Vec<(ObjectsAction, Rect)> {
    let cw = ((l.left.w - 24.0 - 6.0) / 2.0).max(1.0);
    let y0 = objects_action_y(l);
    OBJECTS_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let row = i / 2;
            let col = i % 2;
            (
                *action,
                Rect {
                    x: l.left.x + 12.0 + col as f32 * (cw + 6.0),
                    y: y0 + row as f32 * 24.0,
                    w: cw,
                    h: 21.0,
                },
            )
        })
        .collect()
}

fn objects_list_rects(editor: &Editor, l: &Layout) -> Vec<(String, Rect)> {
    let start = l.left.y + 350.0;
    let end = objects_action_y(l) - 8.0;
    let max_rows = (((end - start) / 22.0).floor() as usize).max(1);
    editor
        .objects
        .iter()
        .take(max_rows)
        .enumerate()
        .map(|(i, o)| {
            (
                o.name.clone(),
                Rect {
                    x: l.left.x + 12.0,
                    y: start + i as f32 * 22.0,
                    w: l.left.w - 24.0,
                    h: 20.0,
                },
            )
        })
        .collect()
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
        ObjectsAction::Place => "Place (click)".into(),
        ObjectsAction::Remove => "Remove".into(),
        ObjectsAction::ToggleSnap => match sel {
            Some(o) if o.snap_to_terrain => "Snap: on".into(),
            Some(_) => "Snap: off".into(),
            None => "Snap: -".into(),
        },
        ObjectsAction::RotMinus => "Rot -15".into(),
        ObjectsAction::RotPlus => "Rot +15".into(),
        ObjectsAction::ScaleMinus => "Scale -".into(),
        ObjectsAction::ScalePlus => "Scale +".into(),
        ObjectsAction::OffsetMinus => "Offset -1".into(),
        ObjectsAction::OffsetPlus => "Offset +1".into(),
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
    Invert,
    Blur,
    AddMaskNode,
    AddMaskOp,
}

const MASK_ACTIONS: [MaskAction; 10] = [
    MaskAction::CycleView,
    MaskAction::CycleMask,
    MaskAction::CycleMaterial,
    MaskAction::Assign,
    MaskAction::GenNoise,
    MaskAction::GenHeight,
    MaskAction::Invert,
    MaskAction::Blur,
    MaskAction::AddMaskNode,
    MaskAction::AddMaskOp,
];

fn mask_panel_rect(l: &Layout) -> Rect {
    Rect {
        x: l.viewport.x + 12.0,
        y: l.viewport.y + 12.0,
        w: (l.viewport.w - 24.0).clamp(60.0, 420.0),
        h: 26.0 + 5.0 * 28.0 + 10.0,
    }
}

fn mask_action_rects(l: &Layout) -> Vec<(MaskAction, Rect)> {
    let p = mask_panel_rect(l);
    let cw = ((p.w - 24.0 - 6.0) / 2.0).max(1.0);
    MASK_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let row = i / 2;
            let col = i % 2;
            (
                *action,
                Rect {
                    x: p.x + 12.0 + col as f32 * (cw + 6.0),
                    y: p.y + 26.0 + row as f32 * 28.0,
                    w: cw,
                    h: 24.0,
                },
            )
        })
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

fn colour_panel_rect(l: &Layout) -> Rect {
    let mp = mask_panel_rect(l);
    Rect {
        x: mp.x,
        y: mp.bottom() + 8.0,
        w: mp.w,
        h: 26.0 + 6.0 * 28.0 + 10.0,
    }
}

fn colour_action_rects(l: &Layout) -> Vec<(ColourAction, Rect)> {
    let p = colour_panel_rect(l);
    let cw = ((p.w - 24.0 - 6.0) / 2.0).max(1.0);
    COLOUR_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let row = i / 2;
            let col = i % 2;
            (
                *action,
                Rect {
                    x: p.x + 12.0 + col as f32 * (cw + 6.0),
                    y: p.y + 26.0 + row as f32 * 28.0,
                    w: cw,
                    h: 24.0,
                },
            )
        })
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
    Render,
    Export,
}

const TOP_ACTIONS: [TopAction; 11] = [
    TopAction::New,
    TopAction::Open,
    TopAction::Save,
    TopAction::Clear,
    TopAction::Undo,
    TopAction::Redo,
    TopAction::Mode,
    TopAction::Eval,
    TopAction::Prompt,
    TopAction::Render,
    TopAction::Export,
];

fn top_rects(width: f32) -> Vec<(TopAction, Rect)> {
    // Compact widths keep all 11 actions clear of the file info at 960 px;
    // wider windows use the roomier set.
    let (widths, mut x) = if width < 1100.0 {
        (
            vec![
                40.0, 44.0, 44.0, 48.0, 42.0, 42.0, 60.0, 40.0, 56.0, 58.0, 56.0,
            ],
            116.0,
        )
    } else {
        (
            vec![
                60.0, 64.0, 64.0, 68.0, 64.0, 64.0, 84.0, 58.0, 74.0, 72.0, 72.0,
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
                y: 9.0,
                w,
                h: 30.0,
            },
        ));
        x += w + 6.0;
    }
    out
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
        TopAction::Render => "Render",
        TopAction::Export => "Export",
    }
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
    26.0 + n as f32 * 16.0 + 8.0
}

fn node_rect(node: &Node, canvas: Rect, pan: (f32, f32)) -> Rect {
    Rect {
        x: canvas.x + 12.0 + node.x + pan.0,
        y: canvas.y + 12.0 + node.y + pan.1,
        w: 156.0,
        h: node_height(node),
    }
}

fn port_pos(
    node: &Node,
    canvas: Rect,
    pan: (f32, f32),
    is_output: bool,
    index: usize,
) -> (f32, f32) {
    let r = node_rect(node, canvas, pan);
    let y = r.y + 34.0 + index as f32 * 16.0;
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
    Render,
    Export,
}

#[derive(Clone, Debug)]
struct Modal {
    kind: ModalKind,
    text: String,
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
    Prompt(PromptAction),
    Viewport,
}

fn hit_test(editor: &Editor, l: &Layout, pan: (f32, f32), x: f32, y: f32) -> Hit {
    for (action, r) in top_rects(l.w) {
        if r.contains(x, y) {
            return Hit::Top(action);
        }
    }
    for (action, r) in mask_action_rects(l) {
        if r.contains(x, y) {
            return Hit::Mask(action);
        }
    }
    for (action, r) in colour_action_rects(l) {
        if r.contains(x, y) {
            return Hit::Colour(action);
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
        if matches!(editor.tool, Tool::River | Tool::Road) {
            for (action, r) in carve_action_rects(l) {
                if r.contains(x, y) {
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
        if editor.objects_panel_visible() {
            for (name, r) in objects_list_rects(editor, l) {
                if r.contains(x, y) {
                    return Hit::ObjectList(name);
                }
            }
            for (action, r) in objects_action_rects(l) {
                if r.contains(x, y) {
                    return Hit::ObjectsAction(action);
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
    encoder: &mut wgpu::CommandEncoder,
    target_view: &wgpu::TextureView,
    target_w: u32,
    target_h: u32,
) {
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
    let snow = col(colours::SNOW);
    let shallow = col(colours::SHALLOW);
    let meridian = col(colours::MERIDIAN);
    let rock = col(colours::ROCK);
    let ink = col(colours::INK);
    let deep = col(colours::DEEP);
    let sea = col(colours::SEA);
    let amber = col(colours::AMBER);
    let flow = col(colours::FLOW);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);

    // Viewport image.
    let vp = l.viewport.scaled(s);
    ui.image(vp.x, vp.y, vp.w, vp.h);
    ui.rect_outline(vp.x, vp.y, vp.w, vp.h, s, sea);

    // Viewport hints and brush cursor.
    let hint = if vp.w >= 500.0 * s {
        "Right-drag orbit  Wheel zoom  Shift+pan  1-0 tools  Enter finish path  V view  Ctrl+Z undo"
    } else {
        "Drag orbit  Wheel zoom  Shift+drag pan"
    };
    ui.text_clipped(
        vp.x + 10.0 * s,
        vp.y + vp.h - 18.0 * s,
        vp.w - 20.0 * s,
        hint,
        1.0 * s,
        col_a(colours::SNOW, 0.72),
    );
    if let Some((px, py)) = pointer {
        if l.viewport.contains(px, py) && editor.tool != Tool::Orbit {
            let brush_tool = !matches!(editor.tool, Tool::River | Tool::Road | Tool::Object);
            if brush_tool {
                let r = editor.brush_radius * l.viewport.w * 0.55;
                ui.circle_outline(px * s, py * s, r * s, 1.5 * s, meridian, 28);
            }
            ui.rect(px * s - 3.0 * s, py * s - 0.5 * s, 6.0 * s, 1.0 * s, snow);
            ui.rect(px * s - 0.5 * s, py * s - 3.0 * s, 1.0 * s, 6.0 * s, snow);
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

    // Mask and splat panel inside the viewport.
    let mp = mask_panel_rect(l);
    let mpr = mp.scaled(s);
    ui.rect(mpr.x, mpr.y, mpr.w, mpr.h, col_a(colours::DEEP, 0.94));
    ui.rect_outline(mpr.x, mpr.y, mpr.w, mpr.h, s, sea);
    ui.text(
        (mp.x + 10.0) * s,
        (mp.y + 7.0) * s,
        "MASKS / SPLATS",
        2.0 * s,
        shallow,
    );
    for (action, r) in mask_action_rects(l) {
        let rr = r.scaled(s);
        let bg = if hover(r) {
            col(colours::SHALLOW)
        } else if matches!(
            action,
            MaskAction::CycleView | MaskAction::CycleMask | MaskAction::CycleMaterial
        ) {
            sea
        } else {
            deep
        };
        ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
        ui.rect_outline(rr.x, rr.y, rr.w, rr.h, s, col(colours::SEA));
        let label = mask_action_label(action, editor);
        ui.text_clipped(
            rr.x + 5.0 * s,
            rr.y + 6.0 * s,
            rr.w - 10.0 * s,
            &label,
            1.0 * s,
            snow,
        );
    }

    // Colour and texture stack panel inside the viewport.
    let cp = colour_panel_rect(l);
    let cpr = cp.scaled(s);
    ui.rect(cpr.x, cpr.y, cpr.w, cpr.h, col_a(colours::DEEP, 0.94));
    ui.rect_outline(cpr.x, cpr.y, cpr.w, cpr.h, s, sea);
    ui.text(
        (cp.x + 10.0) * s,
        (cp.y + 7.0) * s,
        &format!(
            "COLOUR / TEXTURE  rough {:.2}  layers {}",
            editor.albedo.roughness.base,
            editor.albedo.layers.len()
        ),
        2.0 * s,
        shallow,
    );
    for (action, r) in colour_action_rects(l) {
        let rr = r.scaled(s);
        let bg = if hover(r) {
            col(colours::SHALLOW)
        } else if matches!(
            action,
            ColourAction::CycleLayer | ColourAction::CycleBlend | ColourAction::CycleTexture
        ) {
            sea
        } else {
            deep
        };
        ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
        ui.rect_outline(rr.x, rr.y, rr.w, rr.h, s, col(colours::SEA));
        let label = colour_action_label(action, editor);
        ui.text_clipped(
            rr.x + 5.0 * s,
            rr.y + 6.0 * s,
            rr.w - 10.0 * s,
            &label,
            1.0 * s,
            snow,
        );
    }

    // Top bar.
    let top = l.top.scaled(s);
    ui.rect(top.x, top.y, top.w, top.h, deep);
    ui.rect(top.x, top.bottom() - s, top.w, s, sea);
    ui.rect(12.0 * s, 14.0 * s, 4.0 * s, 20.0 * s, meridian);
    ui.text(22.0 * s, 14.0 * s, "TERRANE", 2.0 * s, snow);
    ui.text(
        22.0 * s,
        32.0 * s,
        &format!("v{APP_VERSION}"),
        1.0 * s,
        shallow,
    );
    for (action, r) in top_rects(l.w) {
        let rr = r.scaled(s);
        let active = (matches!(action, TopAction::Mode) && editor.shaded)
            || (matches!(action, TopAction::Prompt) && editor.prompt_panel_visible());
        let bg = if active {
            col(colours::MERIDIAN)
        } else if hover(r) {
            col(colours::SHALLOW)
        } else {
            sea
        };
        ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
        ui.rect_outline(
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            s,
            if active { meridian } else { col(colours::DEEP) },
        );
        let label = top_label(action, editor);
        let tw = font::text_width(label, 2.0 * s);
        ui.text(
            rr.x + (rr.w - tw) * 0.5,
            rr.y + (rr.h - 14.0 * s) * 0.5,
            label,
            2.0 * s,
            if active { ink } else { snow },
        );
    }
    // Top-right file info.
    let file_name = editor
        .file_path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("untitled.terrane");
    let info_x = l.w - 250.0;
    ui.text_clipped(info_x * s, 10.0 * s, 238.0 * s, file_name, 1.0 * s, snow);
    ui.text(
        info_x * s,
        24.0 * s,
        &format!(
            "{}x{}  undo {}  redo {}",
            editor.heightfield.width,
            editor.heightfield.height,
            editor.undo_depth(),
            editor.redo_depth()
        ),
        1.0 * s,
        shallow,
    );

    // Left panel.
    let left = l.left.scaled(s);
    ui.rect(left.x, left.y, left.w, left.h, deep);
    ui.rect(left.right() - s, left.y, s, left.h, sea);
    ui.text(12.0 * s, (l.left.y + 9.0) * s, "TOOLS", 2.0 * s, shallow);
    for (i, r) in tool_rects(l).iter().enumerate() {
        let tool = Tool::ALL[i];
        let rr = r.scaled(s);
        let active = editor.tool == tool;
        let bg = if active || hover(*r) {
            col(colours::SEA)
        } else {
            deep
        };
        ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
        ui.rect_outline(
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            s,
            if active { meridian } else { col(colours::SEA) },
        );
        draw_tool_icon(
            ui,
            tool,
            (r.x + 20.0) * s,
            (r.y + 9.5) * s,
            s,
            if active { meridian } else { shallow },
        );
        ui.text(
            (r.x + 38.0) * s,
            (r.y + 2.0) * s,
            tool.label(),
            2.0 * s,
            snow,
        );
        ui.text_right(
            (r.right() - 8.0) * s,
            (r.y + 7.0) * s,
            tool.shortcut(),
            1.0 * s,
            rock,
        );
    }
    // Sliders.
    let (r_rad, r_str) = slider_rects(l);
    draw_slider(
        ui,
        l,
        s,
        "Radius",
        editor.brush_radius,
        0.02,
        0.5,
        r_rad,
        meridian,
        sea,
        snow,
        shallow,
    );
    draw_slider(
        ui,
        l,
        s,
        "Strength",
        editor.brush_strength,
        0.01,
        1.0,
        r_str,
        meridian,
        sea,
        snow,
        shallow,
    );
    if editor.prompt_panel_visible() {
        draw_prompt_panel(ui, editor, l, s, pointer);
    } else if matches!(editor.tool, Tool::River | Tool::Road) {
        let title = if editor.tool == Tool::River {
            format!("RIVER TOOL  {} pt", editor.river_points.len())
        } else {
            format!("ROAD TOOL  {} pt", editor.road_points.len())
        };
        ui.text(12.0 * s, (l.left.y + 326.0) * s, &title, 2.0 * s, shallow);
        for (action, r) in carve_action_rects(l) {
            let rr = r.scaled(s);
            let bg = if hover(r) {
                col(colours::SHALLOW)
            } else if action == CarveAction::Finish {
                sea
            } else {
                deep
            };
            ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
            ui.rect_outline(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                s,
                if action == CarveAction::Finish {
                    meridian
                } else {
                    col(colours::SEA)
                },
            );
            let label = match action {
                CarveAction::Finish => "Finish (Enter)",
                CarveAction::UndoPoint => "Undo point",
                CarveAction::Cancel => "Cancel (Esc)",
            };
            let tw = font::text_width(label, 2.0 * s);
            ui.text(
                rr.x + (rr.w - tw) * 0.5,
                rr.y + (rr.h - 14.0 * s) * 0.5,
                label,
                2.0 * s,
                snow,
            );
        }
        for row in carve_rows(editor, l) {
            let y = row.minus.y - 1.0;
            ui.text_clipped(
                12.0 * s,
                (y + 4.0) * s,
                (l.left.w - 150.0) * s,
                row.label,
                1.0 * s,
                shallow,
            );
            ui.text_right(
                (row.minus.x - 6.0) * s,
                (y + 4.0) * s,
                &row.value,
                1.0 * s,
                snow,
            );
            for (r, label) in [(&row.minus, "-"), (&row.plus, "+")] {
                let rr = r.scaled(s);
                ui.rect(
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    if hover(*r) {
                        col(colours::SHALLOW)
                    } else {
                        sea
                    },
                );
                ui.rect_outline(rr.x, rr.y, rr.w, rr.h, s, col(colours::DEEP));
                let tw = font::text_width(label, 2.0 * s);
                ui.text(
                    rr.x + (rr.w - tw) * 0.5,
                    rr.y + (rr.h - 14.0 * s) * 0.5,
                    label,
                    2.0 * s,
                    snow,
                );
            }
        }
    } else if editor.objects_panel_visible() {
        ui.text(
            12.0 * s,
            (l.left.y + 326.0) * s,
            &format!(
                "OBJECTS  {}  {}",
                editor.objects.len(),
                editor
                    .selected_object
                    .clone()
                    .unwrap_or_else(|| "none".to_string())
            ),
            2.0 * s,
            shallow,
        );
        for (name, r) in objects_list_rects(editor, l) {
            let rr = r.scaled(s);
            let selected = editor.selected_object.as_deref() == Some(name.as_str());
            let bg = if selected {
                sea
            } else if hover(r) {
                col(colours::SHALLOW)
            } else {
                deep
            };
            ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
            ui.rect_outline(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                s,
                if selected {
                    meridian
                } else {
                    col(colours::SEA)
                },
            );
            if let Some(o) = editor.objects.iter().find(|o| o.name == name) {
                let label = format!(
                    "{}  {}  ({:.2},{:.2})",
                    o.name,
                    o.kind.as_str(),
                    o.position[0],
                    o.position[1]
                );
                ui.text_clipped(
                    rr.x + 6.0 * s,
                    rr.y + 5.0 * s,
                    rr.w - 12.0 * s,
                    &label,
                    1.0 * s,
                    snow,
                );
            }
        }
        let info = editor
            .selected_object
            .as_ref()
            .and_then(|n| editor.objects.iter().find(|o| &o.name == n))
            .map(|o| {
                format!(
                    "{} rot {:.0} scale {:.2} off {:.1} {}",
                    o.name,
                    o.rotation_deg,
                    o.scale,
                    o.offset_m,
                    if o.snap_to_terrain { "snap" } else { "free" }
                )
            })
            .unwrap_or_else(|| "Add an object or Import OBJ.".to_string());
        ui.text_clipped(
            12.0 * s,
            (objects_action_y(l) - 20.0) * s,
            (l.left.w - 24.0) * s,
            &info,
            1.0 * s,
            rock,
        );
        for (action, r) in objects_action_rects(l) {
            let rr = r.scaled(s);
            let bg = if hover(r) {
                col(colours::SHALLOW)
            } else if action == ObjectsAction::Place && editor.tool == Tool::Object {
                sea
            } else {
                deep
            };
            ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
            ui.rect_outline(rr.x, rr.y, rr.w, rr.h, s, col(colours::SEA));
            let label = objects_action_label(action, editor);
            ui.text_clipped(
                rr.x + 5.0 * s,
                rr.y + 4.0 * s,
                rr.w - 10.0 * s,
                &label,
                1.0 * s,
                snow,
            );
        }
    } else {
        ui.text(
            12.0 * s,
            (l.left.y + 326.0) * s,
            "NODE GRAPH",
            2.0 * s,
            shallow,
        );
        for (i, (name, r)) in add_rects(l).iter().enumerate() {
            let rr = r.scaled(s);
            let active = name == &"evaluate";
            let bg = if active || hover(*r) {
                col(colours::SEA)
            } else {
                deep
            };
            ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
            ui.rect_outline(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                s,
                if active { meridian } else { col(colours::SEA) },
            );
            let label = match *name {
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
            let tw = font::text_width(label, 2.0 * s);
            ui.text(
                rr.x + (rr.w - tw) * 0.5,
                rr.y + (rr.h - 14.0 * s) * 0.5,
                label,
                2.0 * s,
                snow,
            );
            let _ = i;
        }
        ui.text(
            12.0 * s,
            (l.left.y + 512.0) * s,
            "SELECTED NODE",
            2.0 * s,
            shallow,
        );
        if editor.selected_node.is_some() {
            let dr = delete_rect(l);
            let drr = dr.scaled(s);
            ui.rect(
                drr.x,
                drr.y,
                drr.w,
                drr.h,
                if hover(dr) {
                    col(colours::EROSION)
                } else {
                    sea
                },
            );
            ui.rect_outline(drr.x, drr.y, drr.w, drr.h, s, col(colours::EROSION));
            let tw = font::text_width("Delete", 2.0 * s);
            ui.text(
                drr.x + (drr.w - tw) * 0.5,
                drr.y + (drr.h - 14.0 * s) * 0.5,
                "Delete",
                2.0 * s,
                snow,
            );
        }
        let sel_y = selected_y(l);
        if let Some(id) = &editor.selected_node {
            if let Some(node) = editor.graph.node(id) {
                let title = format!("{id}  {}", node_title(&node.kind));
                ui.text_clipped(
                    12.0 * s,
                    sel_y * s,
                    (l.left.w - 24.0) * s,
                    &title,
                    2.0 * s,
                    snow,
                );
                let rows = param_rows(editor, l);
                for row in &rows {
                    let y = row.minus.y - 1.0;
                    ui.text_clipped(
                        12.0 * s,
                        (y + 4.0) * s,
                        (l.left.w - 150.0) * s,
                        &row.label,
                        1.0 * s,
                        shallow,
                    );
                    ui.text_right(
                        (row.minus.x - 6.0) * s,
                        (y + 4.0) * s,
                        &row.value,
                        1.0 * s,
                        snow,
                    );
                    if row.action.is_some() {
                        for (r, label) in [(&row.minus, "-"), (&row.plus, "+")] {
                            let rr = r.scaled(s);
                            ui.rect(
                                rr.x,
                                rr.y,
                                rr.w,
                                rr.h,
                                if hover(*r) {
                                    col(colours::SHALLOW)
                                } else {
                                    sea
                                },
                            );
                            ui.rect_outline(rr.x, rr.y, rr.w, rr.h, s, col(colours::DEEP));
                            let tw = font::text_width(label, 2.0 * s);
                            ui.text(
                                rr.x + (rr.w - tw) * 0.5,
                                rr.y + (rr.h - 14.0 * s) * 0.5,
                                label,
                                2.0 * s,
                                snow,
                            );
                        }
                    }
                }
            }
        } else {
            ui.text(
                12.0 * s,
                (sel_y + 4.0) * s,
                "Click a node to edit it.",
                1.0 * s,
                rock,
            );
        }
    }
    // Status line.
    ui.text_clipped(
        12.0 * s,
        (l.left.bottom() - 20.0) * s,
        (l.left.w - 24.0) * s,
        &editor.status,
        1.0 * s,
        shallow,
    );

    // Right panel: node graph.
    let right = l.right.scaled(s);
    ui.rect(right.x, right.y, right.w, right.h, ink);
    ui.rect(right.x, right.y, right.w, 28.0 * s, deep);
    ui.rect(right.x, right.y + 28.0 * s - s, right.w, s, sea);
    ui.text(
        (l.right.x + 12.0) * s,
        (l.right.y + 6.0) * s,
        "NODE GRAPH",
        2.0 * s,
        shallow,
    );
    let counts = format!(
        "{} nodes  {} links",
        editor.graph.nodes.len(),
        editor.graph.connections.len()
    );
    ui.text_right(
        (l.right.right() - 12.0) * s,
        (l.right.y + 10.0) * s,
        &counts,
        1.0 * s,
        rock,
    );
    let canvas = l.graph_canvas;
    // Subtle grid dots.
    let mut gx = canvas.x + 20.0;
    while gx < canvas.right() {
        let mut gy = canvas.y + 20.0;
        while gy < canvas.bottom() {
            ui.rect(gx * s, gy * s, s, s, col_a(colours::ROCK, 0.18));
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
    // Nodes.
    for node in &editor.graph.nodes {
        let r = node_rect(node, canvas, graph_pan);
        if r.bottom() < canvas.y || r.y > canvas.bottom() {
            continue;
        }
        let rr = r.scaled(s);
        let selected = editor.selected_node.as_deref() == Some(node.id.as_str());
        ui.rect(rr.x, rr.y, rr.w, rr.h, deep);
        ui.rect(rr.x, rr.y, rr.w, 24.0 * s, sea);
        ui.rect_outline(
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            if selected { 2.0 * s } else { s },
            if selected {
                meridian
            } else {
                col(colours::ROCK_DARK)
            },
        );
        ui.text_clipped(
            (r.x + 8.0) * s,
            (r.y + 5.0) * s,
            (r.w - 44.0) * s,
            node_title(&node.kind),
            2.0 * s,
            snow,
        );
        ui.text_right(
            (r.right() - 6.0) * s,
            (r.y + 9.0) * s,
            &node.id,
            1.0 * s,
            rock,
        );
        for (i, port) in node.kind.inputs().iter().enumerate() {
            let (px, py) = port_pos(node, canvas, graph_pan, false, i);
            let c = col(editor::port_colour(port.ty));
            ui.rect((px - 5.0) * s, (py - 5.0) * s, 10.0 * s, 10.0 * s, ink);
            ui.rect((px - 4.0) * s, (py - 4.0) * s, 8.0 * s, 8.0 * s, c);
            ui.text((r.x + 12.0) * s, (py - 4.0) * s, &port.name, 1.0 * s, snow);
        }
        for (i, port) in node.kind.outputs().iter().enumerate() {
            let (px, py) = port_pos(node, canvas, graph_pan, true, i);
            let c = col(editor::port_colour(port.ty));
            ui.rect((px - 5.0) * s, (py - 5.0) * s, 10.0 * s, 10.0 * s, ink);
            ui.rect((px - 4.0) * s, (py - 4.0) * s, 8.0 * s, 8.0 * s, c);
            let tw = font::text_width(&port.name, 1.0 * s);
            ui.text(
                (r.right() - 12.0) * s - tw,
                (py - 4.0) * s,
                &port.name,
                1.0 * s,
                snow,
            );
        }
    }
    // Port type legend in graph header.
    let legend_y = (l.right.y + 10.0) * s;
    let _ = legend_y;
    // Small legend at bottom of graph canvas.
    let legend = "heightfield  scalar  mask  mask field";
    ui.text(
        (canvas.x + 10.0) * s,
        (canvas.bottom() - 16.0) * s,
        legend,
        1.0 * s,
        col_a(colours::ROCK, 0.9),
    );
    let _ = (amber, flow);

    // Modal dialog.
    if let Some(m) = modal {
        ui.rect(0.0, 0.0, l.w * s, l.h * s, col_a(colours::INK, 0.78));
        let bw = 560.0_f32.min(l.w - 80.0);
        let bh = 132.0;
        let bx = (l.w - bw) * 0.5;
        let by = (l.h - bh) * 0.5;
        let br = Rect {
            x: bx,
            y: by,
            w: bw,
            h: bh,
        }
        .scaled(s);
        ui.rect(br.x, br.y, br.w, br.h, deep);
        ui.rect_outline(br.x, br.y, br.w, br.h, 2.0 * s, meridian);
        let title = match m.kind {
            ModalKind::Open => "Open project",
            ModalKind::Save => "Save project",
            ModalKind::ImportObj => "Import OBJ (path)",
            ModalKind::Render => "Render PNG (path)",
            ModalKind::Export => "Export OBJ (path)",
        };
        ui.text((bx + 20.0) * s, (by + 16.0) * s, title, 2.0 * s, snow);
        let field = Rect {
            x: bx + 20.0,
            y: by + 46.0,
            w: bw - 40.0,
            h: 34.0,
        }
        .scaled(s);
        ui.rect(field.x, field.y, field.w, field.h, ink);
        ui.rect_outline(field.x, field.y, field.w, field.h, s, sea);
        ui.text_clipped(
            field.x + 10.0 * s,
            field.y + 9.0 * s,
            field.w - 20.0 * s,
            &format!("{}_", m.text),
            2.0 * s,
            snow,
        );
        ui.text(
            (bx + 20.0) * s,
            (by + 94.0) * s,
            "Enter: confirm   Esc: cancel",
            1.0 * s,
            shallow,
        );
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
    let snow = col(colours::SNOW);
    let shallow = col(colours::SHALLOW);
    let meridian = col(colours::MERIDIAN);
    let rock = col(colours::ROCK);
    let ink = col(colours::INK);
    let deep = col(colours::DEEP);
    let sea = col(colours::SEA);
    let amber = col(colours::AMBER);
    let hover = |r: Rect| pointer.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
    let top = l.left.y + 326.0;
    let x = l.left.x + 12.0;
    let w = l.left.w - 24.0;

    ui.text(
        x * s,
        (top + 4.0) * s,
        "PROMPT TO HEIGHTMAP",
        2.0 * s,
        shallow,
    );

    // Description field.
    let text_box = Rect {
        x,
        y: top + PROMPT_TEXT_Y,
        w,
        h: PROMPT_TEXT_H,
    };
    let tbr = text_box.scaled(s);
    ui.rect(tbr.x, tbr.y, tbr.w, tbr.h, ink);
    ui.rect_outline(tbr.x, tbr.y, tbr.w, tbr.h, s, sea);
    let text_size = 1.4;
    let text_chars = ((w - 12.0) / font::text_width("n", text_size * s).max(1.0))
        .floor()
        .max(8.0) as usize;
    let shown = if editor.prompt_text.is_empty() {
        "type a description..._".to_string()
    } else {
        format!("{}_", editor.prompt_text)
    };
    let text_colour = if editor.prompt_text.is_empty() {
        rock
    } else {
        snow
    };
    for (i, line) in wrap_prompt_text(&shown, text_chars)
        .into_iter()
        .take(3)
        .enumerate()
    {
        ui.text_clipped(
            tbr.x + 6.0 * s,
            (text_box.y + 5.0 + i as f32 * 14.0) * s,
            (w - 12.0) * s,
            &line,
            text_size * s,
            text_colour,
        );
    }

    // Seed row with -/+ buttons.
    ui.text(
        x * s,
        (top + PROMPT_SEED_Y + 3.0) * s,
        &format!("seed: {}", editor.prompt_seed),
        1.2 * s,
        shallow,
    );
    ui.text_right(
        (l.left.x + l.left.w - 72.0) * s,
        (top + PROMPT_SEED_Y + 5.0) * s,
        "EDIT",
        1.0 * s,
        rock,
    );
    for (action, r) in prompt_action_rects(l) {
        if matches!(action, PromptAction::SeedMinus | PromptAction::SeedPlus) {
            let rr = r.scaled(s);
            ui.rect(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if hover(r) { col(colours::SHALLOW) } else { sea },
            );
            ui.rect_outline(rr.x, rr.y, rr.w, rr.h, s, col(colours::DEEP));
            let label = prompt_action_label(action);
            let tw = font::text_width(label, 2.0 * s);
            ui.text(
                rr.x + (rr.w - tw) * 0.5,
                rr.y + (rr.h - 14.0 * s) * 0.5,
                label,
                2.0 * s,
                snow,
            );
        }
    }
    ui.text(
        x * s,
        (top + PROMPT_HINT_Y) * s,
        "Type to edit text. Enter: propose or accept.",
        1.0 * s,
        rock,
    );

    // Action buttons.
    let has_plan = editor.prompt_plan.is_some();
    let has_text = !editor.prompt_text.trim().is_empty();
    for (action, r) in prompt_action_rects(l) {
        if matches!(action, PromptAction::SeedMinus | PromptAction::SeedPlus) {
            continue;
        }
        let rr = r.scaled(s);
        let enabled = match action {
            PromptAction::Propose => has_text,
            PromptAction::Accept => has_plan,
            PromptAction::Edit => has_text,
            PromptAction::Reject => has_plan,
            _ => true,
        };
        let primary = matches!(
            action,
            PromptAction::Propose | PromptAction::Accept | PromptAction::Edit
        );
        let bg = if enabled && (hover(r) || action == PromptAction::Accept) {
            sea
        } else {
            deep
        };
        ui.rect(rr.x, rr.y, rr.w, rr.h, bg);
        ui.rect_outline(
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            s,
            if enabled && primary {
                meridian
            } else {
                col(colours::SEA)
            },
        );
        let label = prompt_action_label(action);
        ui.text_clipped(
            rr.x + 5.0 * s,
            rr.y + 5.0 * s,
            rr.w - 10.0 * s,
            label,
            1.2 * s,
            if enabled { snow } else { rock },
        );
    }

    // Proposal details: disclosure, parameters, graph summary and steps.
    let detail_x = x;
    let bottom = l.left.bottom() - 26.0;
    let max_chars = ((w / font::text_width("n", 1.0 * s).max(1.0)).floor() as usize).max(8);
    let line_h = 12.5;
    let mut y = top + PROMPT_DETAILS_Y;
    macro_rules! put {
        ($text:expr, $colour:expr) => {{
            let text = $text;
            for line in wrap_prompt_text(&text, max_chars) {
                if y + line_h > bottom {
                    break;
                }
                ui.text_clipped(detail_x * s, y * s, w * s, &line, 1.0 * s, $colour);
                y += line_h;
            }
        }};
    }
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
        put!(source, amber);
        put!(plan.disclosure.clone(), snow);
        put!(
            format!("preset: {}  seed: {}", plan.preset, plan.seed),
            snow
        );
        if plan.keywords.is_empty() {
            put!("keywords: (from model)", shallow);
        } else {
            put!(format!("keywords: {}", plan.keywords.join(", ")), shallow);
        }
        put!(
            format!(
                "graph: {} nodes, {} links, {} steps",
                plan.graph.nodes.len(),
                plan.graph.connections.len(),
                plan.steps.len()
            ),
            snow
        );
        put!(
            format!(
                "rivers {}  roads {}  objects {}  materials {}",
                plan.rivers.len(),
                plan.roads.len(),
                plan.objects.len(),
                plan.materials.len()
            ),
            shallow
        );
        y += 4.0;
        put!("PROPOSED STEPS (not applied yet):", amber);
        for (i, step) in plan.steps.iter().enumerate() {
            put!(format!("{}. {}", i + 1, step), snow);
        }
    } else {
        put!("No proposal yet.", amber);
        put!("Describe a terrain, then press Propose. Examples:", shallow);
        for example in [
            "snowy mountain ridge with a river valley",
            "desert dunes",
            "coastal cliffs with beach",
            "rolling hills with a road over the pass",
            "volcanic crater lake",
        ] {
            put!(format!("- {example}"), snow);
        }
        y += 4.0;
        put!(
            "Nothing changes until you press Accept. Reject or editing text discards the proposal.",
            col_a(colours::ROCK, 0.95)
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_slider(
    ui: &mut UiRenderer,
    l: &Layout,
    s: f32,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    track: Rect,
    accent: [f32; 4],
    track_bg: [f32; 4],
    text: [f32; 4],
    dim: [f32; 4],
) {
    let block_y = track.y - 24.0;
    ui.text((l.left.x + 12.0) * s, block_y * s, label, 2.0 * s, dim);
    ui.text_right(
        (l.left.right() - 12.0) * s,
        block_y * s,
        &format!("{value:.2}"),
        2.0 * s,
        text,
    );
    let tr = track.scaled(s);
    ui.rect(tr.x, tr.y, tr.w, tr.h, track_bg);
    let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
    ui.rect(tr.x, tr.y, tr.w * t, tr.h, accent);
    let kx = tr.x + tr.w * t;
    ui.rect(
        kx - 4.0 * s,
        tr.y - 4.0 * s,
        8.0 * s,
        tr.h + 8.0 * s,
        col(colours::SNOW),
    );
}

fn draw_tool_icon(ui: &mut UiRenderer, tool: Tool, cx: f32, cy: f32, s: f32, c: [f32; 4]) {
    let t = 1.6 * s;
    match tool {
        Tool::Orbit => {
            ui.circle_outline(cx, cy, 7.0 * s, t, c, 20);
            ui.line(cx - 9.0 * s, cy, cx + 9.0 * s, cy, t, c);
            ui.disc(cx, cy, 2.0 * s, c);
        }
        Tool::Raise => {
            ui.line(cx, cy + 7.0 * s, cx, cy - 7.0 * s, t, c);
            ui.line(cx, cy - 7.0 * s, cx - 4.0 * s, cy - 3.0 * s, t, c);
            ui.line(cx, cy - 7.0 * s, cx + 4.0 * s, cy - 3.0 * s, t, c);
            ui.line(cx - 6.0 * s, cy + 7.0 * s, cx + 6.0 * s, cy + 7.0 * s, t, c);
        }
        Tool::Lower => {
            ui.line(cx, cy - 7.0 * s, cx, cy + 7.0 * s, t, c);
            ui.line(cx, cy + 7.0 * s, cx - 4.0 * s, cy + 3.0 * s, t, c);
            ui.line(cx, cy + 7.0 * s, cx + 4.0 * s, cy + 3.0 * s, t, c);
            ui.line(cx - 6.0 * s, cy - 7.0 * s, cx + 6.0 * s, cy - 7.0 * s, t, c);
        }
        Tool::Smooth => {
            for row in [-4.0f32, 0.0, 4.0] {
                let y = cy + row * s;
                ui.line(cx - 8.0 * s, y, cx - 4.0 * s, y - 2.0 * s, t, c);
                ui.line(cx - 4.0 * s, y - 2.0 * s, cx, y, t, c);
                ui.line(cx, y, cx + 4.0 * s, y + 2.0 * s, t, c);
                ui.line(cx + 4.0 * s, y + 2.0 * s, cx + 8.0 * s, y, t, c);
            }
        }
        Tool::Flatten => {
            ui.line(cx - 8.0 * s, cy, cx + 8.0 * s, cy, t, c);
            ui.line(cx - 8.0 * s, cy - 5.0 * s, cx + 8.0 * s, cy - 5.0 * s, t, c);
            ui.line(cx - 8.0 * s, cy + 5.0 * s, cx + 8.0 * s, cy + 5.0 * s, t, c);
        }
        Tool::PaintMask => {
            ui.circle_outline(cx, cy, 7.0 * s, t, c, 20);
            ui.disc(cx, cy, 3.0 * s, c);
            ui.line(cx + 5.0 * s, cy + 5.0 * s, cx + 9.0 * s, cy + 9.0 * s, t, c);
        }
        Tool::PaintSplat => {
            for (dx, dy) in [(-5.0f32, -5.0), (5.0, -5.0), (-5.0, 5.0), (5.0, 5.0)] {
                ui.rect(
                    cx + (dx - 3.0) * s,
                    cy + (dy - 3.0) * s,
                    6.0 * s,
                    6.0 * s,
                    c,
                );
            }
        }
        Tool::River => {
            ui.line(cx - 9.0 * s, cy - 4.0 * s, cx - 3.0 * s, cy + 2.0 * s, t, c);
            ui.line(cx - 3.0 * s, cy + 2.0 * s, cx + 3.0 * s, cy - 2.0 * s, t, c);
            ui.line(cx + 3.0 * s, cy - 2.0 * s, cx + 9.0 * s, cy + 5.0 * s, t, c);
            ui.line(cx - 9.0 * s, cy + 2.0 * s, cx + 9.0 * s, cy + 2.0 * s, t, c);
        }
        Tool::Road => {
            ui.line(cx - 9.0 * s, cy + 4.0 * s, cx - 2.0 * s, cy - 4.0 * s, t, c);
            ui.line(cx - 2.0 * s, cy - 4.0 * s, cx + 8.0 * s, cy - 4.0 * s, t, c);
            ui.line(cx - 9.0 * s, cy + 4.0 * s, cx + 8.0 * s, cy + 4.0 * s, t, c);
            ui.line(cx - 4.0 * s, cy + 4.0 * s, cx - 4.0 * s, cy, t, c);
            ui.line(cx + 1.0 * s, cy + 4.0 * s, cx + 1.0 * s, cy, t, c);
        }
        Tool::Object => {
            ui.line(cx - 7.0 * s, cy - 3.0 * s, cx, cy - 8.0 * s, t, c);
            ui.line(cx, cy - 8.0 * s, cx + 7.0 * s, cy - 3.0 * s, t, c);
            ui.line(cx + 7.0 * s, cy - 3.0 * s, cx + 7.0 * s, cy + 4.0 * s, t, c);
            ui.line(cx + 7.0 * s, cy + 4.0 * s, cx, cy + 8.0 * s, t, c);
            ui.line(cx, cy + 8.0 * s, cx - 7.0 * s, cy + 4.0 * s, t, c);
            ui.line(cx - 7.0 * s, cy + 4.0 * s, cx - 7.0 * s, cy - 3.0 * s, t, c);
            ui.line(cx - 7.0 * s, cy - 3.0 * s, cx + 7.0 * s, cy + 4.0 * s, t, c);
        }
    }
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
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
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
    select: Option<String>,
    tool: Option<String>,
    view: Option<String>,
    mask_name: Option<String>,
    material: Option<String>,
    colour_layer: Option<String>,
    objects_panel: bool,
    prompt_panel: bool,
    prompt: Option<String>,
    prompt_seed: Option<u64>,
    prompt_model_endpoint: Option<String>,
    prompt_model: Option<String>,
    backend: String,
    version: bool,
    help: bool,
}

fn parse_args() -> Result<Args, String> {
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
        select: None,
        tool: None,
        view: None,
        mask_name: None,
        material: None,
        colour_layer: None,
        objects_panel: false,
        prompt_panel: false,
        prompt: None,
        prompt_seed: None,
        prompt_model_endpoint: None,
        prompt_model: None,
        backend: "auto".to_string(),
        version: false,
        help: false,
    };
    let mut it = std::env::args().skip(1);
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
            "--select" => args.select = Some(it.next().ok_or("--select needs a node id")?),
            "--tool" => args.tool = Some(it.next().ok_or("--tool needs a name")?),
            "--view" => args.view = Some(it.next().ok_or("--view needs a value")?),
            "--mask-name" => args.mask_name = Some(it.next().ok_or("--mask-name needs a name")?),
            "--material" => args.material = Some(it.next().ok_or("--material needs a name")?),
            "--colour-layer" => {
                args.colour_layer = Some(it.next().ok_or("--colour-layer needs a name")?)
            }
            "--objects-panel" => args.objects_panel = true,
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
    if args.objects_panel {
        editor.show_objects_panel = true;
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

fn run_snapshot(args: &Args, out: &Path) -> Result<(), String> {
    let started = Instant::now();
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
    let (target_tex, target_view) = create_offscreen_target(&device, args.width, args.height);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("snapshot encoder"),
    });
    let mut uploaded_rev = u64::MAX;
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
        None,
        &mut uploaded_rev,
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
    preview_scale: f32,
    refine_stage: u8,
    last_interaction: Instant,
    modifiers: ModifiersState,
    adapter_name: String,
    backend_name: String,
    smoke: Option<SmokeState>,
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
        match modal.kind {
            ModalKind::Save => {
                if let Err(e) = self.editor.save(&path) {
                    self.editor.status = format!("Save failed: {e}");
                }
            }
            ModalKind::Open => {
                if let Err(e) = self.editor.open(&path) {
                    self.editor.status = format!("Open failed: {e}");
                }
            }
            ModalKind::ImportObj => {
                if let Err(e) = self.editor.import_obj(&path) {
                    self.editor.status = format!("Import failed: {e}");
                }
            }
            ModalKind::Render => match self.editor.render_png(&path, 1280, 800) {
                Ok(()) => self.editor.status = format!("Rendered {}", path.display()),
                Err(e) => self.editor.status = format!("Render failed: {e}"),
            },
            ModalKind::Export => match self.editor.export_obj_file(&path, 750_000) {
                Ok(()) => self.editor.status = format!("Exported {}", path.display()),
                Err(e) => self.editor.status = format!("Export failed: {e}"),
            },
        }
        self.mark_interacting();
    }

    fn top_action(&mut self, action: TopAction) {
        match action {
            TopAction::New => {
                self.editor.new_project();
                self.mark_interacting();
            }
            TopAction::Open => {
                let text = self
                    .editor
                    .file_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "project.terrane".to_string());
                self.modal = Some(Modal {
                    kind: ModalKind::Open,
                    text,
                });
            }
            TopAction::Save => {
                if let Some(path) = self.editor.file_path.clone() {
                    if let Err(e) = self.editor.save(&path) {
                        self.editor.status = format!("Save failed: {e}");
                    }
                    self.mark_interacting();
                } else {
                    self.modal = Some(Modal {
                        kind: ModalKind::Save,
                        text: "project.terrane".to_string(),
                    });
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
            TopAction::Render => {
                let text = self
                    .editor
                    .file_path
                    .as_ref()
                    .map(|p| p.with_extension("png").display().to_string())
                    .unwrap_or_else(|| "render.png".to_string());
                self.modal = Some(Modal {
                    kind: ModalKind::Render,
                    text,
                });
            }
            TopAction::Export => {
                let text = self
                    .editor
                    .file_path
                    .as_ref()
                    .map(|p| p.with_extension("obj").display().to_string())
                    .unwrap_or_else(|| "terrain.obj".to_string());
                self.modal = Some(Modal {
                    kind: ModalKind::Export,
                    text,
                });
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
            Hit::ObjectList(name) => {
                self.editor.select_object(&name);
                self.editor.status = format!("Selected object {name}");
                self.mark_interacting();
            }
            Hit::ObjectsAction(action) => self.objects_action(action),
            Hit::Prompt(action) => self.prompt_action(action),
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

    fn carve_action(&mut self, action: CarveAction) {
        let river = self.editor.tool == Tool::River;
        match action {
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
                let base = self
                    .editor
                    .file_path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|d| d.join("model.obj").display().to_string())
                    .unwrap_or_else(|| "model.obj".to_string());
                self.modal = Some(Modal {
                    kind: ModalKind::ImportObj,
                    text: base,
                });
                Ok(())
            }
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
            ObjectsAction::RotMinus => match &selected_obj {
                Some(o) => self.editor.move_object(
                    &o.name,
                    None,
                    Some(o.rotation_deg - 15.0),
                    None,
                    None,
                    None,
                ),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::RotPlus => match &selected_obj {
                Some(o) => self.editor.move_object(
                    &o.name,
                    None,
                    Some(o.rotation_deg + 15.0),
                    None,
                    None,
                    None,
                ),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::ScaleMinus => match &selected_obj {
                Some(o) => self.editor.move_object(
                    &o.name,
                    None,
                    None,
                    Some((o.scale * 0.9).max(0.05)),
                    None,
                    None,
                ),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::ScalePlus => match &selected_obj {
                Some(o) => self.editor.move_object(
                    &o.name,
                    None,
                    None,
                    Some((o.scale * 1.1).min(1000.0)),
                    None,
                    None,
                ),
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::OffsetMinus => match &selected_obj {
                Some(o) => {
                    self.editor
                        .move_object(&o.name, None, None, None, Some(o.offset_m - 1.0), None)
                }
                None => Err("no object selected".to_string()),
            },
            ObjectsAction::OffsetPlus => match &selected_obj {
                Some(o) => {
                    self.editor
                        .move_object(&o.name, None, None, None, Some(o.offset_m + 1.0), None)
                }
                None => Err("no object selected".to_string()),
            },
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
                "6" => self.editor.tool = Tool::PaintMask,
                "7" => self.editor.tool = Tool::PaintSplat,
                "8" => self.editor.tool = Tool::River,
                "9" => self.editor.tool = Tool::Road,
                "0" => {
                    self.editor.tool = Tool::Object;
                    self.editor.show_objects_panel = true;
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
            &mut encoder,
            &view,
            self.config.width,
            self.config.height,
        );
        self.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}

struct App {
    state: Option<WindowState>,
    args: Args,
    smoke_result: Option<serde_json::Value>,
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
        let preview_scale = if self.args.smoke { 0.5 } else { 1.0 };
        let refine_stage = 2;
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
            modal: None,
            last_uploaded_rev: u64::MAX,
            preview_scale,
            refine_stage,
            last_interaction: Instant::now(),
            modifiers: ModifiersState::empty(),
            adapter_name: info.name.clone(),
            backend_name: format!("{:?}", info.backend),
            smoke,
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
        if state.smoke.is_some() {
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
Options:\n  --open PATH          Open a .terrane project at startup\n  --width N            Window or snapshot width (default {DEFAULT_W})\n  --height N           Window or snapshot height (default {DEFAULT_H})\n  --backend NAME       auto, vulkan or gl (default auto)\n  --snapshot PATH      Render the editor UI offscreen to a PNG and exit
  --render-out PATH    Headless: render the project terrain to a PNG and exit (size from --width/--height)
  --export-obj PATH    Headless: export the project terrain (and objects) as OBJ and exit
  --max-vertices N     Vertex budget for --export-obj (default 750000)\n  --select ID          Select a graph node in snapshot mode\n  --tool NAME          orbit, raise, lower, smooth, flatten, mask, splat, river, road or object\n  --view NAME          terrain, mask, splat, texture, river, road or objects viewport view\n  --mask-name NAME     Active mask layer for mask view and painting\n  --material NAME      Active splat material for assignment and painting\n  --colour-layer NAME  Active albedo layer in the Colour panel (Texture view)\n  --objects-panel      Show the Objects panel in the left panel (snapshot or window)\n  --prompt-panel       Show the Prompt panel in the left panel (snapshot or window)\n  --prompt TEXT        Type TEXT in the Prompt panel and propose a plan (offline by default)\n  --prompt-seed N      Seed for the Prompt proposal (default 7)\n  --prompt-model-endpoint URL  Explicit loopback OpenAI-compatible endpoint for the Prompt panel\n  --prompt-model NAME  Model name sent to the Prompt endpoint (default local-model)\n  --bench-preview      Benchmark the offscreen preview path and exit\n  --frames N           Frame count for --smoke or --bench-preview\n  --smoke              Open the window, render a few frames, test brush/undo, exit\n  --version            Print the version\n  --help               Print this help\n\n\
Controls:\n  Right-drag orbit, Shift+right-drag pan, wheel zoom, 1-7 tools, V cycles view\n  Left-drag paints height, mask or splat with the active brush, or orbits with Orbit\n  Graph: drag nodes, drag from a port to a port to connect, right-click a link to delete\n  Ctrl+Z undo, Ctrl+Shift+Z / Ctrl+Y redo, Ctrl+S save, Ctrl+O open, Ctrl+N new\n  G evaluate graph, M colour/shaded, R reset camera, Delete removes selected node"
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
            let mp = mask_panel_rect(&l);
            assert!(mp.x >= l.viewport.x && mp.right() <= l.viewport.right());
            assert!(mp.y >= l.viewport.y && mp.bottom() <= l.viewport.bottom());
            for (_, r) in mask_action_rects(&l) {
                assert!(r.x >= mp.x && r.right() <= mp.right());
                assert!(r.y >= mp.y && r.bottom() <= mp.bottom());
            }
            let cp = colour_panel_rect(&l);
            assert!(cp.x >= l.viewport.x && cp.right() <= l.viewport.right());
            assert!(cp.y >= mp.bottom());
            assert!(cp.y >= l.viewport.y && cp.bottom() <= l.viewport.bottom());
            for (_, r) in colour_action_rects(&l) {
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
            for row in carve_rows(&ed, &l) {
                assert!(row.minus.y >= l.left.y && row.minus.bottom() <= l.left.bottom());
                assert!(row.plus.y >= l.left.y && row.plus.bottom() <= l.left.bottom());
            }
            for (_, r) in objects_action_rects(&l) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
            }
            ed.add_primitive("box").unwrap();
            for (_, r) in objects_list_rects(&ed, &l) {
                assert!(r.x >= l.left.x && r.right() <= l.left.right());
                assert!(r.y >= l.left.y && r.bottom() <= l.left.bottom());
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
            select: None,
            tool: Some("river".into()),
            view: Some("objects".into()),
            mask_name: None,
            material: None,
            colour_layer: None,
            objects_panel: true,
            prompt_panel: false,
            prompt: None,
            prompt_seed: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            version: false,
            help: false,
        };
        let loaded = load_editor_for(&base).unwrap();
        assert_eq!(loaded.tool, Tool::River);
        assert_eq!(loaded.view_mode, ViewMode::Objects);
        assert!(loaded.objects_panel_visible());
        assert_eq!(loaded.rivers.len(), 1);
        assert_eq!(loaded.roads.len(), 1);
        assert_eq!(loaded.objects.len(), 1);
        assert!(loaded.overlay_rgb().is_some());
        for (tool, view) in [("road", "river"), ("object", "road"), ("orbit", "terrain")] {
            let args = Args {
                tool: Some(tool.into()),
                view: Some(view.into()),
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
            select: None,
            tool: None,
            view: Some("texture".into()),
            mask_name: None,
            material: None,
            colour_layer: Some(second.clone()),
            objects_panel: false,
            prompt_panel: false,
            prompt: None,
            prompt_seed: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            version: false,
            help: false,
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
            select: None,
            tool: None,
            view: None,
            mask_name: None,
            material: None,
            colour_layer: None,
            objects_panel: false,
            prompt_panel: false,
            prompt: Some("snowy mountain ridge with a river valley".into()),
            prompt_seed: Some(9),
            prompt_model_endpoint: None,
            prompt_model: None,
            backend: "auto".into(),
            version: false,
            help: false,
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
        assert_eq!(tops.len(), 11);
        let last = tops.last().unwrap().1;
        assert!(
            last.right() <= MIN_W - 8.0,
            "last top button ends at {}",
            last.right()
        );
        assert!(tops.iter().any(|(a, _)| *a == TopAction::Render));
        assert!(tops.iter().any(|(a, _)| *a == TopAction::Export));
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
    fn bitmap_font_covers_printable_ascii() {
        let a = crate::font::atlas();
        assert!(!a.is_empty());
        for c in ' '..='~' {
            let uv = crate::font::glyph_uv(c);
            assert!(uv[0] >= 0.0 && uv[2] <= 1.0 && uv[3] <= 1.0, "{c}");
        }
        assert!(crate::font::text_width("Terrane", 2.0) > 0.0);
    }
}
