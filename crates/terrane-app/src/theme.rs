//! GitHub Primer design tokens ported into the native editor theme.
//!
//! Source: `@primer/primitives` 9.1.1
//! (https://unpkg.com/@primer/primitives@9.1.1/dist/css/functional/):
//! - `themes/dark.css`, `themes/light.css` (functional colour roles)
//! - `size/border.css` (border widths and radii)
//! - `size/size.css` and `typography/typography.css` (spacing, type scale)
//!
//! Colours are stored as sRGB bytes with an alpha channel (8-digit Primer hex
//! values keep their alpha). Spacing is on Primer's 4px grid. The terrain
//! viewport keeps its own Meridian data colours; only the tool chrome uses
//! these roles.

/// Light or dark UI colour scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    /// Primer dark theme (default).
    Dark,
    /// Primer light theme.
    Light,
}

impl ThemeMode {
    /// Parse `light` or `dark`.
    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "dark" => Some(ThemeMode::Dark),
            "light" => Some(ThemeMode::Light),
            _ => None,
        }
    }

    /// Canonical name used in JSON, CLI and status messages.
    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        }
    }

    /// The opposite scheme.
    pub fn toggled(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }
}

// Primer spacing scale (4px grid), border widths and radii.
/// 4px base spacing unit.
#[allow(dead_code)]
pub const SPACE_1: f32 = 4.0;
/// 8px spacing.
#[allow(dead_code)]
pub const SPACE_2: f32 = 8.0;
/// 12px spacing.
#[allow(dead_code)]
pub const SPACE_3: f32 = 12.0;
/// 16px spacing.
#[allow(dead_code)]
pub const SPACE_4: f32 = 16.0;
/// 20px spacing.
#[allow(dead_code)]
pub const SPACE_5: f32 = 20.0;
/// 24px spacing.
#[allow(dead_code)]
pub const SPACE_6: f32 = 24.0;
/// Thin border width (Primer `borderWidth-thin`).
pub const BORDER_THIN: f32 = 1.0;
/// Thick border width (Primer `borderWidth-thick`).
pub const BORDER_THICK: f32 = 2.0;
/// Small radius (Primer `borderRadius-small`, 3px).
pub const RADIUS_SMALL: f32 = 3.0;
/// Default control radius (Primer `borderRadius-medium` / default, 6px).
pub const RADIUS_MEDIUM: f32 = 6.0;
/// Dialog radius (Primer `borderRadius-large`, 12px).
pub const RADIUS_LARGE: f32 = 12.0;

// Primer typography scale (body small 12/16, body medium 14/20, title small
// 16/24 semibold, title medium 20/32 semibold, caption 12/16).
/// Small body / caption size in px.
pub const FONT_SMALL: f32 = 12.0;
/// Default UI body size in px.
pub const FONT_BODY: f32 = 14.0;
/// Title small size in px.
pub const FONT_TITLE_SMALL: f32 = 16.0;
/// Title medium size in px.
#[allow(dead_code)]
pub const FONT_TITLE_MEDIUM: f32 = 20.0;
/// Line height for small body text.
#[allow(dead_code)]
pub const LINE_SMALL: f32 = 16.0;
/// Line height for body text.
#[allow(dead_code)]
pub const LINE_BODY: f32 = 20.0;
/// Regular weight.
pub const WEIGHT_REGULAR: u8 = 0;
/// Semibold weight.
pub const WEIGHT_SEMIBOLD: u8 = 1;

/// Resolved Primer colour roles, stored as sRGB bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Active scheme.
    pub mode: ThemeMode,
    // Foreground roles.
    /// `fgColor.default`.
    pub fg_default: [u8; 4],
    /// `fgColor.muted`.
    pub fg_muted: [u8; 4],
    /// `fgColor.onEmphasis`.
    pub fg_on_emphasis: [u8; 4],
    /// `fgColor.accent`.
    pub fg_accent: [u8; 4],
    /// `fgColor.success`.
    pub fg_success: [u8; 4],
    /// `fgColor.attention`.
    pub fg_attention: [u8; 4],
    /// `fgColor.danger`.
    pub fg_danger: [u8; 4],
    /// `fgColor.disabled`.
    pub fg_disabled: [u8; 4],
    // Background roles.
    /// `bgColor.default`.
    pub bg_default: [u8; 4],
    /// `bgColor.muted`.
    pub bg_muted: [u8; 4],
    /// `bgColor.inset`.
    pub bg_inset: [u8; 4],
    /// `bgColor.emphasis`.
    pub bg_emphasis: [u8; 4],
    /// `bgColor.accent.emphasis`.
    pub bg_accent_emphasis: [u8; 4],
    /// `bgColor.accent.muted`.
    pub bg_accent_muted: [u8; 4],
    /// `bgColor.success.emphasis`.
    pub bg_success_emphasis: [u8; 4],
    /// `bgColor.success.muted`.
    pub bg_success_muted: [u8; 4],
    /// `bgColor.danger.emphasis`.
    pub bg_danger_emphasis: [u8; 4],
    /// `bgColor.danger.muted`.
    pub bg_danger_muted: [u8; 4],
    /// `bgColor.attention.emphasis`.
    pub bg_attention_emphasis: [u8; 4],
    /// `bgColor.attention.muted`.
    pub bg_attention_muted: [u8; 4],
    /// `bgColor.disabled`.
    pub bg_disabled: [u8; 4],
    /// `bgColor.neutral.muted`.
    pub bg_neutral_muted: [u8; 4],
    // Border roles.
    /// `borderColor.default`.
    pub border_default: [u8; 4],
    /// `borderColor.muted`.
    pub border_muted: [u8; 4],
    /// `borderColor.emphasis`.
    pub border_emphasis: [u8; 4],
    /// `borderColor.accent.emphasis`.
    pub border_accent_emphasis: [u8; 4],
    /// `borderColor.accent.muted`.
    pub border_accent_muted: [u8; 4],
    /// `borderColor.success.emphasis`.
    pub border_success_emphasis: [u8; 4],
    /// `borderColor.danger.emphasis`.
    pub border_danger_emphasis: [u8; 4],
    /// `borderColor.attention.emphasis`.
    pub border_attention_emphasis: [u8; 4],
    /// `borderColor.disabled`.
    pub border_disabled: [u8; 4],
    // Control roles.
    /// `control.bgColor.rest`.
    pub control_bg_rest: [u8; 4],
    /// `control.bgColor.hover`.
    pub control_bg_hover: [u8; 4],
    /// `control.bgColor.active`.
    pub control_bg_active: [u8; 4],
    /// `control.bgColor.disabled`.
    pub control_bg_disabled: [u8; 4],
    /// `control.fgColor.rest`.
    pub control_fg_rest: [u8; 4],
    /// `control.fgColor.disabled`.
    pub control_fg_disabled: [u8; 4],
    /// `control.borderColor.rest`.
    pub control_border_rest: [u8; 4],
    /// `control.borderColor.emphasis`.
    pub control_border_emphasis: [u8; 4],
    /// `control.borderColor.disabled`.
    pub control_border_disabled: [u8; 4],
    /// `control.checked.bgColor.rest`.
    pub control_checked: [u8; 4],
    // Button roles.
    /// `button.default.bgColor.rest`.
    pub btn_default_bg: [u8; 4],
    /// `button.default.bgColor.hover`.
    pub btn_default_hover: [u8; 4],
    /// `button.default.bgColor.active`.
    pub btn_default_active: [u8; 4],
    /// `button.default.borderColor.rest`.
    pub btn_default_border: [u8; 4],
    /// `button.default.fgColor.rest`.
    pub btn_default_fg: [u8; 4],
    /// `button.primary.bgColor.rest`.
    pub btn_primary_bg: [u8; 4],
    /// `button.primary.bgColor.hover`.
    pub btn_primary_hover: [u8; 4],
    /// `button.primary.bgColor.active`.
    pub btn_primary_active: [u8; 4],
    /// `button.primary.bgColor.disabled`.
    pub btn_primary_bg_disabled: [u8; 4],
    /// `button.primary.fgColor.rest`.
    pub btn_primary_fg: [u8; 4],
    /// `button.primary.fgColor.disabled`.
    pub btn_primary_fg_disabled: [u8; 4],
    /// `button.danger.bgColor.rest`.
    pub btn_danger_bg: [u8; 4],
    /// `button.danger.bgColor.hover`.
    pub btn_danger_hover: [u8; 4],
    /// `button.danger.borderColor.rest`.
    pub btn_danger_border: [u8; 4],
    /// `button.danger.fgColor.rest`.
    pub btn_danger_fg: [u8; 4],
    /// `button.danger.fgColor.hover`.
    pub btn_danger_fg_hover: [u8; 4],
    /// `button.invisible.bgColor.hover`.
    pub btn_invisible_hover: [u8; 4],
    /// `button.invisible.bgColor.active`.
    pub btn_invisible_active: [u8; 4],
    /// `button.invisible.fgColor.rest`.
    pub btn_invisible_fg: [u8; 4],
    /// `button.invisible.iconColor.rest`.
    pub btn_invisible_icon: [u8; 4],
    // Focus and overlay roles.
    /// `focus.outlineColor`.
    pub focus_outline: [u8; 4],
    /// `overlay.backdrop.bgColor`.
    pub overlay_backdrop: [u8; 4],
    /// Translucent panel backdrop derived from `bgColor.muted`.
    pub panel_overlay: [u8; 4],
    /// Tooltip / hint backdrop.
    pub hint_backdrop: [u8; 4],
    /// Subtle shadow colour under floating panels.
    pub shadow: [u8; 4],
}

impl Theme {
    /// Resolve the Primer token set for `mode`.
    pub fn for_mode(mode: ThemeMode) -> &'static Theme {
        match mode {
            ThemeMode::Dark => &DARK,
            ThemeMode::Light => &LIGHT,
        }
    }

    /// True for the light scheme.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_light(&self) -> bool {
        self.mode == ThemeMode::Light
    }
}

const fn rgba(hex: u32) -> [u8; 4] {
    [
        ((hex >> 24) & 0xff) as u8,
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    ]
}

const fn rgb(hex: u32) -> [u8; 4] {
    [
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
        0xff,
    ]
}

/// Primer light functional theme (@primer/primitives 9.1.1).
static LIGHT: Theme = Theme {
    mode: ThemeMode::Light,
    fg_default: rgb(0x1f2328),
    fg_muted: rgb(0x59636e),
    fg_on_emphasis: rgb(0xffffff),
    fg_accent: rgb(0x0969da),
    fg_success: rgb(0x1a7f37),
    fg_attention: rgb(0x9a6700),
    fg_danger: rgb(0xd1242f),
    fg_disabled: rgb(0x818b98),
    bg_default: rgb(0xffffff),
    bg_muted: rgb(0xf6f8fa),
    bg_inset: rgb(0xf6f8fa),
    bg_emphasis: rgb(0x25292e),
    bg_accent_emphasis: rgb(0x0969da),
    bg_accent_muted: rgb(0xddf4ff),
    bg_success_emphasis: rgb(0x1f883d),
    bg_success_muted: rgb(0xdafbe1),
    bg_danger_emphasis: rgb(0xcf222e),
    bg_danger_muted: rgb(0xffebe9),
    bg_attention_emphasis: rgb(0x9a6700),
    bg_attention_muted: rgb(0xfff8c5),
    bg_disabled: rgb(0xeff2f5),
    bg_neutral_muted: rgba(0x818b981f),
    border_default: rgb(0xd1d9e0),
    border_muted: rgba(0xd1d9e0b3),
    border_emphasis: rgb(0x818b98),
    border_accent_emphasis: rgb(0x0969da),
    border_accent_muted: rgba(0x54aeff66),
    border_success_emphasis: rgb(0x1a7f37),
    border_danger_emphasis: rgb(0xcf222e),
    border_attention_emphasis: rgb(0x9a6700),
    border_disabled: rgba(0x818b981a),
    control_bg_rest: rgb(0xf6f8fa),
    control_bg_hover: rgb(0xeff2f5),
    control_bg_active: rgb(0xe6eaef),
    control_bg_disabled: rgb(0xeff2f5),
    control_fg_rest: rgb(0x25292e),
    control_fg_disabled: rgb(0x818b98),
    control_border_rest: rgb(0xd1d9e0),
    control_border_emphasis: rgb(0x818b98),
    control_border_disabled: rgba(0x818b981a),
    control_checked: rgb(0x0969da),
    btn_default_bg: rgb(0xf6f8fa),
    btn_default_hover: rgb(0xeff2f5),
    btn_default_active: rgb(0xe6eaef),
    btn_default_border: rgb(0xd1d9e0),
    btn_default_fg: rgb(0x25292e),
    btn_primary_bg: rgb(0x1f883d),
    btn_primary_hover: rgb(0x1c8139),
    btn_primary_active: rgb(0x197935),
    btn_primary_bg_disabled: rgb(0x95d8a6),
    btn_primary_fg: rgb(0xffffff),
    btn_primary_fg_disabled: rgba(0xffffffcc),
    btn_danger_bg: rgb(0xf6f8fa),
    btn_danger_hover: rgb(0xa40e26),
    btn_danger_border: rgb(0xd1d9e0),
    btn_danger_fg: rgb(0xd1242f),
    btn_danger_fg_hover: rgb(0xffffff),
    btn_invisible_hover: rgba(0x818b981a),
    btn_invisible_active: rgba(0x818b9826),
    btn_invisible_fg: rgb(0x25292e),
    btn_invisible_icon: rgb(0x59636e),
    focus_outline: rgb(0x0969da),
    overlay_backdrop: rgba(0xc8d1da66),
    panel_overlay: rgba(0xffffffeb),
    hint_backdrop: rgba(0xffffffe0),
    shadow: rgba(0x25292e1f),
};

/// Primer dark functional theme (@primer/primitives 9.1.1).
static DARK: Theme = Theme {
    mode: ThemeMode::Dark,
    fg_default: rgb(0xf0f6fc),
    fg_muted: rgb(0x9198a1),
    fg_on_emphasis: rgb(0xffffff),
    fg_accent: rgb(0x4493f8),
    fg_success: rgb(0x3fb950),
    fg_attention: rgb(0xd29922),
    fg_danger: rgb(0xf85149),
    fg_disabled: rgba(0x656c7699),
    bg_default: rgb(0x0d1117),
    bg_muted: rgb(0x151b23),
    bg_inset: rgb(0x010409),
    bg_emphasis: rgb(0x3d444d),
    bg_accent_emphasis: rgb(0x1f6feb),
    bg_accent_muted: rgba(0x388bfd1a),
    bg_success_emphasis: rgb(0x238636),
    bg_success_muted: rgba(0x2ea04326),
    bg_danger_emphasis: rgb(0xda3633),
    bg_danger_muted: rgba(0xf851491a),
    bg_attention_emphasis: rgb(0x9e6a03),
    bg_attention_muted: rgba(0xbb800926),
    bg_disabled: rgb(0x212830),
    bg_neutral_muted: rgba(0x656c7633),
    border_default: rgb(0x3d444d),
    border_muted: rgba(0x3d444db3),
    border_emphasis: rgb(0x656c76),
    border_accent_emphasis: rgb(0x1f6feb),
    border_accent_muted: rgba(0x388bfd66),
    border_success_emphasis: rgb(0x238636),
    border_danger_emphasis: rgb(0xda3633),
    border_attention_emphasis: rgb(0x9e6a03),
    border_disabled: rgba(0x656c761a),
    control_bg_rest: rgb(0x212830),
    control_bg_hover: rgb(0x262c36),
    control_bg_active: rgb(0x2a313c),
    control_bg_disabled: rgb(0x212830),
    control_fg_rest: rgb(0xf0f6fc),
    control_fg_disabled: rgba(0x656c7699),
    control_border_rest: rgb(0x3d444d),
    control_border_emphasis: rgb(0x656c76),
    control_border_disabled: rgba(0x656c761a),
    control_checked: rgb(0x1f6feb),
    btn_default_bg: rgb(0x212830),
    btn_default_hover: rgb(0x262c36),
    btn_default_active: rgb(0x2a313c),
    btn_default_border: rgb(0x3d444d),
    btn_default_fg: rgb(0xf0f6fc),
    btn_primary_bg: rgb(0x238636),
    btn_primary_hover: rgb(0x29903b),
    btn_primary_active: rgb(0x2e9a40),
    btn_primary_bg_disabled: rgb(0x105823),
    btn_primary_fg: rgb(0xffffff),
    btn_primary_fg_disabled: rgba(0xffffff66),
    btn_danger_bg: rgb(0x212830),
    btn_danger_hover: rgb(0xb62324),
    btn_danger_border: rgb(0x3d444d),
    btn_danger_fg: rgb(0xfa5e55),
    btn_danger_fg_hover: rgb(0xffffff),
    btn_invisible_hover: rgba(0x656c7633),
    btn_invisible_active: rgba(0x656c7640),
    btn_invisible_fg: rgb(0xf0f6fc),
    btn_invisible_icon: rgb(0x9198a1),
    focus_outline: rgb(0x1f6feb),
    overlay_backdrop: rgba(0x21283066),
    panel_overlay: rgba(0x151b23f2),
    hint_backdrop: rgba(0x0d1117cc),
    shadow: rgba(0x01040966),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primer_roles_match_tokens_in_both_themes() {
        let dark = Theme::for_mode(ThemeMode::Dark);
        assert_eq!(dark.bg_default, [0x0d, 0x11, 0x17, 0xff]);
        assert_eq!(dark.fg_default, [0xf0, 0xf6, 0xfc, 0xff]);
        assert_eq!(dark.bg_accent_emphasis, [0x1f, 0x6f, 0xeb, 0xff]);
        assert_eq!(dark.btn_primary_bg, [0x23, 0x86, 0x36, 0xff]);
        assert_eq!(dark.focus_outline, [0x1f, 0x6f, 0xeb, 0xff]);
        let light = Theme::for_mode(ThemeMode::Light);
        assert_eq!(light.bg_default, [0xff, 0xff, 0xff, 0xff]);
        assert_eq!(light.fg_default, [0x1f, 0x23, 0x28, 0xff]);
        assert_eq!(light.bg_accent_emphasis, [0x09, 0x69, 0xda, 0xff]);
        assert_eq!(light.btn_primary_bg, [0x1f, 0x88, 0x3d, 0xff]);
        assert!(light.is_light() && !dark.is_light());
    }

    #[test]
    fn theme_mode_parses_and_toggles() {
        assert_eq!(ThemeMode::parse("light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::parse("DARK"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::parse("blue"), None);
        assert_eq!(ThemeMode::Dark.toggled(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggled(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Light.as_str(), "light");
    }

    #[test]
    fn spacing_and_radius_follow_primer_scale() {
        assert_eq!(SPACE_1, 4.0);
        assert_eq!(SPACE_2, 8.0);
        assert_eq!(RADIUS_MEDIUM, 6.0);
        assert_eq!(RADIUS_LARGE, 12.0);
        assert_eq!(BORDER_THIN, 1.0);
        assert_eq!(FONT_BODY, 14.0);
        assert_eq!(LINE_BODY, 20.0);
    }
}
