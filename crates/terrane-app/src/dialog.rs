//! Native open/save file dialogs for the editor.
//!
//! Uses the platform dialog through `rfd` (XDG portal on Linux, `NSOpenPanel`
//! on macOS and the common file dialogs on Windows). The old text-path
//! modals remain as an explicit fallback: hold Shift while pressing Open,
//! Save, Render, Export or Import, or set the environment variable
//! `TERRANE_FILE_DIALOG=text`.

use std::path::{Path, PathBuf};

/// Which dialog to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    OpenProject,
    SaveProject,
    ImportObj,
    ImportStl,
    RenderPng,
    ExportObj,
    ImportGltf,
    ExportGltf,
    ExportGlb,
    ImportRiver,
    ExportMap,
    ExportMap16,
    ExportMapExr,
    ImportHeight,
}

impl DialogKind {
    /// True when the dialog asks for a destination path.
    pub fn is_save(self) -> bool {
        matches!(
            self,
            DialogKind::SaveProject
                | DialogKind::RenderPng
                | DialogKind::ExportObj
                | DialogKind::ExportGltf
                | DialogKind::ExportGlb
                | DialogKind::ExportMap
                | DialogKind::ExportMap16
                | DialogKind::ExportMapExr
        )
    }

    /// Dialog title.
    pub fn title(self) -> &'static str {
        match self {
            DialogKind::OpenProject => "Open Terrane project",
            DialogKind::SaveProject => "Save Terrane project",
            DialogKind::ImportObj => "Import Wavefront OBJ",
            DialogKind::ImportStl => "Import STL mesh",
            DialogKind::RenderPng => "Render terrain to PNG",
            DialogKind::ExportObj => "Export terrain to OBJ",
            DialogKind::ImportGltf => "Import glTF or GLB mesh",
            DialogKind::ExportGltf => "Export scene to glTF",
            DialogKind::ExportGlb => "Export scene to GLB",
            DialogKind::ImportRiver => "Import river path",
            DialogKind::ExportMap => "Export map to PNG",
            DialogKind::ExportMap16 => "Export map to 16-bit PNG",
            DialogKind::ExportMapExr => "Export map to OpenEXR",
            DialogKind::ImportHeight => "Import heightfield",
        }
    }

    /// File type filter name.
    pub fn filter_name(self) -> &'static str {
        match self {
            DialogKind::OpenProject | DialogKind::SaveProject => "Terrane project",
            DialogKind::ImportObj | DialogKind::ExportObj => "Wavefront OBJ",
            DialogKind::ImportStl => "STL mesh",
            DialogKind::RenderPng => "PNG image",
            DialogKind::ImportGltf | DialogKind::ExportGltf => "glTF 2.0",
            DialogKind::ExportGlb => "Binary glTF",
            DialogKind::ImportRiver => "River path",
            DialogKind::ExportMap | DialogKind::ExportMap16 => "PNG image",
            DialogKind::ExportMapExr => "OpenEXR image",
            DialogKind::ImportHeight => "Heightfield (PNG or EXR)",
        }
    }

    /// Accepted file extensions (without dots).
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            DialogKind::OpenProject | DialogKind::SaveProject => &["terrane"],
            DialogKind::ImportObj | DialogKind::ExportObj => &["obj"],
            DialogKind::ImportStl => &["stl"],
            DialogKind::RenderPng => &["png"],
            DialogKind::ImportGltf => &["gltf", "glb"],
            DialogKind::ExportGltf => &["gltf"],
            DialogKind::ExportGlb => &["glb"],
            DialogKind::ImportRiver => &["json", "geojson", "csv", "txt"],
            DialogKind::ExportMap | DialogKind::ExportMap16 => &["png"],
            DialogKind::ExportMapExr => &["exr"],
            DialogKind::ImportHeight => &["png", "exr"],
        }
    }

    /// Default file name shown when no current file exists.
    pub fn default_name(self) -> &'static str {
        match self {
            DialogKind::OpenProject | DialogKind::SaveProject => "project.terrane",
            DialogKind::ImportObj => "model.obj",
            DialogKind::ImportStl => "model.stl",
            DialogKind::RenderPng => "render.png",
            DialogKind::ExportObj => "terrain.obj",
            DialogKind::ImportGltf => "model.gltf",
            DialogKind::ExportGltf => "scene.gltf",
            DialogKind::ExportGlb => "scene.glb",
            DialogKind::ImportRiver => "river.json",
            DialogKind::ExportMap => "map.png",
            DialogKind::ExportMap16 => "map16.png",
            DialogKind::ExportMapExr => "map.exr",
            DialogKind::ImportHeight => "heightmap.png",
        }
    }
}

/// Result of asking for a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogOutcome {
    /// The user picked this path.
    Picked(PathBuf),
    /// The user cancelled the native dialog.
    Cancelled,
    /// Native dialogs are disabled for this run; use the text-path modal.
    Fallback,
}

/// True when native dialogs are turned off (environment or build without a
/// display portal). The editor then falls back to the text-path modals.
pub fn native_dialogs_disabled() -> bool {
    matches!(
        std::env::var("TERRANE_FILE_DIALOG")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "text" | "off" | "0" | "false"
    )
}

/// Append `extension` when the path has no extension. Existing extensions are
/// kept so a user can deliberately save `.bak` or similar names.
pub fn ensure_extension(path: &Path, extension: &str) -> PathBuf {
    if path.extension().is_some() {
        return path.to_path_buf();
    }
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".");
    name.push(extension);
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

/// Directory the dialog opens in: the current file's folder when it exists,
/// otherwise the process working directory.
pub fn initial_directory(current_file: Option<&Path>) -> Option<PathBuf> {
    if let Some(parent) = current_file.and_then(|p| p.parent()) {
        if !parent.as_os_str().is_empty() && parent.is_dir() {
            return Some(parent.to_path_buf());
        }
    }
    std::env::current_dir().ok()
}

/// Suggested file name: the current file name when present, otherwise the
/// dialog's default.
pub fn suggested_name(kind: DialogKind, current_file: Option<&Path>) -> String {
    let stem = current_file
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty());
    match kind {
        DialogKind::SaveProject => current_file
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|name| name.to_ascii_lowercase().ends_with(".terrane"))
            .map(|name| name.to_string())
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::RenderPng => stem
            .map(|s| format!("{s}.png"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::ExportObj => stem
            .map(|s| format!("{s}.obj"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::ExportGltf => stem
            .map(|s| format!("{s}.gltf"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::ExportGlb => stem
            .map(|s| format!("{s}.glb"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::ExportMap => stem
            .map(|s| format!("{s}-map.png"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::ExportMap16 => stem
            .map(|s| format!("{s}-map16.png"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::ExportMapExr => stem
            .map(|s| format!("{s}-map.exr"))
            .unwrap_or_else(|| kind.default_name().to_string()),
        DialogKind::OpenProject
        | DialogKind::ImportObj
        | DialogKind::ImportStl
        | DialogKind::ImportGltf
        | DialogKind::ImportRiver
        | DialogKind::ImportHeight => kind.default_name().to_string(),
    }
}

/// Show the native dialog for `kind`.
///
/// Returns [`DialogOutcome::Fallback`] when `TERRANE_FILE_DIALOG=text` is set
/// so the caller can open the text-path modal instead.
pub fn pick_path(
    kind: DialogKind,
    current_file: Option<&Path>,
    default_dir: Option<&Path>,
) -> DialogOutcome {
    if native_dialogs_disabled() {
        return DialogOutcome::Fallback;
    }
    let mut dialog = rfd::FileDialog::new()
        .set_title(kind.title())
        .add_filter(kind.filter_name(), kind.extensions())
        .set_file_name(suggested_name(kind, current_file));
    let dir = initial_directory(current_file).or_else(|| default_dir.map(|d| d.to_path_buf()));
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir);
    }
    let picked = if kind.is_save() {
        dialog.save_file()
    } else {
        dialog.pick_file()
    };
    match picked {
        Some(path) => {
            let path = if kind.is_save() {
                ensure_extension(&path, kind.extensions()[0])
            } else {
                path
            };
            DialogOutcome::Picked(path)
        }
        None => DialogOutcome::Cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_extension_appends_only_when_missing() {
        assert_eq!(
            ensure_extension(Path::new("/tmp/project"), "terrane"),
            PathBuf::from("/tmp/project.terrane")
        );
        assert_eq!(
            ensure_extension(Path::new("/tmp/project.terrane"), "terrane"),
            PathBuf::from("/tmp/project.terrane")
        );
        assert_eq!(
            ensure_extension(Path::new("/tmp/scene.bak"), "terrane"),
            PathBuf::from("/tmp/scene.bak")
        );
        assert_eq!(
            ensure_extension(Path::new("render"), "png"),
            PathBuf::from("render.png")
        );
    }

    #[test]
    fn suggested_names_follow_kind_and_current_file() {
        assert_eq!(
            suggested_name(DialogKind::OpenProject, None),
            "project.terrane"
        );
        assert_eq!(
            suggested_name(
                DialogKind::SaveProject,
                Some(Path::new("/work/valley.terrane"))
            ),
            "valley.terrane"
        );
        // A Render dialog on valley.terrane suggests valley.png.
        assert_eq!(
            suggested_name(
                DialogKind::RenderPng,
                Some(Path::new("/work/valley.terrane"))
            ),
            "valley.png"
        );
        assert_eq!(suggested_name(DialogKind::RenderPng, None), "render.png");
        assert_eq!(
            suggested_name(DialogKind::ExportObj, Some(Path::new("/work/valley.obj"))),
            "valley.obj"
        );
        assert_eq!(suggested_name(DialogKind::ImportStl, None), "model.stl");
    }

    #[test]
    fn dialogs_cover_all_kinds_and_save_flags() {
        assert!(!DialogKind::OpenProject.is_save());
        assert!(!DialogKind::ImportObj.is_save());
        assert!(!DialogKind::ImportStl.is_save());
        assert!(DialogKind::SaveProject.is_save());
        assert!(DialogKind::RenderPng.is_save());
        assert!(DialogKind::ExportObj.is_save());
        assert!(DialogKind::ExportGltf.is_save());
        assert!(DialogKind::ExportGlb.is_save());
        assert!(!DialogKind::ImportGltf.is_save());
        assert!(!DialogKind::ImportRiver.is_save());
        assert!(!DialogKind::ImportHeight.is_save());
        assert!(DialogKind::ExportMap.is_save());
        assert!(DialogKind::ExportMap16.is_save());
        assert!(DialogKind::ExportMapExr.is_save());
        for kind in [
            DialogKind::OpenProject,
            DialogKind::SaveProject,
            DialogKind::ImportObj,
            DialogKind::ImportStl,
            DialogKind::RenderPng,
            DialogKind::ExportObj,
            DialogKind::ImportGltf,
            DialogKind::ExportGltf,
            DialogKind::ExportGlb,
            DialogKind::ImportRiver,
            DialogKind::ExportMap,
            DialogKind::ExportMap16,
            DialogKind::ExportMapExr,
            DialogKind::ImportHeight,
        ] {
            assert!(!kind.title().is_empty());
            assert!(!kind.extensions().is_empty());
            assert!(kind.default_name().contains('.'));
        }
    }

    #[test]
    fn initial_directory_prefers_existing_parent() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("project.terrane");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            initial_directory(Some(&file)),
            Some(dir.path().to_path_buf())
        );
        assert_eq!(
            initial_directory(Some(Path::new("relative-file.terrane"))),
            std::env::current_dir().ok()
        );
    }

    #[test]
    fn text_mode_forces_fallback_without_a_display() {
        // Serialise this env-sensitive test with a unique value; no other
        // test reads TERRANE_FILE_DIALOG.
        std::env::set_var("TERRANE_FILE_DIALOG", "text");
        let out = pick_path(DialogKind::OpenProject, None, None);
        std::env::remove_var("TERRANE_FILE_DIALOG");
        assert_eq!(out, DialogOutcome::Fallback);
    }
}
