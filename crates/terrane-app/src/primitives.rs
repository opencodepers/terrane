//! Spectrum 2 primitive component library for the desktop editor.
//!
//! Every primitive is drawn from Tier 2 (semantic) and Tier 3 (component)
//! tokens through [`Metrics`] and the generated `T2_*` colour constants.
//! Sizes come from the metrics, never from literals in the drawing code.
//! Each primitive reserves its label row, measures its text with the font
//! atlas and truncates with an ellipsis; a truncated label shows a tooltip on
//! hover. The same primitive names and shapes exist in `web/src/s2.css`
//! (Button, ActionButton, TextField, NumberField, Slider, Switch, Checkbox,
//! Tabs, SegmentedControl, Badge, Tooltip, Card, NodeCard, PanelHeader,
//! Toolbar, StatusBar, Table, Toast, Dialog, Disclosure, SplitPane, List).

#![allow(clippy::too_many_arguments)]

use crate::font;
use crate::spectrum_tokens as st;
use crate::theme::{Metrics, Theme, ThemeMode, WEIGHT_REGULAR, WEIGHT_SEMIBOLD};
use crate::ui::{col4, UiRenderer};

/// Light/dark selection for a Tier 2 colour role pair.
fn tc(t: &Theme, light: [u8; 4], dark: [u8; 4]) -> [f32; 4] {
    col4(if t.mode == ThemeMode::Light {
        light
    } else {
        dark
    })
}

/// Measured label fitting: return the text that fits `max_w` and whether it
/// was truncated. Uses the same font atlas the renderer draws with.
pub fn fit_label(text: &str, max_w: f32, size: f32, weight: u8) -> (String, bool) {
    if max_w <= 0.0 {
        return (String::new(), !text.is_empty());
    }
    if font::text_width_px(text, size, weight) <= max_w {
        return (text.to_string(), false);
    }
    let ell = font::text_width_px("...", size, weight);
    if ell >= max_w {
        return ("...".to_string(), true);
    }
    let mut out = String::new();
    let mut w = 0.0f32;
    for ch in text.chars() {
        let cw = font::text_width_px(&ch.to_string(), size, weight);
        if w + cw + ell > max_w {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push_str("...");
    (out, true)
}

/// State of an interactive control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ctl {
    /// Pointer is over the control.
    pub hovered: bool,
    /// Pointer button is down on the control.
    pub down: bool,
    /// Keyboard focus ring is shown.
    pub focused: bool,
    /// Control accepts input.
    pub enabled: bool,
    /// Control is selected / checked.
    pub selected: bool,
}

impl Ctl {
    /// Enabled, resting control.
    pub fn on() -> Self {
        Self {
            enabled: true,
            ..Default::default()
        }
    }
    /// Enabled disabled-style control.
    pub fn off() -> Self {
        Self::default()
    }
    /// Hover state.
    pub fn hover(mut self) -> Self {
        self.hovered = true;
        self
    }
    /// Down state.
    pub fn down(mut self) -> Self {
        self.down = true;
        self
    }
    /// Keyboard focus.
    pub fn focus(mut self) -> Self {
        self.focused = true;
        self
    }
    /// Selected / checked.
    pub fn selected(mut self) -> Self {
        self.selected = true;
        self
    }
}

/// Button emphasis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// Neutral / secondary button with a fill and hairline border.
    Secondary,
    /// Primary button on the neutral emphasis fill.
    Primary,
    /// Quiet button: transparent until hover or down.
    Quiet,
    /// Accent fill (generate / call to action).
    Accent,
    /// Negative (destructive) fill.
    Negative,
}

/// Badge tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Neutral.
    Neutral,
    /// Accent.
    Accent,
    /// Positive.
    Positive,
    /// Notice.
    Notice,
    /// Negative.
    Negative,
    /// Informative.
    Info,
}

/// Draw the S2 focus indicator around a scaled rect.
fn focus_ring(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
) {
    let gap = m.focus_gap * s;
    let th = m.focus_width * s;
    ui.rounded_rect_outline(
        x - gap - th,
        y - gap - th,
        w + 2.0 * (gap + th),
        h + 2.0 * (gap + th),
        r + gap + th,
        th,
        col4(t.focus_outline),
    );
}

/// S2 Tooltip anchored below `(x, y)` (logical units, top centre).
pub fn tooltip(ui: &mut UiRenderer, t: &Theme, m: &Metrics, s: f32, x: f32, y: f32, text: &str) {
    let size = m.font_small * s;
    let pad_x = m.gap_l * s;
    let pad_y = m.gap_m * s;
    let full = ui.text_width_px(text, size, WEIGHT_REGULAR);
    let w = full + 2.0 * pad_x;
    let h = size * m.line_ui + 2.0 * pad_y;
    let bx = (x * s - w * 0.5).max(m.gap_xs * s);
    let by = y * s;
    let tip_fill = tc(t, st::T2_SURFACE_INVERSE_LIGHT, st::T2_SURFACE_INVERSE_DARK);
    ui.rounded_rect(bx, by, w, h, m.radius_small * s, tip_fill);
    ui.text_left_in(
        bx + pad_x,
        by,
        h,
        text,
        size,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_ON_EMPHASIS_LIGHT, st::T2_INK_ON_EMPHASIS_DARK),
    );
}

/// Button colour roles: (fill, border, label, icon).
fn button_colours(
    t: &Theme,
    kind: ButtonKind,
    ctl: Ctl,
) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let clear = [0.0, 0.0, 0.0, 0.0];
    let ink = tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK);
    let disabled_bg = tc(
        t,
        st::T2_SURFACE_DISABLED_LIGHT,
        st::T2_SURFACE_DISABLED_DARK,
    );
    let disabled_ink = tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK);
    let border_disabled = tc(t, st::T2_BORDER_DISABLED_LIGHT, st::T2_BORDER_DISABLED_DARK);
    if !ctl.enabled {
        return match kind {
            ButtonKind::Quiet => (clear, clear, disabled_ink, disabled_ink),
            ButtonKind::Primary => (disabled_bg, disabled_bg, disabled_ink, disabled_ink),
            _ => (disabled_bg, border_disabled, disabled_ink, disabled_ink),
        };
    }
    match kind {
        ButtonKind::Primary => {
            let fill = if ctl.down {
                col4(t.btn_primary_active)
            } else if ctl.hovered {
                col4(t.btn_primary_hover)
            } else {
                tc(t, st::T2_SURFACE_INVERSE_LIGHT, st::T2_SURFACE_INVERSE_DARK)
            };
            let fg = tc(t, st::T2_INK_ON_EMPHASIS_LIGHT, st::T2_INK_ON_EMPHASIS_DARK);
            (fill, fill, fg, fg)
        }
        ButtonKind::Accent => {
            let fill = if ctl.down {
                tc(
                    t,
                    st::T2_SURFACE_ACCENT_DOWN_LIGHT,
                    st::T2_SURFACE_ACCENT_DOWN_DARK,
                )
            } else if ctl.hovered {
                tc(
                    t,
                    st::T2_SURFACE_ACCENT_HOVER_LIGHT,
                    st::T2_SURFACE_ACCENT_HOVER_DARK,
                )
            } else {
                tc(t, st::T2_SURFACE_ACCENT_LIGHT, st::T2_SURFACE_ACCENT_DARK)
            };
            let fg = tc(t, st::T2_INK_ON_ACCENT_LIGHT, st::T2_INK_ON_ACCENT_DARK);
            (fill, fill, fg, fg)
        }
        ButtonKind::Negative => {
            let fill = if ctl.hovered || ctl.down {
                tc(
                    t,
                    st::T2_SURFACE_NEGATIVE_HOVER_LIGHT,
                    st::T2_SURFACE_NEGATIVE_HOVER_DARK,
                )
            } else {
                tc(
                    t,
                    st::T2_SURFACE_NEGATIVE_LIGHT,
                    st::T2_SURFACE_NEGATIVE_DARK,
                )
            };
            let fg = tc(t, st::T2_INK_ON_ACCENT_LIGHT, st::T2_INK_ON_ACCENT_DARK);
            (fill, fill, fg, fg)
        }
        ButtonKind::Quiet => {
            let fill = if ctl.down {
                tc(t, st::T2_SURFACE_DOWN_LIGHT, st::T2_SURFACE_DOWN_DARK)
            } else if ctl.hovered {
                tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK)
            } else {
                clear
            };
            let icon = tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK);
            (fill, clear, ink, icon)
        }
        ButtonKind::Secondary => {
            if ctl.selected {
                let fill = tc(
                    t,
                    st::T2_SURFACE_ACCENT_SUBTLE_LIGHT,
                    st::T2_SURFACE_ACCENT_SUBTLE_DARK,
                );
                let fg = tc(t, st::T2_INK_ACCENT_LIGHT, st::T2_INK_ACCENT_DARK);
                let b = tc(t, st::T2_BORDER_ACCENT_LIGHT, st::T2_BORDER_ACCENT_DARK);
                return (fill, b, fg, fg);
            }
            let fill = if ctl.down {
                tc(t, st::T2_SURFACE_DOWN_LIGHT, st::T2_SURFACE_DOWN_DARK)
            } else if ctl.hovered {
                tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK)
            } else {
                tc(t, st::T2_SURFACE_LAYER_2_LIGHT, st::T2_SURFACE_LAYER_2_DARK)
            };
            let b = tc(t, st::T2_BORDER_DEFAULT_LIGHT, st::T2_BORDER_DEFAULT_DARK);
            (fill, b, ink, ink)
        }
    }
}

/// S2 Button (pill). Returns true when the label was truncated.
pub fn button(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    label: Option<&str>,
    icon: Option<&str>,
    kind: ButtonKind,
    ctl: Ctl,
) -> bool {
    if lw <= 0.0 || lh <= 0.0 {
        return false;
    }
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let (fill, border, fg, icon_fg) = button_colours(t, kind, ctl);
    let radius = (m.radius_pill * s).min(h * 0.5);
    ui.rounded_rect(x, y, w, h, radius, fill);
    if border[3] > 0.0
        && !matches!(
            kind,
            ButtonKind::Primary | ButtonKind::Accent | ButtonKind::Negative
        )
    {
        ui.rounded_rect_outline(x, y, w, h, radius, m.border_hairline * s, border);
    }
    let size = m.font_ui * s;
    let icon_size = m.icon_size * s;
    let gap = m.gap_s * s;
    // S2 pill padding, reduced only as far as needed to keep the measured
    // label whole inside a tight toolbar slot (never below the 4px gap).
    let need = match label {
        Some(lbl) => {
            ui.text_width_px(lbl, size, WEIGHT_SEMIBOLD)
                + if icon.is_some() { icon_size + gap } else { 0.0 }
                + m.gap_xs * s
        }
        None => 0.0,
    };
    let pad = if label.is_some() {
        (m.pill_edge * s).min(((w - need) * 0.5).max(m.gap_s * s))
    } else {
        m.pill_edge * s
    };
    let mut truncated = false;
    match (icon, label) {
        (Some(ic), Some(lbl)) => {
            let max_text = (w - 2.0 * pad - icon_size - gap).max(0.0);
            let (shown, cut) = fit_label(lbl, max_text, size, WEIGHT_SEMIBOLD);
            truncated = cut;
            let tw = ui.text_width_px(&shown, size, WEIGHT_SEMIBOLD);
            let total = icon_size + gap + tw;
            let start = if total <= w - 2.0 * pad {
                x + (w - total) * 0.5
            } else {
                x + pad
            };
            ui.icon(
                ic,
                start.round(),
                (y + (h - icon_size) * 0.5).round(),
                icon_size,
                icon_fg,
            );
            ui.text_left_in(
                start + icon_size + gap,
                y,
                h,
                &shown,
                size,
                WEIGHT_SEMIBOLD,
                fg,
            );
        }
        (Some(ic), None) => {
            ui.icon_centered(ic, x + w * 0.5, y + h * 0.5, icon_size, icon_fg);
        }
        (None, Some(lbl)) => {
            let max_text = (w - 2.0 * pad).max(0.0);
            let (shown, cut) = fit_label(lbl, max_text, size, WEIGHT_SEMIBOLD);
            truncated = cut;
            ui.text_in(
                x + pad,
                y,
                w - 2.0 * pad,
                h,
                &shown,
                size,
                WEIGHT_SEMIBOLD,
                fg,
            );
        }
        (None, None) => {}
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
    if truncated && ctl.hovered {
        if let Some(lbl) = label {
            tooltip(ui, t, m, s, x + w * 0.5, y + h + m.gap_s * s, lbl);
        }
    }
    truncated
}

/// S2 ActionButton (icon only, rounded square).
pub fn icon_button(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    icon: &str,
    ctl: Ctl,
) {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    let clear = [0.0, 0.0, 0.0, 0.0];
    let fill = if !ctl.enabled {
        clear
    } else if ctl.down {
        tc(t, st::T2_SURFACE_DOWN_LIGHT, st::T2_SURFACE_DOWN_DARK)
    } else if ctl.selected {
        tc(
            t,
            st::T2_SURFACE_SELECTED_LIGHT,
            st::T2_SURFACE_SELECTED_DARK,
        )
    } else if ctl.hovered {
        tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK)
    } else {
        clear
    };
    if fill[3] > 0.0 {
        ui.rounded_rect(x, y, w, h, radius, fill);
    }
    let fg = if ctl.enabled {
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
    } else {
        tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
    };
    ui.icon_centered(icon, x + w * 0.5, y + h * 0.5, m.icon_size * s, fg);
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
}

/// S2 Badge: short status pill, auto width, truncated at `max_w`.
pub fn badge(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    max_w: f32,
    text: &str,
    tone: Tone,
) -> f32 {
    let size = m.font_small * s;
    let pad = m.gap_m * s;
    let (bg, fg) = match tone {
        Tone::Neutral => (
            tc(
                t,
                st::T2_SURFACE_NEUTRAL_SUBTLE_LIGHT,
                st::T2_SURFACE_NEUTRAL_SUBTLE_DARK,
            ),
            tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
        ),
        Tone::Accent => (
            tc(
                t,
                st::T2_SURFACE_ACCENT_SUBTLE_LIGHT,
                st::T2_SURFACE_ACCENT_SUBTLE_DARK,
            ),
            tc(t, st::T2_INK_ACCENT_LIGHT, st::T2_INK_ACCENT_DARK),
        ),
        Tone::Positive => (
            tc(
                t,
                st::T2_SURFACE_POSITIVE_SUBTLE_LIGHT,
                st::T2_SURFACE_POSITIVE_SUBTLE_DARK,
            ),
            tc(t, st::T2_INK_POSITIVE_LIGHT, st::T2_INK_POSITIVE_DARK),
        ),
        Tone::Notice => (
            tc(
                t,
                st::T2_SURFACE_NOTICE_SUBTLE_LIGHT,
                st::T2_SURFACE_NOTICE_SUBTLE_DARK,
            ),
            tc(t, st::T2_INK_NOTICE_LIGHT, st::T2_INK_NOTICE_DARK),
        ),
        Tone::Negative => (
            tc(
                t,
                st::T2_SURFACE_NEGATIVE_SUBTLE_LIGHT,
                st::T2_SURFACE_NEGATIVE_SUBTLE_DARK,
            ),
            tc(t, st::T2_INK_NEGATIVE_LIGHT, st::T2_INK_NEGATIVE_DARK),
        ),
        Tone::Info => (
            tc(
                t,
                st::T2_SURFACE_INFO_SUBTLE_LIGHT,
                st::T2_SURFACE_INFO_SUBTLE_DARK,
            ),
            tc(t, st::T2_INK_INFO_LIGHT, st::T2_INK_INFO_DARK),
        ),
    };
    let (shown, _) = fit_label(
        text,
        (max_w * s - 2.0 * pad).max(0.0),
        size,
        WEIGHT_SEMIBOLD,
    );
    let tw = ui.text_width_px(&shown, size, WEIGHT_SEMIBOLD);
    let w = (tw + 2.0 * pad).min(max_w * s);
    let h = m.control_height_small * s;
    ui.rounded_rect(lx * s, ly * s, w, h, m.radius_pill * s, bg);
    ui.text_in(
        lx * s + pad,
        ly * s,
        w - 2.0 * pad,
        h,
        &shown,
        size,
        WEIGHT_SEMIBOLD,
        fg,
    );
    w / s
}

/// S2 PanelHeader: icon + title row with a reserved right-hand slot.
pub fn panel_header(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    icon: Option<&str>,
    title: &str,
    right: &str,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let right_w = if right.is_empty() {
        0.0
    } else {
        ui.text_width_px(right, m.font_small * s, WEIGHT_REGULAR)
    };
    let mut tx = x;
    if let Some(ic) = icon {
        let is = m.icon_size * s;
        ui.icon(
            ic,
            x,
            y + (h - is) * 0.5,
            is,
            tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
        );
        tx += is + m.gap_m * s;
    }
    let max_title = (x + w
        - (if right_w > 0.0 {
            right_w + m.gap_m * s
        } else {
            0.0
        })
        - tx)
        .max(0.0);
    let (shown, cut) = fit_label(title, max_title, m.font_label * s, WEIGHT_SEMIBOLD);
    ui.text_left_in(
        tx,
        y,
        h,
        &shown,
        m.font_label * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    if right_w > 0.0 {
        ui.text_right_in(
            x + w,
            y,
            h,
            right,
            m.font_small * s,
            WEIGHT_REGULAR,
            tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
        );
    }
    cut
}

/// S2 TextField. Returns true when the value was truncated.
pub fn text_field(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    value: &str,
    ctl: Ctl,
    invalid: bool,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    let fill = if ctl.enabled {
        tc(t, st::T2_SURFACE_FIELD_LIGHT, st::T2_SURFACE_FIELD_DARK)
    } else {
        tc(
            t,
            st::T2_SURFACE_DISABLED_LIGHT,
            st::T2_SURFACE_DISABLED_DARK,
        )
    };
    let border = if !ctl.enabled {
        tc(t, st::T2_BORDER_DISABLED_LIGHT, st::T2_BORDER_DISABLED_DARK)
    } else if invalid {
        tc(t, st::T2_INK_NEGATIVE_LIGHT, st::T2_INK_NEGATIVE_DARK)
    } else if ctl.focused {
        tc(t, st::T2_FOCUS_RING_LIGHT, st::T2_FOCUS_RING_DARK)
    } else if ctl.hovered {
        tc(t, st::T2_BORDER_HOVER_LIGHT, st::T2_BORDER_HOVER_DARK)
    } else {
        tc(t, st::T2_BORDER_STRONG_LIGHT, st::T2_BORDER_STRONG_DARK)
    };
    let border_w = if ctl.focused || invalid {
        m.border_thick
    } else {
        m.border_hairline
    };
    ui.rounded_rect(x, y, w, h, radius, fill);
    ui.rounded_rect_outline(x, y, w, h, radius, border_w * s, border);
    let fg = if ctl.enabled {
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
    } else {
        tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
    };
    let pad = m.control_edge * s;
    let (shown, cut) = fit_label(
        value,
        (w - 2.0 * pad).max(0.0),
        m.font_ui * s,
        WEIGHT_REGULAR,
    );
    ui.text_left_in(x + pad, y, h, &shown, m.font_ui * s, WEIGHT_REGULAR, fg);
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
    cut
}

/// S2 NumberField: TextField with right-aligned tabular value and inline
/// stepper buttons when the field is tall enough.
pub fn number_field(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    value: &str,
    ctl: Ctl,
    invalid: bool,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    let fill = if ctl.enabled {
        tc(t, st::T2_SURFACE_FIELD_LIGHT, st::T2_SURFACE_FIELD_DARK)
    } else {
        tc(
            t,
            st::T2_SURFACE_DISABLED_LIGHT,
            st::T2_SURFACE_DISABLED_DARK,
        )
    };
    let border = if !ctl.enabled {
        tc(t, st::T2_BORDER_DISABLED_LIGHT, st::T2_BORDER_DISABLED_DARK)
    } else if invalid {
        tc(t, st::T2_INK_NEGATIVE_LIGHT, st::T2_INK_NEGATIVE_DARK)
    } else if ctl.focused {
        tc(t, st::T2_FOCUS_RING_LIGHT, st::T2_FOCUS_RING_DARK)
    } else if ctl.hovered {
        tc(t, st::T2_BORDER_HOVER_LIGHT, st::T2_BORDER_HOVER_DARK)
    } else {
        tc(t, st::T2_BORDER_STRONG_LIGHT, st::T2_BORDER_STRONG_DARK)
    };
    let border_w = if ctl.focused || invalid {
        m.border_thick
    } else {
        m.border_hairline
    };
    ui.rounded_rect(x, y, w, h, radius, fill);
    ui.rounded_rect_outline(x, y, w, h, radius, border_w * s, border);
    let fg = if ctl.enabled {
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
    } else {
        tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
    };
    let step_w = (m.control_height_small * s).min(h);
    let has_steps = h >= m.control_height_small * s;
    let pad = m.control_edge * s;
    let right = if has_steps {
        x + w - step_w
    } else {
        x + w - pad
    };
    let max_text = (right - (x + pad)).max(0.0);
    let (shown, cut) = fit_label(value, max_text, m.font_ui * s, WEIGHT_REGULAR);
    ui.text_right_in(
        right - if has_steps { pad * 0.5 } else { 0.0 },
        y,
        h,
        &shown,
        m.font_ui * s,
        WEIGHT_REGULAR,
        fg,
    );
    if has_steps {
        let half = h * 0.5;
        let ink = tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK);
        ui.icon_centered(
            "plus",
            x + w - step_w * 0.5,
            y + half * 0.5,
            m.icon_size * s * 0.75,
            ink,
        );
        ui.icon_centered(
            "dash",
            x + w - step_w * 0.5,
            y + half * 1.5,
            m.icon_size * s * 0.75,
            ink,
        );
        ui.rect(
            x + w - step_w,
            y + half,
            step_w,
            m.border_hairline * s,
            border,
        );
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
    cut
}

/// S2 Slider with a reserved label row and a value readout.
/// `frac` is 0..=1. Returns the track hit rect in logical units
/// `(x, y, w, h)` for pointer mapping.
pub fn slider(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    label: &str,
    value_text: &str,
    frac: f32,
    ctl: Ctl,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let size = m.font_small * s;
    let row = m.label_row * s;
    let muted = tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK);
    let fg = if ctl.enabled {
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
    } else {
        tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
    };
    let vw = ui.text_width_px(value_text, size, WEIGHT_SEMIBOLD);
    let (shown, _) = fit_label(label, (w - vw - m.gap_m * s).max(0.0), size, WEIGHT_REGULAR);
    ui.text_left_in(
        x,
        y,
        row,
        &shown,
        size,
        WEIGHT_REGULAR,
        if ctl.enabled { muted } else { fg },
    );
    ui.text_right_in(x + w, y, row, value_text, size, WEIGHT_SEMIBOLD, fg);
    let track_h = m.slider_track * s;
    let ty = y + row + (h - row - track_h) * 0.5;
    let track = tc(t, st::T2_BORDER_DEFAULT_LIGHT, st::T2_BORDER_DEFAULT_DARK);
    let accent = if ctl.enabled {
        tc(t, st::T2_SURFACE_ACCENT_LIGHT, st::T2_SURFACE_ACCENT_DARK)
    } else {
        tc(t, st::T2_BORDER_DISABLED_LIGHT, st::T2_BORDER_DISABLED_DARK)
    };
    let handle = m.slider_handle * s;
    let inset = handle * 0.5;
    let tx = x + inset;
    let tw = (w - handle).max(1.0);
    ui.rounded_rect(tx, ty, tw, track_h, track_h * 0.5, track);
    let filled = (tw * frac.clamp(0.0, 1.0)).max(0.0);
    if filled > 0.0 {
        ui.rounded_rect(tx, ty, filled.max(track_h), track_h, track_h * 0.5, accent);
    }
    let hx = tx + tw * frac.clamp(0.0, 1.0);
    let hy = ty + track_h * 0.5;
    ui.disc(hx, hy, handle * 0.5, accent);
    if handle > m.border_thick * s * 2.0 {
        ui.disc(
            hx,
            hy,
            handle * 0.5 - m.border_thick * s,
            tc(t, st::T2_SURFACE_FIELD_LIGHT, st::T2_SURFACE_FIELD_DARK),
        );
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, m.radius_control * s);
    }
    (lx, ly, lw, lh)
}

/// S2 Switch. Returns the full hit rect height centred in `lh`.
pub fn switch(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lh: f32,
    ctl: Ctl,
) {
    let (x, y, h) = (lx * s, ly * s, lh * s);
    let sw = m.switch_width * s;
    let sh = m.switch_height * s;
    let sx = x;
    let sy = y + (h - sh) * 0.5;
    let track = if !ctl.enabled {
        tc(
            t,
            st::T2_SURFACE_DISABLED_LIGHT,
            st::T2_SURFACE_DISABLED_DARK,
        )
    } else if ctl.selected {
        tc(t, st::T2_SURFACE_ACCENT_LIGHT, st::T2_SURFACE_ACCENT_DARK)
    } else {
        tc(t, st::T2_BORDER_STRONG_LIGHT, st::T2_BORDER_STRONG_DARK)
    };
    ui.rounded_rect(sx, sy, sw, sh, sh * 0.5, track);
    let hd = m.switch_handle * s;
    let inset = (sh - hd) * 0.5;
    let cx = if ctl.selected {
        sx + sw - inset - hd * 0.5
    } else {
        sx + inset + hd * 0.5
    };
    let knob = tc(t, st::T2_SURFACE_FIELD_LIGHT, st::T2_SURFACE_FIELD_DARK);
    ui.disc(cx, sy + sh * 0.5, hd * 0.5, knob);
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, sx, sy, sw, sh, sh * 0.5);
    }
}

/// S2 Checkbox with a tick when selected.
pub fn checkbox(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lh: f32,
    ctl: Ctl,
) {
    let size = m.checkbox_size * s;
    let x = lx * s;
    let y = ly * s + (lh * s - size) * 0.5;
    let radius = m.radius_small * s;
    let (fill, border) = if !ctl.enabled {
        (
            tc(
                t,
                st::T2_SURFACE_DISABLED_LIGHT,
                st::T2_SURFACE_DISABLED_DARK,
            ),
            tc(t, st::T2_BORDER_DISABLED_LIGHT, st::T2_BORDER_DISABLED_DARK),
        )
    } else if ctl.selected {
        let a = tc(t, st::T2_SURFACE_ACCENT_LIGHT, st::T2_SURFACE_ACCENT_DARK);
        (a, a)
    } else {
        (
            tc(t, st::T2_SURFACE_FIELD_LIGHT, st::T2_SURFACE_FIELD_DARK),
            if ctl.hovered {
                tc(t, st::T2_BORDER_HOVER_LIGHT, st::T2_BORDER_HOVER_DARK)
            } else {
                tc(t, st::T2_BORDER_STRONG_LIGHT, st::T2_BORDER_STRONG_DARK)
            },
        )
    };
    ui.rounded_rect(x, y, size, size, radius, fill);
    ui.rounded_rect_outline(x, y, size, size, radius, m.border_hairline * s, border);
    if ctl.selected {
        ui.icon_centered(
            "check",
            x + size * 0.5,
            y + size * 0.5,
            size * 0.7,
            tc(t, st::T2_INK_ON_ACCENT_LIGHT, st::T2_INK_ON_ACCENT_DARK),
        );
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, size, size, radius);
    }
}

/// S2 Tabs (underline style). Returns each tab's logical `(x, width)`.
pub fn tabs(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lh: f32,
    labels: &[&str],
    selected: usize,
    ctl: Ctl,
) -> Vec<(f32, f32)> {
    let (x, y, h) = (lx * s, ly * s, lh * s);
    let pad_x = m.control_edge * s;
    let size = m.font_ui * s;
    let gap = m.gap_xs * s;
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| ui.text_width_px(l, size, WEIGHT_SEMIBOLD) + 2.0 * pad_x)
        .collect();
    let total: f32 = widths.iter().sum::<f32>()
        + gap * (labels.len().saturating_sub(1).max(0)) as f32
        + 2.0 * gap;
    ui.rounded_rect(
        x,
        y,
        total,
        h,
        m.radius_control * s,
        tc(t, st::T2_SURFACE_INSET_LIGHT, st::T2_SURFACE_INSET_DARK),
    );
    ui.rounded_rect_outline(
        x,
        y,
        total,
        h,
        m.radius_control * s,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let mut cx = x + gap;
    let mut out = Vec::new();
    for (i, (lbl, w)) in labels.iter().zip(&widths).enumerate() {
        let active = i == selected;
        if active {
            ui.rounded_rect(
                cx,
                y + gap,
                *w,
                h - 2.0 * gap,
                m.radius_small * s,
                tc(t, st::T2_SURFACE_FIELD_LIGHT, st::T2_SURFACE_FIELD_DARK),
            );
        }
        let fg = if !ctl.enabled {
            tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
        } else if active {
            tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
        } else {
            tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK)
        };
        let (shown, _) = fit_label(lbl, *w - 2.0 * pad_x, size, WEIGHT_SEMIBOLD);
        ui.text_in(cx, y, *w, h, &shown, size, WEIGHT_SEMIBOLD, fg);
        if active {
            ui.rounded_rect(
                cx + pad_x * 0.5,
                y + h - gap - m.tab_indicator * s,
                *w - pad_x,
                m.tab_indicator * s,
                m.tab_indicator * s * 0.5,
                tc(t, st::T2_SURFACE_ACCENT_LIGHT, st::T2_SURFACE_ACCENT_DARK),
            );
        }
        out.push((cx / s, w / s));
        cx += w + gap;
    }
    out
}

/// S2 SegmentedControl: equal-height items, selected item on the inverse fill.
pub fn segmented(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    labels: &[&str],
    selected: usize,
    ctl: Ctl,
) {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let pad = m.gap_xs * s;
    ui.rounded_rect(
        x,
        y,
        w,
        h,
        m.radius_pill * s,
        tc(t, st::T2_SURFACE_INSET_LIGHT, st::T2_SURFACE_INSET_DARK),
    );
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        m.radius_pill * s,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    if labels.is_empty() {
        return;
    }
    let cell = (w - 2.0 * pad) / labels.len() as f32;
    for (i, lbl) in labels.iter().enumerate() {
        let cx = x + pad + cell * i as f32;
        let active = i == selected;
        let radius = ((h - 2.0 * pad) * 0.5).min(m.radius_pill * s);
        if active {
            ui.rounded_rect(
                cx,
                y + pad,
                cell,
                h - 2.0 * pad,
                radius,
                tc(t, st::T2_SURFACE_INVERSE_LIGHT, st::T2_SURFACE_INVERSE_DARK),
            );
        }
        let fg = if !ctl.enabled {
            tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
        } else if active {
            tc(t, st::T2_INK_ON_EMPHASIS_LIGHT, st::T2_INK_ON_EMPHASIS_DARK)
        } else {
            tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
        };
        let (shown, _) = fit_label(
            lbl,
            (cell - 2.0 * m.gap_s * s).max(0.0),
            m.font_small * s,
            WEIGHT_SEMIBOLD,
        );
        ui.text_in(
            cx,
            y,
            cell,
            h,
            &shown,
            m.font_small * s,
            WEIGHT_SEMIBOLD,
            fg,
        );
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, m.radius_pill * s);
    }
}

/// Height of a node card title row (Tier 3 `node-title-row`).
pub fn node_title_row() -> f32 {
    st::T3_NODE_TITLE_ROW
}

/// Height of one node card port row: small font on the S2 line height.
pub fn node_port_row() -> f32 {
    st::T3_NODE_SUB_FONT * st::T2_LINE_UI
}

/// Y offset of port row `i` inside a node card (logical px).
pub fn node_port_offset(i: usize) -> f32 {
    node_title_row() + st::T2_BORDER_THICK + node_port_row() * (i as f32 + 0.5)
}

/// Total node card height for `n` port rows (at least one row).
pub fn node_card_height(n: usize) -> f32 {
    let rows = n.max(1) as f32;
    node_title_row() + st::T2_BORDER_THICK + rows * node_port_row() + st::T2_GAP_S
}

/// S2 NodeCard: header row (title left, id right) with reserved port rows.
/// Port labels are measured and clipped to their half row so a title can
/// never be printed on top of a port label. Returns true when truncated.
pub fn node_card(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    title: &str,
    id: &str,
    inputs: &[&str],
    outputs: &[&str],
    ctl: Ctl,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    let fill = tc(t, st::T2_SURFACE_LAYER_2_LIGHT, st::T2_SURFACE_LAYER_2_DARK);
    let border = if ctl.selected {
        tc(t, st::T2_SURFACE_ACCENT_LIGHT, st::T2_SURFACE_ACCENT_DARK)
    } else {
        tc(t, st::T2_BORDER_DEFAULT_LIGHT, st::T2_BORDER_DEFAULT_DARK)
    };
    ui.rounded_rect(x, y + m.gap_s * s, w, h, radius, col4(t.shadow));
    ui.rounded_rect(x, y, w, h, radius, fill);
    // Header row: title left, id right, both measured against reserved rows.
    let row = node_title_row() * s;
    let pad = m.gap_l * s;
    // The id slot is reserved at no more than 35% of the card width; the title
    // is measured against what is left so the two never collide.
    let (id_fit, _) = fit_label(id, w * 0.35, m.font_small * s, WEIGHT_REGULAR);
    let id_show = ui.text_width_px(&id_fit, m.font_small * s, WEIGHT_REGULAR);
    let title_max = (w - 2.0 * pad - id_show - m.gap_s * s).max(0.0);
    let (t_show, mut cut) = fit_label(title, title_max, m.font_label * s, WEIGHT_SEMIBOLD);
    ui.text_left_in(
        x + pad,
        y,
        row,
        &t_show,
        m.font_label * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    ui.text_right_in(
        x + w - pad,
        y,
        row,
        &id_fit,
        m.font_small * s,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    ui.rect(
        x + pad,
        y + row,
        w - 2.0 * pad,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    // Port rows: input label left half, output label right half.
    let rows = inputs.len().max(outputs.len());
    let half = (w - 2.0 * pad - m.gap_l * s) * 0.5;
    let port_fg = tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK);
    for i in 0..rows {
        let cy =
            y + node_title_row() * s + m.border_thick * s + node_port_row() * s * (i as f32 + 0.5);
        let rh = node_port_row() * s;
        if let Some(lbl) = inputs.get(i) {
            let (shown, c1) = fit_label(lbl, half, m.font_small * s, WEIGHT_REGULAR);
            cut |= c1;
            ui.text_left_in(
                x + pad,
                cy - rh * 0.5,
                rh,
                &shown,
                m.font_small * s,
                WEIGHT_REGULAR,
                port_fg,
            );
        }
        if let Some(lbl) = outputs.get(i) {
            let (shown, c2) = fit_label(lbl, half, m.font_small * s, WEIGHT_REGULAR);
            cut |= c2;
            ui.text_right_in(
                x + w - pad,
                cy - rh * 0.5,
                rh,
                &shown,
                m.font_small * s,
                WEIGHT_REGULAR,
                port_fg,
            );
        }
    }
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        radius,
        if ctl.selected {
            m.border_thick
        } else {
            m.border_hairline
        } * s,
        border,
    );
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
    cut
}

/// S2 selectable Card (layer list): thumbnail, title and two detail lines.
pub fn layer_card(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    icon: &str,
    title: &str,
    detail1: &str,
    detail2: &str,
    ctl: Ctl,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    let fill = if ctl.selected {
        tc(
            t,
            st::T2_SURFACE_SELECTED_LIGHT,
            st::T2_SURFACE_SELECTED_DARK,
        )
    } else if ctl.hovered {
        tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK)
    } else {
        tc(t, st::T2_SURFACE_LAYER_2_LIGHT, st::T2_SURFACE_LAYER_2_DARK)
    };
    ui.rounded_rect(x, y, w, h, radius, fill);
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        radius,
        if ctl.selected {
            m.border_thick
        } else {
            m.border_hairline
        } * s,
        if ctl.selected {
            tc(t, st::T2_BORDER_ACCENT_LIGHT, st::T2_BORDER_ACCENT_DARK)
        } else {
            tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK)
        },
    );
    let pad = m.pad_card * s;
    let thumb = m.control_height * s;
    let tx = x + pad;
    let ty = y + (h - thumb) * 0.5;
    ui.rounded_rect(
        tx,
        ty,
        thumb,
        thumb,
        m.radius_small * s,
        tc(t, st::T2_SURFACE_INSET_LIGHT, st::T2_SURFACE_INSET_DARK),
    );
    ui.icon_centered(
        icon,
        tx + thumb * 0.5,
        ty + thumb * 0.5,
        m.icon_size * s,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    let bx = tx + thumb + m.gap_l * s;
    let bw = (x + w - pad - bx).max(0.0);
    let row = m.label_row * s;
    let mut cut = false;
    let lines = [
        (
            title,
            m.font_label * s,
            WEIGHT_SEMIBOLD,
            st::T2_INK_DEFAULT_LIGHT,
            st::T2_INK_DEFAULT_DARK,
        ),
        (
            detail1,
            m.font_small * s,
            WEIGHT_REGULAR,
            st::T2_INK_SUBDUED_LIGHT,
            st::T2_INK_SUBDUED_DARK,
        ),
        (
            detail2,
            m.font_small * s,
            WEIGHT_REGULAR,
            st::T2_INK_SUBDUED_LIGHT,
            st::T2_INK_SUBDUED_DARK,
        ),
    ];
    let total = row * 3.0;
    let mut cy = y + (h - total).max(0.0) * 0.5;
    for (text, size, weight, l, d) in lines {
        let (shown, c) = fit_label(text, bw, size, weight);
        cut |= c;
        ui.text_left_in(bx, cy, row, &shown, size, weight, tc(t, l, d));
        cy += row;
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
    cut
}

/// S2 Table row: `cols` are (text, width share) in logical px.
pub fn table_row(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    cols: &[(&str, f32)],
    header: bool,
    ctl: Ctl,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    if header {
        ui.rect(
            x,
            y + h - m.border_hairline * s,
            w,
            m.border_hairline * s,
            tc(t, st::T2_BORDER_DEFAULT_LIGHT, st::T2_BORDER_DEFAULT_DARK),
        );
    } else if ctl.selected {
        ui.rect(
            x,
            y,
            w,
            h,
            tc(
                t,
                st::T2_SURFACE_SELECTED_LIGHT,
                st::T2_SURFACE_SELECTED_DARK,
            ),
        );
    } else if ctl.hovered {
        ui.rect(
            x,
            y,
            w,
            h,
            tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK),
        );
    } else {
        ui.rect(
            x,
            y + h - m.border_hairline * s,
            w,
            m.border_hairline * s,
            tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
        );
    }
    let pad = m.gap_l * s;
    let size = m.font_small * s;
    let weight = if header {
        WEIGHT_SEMIBOLD
    } else {
        WEIGHT_REGULAR
    };
    let fg = if header {
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK)
    } else {
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
    };
    let mut cx = x + pad;
    let mut cut = false;
    for (i, (text, share)) in cols.iter().enumerate() {
        let cw = (w - 2.0 * pad) * share;
        let max = (cw
            - if i + 1 == cols.len() {
                0.0
            } else {
                m.gap_l * s
            })
        .max(0.0);
        let (shown, c) = fit_label(text, max, size, weight);
        cut |= c;
        ui.text_left_in(cx, y, h, &shown, size, weight, fg);
        cx += cw;
    }
    cut
}

/// S2 Toast pill: auto width, centred on `lx`.
pub fn toast(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw_max: f32,
    text: &str,
) -> f32 {
    let size = m.font_small * s;
    let pad_x = m.gap_xl * s;
    let (shown, _) = fit_label(
        text,
        (lw_max * s - 2.0 * pad_x).max(0.0),
        size,
        WEIGHT_REGULAR,
    );
    let tw = ui.text_width_px(&shown, size, WEIGHT_REGULAR);
    let w = tw + 2.0 * pad_x;
    let h = size * m.line_ui + 2.0 * m.gap_m * s;
    let x = lx * s - w * 0.5;
    let fill = tc(t, st::T2_SURFACE_INVERSE_LIGHT, st::T2_SURFACE_INVERSE_DARK);
    ui.rounded_rect(x, ly * s, w, h, m.radius_pill * s, fill);
    ui.text_in(
        x + pad_x,
        ly * s,
        w - 2.0 * pad_x,
        h,
        &shown,
        size,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_ON_EMPHASIS_LIGHT, st::T2_INK_ON_EMPHASIS_DARK),
    );
    w / s
}

/// S2 Dialog surface: large radius, elevated shadow, header with title and
/// close icon button, body area. Returns the logical body rect `(x,y,w,h)`.
pub fn dialog_frame(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    title: &str,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_large * s;
    let fill = tc(t, st::T2_SURFACE_LAYER_2_LIGHT, st::T2_SURFACE_LAYER_2_DARK);
    ui.rounded_rect(x, y + m.gap_l * s, w, h, radius, col4(t.shadow));
    ui.rounded_rect(x, y, w, h, radius, fill);
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        radius,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let head = m.control_height * s;
    ui.rect(
        x + m.pad_panel * s,
        y + head,
        w - 2.0 * m.pad_panel * s,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let close = m.control_height * s;
    let max_title = (w - 3.0 * m.pad_panel * s - close).max(0.0);
    let (shown, _) = fit_label(title, max_title, m.font_title * s, WEIGHT_SEMIBOLD);
    ui.text_left_in(
        x + m.pad_panel * s,
        y,
        head,
        &shown,
        m.font_title * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    icon_button(
        ui,
        t,
        m,
        s,
        lx + lw - m.pad_panel - m.control_height,
        ly + (head / s - m.control_height) * 0.5,
        m.control_height,
        m.control_height,
        "x",
        Ctl::on(),
    );
    (
        lx + m.pad_panel,
        ly + (head + m.gap_m * s) / s,
        lw - 2.0 * m.pad_panel,
        lh - (head + 2.0 * m.gap_m * s) / s,
    )
}

/// S2 Toolbar: frame fill and hairline, with a reserved row height.
pub fn toolbar(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
) {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    ui.rect(
        x,
        y,
        w,
        h,
        tc(t, st::T2_SURFACE_LAYER_1_LIGHT, st::T2_SURFACE_LAYER_1_DARK),
    );
    ui.rect(
        x,
        y + h - m.border_hairline * s,
        w,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
}

/// One S2 StatusBar field: subdued label on the left, optional value bold.
pub fn status_item(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    text: &str,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let (shown, cut) = fit_label(text, w, m.font_small * s, WEIGHT_REGULAR);
    ui.text_left_in(
        x,
        y,
        h,
        &shown,
        m.font_small * s,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    cut
}

/// S2 Disclosure summary row. Returns the summary's required width.
pub fn disclosure(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    title: &str,
    expanded: bool,
    ctl: Ctl,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    if ctl.hovered || ctl.focused {
        ui.rounded_rect(
            x,
            y,
            w,
            h,
            m.radius_small * s,
            tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK),
        );
    }
    let icon = if expanded {
        "arrow-down"
    } else {
        "arrow-right"
    };
    let is = m.icon_size * s;
    ui.icon(
        icon,
        x,
        y + (h - is) * 0.5,
        is,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    let max = (w - is - m.gap_m * s).max(0.0);
    let (shown, cut) = fit_label(title, max, m.font_label * s, WEIGHT_SEMIBOLD);
    ui.text_left_in(
        x + is + m.gap_m * s,
        y,
        h,
        &shown,
        m.font_label * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    if ctl.focused {
        focus_ring(ui, t, m, s, x, y, w, h, m.radius_small * s);
    }
    cut
}

/// Split pane geometry: returns `(first, divider, second)` lengths. The first
/// pane is never smaller than `min_first`, the second never smaller than
/// `min_second`, and the divider keeps its full size.
pub fn split_pane(
    total: f32,
    ratio: f32,
    min_first: f32,
    min_second: f32,
    divider: f32,
) -> (f32, f32, f32) {
    let avail = (total - divider).max(0.0);
    let mut first = avail * ratio.clamp(0.0, 1.0);
    let min_first = min_first.min(avail);
    let min_second = min_second.min(avail - min_first);
    first = first.clamp(min_first, (avail - min_second).max(min_first));
    (first, divider, avail - first)
}

/// S2 Picker: a field showing the current option with a chevron. The option
/// text is measured so it never reaches the chevron.
pub fn picker(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    value: &str,
    ctl: Ctl,
) -> f32 {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let size = m.font_small * s;
    let edge = m.control_edge * s;
    let chevron = "v";
    let cw = ui.text_width_px(chevron, size, WEIGHT_REGULAR);
    let (shown, _) = fit_label(
        value,
        (w - 2.0 * edge - cw - m.gap_m * s).max(0.0),
        size,
        WEIGHT_REGULAR,
    );
    let _ = text_field(ui, t, m, s, lx, ly, lw, lh, &shown, ctl, false);
    let fg = if ctl.enabled {
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK)
    } else {
        tc(t, st::T2_INK_DISABLED_LIGHT, st::T2_INK_DISABLED_DARK)
    };
    ui.text_right_in(x + w - edge, y, h, chevron, size, WEIGHT_REGULAR, fg);
    ly + lh
}

/// S2 Combobox: picker field plus an option list when open. Option rows use
/// the reserved list-item row height; the selected row uses the selected
/// surface and accent ink. Returns the bottom edge (logical units).
#[allow(clippy::too_many_arguments)]
pub fn combobox(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    value: &str,
    options: &[&str],
    selected: usize,
    open: bool,
    ctl: Ctl,
) -> f32 {
    let bottom = picker(ui, t, m, s, lx, ly, lw, lh, value, ctl);
    if !open {
        return bottom;
    }
    let (x, w) = (lx * s, lw * s);
    let y = (bottom + m.gap_xs) * s;
    let pad = m.gap_xs * s;
    let row = m.list_item_height * s;
    let list_h = 2.0 * pad + row * options.len() as f32;
    let radius = m.radius_control * s;
    ui.rounded_rect(
        x,
        y,
        w,
        list_h,
        radius,
        tc(
            t,
            st::T2_SURFACE_ELEVATED_LIGHT,
            st::T2_SURFACE_ELEVATED_DARK,
        ),
    );
    ui.rounded_rect_outline(
        x,
        y,
        w,
        list_h,
        radius,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let size = m.font_small * s;
    for (i, opt) in options.iter().enumerate() {
        let ry = y + pad + row * i as f32;
        let is_sel = i == selected;
        if is_sel {
            ui.rounded_rect(
                x + pad,
                ry,
                w - 2.0 * pad,
                row,
                m.radius_small * s,
                tc(
                    t,
                    st::T2_SURFACE_SELECTED_LIGHT,
                    st::T2_SURFACE_SELECTED_DARK,
                ),
            );
        }
        let fg = if is_sel {
            tc(t, st::T2_INK_ACCENT_LIGHT, st::T2_INK_ACCENT_DARK)
        } else {
            tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
        };
        let (shown, _) = fit_label(opt, (w - 4.0 * pad).max(0.0), size, WEIGHT_REGULAR);
        ui.text_left_in(x + 2.0 * pad, ry, row, &shown, size, WEIGHT_REGULAR, fg);
    }
    bottom + m.gap_xs + list_h / s
}

/// S2 Section / region heading: a semibold title on the left and an optional
/// subdued note on the right, on one reserved label row. Returns the next y.
#[allow(clippy::too_many_arguments)]
pub fn section(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    note: &str,
) -> f32 {
    let row = m.label_row;
    let size = m.font_small * s;
    let note_w = if note.is_empty() {
        0.0
    } else {
        ui.text_width_px(note, size, WEIGHT_REGULAR) / s + m.gap_l
    };
    let (shown, _) = fit_label(
        title,
        ((w - note_w) * s).max(0.0),
        m.font_label * s,
        WEIGHT_SEMIBOLD,
    );
    ui.text_left_in(
        x * s,
        y * s,
        row * s,
        &shown,
        m.font_label * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    if !note.is_empty() {
        ui.text_right_in(
            (x + w) * s,
            y * s,
            row * s,
            note,
            size,
            WEIGHT_REGULAR,
            tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
        );
    }
    y + row + m.gap_s
}

/// Project block in the top bar (name over detail, right aligned).
pub fn project_block(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    name: &str,
    detail: &str,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let row = (h * 0.5).min(m.label_row * s);
    let (n, c1) = fit_label(name, w, m.font_label * s, WEIGHT_SEMIBOLD);
    let (d, c2) = fit_label(detail, w, m.font_small * s, WEIGHT_REGULAR);
    ui.text_right_in(
        x + w,
        y + (h * 0.5 - row),
        row,
        &n,
        m.font_label * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
    );
    ui.text_right_in(
        x + w,
        y + h * 0.5,
        row,
        &d,
        m.font_small * s,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    c1 || c2
}

/// Specimen row helper for the workbench: caption above content.
fn wb_caption(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    x: f32,
    y: f32,
    _w: f32,
    text: &str,
) -> f32 {
    let h = m.label_row;
    ui.text_left_in(
        x * s,
        y * s,
        h * s,
        text,
        m.font_small * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    y + h + m.gap_s
}

/// Shared content inset for a docked sidebar panel: below the PanelHeader
/// row. Returns `(x, y, w, h)` in logical units for a panel at `(l)`.
pub fn sidebar_content(lx: f32, ly: f32, lw: f32, lh: f32, m: &Metrics) -> (f32, f32, f32, f32) {
    let pad = m.pad_panel;
    let head = m.control_height;
    let x = lx + pad;
    let y = ly + pad + head + m.gap_m;
    let w = (lw - 2.0 * pad).max(1.0);
    let h = (lh - (pad + head + m.gap_m) - pad).max(1.0);
    (x, y, w, h)
}

/// S2 docked sidebar frame (materials, objects): base surface, hairline right
/// edge and the shared PanelHeader (icon, title, right-hand note). Returns the
/// content rect `(x, y, w, h)` in logical units.
#[allow(clippy::too_many_arguments)]
pub fn sidebar_frame(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    icon: &str,
    title: &str,
    note: &str,
) -> (f32, f32, f32, f32) {
    ui.rect(
        lx * s,
        ly * s,
        lw * s,
        lh * s,
        tc(t, st::T2_SURFACE_BASE_LIGHT, st::T2_SURFACE_BASE_DARK),
    );
    ui.rect(
        (lx + lw) * s - m.border_hairline * s,
        ly * s,
        m.border_hairline * s,
        lh * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let (cx, _cy, cw, _ch) = sidebar_content(lx, ly, lw, lh, m);
    let _ = panel_header(
        ui,
        t,
        m,
        s,
        cx,
        ly + m.pad_panel,
        cw,
        m.control_height,
        Some(icon),
        title,
        note,
    );
    sidebar_content(lx, ly, lw, lh, m)
}

/// S2 floating panel frame (map viewer, masks, colour): elevated surface,
/// shadow, hairline outline, shared PanelHeader and a reserved content rect
/// `(x, y, w, h)` in logical units.
#[allow(clippy::too_many_arguments)]
pub fn floating_frame(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    icon: &str,
    title: &str,
    note: &str,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_large * s;
    ui.rounded_rect(x, y + m.gap_s * s, w, h, radius, col4(t.shadow));
    ui.rounded_rect(
        x,
        y,
        w,
        h,
        radius,
        tc(
            t,
            st::T2_SURFACE_ELEVATED_LIGHT,
            st::T2_SURFACE_ELEVATED_DARK,
        ),
    );
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        radius,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let pad = m.pad_panel;
    let head_y = ly + pad;
    let _ = panel_header(
        ui,
        t,
        m,
        s,
        lx + pad,
        head_y,
        lw - 2.0 * pad,
        m.control_height,
        Some(icon),
        title,
        note,
    );
    ui.rect(
        (lx + pad) * s,
        (head_y + m.control_height + m.gap_m) * s,
        (lw - 2.0 * pad) * s,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let cy = head_y + m.control_height + m.gap_m + m.gap_m;
    (
        lx + pad,
        cy,
        (lw - 2.0 * pad).max(1.0),
        (ly + lh - pad - cy).max(1.0),
    )
}

/// S2 ListItem: single-line selectable row with reserved height, selected and
/// hover fills and measured single-line label. Returns true when truncated.
#[allow(clippy::too_many_arguments)]
pub fn list_item(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    text: &str,
    selected: bool,
    hovered: bool,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_small * s;
    let fill = if selected {
        Some(tc(
            t,
            st::T2_SURFACE_SELECTED_LIGHT,
            st::T2_SURFACE_SELECTED_DARK,
        ))
    } else if hovered {
        Some(tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK))
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.rounded_rect(x, y, w, h, radius, fill);
    }
    if selected {
        ui.rounded_rect_outline(
            x,
            y,
            w,
            h,
            radius,
            m.border_thick * s,
            tc(t, st::T2_BORDER_ACCENT_LIGHT, st::T2_BORDER_ACCENT_DARK),
        );
    }
    let pad = m.gap_m * s;
    let fg = if selected {
        tc(t, st::T2_INK_ACCENT_LIGHT, st::T2_INK_ACCENT_DARK)
    } else {
        tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK)
    };
    let (shown, cut) = fit_label(
        text,
        (w - 2.0 * pad).max(0.0),
        m.font_small * s,
        if selected {
            WEIGHT_SEMIBOLD
        } else {
            WEIGHT_REGULAR
        },
    );
    ui.text_left_in(
        x + pad,
        y,
        h,
        &shown,
        m.font_small * s,
        if selected {
            WEIGHT_SEMIBOLD
        } else {
            WEIGHT_REGULAR
        },
        fg,
    );
    cut
}

/// S2 list card with a live thumbnail quad (material weights) or an icon:
/// rounded surface, reserved three-line text block, selected/hover/focus
/// states and measured ellipsis. Returns true when any line was truncated.
#[allow(clippy::too_many_arguments)]
pub fn thumb_card(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    thumb_uv: Option<(f32, f32, f32, f32)>,
    icon: &str,
    title: &str,
    detail1: &str,
    detail2: &str,
    ctl: Ctl,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    let fill = if ctl.selected {
        tc(
            t,
            st::T2_SURFACE_SELECTED_LIGHT,
            st::T2_SURFACE_SELECTED_DARK,
        )
    } else if ctl.hovered {
        tc(t, st::T2_SURFACE_HOVER_LIGHT, st::T2_SURFACE_HOVER_DARK)
    } else {
        tc(t, st::T2_SURFACE_LAYER_2_LIGHT, st::T2_SURFACE_LAYER_2_DARK)
    };
    ui.rounded_rect(x, y, w, h, radius, fill);
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        radius,
        if ctl.selected {
            m.border_thick
        } else {
            m.border_hairline
        } * s,
        if ctl.selected {
            tc(t, st::T2_BORDER_ACCENT_LIGHT, st::T2_BORDER_ACCENT_DARK)
        } else {
            tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK)
        },
    );
    let pad = m.pad_card * s;
    let thumb = m.control_height * s;
    let tx = x + pad;
    let ty = y + (h - thumb) * 0.5;
    ui.rounded_rect(
        tx,
        ty,
        thumb,
        thumb,
        m.radius_small * s,
        tc(t, st::T2_SURFACE_INSET_LIGHT, st::T2_SURFACE_INSET_DARK),
    );
    if let Some((u0, v0, u1, v1)) = thumb_uv {
        ui.thumb_quad(tx, ty, thumb, thumb, u0, v0, u1, v1);
    } else {
        ui.icon_centered(
            icon,
            tx + thumb * 0.5,
            ty + thumb * 0.5,
            m.icon_size * s,
            tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK),
        );
    }
    ui.rect_outline(
        tx,
        ty,
        thumb,
        thumb,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let bx = tx + thumb + m.gap_l * s;
    let bw = (x + w - pad - bx).max(0.0);
    let row = m.font_small * m.line_ui * s;
    let mut cut = false;
    let lines = [
        (
            title,
            m.font_label * s,
            WEIGHT_SEMIBOLD,
            st::T2_INK_DEFAULT_LIGHT,
            st::T2_INK_DEFAULT_DARK,
        ),
        (
            detail1,
            m.font_small * s,
            WEIGHT_REGULAR,
            st::T2_INK_SUBDUED_LIGHT,
            st::T2_INK_SUBDUED_DARK,
        ),
        (
            detail2,
            m.font_small * s,
            WEIGHT_REGULAR,
            st::T2_INK_SUBDUED_LIGHT,
            st::T2_INK_SUBDUED_DARK,
        ),
    ];
    let total = row * 3.0;
    let mut cy = y + ((h - total) * 0.5).max(0.0);
    for (text, size, weight, l, d) in lines {
        let (shown, c) = fit_label(text, bw, size, weight);
        cut |= c;
        ui.text_left_in(bx, cy, row, &shown, size, weight, tc(t, l, d));
        cy += row;
    }
    if ctl.focused && ctl.enabled {
        focus_ring(ui, t, m, s, x, y, w, h, radius);
    }
    cut
}

/// S2 EmptyState: dashed hairline well with a centred, measured message.
#[allow(clippy::too_many_arguments)]
pub fn empty_state(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    lh: f32,
    text: &str,
) -> bool {
    let (x, y, w, h) = (lx * s, ly * s, lw * s, lh * s);
    let radius = m.radius_control * s;
    ui.rounded_rect(
        x,
        y,
        w,
        h,
        radius,
        tc(t, st::T2_SURFACE_LAYER_1_LIGHT, st::T2_SURFACE_LAYER_1_DARK),
    );
    ui.rounded_rect_outline(
        x,
        y,
        w,
        h,
        radius,
        m.border_hairline * s,
        tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
    );
    let pad = m.pad_card * s;
    let (shown, cut) = fit_label(
        text,
        (w - 2.0 * pad).max(0.0),
        m.font_small * s,
        WEIGHT_REGULAR,
    );
    ui.text_in(
        x + pad,
        y,
        w - 2.0 * pad,
        h,
        &shown,
        m.font_small * s,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    cut
}

/// S2 field label row: small subdued label above a control. Returns the label
/// row height in logical units (`font-small * line-ui`).
pub fn field_label(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lx: f32,
    ly: f32,
    lw: f32,
    text: &str,
) -> f32 {
    let row = m.font_small * m.line_ui;
    let (shown, _) = fit_label(text, lw * s, m.font_small * s, WEIGHT_SEMIBOLD);
    ui.text_left_in(
        lx * s,
        ly * s,
        row * s,
        &shown,
        m.font_small * s,
        WEIGHT_SEMIBOLD,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    row
}

/// S2 path dialog (export dialogs and text fallback): backdrop, shared
/// DialogFrame, a field label, the focused TextField and a keyboard hint.
/// Returns the input field rect `(x, y, w, h)` in logical units.
#[allow(clippy::too_many_arguments)]
pub fn path_dialog(
    ui: &mut UiRenderer,
    t: &Theme,
    m: &Metrics,
    s: f32,
    lw: f32,
    lh: f32,
    title: &str,
    text: &str,
) -> (f32, f32, f32, f32) {
    ui.rect(
        0.0,
        0.0,
        lw * s,
        lh * s,
        tc(
            t,
            st::T2_OVERLAY_BACKDROP_LIGHT,
            st::T2_OVERLAY_BACKDROP_DARK,
        ),
    );
    let bw = 560.0_f32.min(lw - 80.0);
    let row = m.font_small * m.line_ui;
    let head = m.control_height;
    let body_h = row + m.gap_xs + m.control_height + m.gap_m + row;
    let bh = head + m.gap_m + body_h + m.gap_m;
    let bx = (lw - bw) * 0.5;
    let by = (lh - bh) * 0.5;
    let (ix, iy, iw, _ih) = dialog_frame(ui, t, m, s, bx, by, bw, bh, title);
    let _ = field_label(ui, t, m, s, ix, iy, iw, "File path");
    let fy = iy + row + m.gap_xs;
    let value = format!("{text}_");
    let _ = text_field(
        ui,
        t,
        m,
        s,
        ix,
        fy,
        iw,
        m.control_height,
        &value,
        Ctl::on().focus(),
        false,
    );
    ui.text_left_in(
        ix * s,
        (fy + m.control_height + m.gap_m) * s,
        row * s,
        "Enter: confirm   Esc: cancel",
        m.font_small * s,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    (ix, fy, iw, m.control_height)
}

/// The desktop Spectrum 2 workbench: every primitive in every state, for the
/// active theme and density. Used by `terrane-app --workbench OUT.png`.
pub fn workbench(ui: &mut UiRenderer, t: &Theme, m: &Metrics, s: f32, lw: f32, lh: f32) {
    let fg = tc(t, st::T2_INK_DEFAULT_LIGHT, st::T2_INK_DEFAULT_DARK);
    let bg = tc(t, st::T2_SURFACE_BASE_LIGHT, st::T2_SURFACE_BASE_DARK);
    ui.set_clear(bg);
    let pad = m.pad_panel;
    let col_w = ((lw - 3.0 * pad) / 2.0).max(260.0);
    let mut y = m.gap_xl;
    ui.text_left_in(
        pad * s,
        y * s,
        28.0 * s,
        "Terrane Spectrum 2 workbench",
        m.font_title * s,
        WEIGHT_SEMIBOLD,
        fg,
    );
    let meta = format!(
        "{}  |  {}  |  tiers: {} colour roles, {} sizes, {} component tokens",
        t.mode.as_str(),
        m.density.as_str(),
        st::TIER2_COLOUR_COUNT,
        st::TIER2_SIZE_COUNT,
        st::TIER3_COUNT
    );
    ui.text_right_in(
        (lw - pad) * s,
        y * s,
        28.0 * s,
        &meta,
        m.font_small * s,
        WEIGHT_REGULAR,
        tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
    );
    y += 40.0;

    // Column 1: buttons, icon buttons, badges, tabs, segmented.
    let x1 = pad;
    let mut ya = y;
    ya = wb_caption(ui, t, m, s, x1, ya, col_w, "Button - primary / secondary / accent / negative / quiet; default, hover, down, focus, disabled; S / M / L");
    let bw = 104.0;
    let bh = m.control_height;
    let gap = m.gap_m;
    let row_states = [
        Ctl::on(),
        Ctl::on().hover(),
        Ctl::on().down(),
        Ctl::on().focus(),
        Ctl::off(),
    ];
    for (i, kind) in [
        ButtonKind::Primary,
        ButtonKind::Secondary,
        ButtonKind::Accent,
        ButtonKind::Negative,
        ButtonKind::Quiet,
    ]
    .into_iter()
    .enumerate()
    {
        for (j, ctl) in row_states.iter().enumerate() {
            let bx = x1 + j as f32 * (bw + gap);
            let by = ya + i as f32 * (bh + gap);
            button(
                ui,
                t,
                m,
                s,
                bx,
                by,
                bw,
                bh,
                Some(kind_name(kind)),
                None,
                kind,
                *ctl,
            );
        }
    }
    ya += 5.0 * (bh + gap) + gap;
    let small = [
        ("S", m.control_height_small),
        ("M", m.control_height),
        ("L", m.control_height_large),
    ];
    let mut bx = x1;
    for (lbl, h) in small {
        button(
            ui,
            t,
            m,
            s,
            bx,
            ya,
            82.0,
            h,
            Some(&format!("Size {lbl}")),
            Some("play"),
            ButtonKind::Secondary,
            Ctl::on(),
        );
        bx += 90.0;
    }
    button(
        ui,
        t,
        m,
        s,
        bx,
        ya,
        120.0,
        m.control_height,
        Some("Truncated label that is too long"),
        Some("info"),
        ButtonKind::Secondary,
        Ctl::on().hover(),
    );
    ya += m.control_height_large + gap * 2.0;

    ya = wb_caption(
        ui,
        t,
        m,
        s,
        x1,
        ya,
        col_w,
        "ActionButton + Tooltip - default, hover, selected, focus, disabled",
    );
    let ab = m.control_height;
    let mut bx = x1;
    for (i, icon) in ["play", "undo", "check", "gear", "info"].iter().enumerate() {
        let ctl = match i {
            1 => Ctl::on().hover(),
            2 => Ctl::on().selected(),
            3 => Ctl::on().focus(),
            4 => Ctl::off(),
            _ => Ctl::on(),
        };
        icon_button(ui, t, m, s, bx, ya, ab, ab, icon, ctl);
        bx += ab + gap;
    }
    tooltip(
        ui,
        t,
        m,
        s,
        bx + 60.0,
        ya + 2.0,
        "S2 Tooltip on hover or focus",
    );
    ya += ab + gap * 2.0;

    ya = wb_caption(
        ui,
        t,
        m,
        s,
        x1,
        ya,
        col_w,
        "Badge - neutral, accent, positive, notice, negative, informative",
    );
    let mut bx = x1;
    for (tone, name) in [
        (Tone::Neutral, "Neutral"),
        (Tone::Accent, "Accent"),
        (Tone::Positive, "Ready"),
        (Tone::Notice, "Notice"),
        (Tone::Negative, "Error"),
        (Tone::Info, "Info"),
    ] {
        bx += badge(ui, t, m, s, bx, ya, 120.0, name, tone) + m.gap_s;
    }
    badge(
        ui,
        t,
        m,
        s,
        bx,
        ya,
        70.0,
        "A very long badge label",
        Tone::Neutral,
    );
    ya += m.control_height_small + gap * 2.0;

    ya = wb_caption(
        ui,
        t,
        m,
        s,
        x1,
        ya,
        col_w,
        "Tabs + SegmentedControl - selected, hover, disabled",
    );
    tabs(
        ui,
        t,
        m,
        s,
        x1,
        ya,
        bh,
        &["Terrain", "Map", "Mesh"],
        0,
        Ctl::on(),
    );
    segmented(
        ui,
        t,
        m,
        s,
        x1 + 240.0,
        ya,
        240.0,
        bh,
        &["Comfortable", "Compact"],
        if m.density == crate::theme::Density::Compact {
            1
        } else {
            0
        },
        Ctl::on(),
    );
    tabs(
        ui,
        t,
        m,
        s,
        x1,
        ya + bh + gap,
        bh,
        &["Terrain", "Map", "Mesh"],
        1,
        Ctl::off(),
    );
    segmented(
        ui,
        t,
        m,
        s,
        x1 + 240.0,
        ya + bh + gap,
        240.0,
        bh,
        &["Off", "Disabled"],
        0,
        Ctl::off(),
    );
    ya += 2.0 * bh + gap * 3.0;

    // Column 2: fields, slider, switches, checkboxes, disclosure, table.
    let x2 = pad + col_w + pad;
    let mut yb = y;
    yb = wb_caption(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        col_w,
        "TextField / NumberField / Combobox - default, hover, focus, error, disabled",
    );
    let fw = ((col_w - gap) / 2.0).min(220.0);
    text_field(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        fw,
        bh,
        "alpine | seed 7",
        Ctl::on(),
        false,
    );
    text_field(
        ui,
        t,
        m,
        s,
        x2 + fw + gap,
        yb,
        fw,
        bh,
        "Hover state",
        Ctl::on().hover(),
        false,
    );
    text_field(
        ui,
        t,
        m,
        s,
        x2,
        yb + bh + gap,
        fw,
        bh,
        "Focus state",
        Ctl::on().focus(),
        false,
    );
    text_field(
        ui,
        t,
        m,
        s,
        x2 + fw + gap,
        yb + bh + gap,
        fw,
        bh,
        "Invalid value",
        Ctl::on(),
        true,
    );
    text_field(
        ui,
        t,
        m,
        s,
        x2,
        yb + 2.0 * (bh + gap),
        fw,
        bh,
        "Disabled field",
        Ctl::off(),
        false,
    );
    number_field(
        ui,
        t,
        m,
        s,
        x2 + fw + gap,
        yb + 2.0 * (bh + gap),
        fw,
        bh,
        "0.42",
        Ctl::on(),
        false,
    );
    yb += 3.0 * (bh + gap) + gap;

    yb = wb_caption(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        col_w,
        "Slider + NumberField + Picker + Combobox - default, focus, disabled, open",
    );
    slider(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        fw,
        bh,
        "Strength",
        "0.42",
        0.42,
        Ctl::on(),
    );
    number_field(
        ui,
        t,
        m,
        s,
        x2 + fw + gap,
        yb,
        100.0,
        bh,
        "42",
        Ctl::on(),
        false,
    );
    slider(
        ui,
        t,
        m,
        s,
        x2,
        yb + bh + gap,
        fw,
        bh,
        "Radius",
        "0.15",
        0.15,
        Ctl::on().focus(),
    );
    picker(
        ui,
        t,
        m,
        s,
        x2 + fw + gap,
        yb + bh + gap,
        fw,
        bh,
        "Shaded",
        Ctl::on(),
    );
    slider(
        ui,
        t,
        m,
        s,
        x2,
        yb + 2.0 * (bh + gap),
        fw,
        bh,
        "Disabled",
        "0.70",
        0.70,
        Ctl::off(),
    );
    combobox(
        ui,
        t,
        m,
        s,
        x2 + fw + gap,
        yb + 2.0 * (bh + gap),
        fw,
        bh,
        "al",
        &["alpine", "badlands", "billow"],
        0,
        true,
        Ctl::on().focus(),
    );
    yb += 3.0 * (bh + gap) + 3.0 * m.gap_xs + 3.0 * m.list_item_height - m.gap_s;

    yb = wb_caption(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        col_w,
        "Switch + Checkbox - off, on, focus, disabled; Disclosure",
    );
    switch(ui, t, m, s, x2, yb, m.control_height, Ctl::on());
    switch(
        ui,
        t,
        m,
        s,
        x2 + 60.0,
        yb,
        m.control_height,
        Ctl::on().selected(),
    );
    switch(
        ui,
        t,
        m,
        s,
        x2 + 120.0,
        yb,
        m.control_height,
        Ctl::on().selected().focus(),
    );
    switch(ui, t, m, s, x2 + 180.0, yb, m.control_height, Ctl::off());
    checkbox(ui, t, m, s, x2 + 260.0, yb, m.control_height, Ctl::on());
    checkbox(
        ui,
        t,
        m,
        s,
        x2 + 300.0,
        yb,
        m.control_height,
        Ctl::on().selected(),
    );
    checkbox(
        ui,
        t,
        m,
        s,
        x2 + 340.0,
        yb,
        m.control_height,
        Ctl::on().selected().focus(),
    );
    checkbox(ui, t, m, s, x2 + 380.0, yb, m.control_height, Ctl::off());
    disclosure(
        ui,
        t,
        m,
        s,
        x2,
        yb + m.control_height + gap,
        col_w,
        bh,
        "Terrain source (expanded)",
        true,
        Ctl::on(),
    );
    disclosure(
        ui,
        t,
        m,
        s,
        x2,
        yb + m.control_height + gap + bh + gap,
        col_w,
        bh,
        "Grid and seed (collapsed)",
        false,
        Ctl::on().hover(),
    );
    yb += m.control_height + 2.0 * (bh + gap) + gap;

    yb = wb_caption(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        col_w,
        "Table - header, selected row, hover row, numeric column",
    );
    let th = m.control_height_small;
    table_row(
        ui,
        t,
        m,
        s,
        x2,
        yb,
        col_w,
        th,
        &[("Map", 0.5), ("Mean", 0.25), ("Cells", 0.25)],
        true,
        Ctl::on(),
    );
    table_row(
        ui,
        t,
        m,
        s,
        x2,
        yb + th,
        col_w,
        th,
        &[("Height", 0.5), ("0.473", 0.25), ("65,536", 0.25)],
        false,
        Ctl::on(),
    );
    table_row(
        ui,
        t,
        m,
        s,
        x2,
        yb + 2.0 * th,
        col_w,
        th,
        &[("Flow", 0.5), ("0.120", 0.25), ("65,536", 0.25)],
        false,
        Ctl::on().selected(),
    );
    table_row(
        ui,
        t,
        m,
        s,
        x2,
        yb + 3.0 * th,
        col_w,
        th,
        &[
            ("A very long map name that must be clipped", 0.5),
            ("0.088", 0.25),
            ("65,536", 0.25),
        ],
        false,
        Ctl::on().hover(),
    );
    table_row(
        ui,
        t,
        m,
        s,
        x2,
        yb + 4.0 * th,
        col_w,
        th,
        &[("Sediment", 0.5), ("-", 0.25), ("-", 0.25)],
        false,
        Ctl::on(),
    );
    yb += 5.0 * th + gap * 2.0;

    // Bottom band: cards, node cards, toolbar, status bar, toast, dialog.
    let y3 = ya.max(yb) + pad;
    let card_h = 3.0 * m.label_row + 2.0 * m.pad_card;
    let card_w = ((lw - 2.0 * pad - 3.0 * gap) / 4.0).min(270.0);
    section(
        ui,
        t,
        m,
        s,
        pad,
        y3,
        lw - 2.0 * pad,
        "Card / LayerCard",
        "default, hover, selected, focus, truncated",
    );
    let cx0 = pad;
    let cy0 = y3 + m.label_row + m.gap_s;
    layer_card(
        ui,
        t,
        m,
        s,
        cx0,
        cy0,
        card_w,
        card_h,
        "image",
        "Generate",
        "Presets and custom generators",
        "alpine | 256x256 | seed 7",
        Ctl::on(),
    );
    layer_card(
        ui,
        t,
        m,
        s,
        cx0 + (card_w + gap),
        cy0,
        card_w,
        card_h,
        "zap",
        "Erosion",
        "Hydraulic + thermal droplets",
        "not run yet",
        Ctl::on().hover(),
    );
    layer_card(
        ui,
        t,
        m,
        s,
        cx0 + 2.0 * (card_w + gap),
        cy0,
        card_w,
        card_h,
        "gear",
        "Brush",
        "Raise, lower, smooth, flatten",
        "alive",
        Ctl::on().selected(),
    );
    layer_card(
        ui,
        t,
        m,
        s,
        cx0 + 3.0 * (card_w + gap),
        cy0,
        card_w,
        card_h,
        "download",
        "Export with a long name",
        "PNG | OBJ | STL | .terrane",
        "local save slots and .tses",
        Ctl::on().focus(),
    );

    let ny = cy0 + card_h + gap * 2.0;
    wb_caption(
        ui,
        t,
        m,
        s,
        pad,
        ny,
        300.0,
        "NodeCard - default, hover, selected, focus; title and port rows never overlap",
    );
    let nw = 190.0;
    let nh = node_card_height(3);
    let n0 = ny + m.label_row + m.gap_s;
    node_card(
        ui,
        t,
        m,
        s,
        pad,
        n0,
        nw,
        nh,
        "Generator",
        "gen1",
        &["mask"],
        &["height", "scalar"],
        Ctl::on(),
    );
    node_card(
        ui,
        t,
        m,
        s,
        pad + nw + gap,
        n0,
        nw,
        nh,
        "Operation",
        "op1",
        &["height", "layer", "amount"],
        &["height"],
        Ctl::on().hover(),
    );
    node_card(
        ui,
        t,
        m,
        s,
        pad + 2.0 * (nw + gap),
        n0,
        210.0,
        nh,
        "Long node title clipped with tooltip",
        "msk1",
        &["height", "protect"],
        &["mask"],
        Ctl::on().selected(),
    );
    node_card(
        ui,
        t,
        m,
        s,
        pad + 2.0 * (nw + gap) + 220.0,
        n0,
        nw,
        nh,
        "Focus state",
        "thm1",
        &["height"],
        &["height"],
        Ctl::on().focus(),
    );

    let by = n0 + nh + gap * 2.0;
    let bar_w = lw - 2.0 * pad;
    let th3 = m.control_height_large;
    toolbar(ui, t, m, s, pad, by, bar_w, th3);
    let mut bx2 = pad + m.gap_l;
    for (lbl, kind) in [
        ("New", ButtonKind::Secondary),
        ("Open", ButtonKind::Secondary),
        ("Save", ButtonKind::Primary),
        ("Export", ButtonKind::Accent),
    ] {
        let w = (ui.text_width_px(lbl, m.font_ui * s, WEIGHT_SEMIBOLD) / s)
            + m.icon_size
            + m.gap_s
            + 2.0 * m.pill_edge;
        button(
            ui,
            t,
            m,
            s,
            bx2,
            by + (th3 - m.control_height) * 0.5,
            w,
            m.control_height,
            Some(lbl),
            Some("play"),
            kind,
            Ctl::on(),
        );
        bx2 += w + gap;
    }
    panel_header(
        ui,
        t,
        m,
        s,
        pad,
        by + th3 + gap,
        320.0,
        m.control_height,
        Some("workflow"),
        "Node graph",
        "9 nodes  9 links",
    );
    project_block(
        ui,
        t,
        m,
        s,
        pad + 360.0,
        by + th3 + gap,
        220.0,
        m.control_height,
        "untitled.terrane",
        "512x512 | v1.4.0 | undo 0",
    );
    toast(
        ui,
        t,
        m,
        s,
        lw - pad - 160.0,
        by + th3 + gap,
        320.0,
        "Toast: saved to slot 1",
    );

    let sb_y = by + th3 + 2.0 * gap + m.control_height;
    toolbar(ui, t, m, s, pad, sb_y, bar_w, m.control_height);
    let mut sx = pad + m.gap_l;
    for text in [
        "Terrane core 1.4.0",
        "grid 512x512",
        "backend WebGL 2",
        "local save | slot 1",
        "step 12 ms",
    ] {
        let w = ui.text_width_px(text, m.font_small * s, WEIGHT_REGULAR) / s;
        status_item(ui, t, m, s, sx, sb_y, w, m.control_height, text);
        sx += w + m.gap_xl;
    }
    status_item(
        ui,
        t,
        m,
        s,
        sx,
        sb_y,
        (pad + bar_w - sx).max(0.0),
        m.control_height,
        "limits: grid 64-2048 | 1,024 MiB budget",
    );

    let dlg_y = sb_y + m.control_height + gap * 2.0;
    let dlg_w = 340.0_f32.min(col_w);
    if dlg_y + 130.0 < lh - m.gap_s {
        let body = dialog_frame(
            ui,
            t,
            m,
            s,
            pad,
            dlg_y,
            dlg_w,
            120.0,
            "About this web build",
        );
        let (bx3, by3, bw3, _) = body;
        text_field(
            ui,
            t,
            m,
            s,
            bx3,
            by3 + 4.0,
            bw3,
            m.control_height,
            "Dialog body text field",
            Ctl::on(),
            false,
        );
    }
    if dlg_y + 130.0 < lh - m.gap_s {
        // SplitPane specimen: geometry from split_pane(), divider from Tier 3.
        let (a, d, b) = split_pane(300.0, 0.35, 80.0, 120.0, m.gap_l);
        let sx = pad + dlg_w + pad;
        let sy = dlg_y + 60.0;
        wb_caption(
            ui,
            t,
            m,
            s,
            sx,
            dlg_y,
            300.0,
            "SplitPane - first pane, divider, second pane",
        );
        ui.rounded_rect(
            sx * s,
            sy * s,
            a * s,
            48.0 * s,
            m.radius_control * s,
            tc(t, st::T2_SURFACE_LAYER_1_LIGHT, st::T2_SURFACE_LAYER_1_DARK),
        );
        ui.rect(
            (sx + a) * s,
            sy * s,
            d * s,
            48.0 * s,
            tc(t, st::T2_BORDER_SUBTLE_LIGHT, st::T2_BORDER_SUBTLE_DARK),
        );
        ui.rounded_rect(
            (sx + a + d) * s,
            sy * s,
            b * s,
            48.0 * s,
            m.radius_control * s,
            tc(t, st::T2_SURFACE_LAYER_2_LIGHT, st::T2_SURFACE_LAYER_2_DARK),
        );
        let dx = sx;
        wb_caption(
            ui,
            t,
            m,
            s,
            dx,
            dlg_y + 132.0,
            300.0,
            "Empty state and loading state",
        );
        ui.rounded_rect(
            dx * s,
            (dlg_y + m.label_row + m.gap_s) * s,
            220.0 * s,
            64.0 * s,
            m.radius_control * s,
            tc(t, st::T2_SURFACE_LAYER_1_LIGHT, st::T2_SURFACE_LAYER_1_DARK),
        );
        ui.text_in(
            dx * s,
            (dlg_y + m.label_row + m.gap_s) * s,
            220.0 * s,
            64.0 * s,
            "No layer matches this filter.",
            m.font_small * s,
            WEIGHT_REGULAR,
            tc(t, st::T2_INK_SUBDUED_LIGHT, st::T2_INK_SUBDUED_DARK),
        );
        let lx2 = dx + 240.0;
        ui.rounded_rect(
            lx2 * s,
            (dlg_y + m.label_row + m.gap_s) * s,
            160.0 * s,
            64.0 * s,
            m.radius_control * s,
            tc(t, st::T2_SURFACE_LAYER_1_LIGHT, st::T2_SURFACE_LAYER_1_DARK),
        );
        button(
            ui,
            t,
            m,
            s,
            lx2 + 20.0,
            dlg_y + m.label_row + m.gap_s + 14.0,
            120.0,
            m.control_height,
            Some("Generating..."),
            Some("sync"),
            ButtonKind::Secondary,
            Ctl::off(),
        );
    }

    // Panels and dialogs: the shared pieces the rewritten Materials, Objects,
    // Maps, Masks and export dialog panels are built from.
    let py = lh - 272.0;
    wb_caption(
        ui,
        t,
        m,
        s,
        pad,
        py,
        lw - 2.0 * pad,
        "Panels and dialogs - sidebar_frame, PanelHeader, ListItem, thumb_card, EmptyState, field_label",
    );
    let py2 = py + m.label_row + m.gap_s;
    let fw = 300.0;
    let (sx, sy, sw, _sh) = sidebar_frame(
        ui,
        t,
        m,
        s,
        pad,
        py2,
        fw,
        240.0,
        "package",
        "Objects panel",
        "2 items",
    );
    list_item(
        ui,
        t,
        m,
        s,
        sx,
        sy,
        sw,
        m.control_height,
        "box1 | box | 0.50, 0.50",
        true,
        false,
    );
    list_item(
        ui,
        t,
        m,
        s,
        sx,
        sy + m.control_height + m.gap_xs,
        sw,
        m.control_height,
        "cyl1 | cylinder | 0.25, 0.75",
        false,
        true,
    );
    let card_h = 3.0 * (m.font_small * m.line_ui) + 2.0 * m.gap_m;
    let ty = sy + 2.0 * (m.control_height + m.gap_xs) + m.gap_s;
    let _ = thumb_card(
        ui,
        t,
        m,
        s,
        sx,
        ty,
        sw,
        card_h,
        None,
        "image",
        "grass",
        "rough 0.80 | colour grass | roughness flat",
        "slope 0..30 deg | height 0..0.58",
        Ctl::on(),
    );
    let ey = ty + card_h + m.gap_m;
    let _ = empty_state(
        ui,
        t,
        m,
        s,
        sx,
        ey,
        sw,
        m.control_height,
        "EmptyState: no objects yet. Add a box or import a mesh.",
    );
    let fx = pad + fw + pad;
    let label_row = field_label(ui, t, m, s, fx, py2, fw, "Field label above a TextField");
    let _ = text_field(
        ui,
        t,
        m,
        s,
        fx,
        py2 + label_row + m.gap_xs,
        240.0,
        m.control_height,
        "Select an object",
        Ctl::off(),
        false,
    );
    let _ = list_item(
        ui,
        t,
        m,
        s,
        fx,
        py2 + label_row + m.gap_xs + m.control_height + m.gap_m,
        240.0,
        m.control_height,
        "ListItem default",
        false,
        false,
    );
    let _ = lh;
}

fn kind_name(kind: ButtonKind) -> &'static str {
    match kind {
        ButtonKind::Primary => "Primary",
        ButtonKind::Secondary => "Secondary",
        ButtonKind::Quiet => "Quiet",
        ButtonKind::Accent => "Accent",
        ButtonKind::Negative => "Negative",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_label_truncates_with_three_dots_and_never_overflows() {
        let (s, cut) = fit_label("Generator", 1000.0, 12.0, WEIGHT_SEMIBOLD);
        assert_eq!(s, "Generator");
        assert!(!cut);
        let (s, cut) = fit_label(
            "A very long node title that cannot fit",
            80.0,
            12.0,
            WEIGHT_SEMIBOLD,
        );
        assert!(cut && s.ends_with("..."));
        assert!(font::text_width_px(&s, 12.0, WEIGHT_SEMIBOLD) <= 80.0);
        let (s, cut) = fit_label("x", 1.0, 12.0, WEIGHT_REGULAR);
        assert!(cut && s == "...");
        assert_eq!(
            fit_label("", 10.0, 12.0, WEIGHT_REGULAR),
            (String::new(), false)
        );
    }

    #[test]
    fn tiers_and_metrics_come_from_the_generated_tokens() {
        let c = Metrics::new(crate::theme::Density::Comfortable);
        let k = Metrics::new(crate::theme::Density::Compact);
        assert_eq!(c.control_height, 32.0);
        assert_eq!(k.control_height, 24.0);
        assert_eq!(c.control_height_small, 24.0);
        assert_eq!(k.control_height_small, 20.0);
        assert_eq!(c.label_row, 24.0);
        assert_eq!(k.label_row, 20.0);
        assert_eq!(c.pill_edge, 16.0);
        assert_eq!(k.pill_edge, 12.0);
        assert_eq!(c.font_ui, 14.0);
        assert_eq!(c.font_small, 12.0);
        assert_eq!(c.line_ui, 1.5);
        assert_eq!(c.border_hairline, 1.0);
        assert_eq!(c.border_thick, 2.0);
        // compact rows never collide: every compact step is smaller and the
        // compact control still meets the 20 px minimum hit target.
        assert!(k.control_height < c.control_height);
        assert!(k.control_height_small >= 20.0);
        assert!(k.label_row <= k.control_height);
        assert_eq!(st::TIER2_COLOUR_COUNT, 47);
        assert_eq!(st::TIER3_COUNT, 79);
    }

    #[test]
    fn node_card_reserves_title_and_port_rows() {
        // The first port centre starts below the title row.
        assert!(node_port_offset(0) > node_title_row());
        // Each port row is at least the small line height.
        assert!(node_port_row() >= st::T2_FONT_SMALL * st::T2_LINE_UI - 0.01);
        assert!(node_port_offset(1) - node_port_offset(0) >= node_port_row() - 0.01);
        // Total height contains the last port row.
        let h = node_card_height(3);
        assert!(h > node_port_offset(2) + node_port_row() * 0.5);
    }

    #[test]
    fn split_pane_keeps_minimums_and_total() {
        let (a, d, b) = split_pane(1000.0, 0.25, 270.0, 400.0, 8.0);
        assert_eq!(d, 8.0);
        assert_eq!(a + d + b, 1000.0);
        assert!(a >= 270.0 && b >= 400.0);
        let (a, d, b) = split_pane(600.0, 0.95, 270.0, 400.0, 8.0);
        assert!(a + d + b == 600.0 && a >= 270.0 && d == 8.0);
        // When the two minimums cannot both fit, the first keeps its minimum
        // and the second yields; the panes still fill the total.
        let (a, d, b) = split_pane(500.0, 0.5, 270.0, 400.0, 8.0);
        assert!(a + d + b == 500.0 && a >= 270.0 && b > 0.0);
    }
}
