//! The Meridian palette shared by maps and renders.
//!
//! Hex values are sRGB. See `docs/BRAND.md` for the rules that go with them.

/// Meridian palette colour: name, sRGB hex, 8-bit RGB.
#[derive(Clone, Copy, Debug)]
pub struct Colour {
    /// Colour name.
    pub name: &'static str,
    /// sRGB hex string.
    pub hex: &'static str,
    /// 8-bit sRGB channels.
    pub rgb: [u8; 3],
}

/// Ink: background and text.
pub const INK: Colour = Colour {
    name: "Ink",
    hex: "#0B1620",
    rgb: [0x0B, 0x16, 0x20],
};
/// Deep meridian water.
pub const DEEP: Colour = Colour {
    name: "Deep",
    hex: "#0E3B43",
    rgb: [0x0E, 0x3B, 0x43],
};
/// Sea water.
pub const SEA: Colour = Colour {
    name: "Sea",
    hex: "#124E5C",
    rgb: [0x12, 0x4E, 0x5C],
};
/// Meridian accent (brand teal).
pub const MERIDIAN: Colour = Colour {
    name: "Meridian",
    hex: "#1FA7A0",
    rgb: [0x1F, 0xA7, 0xA0],
};
/// Shallow water.
pub const SHALLOW: Colour = Colour {
    name: "Shallow",
    hex: "#4FB8B0",
    rgb: [0x4F, 0xB8, 0xB0],
};
/// Sand and beaches.
pub const SAND: Colour = Colour {
    name: "Sand",
    hex: "#E3D2A6",
    rgb: [0xE3, 0xD2, 0xA6],
};
/// Grass and meadows.
pub const GRASS: Colour = Colour {
    name: "Grass",
    hex: "#7FA35C",
    rgb: [0x7F, 0xA3, 0x5C],
};
/// Forest.
pub const FOREST: Colour = Colour {
    name: "Forest",
    hex: "#3F6B4B",
    rgb: [0x3F, 0x6B, 0x4B],
};
/// Rock.
pub const ROCK: Colour = Colour {
    name: "Rock",
    hex: "#817A6E",
    rgb: [0x81, 0x7A, 0x6E],
};
/// Dark rock and shadowed cliffs.
pub const ROCK_DARK: Colour = Colour {
    name: "Rock Dark",
    hex: "#4B4742",
    rgb: [0x4B, 0x47, 0x42],
};
/// Snow and ice.
pub const SNOW: Colour = Colour {
    name: "Snow",
    hex: "#F4F6F8",
    rgb: [0xF4, 0xF6, 0xF8],
};
/// Sediment and silt.
pub const SEDIMENT: Colour = Colour {
    name: "Sediment",
    hex: "#C49A6C",
    rgb: [0xC4, 0x9A, 0x6C],
};
/// Erosion scars.
pub const EROSION: Colour = Colour {
    name: "Erosion",
    hex: "#B4553A",
    rgb: [0xB4, 0x55, 0x3A],
};
/// Amber accent for warnings and highlights.
pub const AMBER: Colour = Colour {
    name: "Amber",
    hex: "#E0A23C",
    rgb: [0xE0, 0xA2, 0x3C],
};
/// Flow lines and teal highlights.
pub const FLOW: Colour = Colour {
    name: "Flow",
    hex: "#4FD1C5",
    rgb: [0x4F, 0xD1, 0xC5],
};
/// Wet ground.
pub const WET: Colour = Colour {
    name: "Wet",
    hex: "#2F6F80",
    rgb: [0x2F, 0x6F, 0x80],
};
/// Wireframe lines.
pub const WIRE: Colour = Colour {
    name: "Wire",
    hex: "#8BE9E0",
    rgb: [0x8B, 0xE9, 0xE0],
};
/// Paper: light neutral for documents.
pub const PAPER: Colour = Colour {
    name: "Paper",
    hex: "#F7F4EE",
    rgb: [0xF7, 0xF4, 0xEE],
};

/// All Meridian palette colours, in documentation order.
pub const ALL: [Colour; 16] = [
    INK, DEEP, SEA, MERIDIAN, SHALLOW, SAND, GRASS, FOREST, ROCK, ROCK_DARK, SNOW, SEDIMENT,
    EROSION, AMBER, FLOW, WIRE,
];

/// Convert a colour channel to normalized float.
#[inline]
pub fn f(c: u8) -> f32 {
    c as f32 / 255.0
}

/// Convert an RGB triple to normalized floats.
#[inline]
pub fn rgb_f(rgb: [u8; 3]) -> [f32; 3] {
    [f(rgb[0]), f(rgb[1]), f(rgb[2])]
}

/// Linear blend of two 8-bit colours.
pub fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}
