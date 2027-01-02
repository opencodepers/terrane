//! Sandboxed WebAssembly plugin nodes.
//!
//! Plugins are validated WebAssembly modules interpreted by the pure-Rust
//! `wasmi` runtime. There are no imports, no WASI, no network and no host
//! functions. Every call has a fuel limit and a linear-memory limit, and runs
//! on a fresh instance, so a hostile plugin can only burn its own fuel or
//! trap. Output heights are checked for finite values before they replace the
//! heightfield.

use crate::heightfield::Heightfield;
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use wasmi::{
    Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
};

/// Plugin ABI version implemented by this build.
pub const PLUGIN_ABI_VERSION: u32 = 1;
/// Fuel granted before any work, per plugin call.
pub const PLUGIN_FUEL_BASE: u64 = 200_000;
/// Extra fuel granted per heightfield cell.
pub const PLUGIN_FUEL_PER_CELL: u64 = 512;
/// Upper bound on fuel for a single call.
pub const PLUGIN_MAX_FUEL: u64 = 1_000_000_000;
/// Maximum linear memory a plugin may use, in bytes (64 MiB).
pub const PLUGIN_MAX_MEMORY_BYTES: usize = 64 * 1024 * 1024;
/// Export name of the linear memory.
pub const PLUGIN_MEMORY_EXPORT: &str = "memory";
/// Export name of the ABI version function.
pub const PLUGIN_ABI_EXPORT: &str = "terrane_abi_version";
/// Export name of the operator function.
pub const PLUGIN_APPLY_EXPORT: &str = "terrane_apply";

/// Parameters passed to a plugin operator node.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PluginParams {
    /// Deterministic seed passed to the plugin.
    pub seed: u64,
    /// Primary strength parameter.
    pub strength: f32,
    /// Spatial frequency parameter.
    pub frequency: f32,
    /// Free auxiliary parameter A.
    pub aux_a: f32,
    /// Free auxiliary parameter B.
    pub aux_b: f32,
}

impl Default for PluginParams {
    fn default() -> Self {
        PluginParams {
            seed: 1,
            strength: 1.0,
            frequency: 0.05,
            aux_a: 0.0,
            aux_b: 0.0,
        }
    }
}

impl PluginParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        let finite = |name: &str, v: f32| -> Result<()> {
            if !v.is_finite() {
                Err(TerraneError::Invalid(format!(
                    "plugin parameter {name} must be finite, got {v}"
                )))
            } else {
                Ok(())
            }
        };
        finite("strength", self.strength)?;
        finite("frequency", self.frequency)?;
        finite("aux_a", self.aux_a)?;
        finite("aux_b", self.aux_b)?;
        if !(-10.0..=10.0).contains(&self.strength) {
            return Err(TerraneError::Invalid(format!(
                "plugin parameter strength must be between -10 and 10, got {}",
                self.strength
            )));
        }
        if !(0.0..=100.0).contains(&self.frequency) {
            return Err(TerraneError::Invalid(format!(
                "plugin parameter frequency must be between 0 and 100, got {}",
                self.frequency
            )));
        }
        Ok(())
    }
}

/// Result of applying a plugin to a heightfield.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PluginReport {
    /// Plugin name (file stem).
    pub plugin: String,
    /// Plugin path used.
    pub path: String,
    /// ABI version reported by the module.
    pub abi_version: u32,
    /// Grid width.
    pub width: usize,
    /// Grid height.
    pub height: usize,
    /// Seed passed to the plugin.
    pub seed: u64,
    /// Fuel consumed by this call (including the ABI check).
    pub fuel_used: u64,
    /// Fuel limit for this call.
    pub fuel_limit: u64,
    /// Linear memory size after the call, in bytes.
    pub memory_bytes: usize,
    /// Smallest height change.
    pub min_change: f32,
    /// Largest height change.
    pub max_change: f32,
    /// Mean absolute height change.
    pub mean_abs_change: f32,
}

/// Description of a plugin file or module.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PluginInfo {
    /// Plugin name (file stem).
    pub name: String,
    /// File path.
    pub path: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// ABI version when the module is valid.
    pub abi_version: Option<u32>,
    /// True when the module validates and reports ABI version 1.
    pub valid: bool,
    /// Validation error when invalid.
    pub error: Option<String>,
}

struct HostState {
    limits: StoreLimits,
}

struct Loaded {
    engine: Engine,
    module: Module,
}

fn engine() -> Engine {
    let mut config = Config::default();
    config.consume_fuel(true);
    Engine::new(&config)
}

fn limits(max_memory_bytes: usize) -> StoreLimits {
    StoreLimitsBuilder::new()
        .memory_size(max_memory_bytes)
        .memories(1)
        .tables(1)
        .table_elements(10_000)
        .instances(1)
        .trap_on_grow_failure(true)
        .build()
}

fn load_module(wasm: &[u8]) -> Result<Loaded> {
    let engine = engine();
    let module = Module::new(&engine, wasm)
        .map_err(|e| TerraneError::Invalid(format!("plugin rejected: {e}")))?;
    Ok(Loaded { engine, module })
}

fn instantiate(
    loaded: &Loaded,
    fuel: u64,
    max_memory_bytes: usize,
) -> Result<(Store<HostState>, Instance)> {
    let mut store = Store::new(
        &loaded.engine,
        HostState {
            limits: limits(max_memory_bytes),
        },
    );
    store.limiter(|s| &mut s.limits);
    store
        .set_fuel(fuel)
        .map_err(|e| TerraneError::Invalid(format!("plugin fuel setup failed: {e}")))?;
    let linker = <Linker<HostState>>::new(&loaded.engine);
    // The linker defines no imports: any module with imports is rejected.
    let pre = linker
        .instantiate(&mut store, &loaded.module)
        .map_err(|e| {
            TerraneError::Invalid(format!(
                "plugin rejected: cannot instantiate with no imports and the memory limit ({e})"
            ))
        })?;
    let instance = pre.start(&mut store).map_err(|e| {
        TerraneError::Invalid(format!(
            "plugin rejected: start function failed within the memory and fuel limits ({e})"
        ))
    })?;
    Ok((store, instance))
}

fn check_abi(
    instance: &Instance,
    store: &mut Store<HostState>,
    fuel_limit: u64,
) -> Result<(Memory, u32, wasmi::Func)> {
    let memory = instance
        .get_memory(&store, PLUGIN_MEMORY_EXPORT)
        .ok_or_else(|| {
            TerraneError::Invalid(format!(
                "plugin rejected: missing exported memory '{PLUGIN_MEMORY_EXPORT}'"
            ))
        })?;
    let abi_fn = instance
        .get_typed_func::<(), i32>(&store, PLUGIN_ABI_EXPORT)
        .map_err(|e| {
            TerraneError::Invalid(format!(
                "plugin rejected: missing or wrong export '{PLUGIN_ABI_EXPORT}' (expected () -> i32): {e}"
            ))
        })?;
    let abi = abi_fn.call(&mut *store, ()).map_err(|e| {
        TerraneError::Invalid(format!(
            "plugin rejected: '{PLUGIN_ABI_EXPORT}' trapped: {e}"
        ))
    })?;
    if abi < 0 || abi as u32 != PLUGIN_ABI_VERSION {
        return Err(TerraneError::Invalid(format!(
            "plugin rejected: unsupported ABI version {abi} (this build supports {PLUGIN_ABI_VERSION})"
        )));
    }
    let apply = instance
        .get_export(&store, PLUGIN_APPLY_EXPORT)
        .and_then(wasmi::Extern::into_func)
        .ok_or_else(|| {
            TerraneError::Invalid(format!(
                "plugin rejected: missing exported function '{PLUGIN_APPLY_EXPORT}'"
            ))
        })?;
    let ty = apply.ty(&store);
    let expected_params = [
        wasmi::core::ValType::I32,
        wasmi::core::ValType::I32,
        wasmi::core::ValType::I64,
        wasmi::core::ValType::F32,
        wasmi::core::ValType::F32,
        wasmi::core::ValType::F32,
        wasmi::core::ValType::F32,
    ];
    if ty.params() != expected_params || ty.results() != [wasmi::core::ValType::I32] {
        return Err(TerraneError::Invalid(format!(
            "plugin rejected: '{PLUGIN_APPLY_EXPORT}' must have signature (i32 width, i32 height, i64 seed, f32 strength, f32 frequency, f32 aux_a, f32 aux_b) -> i32"
        )));
    }
    let _ = fuel_limit;
    Ok((memory, abi as u32, apply))
}

fn fuel_budget(cells: usize) -> u64 {
    PLUGIN_FUEL_BASE
        .saturating_add((cells as u64).saturating_mul(PLUGIN_FUEL_PER_CELL))
        .min(PLUGIN_MAX_FUEL)
}

fn plugin_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("plugin")
        .to_string()
}

/// Validate plugin bytes and return ABI information. A hostile start function
/// only burns the bounded validation fuel. `Module::new` accepts both binary
/// `.wasm` and text `.wat` input through wasmi's `wat` feature.
pub fn validate_plugin_bytes(wasm: &[u8]) -> Result<u32> {
    let loaded = load_module(wasm)?;
    let fuel = PLUGIN_FUEL_BASE.max(2_000_000);
    let (mut store, instance) = instantiate(&loaded, fuel, PLUGIN_MAX_MEMORY_BYTES)?;
    let (_memory, abi, _apply) = check_abi(&instance, &mut store, fuel)?;
    Ok(abi)
}

/// Validate a plugin file.
pub fn validate_plugin(path: &Path) -> Result<PluginInfo> {
    let bytes = std::fs::read(path).map_err(|e| {
        TerraneError::Invalid(format!("cannot read plugin '{}': {e}", path.display()))
    })?;
    let name = plugin_name(path);
    let path_str = path.display().to_string();
    match validate_plugin_bytes(&bytes) {
        Ok(abi) => Ok(PluginInfo {
            name,
            path: path_str,
            size_bytes: bytes.len() as u64,
            abi_version: Some(abi),
            valid: true,
            error: None,
        }),
        Err(e) => Ok(PluginInfo {
            name,
            path: path_str,
            size_bytes: bytes.len() as u64,
            abi_version: None,
            valid: false,
            error: Some(e.to_string()),
        }),
    }
}

/// List `.wasm` plugin files in a directory, sorted by name, validating each.
pub fn list_plugins(dir: &Path) -> Result<Vec<PluginInfo>> {
    if !dir.is_dir() {
        return Err(TerraneError::Invalid(format!(
            "plugin directory '{}' does not exist or is not a directory",
            dir.display()
        )));
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("wasm") {
            files.push(path);
        }
    }
    files.sort();
    let mut out = Vec::new();
    for path in files {
        out.push(validate_plugin(&path)?);
    }
    Ok(out)
}

/// Apply plugin bytes to a heightfield in place.
///
/// The plugin receives the heights as little-endian f32 values at linear
/// memory offset 0 and writes the result back in place. The call fails without
/// changing the heightfield when the plugin traps, runs out of fuel, exceeds
/// its memory limit, returns a non-zero status or writes a non-finite height.
pub fn apply_plugin_bytes(
    hf: &mut Heightfield,
    wasm: &[u8],
    plugin: &str,
    path_label: &str,
    params: &PluginParams,
) -> Result<PluginReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    if hf.width > i32::MAX as usize || hf.height > i32::MAX as usize {
        return Err(TerraneError::Invalid(format!(
            "plugin grid {}x{} is too large for 32-bit coordinates",
            hf.width, hf.height
        )));
    }
    let needed = cells
        .checked_mul(4)
        .ok_or_else(|| TerraneError::Invalid("plugin buffer size overflow".to_string()))?;
    if needed > PLUGIN_MAX_MEMORY_BYTES {
        return Err(TerraneError::Invalid(format!(
            "plugin needs {needed} bytes of linear memory for {}x{}, above the {} byte limit",
            hf.width, hf.height, PLUGIN_MAX_MEMORY_BYTES
        )));
    }
    let loaded = load_module(wasm)?;
    let fuel_limit = fuel_budget(cells);
    let (mut store, instance) = instantiate(&loaded, fuel_limit, PLUGIN_MAX_MEMORY_BYTES)?;
    let (memory, abi, apply) = check_abi(&instance, &mut store, fuel_limit)?;

    let page_size = 65_536usize;
    let needed_pages = needed.div_ceil(page_size);
    let current_pages = memory.ty(&store).minimum() as usize;
    let current_bytes = memory.data(&store).len();
    let have_pages = current_bytes / page_size;
    if have_pages < needed_pages {
        let grow = (needed_pages - have_pages) as u64;
        let _ = current_pages;
        memory.grow(&mut store, grow).map_err(|e| {
            TerraneError::Invalid(format!(
                "plugin memory limit exceeded: needs {needed} bytes, module allows {current_bytes} initial bytes and growth failed ({e})"
            ))
        })?;
    }
    if memory.data(&store).len() < needed {
        return Err(TerraneError::Invalid(format!(
            "plugin memory too small: needs {needed} bytes, has {}",
            memory.data(&store).len()
        )));
    }
    {
        let mem = memory.data_mut(&mut store);
        for (i, h) in hf.data.iter().enumerate() {
            mem[i * 4..i * 4 + 4].copy_from_slice(&h.to_le_bytes());
        }
    }
    let typed = apply
        .typed::<(i32, i32, i64, f32, f32, f32, f32), i32>(&store)
        .map_err(|e| TerraneError::Invalid(format!("plugin rejected: {e}")))?;
    let status = typed
        .call(
            &mut store,
            (
                hf.width as i32,
                hf.height as i32,
                params.seed as i64,
                params.strength,
                params.frequency,
                params.aux_a,
                params.aux_b,
            ),
        )
        .map_err(|e| TerraneError::Invalid(format!("plugin trapped: {e}")))?;
    if status != 0 {
        return Err(TerraneError::Invalid(format!(
            "plugin returned error status {status}"
        )));
    }
    let remaining = store.get_fuel().unwrap_or(0);
    let fuel_used = fuel_limit.saturating_sub(remaining);
    let memory_bytes = memory.data(&store).len();
    let mut out = Vec::with_capacity(cells);
    {
        let mem = memory.data(&store);
        for i in 0..cells {
            let v =
                f32::from_le_bytes([mem[i * 4], mem[i * 4 + 1], mem[i * 4 + 2], mem[i * 4 + 3]]);
            if !v.is_finite() {
                return Err(TerraneError::Invalid(format!(
                    "plugin wrote a non-finite height at cell {i} ({v}); heightfield unchanged"
                )));
            }
            out.push(v);
        }
    }
    let mut min_change = f32::INFINITY;
    let mut max_change = f32::NEG_INFINITY;
    let mut abs_sum = 0.0f64;
    for (i, &new) in out.iter().enumerate() {
        let d = new - hf.data[i];
        min_change = min_change.min(d);
        max_change = max_change.max(d);
        abs_sum += d.abs() as f64;
    }
    if cells == 0 {
        min_change = 0.0;
        max_change = 0.0;
    }
    hf.data = out;
    Ok(PluginReport {
        plugin: plugin.to_string(),
        path: path_label.to_string(),
        abi_version: abi,
        width: hf.width,
        height: hf.height,
        seed: params.seed,
        fuel_used,
        fuel_limit,
        memory_bytes,
        min_change,
        max_change,
        mean_abs_change: (abs_sum / cells.max(1) as f64) as f32,
    })
}

/// Apply a plugin file to a heightfield in place.
pub fn apply_plugin(
    hf: &mut Heightfield,
    path: &Path,
    params: &PluginParams,
) -> Result<PluginReport> {
    let bytes = std::fs::read(path).map_err(|e| {
        TerraneError::Invalid(format!("cannot read plugin '{}': {e}", path.display()))
    })?;
    let name = plugin_name(path);
    let label = path.display().to_string();
    apply_plugin_bytes(hf, &bytes, &name, &label, params)
}

// Keep `Memory` and `wasmi::Func` in the public signature of `check_abi` out
// of warnings when features change; these aliases also document the types.
#[allow(dead_code)]
type _PluginMemory = Memory;
