use serde_json::Value;
use std::io::Read;
use terrane_core::color::{Texture, TextureKind};
use terrane_core::format::{load_project, parse_project, save_project};
use terrane_core::gltf::{export_glb_scene, export_gltf_scene, parse_glb, parse_gltf};
use terrane_core::maps::{self, MapKind};
use terrane_core::materials::{
    apply_auto_weights, bake_material_albedo, bake_material_normal, bake_material_roughness,
    export_material_maps, packed_splat_maps,
};
use terrane_core::objects::{load_gltf_file, MeshObject, MeshObjectKind};
use terrane_core::protect::{
    flatten_pads, project_carve_protect_mask, project_protect_mask, protect_mask_full, PadSpec,
};
use terrane_core::{
    carve_rivers_protected, carve_roads_protected, erode_hydraulic, parse_river_path, sediment_map,
    ErosionParams, Heightfield, Meta, Project, RiverSpec, RoadSpec, SplatMap,
};

fn meta() -> Meta {
    Meta {
        name: "v13".into(),
        world_size_m: 1024.0,
        height_scale_m: 300.0,
        sea_level_m: 0.0,
        seed: 7,
    }
}

fn terrain(w: usize, h: usize) -> Heightfield {
    let data: Vec<f32> = (0..w * h)
        .map(|i| {
            let x = (i % w) as f32 / (w - 1).max(1) as f32;
            let y = (i / w) as f32 / (h - 1).max(1) as f32;
            0.2 + 0.5 * x + 0.25 * (y * std::f32::consts::PI * 2.0).sin()
        })
        .collect();
    Heightfield::from_data(w, h, data, meta()).unwrap()
}

fn textured_project() -> Project {
    let hf = terrain(64, 64);
    let mut project = Project::new(hf);
    project.splat = Some(SplatMap::new(vec!["grass".into()], hf_cells(&project)));
    for name in ["rock", "sand", "snow", "dirt", "moss"] {
        project.add_material(name).unwrap();
    }
    let cells = project.heightfield.cells();
    // Deterministic weights over the five layers.
    let splat = project.splat.as_mut().unwrap();
    for (li, plane) in splat.weights.iter_mut().enumerate() {
        for (i, v) in plane.iter_mut().enumerate() {
            *v = ((i + li * 7) % 23) as f32 / 22.0;
        }
    }
    splat.normalize();
    let _ = cells;
    project
}

fn hf_cells(project: &Project) -> usize {
    project.heightfield.cells()
}

fn texture(name: &str, kind: TextureKind, w: usize, h: usize, seed: u8) -> Texture {
    let mut pixels = Vec::with_capacity(w * h * 4);
    for i in 0..w * h {
        let v = ((i * 13 + seed as usize) % 256) as u8;
        match kind {
            TextureKind::Albedo => pixels.extend_from_slice(&[v, v / 2, 255 - v, 255]),
            TextureKind::Roughness => pixels.extend_from_slice(&[v, v, v, 255]),
            TextureKind::Normal => pixels.extend_from_slice(&[128, 128, 255, 255]),
        }
    }
    Texture {
        name: name.to_string(),
        kind,
        width: w,
        height: h,
        pixels,
    }
}

fn png_bit_depth(path: &std::path::Path) -> u8 {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&bytes[12..16], b"IHDR");
    bytes[24]
}

#[test]
fn material_layers_add_reorder_mute_delete_and_auto_weights() {
    let hf = terrain(48, 48);
    let mut project = Project::new(hf);
    project.splat = Some(SplatMap::new(
        vec!["grass".into()],
        project.heightfield.cells(),
    ));
    for name in ["rock", "sand", "snow", "dirt"] {
        project.add_material(name).unwrap();
    }
    assert_eq!(project.materials.len(), 5);
    assert_eq!(project.splat.as_ref().unwrap().materials.len(), 5);

    // Reorder: move snow to index 1.
    let idx = project.move_material("snow", 1).unwrap();
    assert_eq!(idx, 1);
    assert_eq!(project.materials[1].name, "snow");
    assert_eq!(project.splat.as_ref().unwrap().materials[1], "snow");

    // Mute a layer and generate automatic weights from slope, height, curvature.
    project.set_material_muted("dirt", true).unwrap();
    apply_auto_weights(&mut project).unwrap();
    let splat = project.splat.as_ref().unwrap();
    let cells = project.heightfield.cells();
    splat.validate(cells).unwrap();
    for i in 0..cells {
        let sum: f32 = splat.weights.iter().map(|p| p[i]).sum();
        assert!((sum - 1.0).abs() < 1e-4, "cell {i} sum {sum}");
    }
    let dirt_idx = splat.material_index("dirt").unwrap();
    assert!(splat.weights[dirt_idx].iter().all(|&v| v == 0.0));
    // The slope-based auto weights must not be uniform.
    assert!(splat.weights[1].iter().any(|&v| v > 0.0));

    // Paint a weight plane by hand with the brush.
    let before: f32 = splat
        .plane_u8("rock")
        .unwrap()
        .iter()
        .map(|&v| v as u64)
        .sum::<u64>() as f32;
    project.paint_material("rock", 0.5, 0.5, 0.2, 1.0).unwrap();
    let after: f32 = project
        .splat
        .as_ref()
        .unwrap()
        .plane_u8("rock")
        .unwrap()
        .iter()
        .map(|&v| v as u64)
        .sum::<u64>() as f32;
    assert!(after > before, "painting rock should raise its weight");

    // Delete a layer (and keep the splat in sync); the last layer cannot be removed.
    project.remove_material("dirt").unwrap();
    assert_eq!(project.materials.len(), 4);
    assert!(!project.materials.iter().any(|l| l.name == "dirt"));
    assert_eq!(project.splat.as_ref().unwrap().materials.len(), 4);
    let mut one = Project::new(terrain(16, 16));
    one.add_material("only").unwrap();
    assert!(one.remove_material("only").is_err());
}

#[test]
fn material_textures_bake_and_export_weight_packed_and_combined_normal_maps() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = textured_project();
    project
        .textures
        .push(texture("grass-colour", TextureKind::Albedo, 8, 8, 3));
    project
        .textures
        .push(texture("grass-rough", TextureKind::Roughness, 8, 8, 9));
    project
        .textures
        .push(texture("rock-normal", TextureKind::Normal, 8, 8, 1));
    project
        .set_material_texture("grass", TextureKind::Albedo, Some("grass-colour"))
        .unwrap();
    project
        .set_material_texture("grass", TextureKind::Roughness, Some("grass-rough"))
        .unwrap();
    project
        .set_material_texture("rock", TextureKind::Normal, Some("rock-normal"))
        .unwrap();
    // Wrong texture kind is rejected.
    assert!(project
        .set_material_texture("grass", TextureKind::Normal, Some("grass-colour"))
        .is_err());

    let cells = project.heightfield.cells();
    let splat = project.splat.as_ref().unwrap();
    let albedo = bake_material_albedo(
        &project.heightfield,
        &project.materials,
        splat,
        &project.textures,
    )
    .unwrap();
    let rough = bake_material_roughness(
        &project.heightfield,
        &project.materials,
        splat,
        &project.textures,
    )
    .unwrap();
    let normal = bake_material_normal(
        &project.heightfield,
        &project.materials,
        splat,
        &project.textures,
    )
    .unwrap();
    assert_eq!(albedo.len(), cells * 3);
    assert_eq!(rough.len(), cells);
    assert_eq!(normal.len(), cells * 3);
    assert!(rough.iter().all(|v| (0.0..=1.0).contains(v)));

    // Packed splat maps: six layers -> two RGBA maps (4 + 2).
    let packed = packed_splat_maps(splat, cells).unwrap();
    assert_eq!(packed.len(), 2);
    assert_eq!(packed[0].rgba.len(), cells * 4);
    assert_eq!(packed[0].layers[0].as_deref(), Some("grass"));
    assert_eq!(packed[1].layers[2], None);

    let paths = export_material_maps(
        &project.heightfield,
        &project.materials,
        splat,
        &project.textures,
        dir.path(),
        "mat",
    )
    .unwrap();
    // 6 weight maps + preview + 2 packed + albedo + roughness + normal = 12.
    assert_eq!(paths.len(), 12);
    for name in [
        "mat-grass.png",
        "mat-rock.png",
        "mat-sand.png",
        "mat-snow.png",
        "mat-dirt.png",
        "mat-moss.png",
        "mat-preview.png",
        "mat-packed-0.png",
        "mat-packed-1.png",
        "mat-albedo.png",
        "mat-roughness.png",
        "mat-normal.png",
    ] {
        assert!(dir.path().join(name).exists(), "missing {name}");
    }
    // Packed map is RGBA: 4 channels, 8-bit.
    let mut packed_png = Vec::new();
    std::fs::File::open(dir.path().join("mat-packed-0.png"))
        .unwrap()
        .read_to_end(&mut packed_png)
        .unwrap();
    assert_eq!(packed_png[25], 6, "PNG colour type RGBA");
    // Combined normal differs from the flat terrain-only normal where a layer
    // normal texture is active.
    let terrain_normal = maps::normal_map(&project.heightfield, 1.0).unwrap();
    assert_ne!(normal, terrain_normal);
}

#[test]
fn material_layers_pads_and_round_trip_in_project_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = textured_project();
    project.materials[0].colour = [10, 20, 30];
    project.materials[0].roughness = 0.42;
    project.set_material_muted("sand", true).unwrap();
    project
        .pads
        .push(PadSpec::new("helipad", [0.5, 0.5], 80.0, 20.0).with_height(Some(120.0)));
    let path = dir.path().join("mats.terrane");
    save_project(&path, &project).unwrap();
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded.materials, project.materials);
    assert_eq!(loaded.pads, project.pads);
    assert_eq!(loaded.splat, project.splat);
    // Header stays schema v2 (envelope 7 since 1.5.0); materials and pads are additive fields.
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
        terrane_core::format::FORMAT_VERSION
    );
    let header_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let header: Value = serde_json::from_slice(&bytes[16..16 + header_len]).unwrap();
    assert_eq!(header["schema_version"], 2);
    assert_eq!(header["materials"].as_array().unwrap().len(), 6);
    assert_eq!(header["pads"][0]["name"], "helipad");
    // parse_project agrees with load_project.
    assert_eq!(parse_project(&bytes).unwrap(), loaded);
}

#[test]
fn erosion_outputs_sediment_and_flow_maps_and_exports_16_bit_png() {
    let dir = tempfile::tempdir().unwrap();
    let mut hf = terrain(64, 64);
    let params = ErosionParams {
        droplets: 4000,
        ..ErosionParams::default()
    };
    erode_hydraulic(&mut hf, &params).unwrap();
    let cells = hf.cells();
    assert_eq!(hf.maps.sediment.len(), cells);
    assert_eq!(hf.maps.flow.len(), cells);
    assert!(hf.maps.sediment.iter().any(|&v| v > 0.0));
    assert_eq!(
        hf.maps.sediment,
        sediment_map(&hf.maps.erosion, &hf.maps.deposition, &hf.maps.flow, cells)
    );
    // Sediment derives from deposition plus settled fines, so it is at least the deposit.
    for i in 0..cells {
        assert!(hf.maps.sediment[i] + 1e-6 >= hf.maps.deposition[i]);
    }
    assert_eq!(MapKind::parse("sediment").unwrap(), MapKind::Sediment);
    assert_eq!(MapKind::Sediment.name(), "sediment");
    // 8-bit PNG for sediment and flow.
    for kind in [MapKind::Sediment, MapKind::Flow] {
        let p = dir.path().join(format!("{}.png", kind.name()));
        maps::save_map_png(&hf, kind, &p, false).unwrap();
        assert_eq!(png_bit_depth(&p), 8);
        // 16-bit PNG for the same maps.
        let p16 = dir.path().join(format!("{}-16.png", kind.name()));
        maps::save_map_png16(&hf, kind, &p16).unwrap();
        assert_eq!(png_bit_depth(&p16), 16);
        assert_eq!(maps::map_gray16(&hf, kind).unwrap().len(), cells * 2);
    }
    // Colour and normal maps have no 16-bit grayscale form.
    let err = maps::save_map_png16(&hf, MapKind::Normal, &dir.path().join("bad.png")).unwrap_err();
    assert!(err.to_string().contains("no 16-bit"), "{err}");
    // Missing erosion maps give a clear error.
    let flat = terrain(16, 16);
    assert!(maps::save_map_png16(&flat, MapKind::Sediment, &dir.path().join("x.png")).is_err());
}

#[test]
fn maps_survive_project_round_trip_with_derived_sediment() {
    let dir = tempfile::tempdir().unwrap();
    let mut hf = terrain(32, 32);
    let params = ErosionParams {
        droplets: 1500,
        ..ErosionParams::default()
    };
    erode_hydraulic(&mut hf, &params).unwrap();
    let expected = hf.maps.sediment.clone();
    let path = dir.path().join("eroded.terrane");
    terrane_core::format::save(&path, &hf).unwrap();
    let loaded = terrane_core::format::load(&path).unwrap();
    assert_eq!(loaded.maps.deposition, hf.maps.deposition);
    assert_eq!(loaded.maps.flow, hf.maps.flow);
    assert_eq!(loaded.maps.sediment, expected);
}

#[test]
fn river_profiles_import_and_protected_carving() {
    let mut hf = terrain(64, 64);
    let base = hf.clone();
    let river = RiverSpec::new("profiled", vec![[0.1, 0.5], [0.9, 0.5]], 40.0, 10.0)
        .with_width_profile(vec![20.0, 120.0])
        .with_depth_profile(vec![2.0, 30.0]);
    river.validate().unwrap();
    assert_eq!(river.max_width(), 120.0);
    // Mismatched profile length is rejected.
    let bad = RiverSpec::new("bad", vec![[0.1, 0.5], [0.9, 0.5]], 40.0, 10.0)
        .with_width_profile(vec![20.0, 30.0, 40.0]);
    assert!(bad.validate().is_err());

    let res = terrane_core::carve_rivers(&mut hf, &[river.clone()], None).unwrap();
    assert!(res.reports[0].carved_cells > 0);
    let w = hf.width;
    // Downstream (wide, deep profile) is cut deeper than upstream (narrow, shallow).
    let up = base.get(8, 32) - hf.get(8, 32);
    let down = base.get(56, 32) - hf.get(56, 32);
    assert!(
        down > up,
        "downstream cut {down} should exceed upstream {up}"
    );
    // The wide downstream section carves cells farther from the centreline.
    let far_up = base.get(8, 38) - hf.get(8, 38);
    let far_down = base.get(56, 38) - hf.get(56, 38);
    assert!(far_down >= far_up - 1e-6);

    // Protected carve leaves protected cells unchanged.
    let mut protected_hf = base.clone();
    let mut mask = vec![0.0f32; protected_hf.cells()];
    for y in 0..64 {
        for x in 24..40 {
            mask[y * w + x] = 1.0;
        }
    }
    let r = carve_rivers_protected(&mut protected_hf, &[river.clone()], None, Some(&mask)).unwrap();
    assert!(r.reports[0].carved_cells > 0);
    for y in 0..64 {
        for x in 24..40 {
            assert_eq!(
                protected_hf.get(x, y),
                base.get(x, y),
                "protected cell ({x},{y}) changed"
            );
        }
    }
    // Road carve protection also keeps protected cells unchanged.
    let road = RoadSpec::new("road", vec![[0.1, 0.5], [0.9, 0.5]], 30.0);
    let mut road_hf = base.clone();
    let rmask: Vec<f32> = (0..base.cells())
        .map(|i| {
            if (i % w) >= 28 && (i % w) < 36 {
                1.0
            } else {
                0.0
            }
        })
        .collect();
    let rr = carve_roads_protected(&mut road_hf, &[road], None, Some(&rmask)).unwrap();
    assert!(rr.reports[0].changed_cells > 0);
    for y in 0..64 {
        for x in 28..36 {
            assert_eq!(road_hf.get(x, y), base.get(x, y));
        }
    }

    // Import a path from JSON, GeoJSON and CSV.
    let json_pts = parse_river_path("[[0.1,0.2],[0.5,0.6],[0.9,0.8]]").unwrap();
    assert_eq!(json_pts, vec![[0.1, 0.2], [0.5, 0.6], [0.9, 0.8]]);
    let geo = r#"{"type":"Feature","geometry":{"type":"LineString","coordinates":[[0.1,0.2],[0.4,0.5]]}}"#;
    assert_eq!(parse_river_path(geo).unwrap(), vec![[0.1, 0.2], [0.4, 0.5]]);
    let csv = "# path\n0.1, 0.2\n0.3 0.4\n\n0.7\t0.9\n";
    assert_eq!(
        parse_river_path(csv).unwrap(),
        vec![[0.1, 0.2], [0.3, 0.4], [0.7, 0.9]]
    );
    assert!(parse_river_path("").is_err());
    assert!(parse_river_path("[[1.5, 0.2],[0.4,0.5]]").is_err());
}

#[test]
fn pads_and_painted_masks_protect_terrain_from_erosion_and_carving() {
    let mut hf = terrain(64, 64);
    let pad = PadSpec::new("yard", [0.5, 0.5], 60.0, 20.0).with_height(Some(150.0));
    let changed = flatten_pads(&mut hf, &[pad.clone()]).unwrap();
    assert!(changed > 0);
    // Inside the pad radius the terrain is flat at the target height (150 m / 300 m = 0.5).
    for (x, y) in [(32, 32), (31, 32), (33, 33), (32, 34)] {
        assert!(
            (hf.get(x, y) - 0.5).abs() < 1e-5,
            "pad cell ({x},{y}) = {}",
            hf.get(x, y)
        );
    }
    // Erosion protection includes the pad, a painted "protect" mask and roads/rivers.
    let mut painted = vec![0.0f32; hf.cells()];
    painted[10 * 64 + 10] = 1.0;
    let mut mask = vec![0.0f32; hf.cells()];
    mask[55 * 64 + 55] = 1.0;
    let masks = vec![terrane_core::MaskLayer {
        name: "protect".into(),
        data: painted.clone(),
    }];
    let road = RoadSpec::new("r", vec![[0.78, 0.78], [0.95, 0.78]], 40.0);
    let rivers = vec![RiverSpec::new(
        "rv",
        vec![[0.08, 0.08], [0.2, 0.1]],
        40.0,
        8.0,
    )];
    let p = project_protect_mask(
        &hf,
        &rivers,
        &[road.clone()],
        &[pad.clone()],
        &masks,
        0.0,
        0.0,
    )
    .unwrap();
    assert_eq!(p[32 * 64 + 32], 1.0, "pad centre protected");
    assert_eq!(p[10 * 64 + 10], 1.0, "painted protect cell protected");
    assert!(p[50 * 64 + 55] > 0.5, "road corridor protected");
    assert!(p[5 * 64 + 5] > 0.5, "river corridor protected");

    // Erosion with the protect mask (combine_with_mask -> 0 inside protected
    // areas) leaves those protected cells unchanged.
    let mut frozen = hf.clone();
    let erosion_mask = terrane_core::combine_with_mask(None, &p).unwrap();
    let params = ErosionParams {
        droplets: 2000,
        ..ErosionParams::default()
    };
    terrane_core::erode_hydraulic_masked(&mut frozen, &params, Some(&erosion_mask)).unwrap();
    assert_eq!(
        frozen.get(32, 32),
        hf.get(32, 32),
        "pad cells frozen by erosion"
    );
    assert_eq!(
        frozen.get(10, 10),
        hf.get(10, 10),
        "painted protect cell frozen by erosion"
    );
    assert_eq!(
        frozen.get(55, 50),
        hf.get(55, 50),
        "road corridor frozen by erosion"
    );
    assert_ne!(frozen.data, hf.data, "unprotected terrain still erodes");

    // Carve protection for rivers protects pads, the painted mask and roads, but not the river itself.
    let carve_mask = project_carve_protect_mask(
        &hf,
        &rivers,
        &[road.clone()],
        &[pad.clone()],
        &masks,
        true,
        0.0,
        0.0,
    )
    .unwrap();
    assert_eq!(
        carve_mask[32 * 64 + 32],
        1.0,
        "pad protected from river carve"
    );
    assert_eq!(
        carve_mask[10 * 64 + 10],
        1.0,
        "painted cell protected from river carve"
    );
    assert!(
        carve_mask[50 * 64 + 55] > 0.5,
        "road protected from river carve"
    );
    assert_eq!(
        carve_mask[5 * 64 + 5],
        0.0,
        "river channel not protected from itself"
    );
    // Roads are protected from road carving only outside the road surface; pads and paint still protected.
    let road_mask =
        project_carve_protect_mask(&hf, &rivers, &[road], &[pad], &masks, false, 0.0, 0.0).unwrap();
    assert_eq!(road_mask[32 * 64 + 32], 1.0);
    assert_eq!(road_mask[10 * 64 + 10], 1.0);
    assert!(
        road_mask[5 * 64 + 5] > 0.5,
        "river protected from road carve"
    );
    // protect_mask_full combines pads and painted masks with max.
    let full_mask = protect_mask_full(
        64,
        64,
        1024.0,
        &[],
        &[],
        &[PadSpec::new("p", [0.25, 0.25], 50.0, 10.0)],
        Some(&painted),
        0.0,
        0.0,
    )
    .unwrap();
    assert_eq!(full_mask[16 * 64 + 16], 1.0);
    assert_eq!(full_mask[10 * 64 + 10], 1.0);
    // Invalid pad data is rejected.
    assert!(PadSpec::new("bad", [2.0, 0.5], 10.0, 5.0)
        .validate()
        .is_err());
    assert!(PadSpec::new("bad", [0.5, 0.5], 0.0, 5.0)
        .validate()
        .is_err());
}

#[test]
fn pad_and_materials_round_trip_with_splat_and_textures() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = textured_project();
    project
        .textures
        .push(texture("t", TextureKind::Albedo, 4, 4, 1));
    project
        .set_material_texture("dirt", TextureKind::Albedo, Some("t"))
        .unwrap();
    let pad = PadSpec::new("pad", [0.4, 0.6], 30.0, 8.0);
    flatten_pads(&mut project.heightfield, &[pad.clone()]).unwrap();
    project.pads.push(pad);
    let path = dir.path().join("p.terrane");
    save_project(&path, &project).unwrap();
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded.pads.len(), 1);
    assert_eq!(loaded.materials[4].colour_texture.as_deref(), Some("t"));
    assert_eq!(loaded.heightfield.data, project.heightfield.data);
}

fn tiny_gltf_triangle() -> String {
    // One triangle with a translation node, positions as base64 float32 little endian.
    let positions: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let mut bytes = Vec::new();
    for p in positions {
        bytes.extend_from_slice(&p.to_le_bytes());
    }
    format!(
        r#"{{
          "asset": {{ "version": "2.0" }},
          "scene": 0,
          "scenes": [{{ "nodes": [0] }}],
          "nodes": [{{ "mesh": 0, "translation": [10.0, 2.0, -3.0] }}],
          "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }}, "indices": 1, "mode": 4 }}] }}],
          "accessors": [
            {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
            {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
          ],
          "bufferViews": [
            {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
            {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
          ],
          "buffers": [{{ "byteLength": 42, "uri": "data:application/octet-stream;base64,{}" }}]
        }}"#,
        {
            // append three u16 indices (0,1,2) to the same base64 buffer
            let mut all = bytes.clone();
            for i in 0u16..3 {
                all.extend_from_slice(&i.to_le_bytes());
            }
            let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for chunk in all.chunks(3) {
                let b0 = chunk[0] as u32;
                let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
                let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
                let n = (b0 << 16) | (b1 << 8) | b2;
                out.push(table[((n >> 18) & 63) as usize] as char);
                out.push(table[((n >> 12) & 63) as usize] as char);
                out.push(if chunk.len() > 1 {
                    table[((n >> 6) & 63) as usize] as char
                } else {
                    '='
                });
                out.push(if chunk.len() > 2 {
                    table[(n & 63) as usize] as char
                } else {
                    '='
                });
            }
            out
        }
    )
}

#[test]
fn gltf_and_glb_import_triangles_with_node_transform_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let text = tiny_gltf_triangle();
    let kind = parse_gltf(&text, dir.path(), None).unwrap();
    match &kind {
        MeshObjectKind::Gltf {
            vertices,
            triangles,
        } => {
            assert_eq!(triangles.len(), 1);
            assert_eq!(vertices.len(), 3);
            // Node translation (10, 2, -3) is applied.
            assert_eq!(vertices[0], [10.0, 2.0, -3.0]);
            assert_eq!(vertices[1], [11.0, 2.0, -3.0]);
            assert_eq!(vertices[2], [10.0, 2.0, -2.0]);
        }
        other => panic!("expected gltf, got {other:?}"),
    }
    assert_eq!(kind.as_str(), "gltf");
    // Round trip through a .gltf file on disk.
    let path = dir.path().join("tri.gltf");
    std::fs::write(&path, &text).unwrap();
    assert_eq!(load_gltf_file(&path).unwrap(), kind);
    // GLB wrapper around the same JSON.
    let mut json = text.into_bytes();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let total = 12 + 8 + json.len();
    let mut glb = Vec::new();
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
    glb.extend_from_slice(&json);
    let glb_path = dir.path().join("tri.glb");
    std::fs::write(&glb_path, &glb).unwrap();
    assert_eq!(load_gltf_file(&glb_path).unwrap(), kind);
    assert_eq!(parse_glb(&glb, dir.path()).unwrap(), kind);
    // Errors are clear.
    assert!(parse_glb(b"glTF", dir.path()).is_err());
    assert!(parse_gltf("{\"asset\":{\"version\":\"1.0\"}}", dir.path(), None).is_err());
    assert!(parse_gltf("not json", dir.path(), None).is_err());
    assert!(parse_gltf("{\"asset\":{\"version\":\"2.0\"}}", dir.path(), None).is_err());
    assert!(parse_glb(&glb[..glb.len() - 1], dir.path()).is_err());
}

#[test]
fn gltf_scene_export_contains_terrain_material_splat_maps_and_objects_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = textured_project();
    project.heightfield.meta.world_size_m = 1024.0;
    project.heightfield.meta.height_scale_m = 300.0;
    // Use a 32x32 grid so the round trip is fast and stride 1 is exact.
    let hf = terrain(32, 32);
    project.heightfield = hf.clone();
    // Rebuild splat weights for the new cell count.
    let splat = project.splat.as_mut().unwrap();
    for (li, plane) in splat.weights.iter_mut().enumerate() {
        *plane = (0..hf.cells())
            .map(|i| ((i + li * 5) % 19) as f32 / 18.0)
            .collect();
    }
    splat.normalize();
    project
        .textures
        .push(texture("nrm", TextureKind::Normal, 8, 8, 2));
    project
        .set_material_texture("rock", TextureKind::Normal, Some("nrm"))
        .unwrap();
    let mut box_obj = MeshObject::new(
        "crate",
        MeshObjectKind::Box {
            width: 10.0,
            depth: 8.0,
            height: 6.0,
        },
        [0.4, 0.55],
    );
    box_obj.rotation_deg = 20.0;
    project.objects.push(box_obj.clone());

    // GLB export.
    let glb_path = dir.path().join("scene.glb");
    let report = export_glb_scene(&project, &glb_path, 1).unwrap();
    assert_eq!(report.format, "glb");
    assert_eq!(report.terrain_vertices, 32 * 32);
    assert_eq!(report.terrain_triangles, 31 * 31 * 2);
    assert_eq!(report.objects, 1);
    assert_eq!(report.splat_layers, 6);
    // Images: albedo, roughness, normal, 6 weight maps, 2 packed = 11.
    assert_eq!(report.images, 11);
    assert_eq!(report.materials, 2);
    assert_eq!(report.bytes, std::fs::metadata(&glb_path).unwrap().len());

    // Read the GLB JSON and binary chunk back like an external consumer.
    let bytes = std::fs::read(&glb_path).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let bin_start = 20 + json_len + 8;
    let bin = &bytes[bin_start..];
    assert_eq!(json["asset"]["version"], "2.0");
    assert!(json["asset"]["generator"]
        .as_str()
        .unwrap()
        .starts_with("Terrane "));
    let nodes = json["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[1]["name"], "crate");
    let meshes = json["meshes"].as_array().unwrap();
    assert_eq!(meshes.len(), 2);
    assert_eq!(json["materials"][0]["name"], "terrain");
    assert!(json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_number());
    assert!(json["materials"][0]["normalTexture"]["index"].is_number());
    assert!(
        json["materials"][0]["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"]
            .is_number()
    );
    // Splat weight maps and packed splat map are embedded and referenced in extras.
    let images = json["images"].as_array().unwrap();
    let image_names: Vec<&str> = images.iter().map(|i| i["name"].as_str().unwrap()).collect();
    for m in project.splat.as_ref().unwrap().materials.iter() {
        assert!(
            image_names.contains(&format!("splat-{m}").as_str()),
            "missing splat image {m}"
        );
    }
    assert!(image_names.contains(&"splat-packed-0"));
    assert!(image_names.contains(&"splat-packed-1"));
    assert!(image_names.contains(&"terrain-albedo"));
    assert!(image_names.contains(&"terrain-normal"));
    assert!(image_names.contains(&"terrain-roughness"));
    let extras = &json["materials"][0]["extras"]["terrane"];
    assert_eq!(extras["splat"].as_array().unwrap().len(), 6);
    assert_eq!(extras["packedSplat"].as_array().unwrap().len(), 2);

    // Decode the terrain POSITION accessor and compare every vertex with the heightfield.
    let read_accessor_f32 = |idx: usize| -> Vec<f32> {
        let acc = &json["accessors"][idx];
        let view = &json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let off = view["byteOffset"].as_u64().unwrap() as usize;
        let len = view["byteLength"].as_u64().unwrap() as usize;
        bin[off..off + len]
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    };
    let read_accessor_u32 = |idx: usize| -> Vec<u32> {
        let acc = &json["accessors"][idx];
        let view = &json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let off = view["byteOffset"].as_u64().unwrap() as usize;
        let len = view["byteLength"].as_u64().unwrap() as usize;
        bin[off..off + len]
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    };
    let terrain_prim = &meshes[0]["primitives"][0];
    let pos = read_accessor_f32(terrain_prim["attributes"]["POSITION"].as_u64().unwrap() as usize);
    assert_eq!(pos.len(), 32 * 32 * 3);
    for y in 0..32 {
        for x in 0..32 {
            let i = (y * 32 + x) * 3;
            let expect_y = hf.get(x, y) * 300.0;
            assert!((pos[i + 1] - expect_y).abs() < 1e-3, "height at ({x},{y})");
            assert!((pos[i] - (x as f32 * 1024.0 / 31.0 - 512.0)).abs() < 1e-2);
            assert!((pos[i + 2] - (y as f32 * 1024.0 / 31.0 - 512.0)).abs() < 1e-2);
        }
    }
    let idx = read_accessor_u32(terrain_prim["indices"].as_u64().unwrap() as usize);
    assert_eq!(idx.len(), 31 * 31 * 6);
    assert!(idx.iter().all(|&v| (v as usize) < 32 * 32));

    // Object mesh geometry matches world_mesh.
    let wm = box_obj.render_mesh(&hf).unwrap();
    let obj_prim = &meshes[1]["primitives"][0];
    let obj_pos = read_accessor_f32(obj_prim["attributes"]["POSITION"].as_u64().unwrap() as usize);
    assert_eq!(obj_pos.len(), wm.vertices.len() * 3);
    for (i, v) in wm.vertices.iter().enumerate() {
        assert!((obj_pos[i * 3] - v[0]).abs() < 1e-4);
        assert!((obj_pos[i * 3 + 1] - v[1]).abs() < 1e-4);
        assert!((obj_pos[i * 3 + 2] - v[2]).abs() < 1e-4);
    }
    let obj_idx = read_accessor_u32(obj_prim["indices"].as_u64().unwrap() as usize);
    assert_eq!(obj_idx.len(), wm.triangles.len() * 3);

    // Material albedo image decodes to the same pixels as bake_material_albedo.
    let albedo_img = images
        .iter()
        .position(|i| i["name"] == "terrain-albedo")
        .unwrap();
    let view = &json["bufferViews"][images[albedo_img]["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    let len = view["byteLength"].as_u64().unwrap() as usize;
    let png_path = dir.path().join("albedo-roundtrip.png");
    std::fs::write(&png_path, &bin[off..off + len]).unwrap();
    let (pw, ph, rgba) = maps::load_png_rgba(&png_path).unwrap();
    assert_eq!((pw, ph), (32, 32));
    let baked = bake_material_albedo(
        &hf,
        &project.materials,
        project.splat.as_ref().unwrap(),
        &project.textures,
    )
    .unwrap();
    for i in 0..hf.cells() {
        assert_eq!(
            &rgba[i * 4..i * 4 + 3],
            &baked[i * 3..i * 3 + 3],
            "albedo cell {i}"
        );
        assert_eq!(rgba[i * 4 + 3], 255);
    }
    // Splat weight image round-trips the weight plane bytes.
    let rock_img = images
        .iter()
        .position(|i| i["name"] == "splat-rock")
        .unwrap();
    let view = &json["bufferViews"][images[rock_img]["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    let len = view["byteLength"].as_u64().unwrap() as usize;
    let png_path = dir.path().join("rock-weight-roundtrip.png");
    std::fs::write(&png_path, &bin[off..off + len]).unwrap();
    let (_, _, rgba) = maps::load_png_rgba(&png_path).unwrap();
    let plane = project.splat.as_ref().unwrap().plane_u8("rock").unwrap();
    for i in 0..hf.cells() {
        assert_eq!(rgba[i * 4], plane[i], "weight cell {i}");
    }

    // The embedded object mesh can be imported back with the glTF importer.
    let single = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1,"mode":4}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{},"type":"VEC3"}},{{"bufferView":1,"componentType":5125,"count":{},"type":"SCALAR"}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}}],"buffers":[{{"byteLength":{},"uri":"data:application/octet-stream;base64,{}"}}]}}"#,
        obj_pos.len() / 3,
        obj_idx.len(),
        obj_pos.len() * 4,
        obj_pos.len() * 4,
        obj_idx.len() * 4,
        obj_pos.len() * 4 + obj_idx.len() * 4,
        {
            let mut raw = Vec::new();
            for v in &obj_pos {
                raw.extend_from_slice(&v.to_le_bytes());
            }
            for v in &obj_idx {
                raw.extend_from_slice(&v.to_le_bytes());
            }
            let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for chunk in raw.chunks(3) {
                let b0 = chunk[0] as u32;
                let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
                let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
                let n = (b0 << 16) | (b1 << 8) | b2;
                out.push(table[((n >> 18) & 63) as usize] as char);
                out.push(table[((n >> 12) & 63) as usize] as char);
                out.push(if chunk.len() > 1 {
                    table[((n >> 6) & 63) as usize] as char
                } else {
                    '='
                });
                out.push(if chunk.len() > 2 {
                    table[(n & 63) as usize] as char
                } else {
                    '='
                });
            }
            out
        }
    );
    let imported = parse_gltf(&single, dir.path(), None).unwrap();
    match imported {
        MeshObjectKind::Gltf {
            vertices,
            triangles,
        } => {
            assert_eq!(triangles, wm.triangles);
            assert_eq!(vertices.len(), wm.vertices.len());
            for (a, b) in vertices.iter().zip(wm.vertices.iter()) {
                for c in 0..3 {
                    assert!((a[c] - b[c]).abs() < 1e-4);
                }
            }
        }
        other => panic!("expected gltf, got {other:?}"),
    }

    // .gltf export is self-contained (data URI) and reports the same geometry.
    let gltf_path = dir.path().join("scene.gltf");
    let rep = export_gltf_scene(&project, &gltf_path, 1).unwrap();
    assert_eq!(rep.format, "gltf");
    assert_eq!(rep.terrain_vertices, report.terrain_vertices);
    assert_eq!(rep.objects, 1);
    let parsed: Value = serde_json::from_slice(&std::fs::read(&gltf_path).unwrap()).unwrap();
    assert!(parsed["buffers"][0]["uri"]
        .as_str()
        .unwrap()
        .starts_with("data:application/octet-stream;base64,"));
}

#[test]
fn gltf_multi_file_loader_reads_external_buffer_and_image_and_refuses_bad_uris() {
    use terrane_core::gltf::{parse_gltf_with_loader, safe_gltf_uri};
    let scene = include_str!("../../../web/checks/fixtures/multi/scene.gltf");
    let bin = include_bytes!("../../../web/checks/fixtures/multi/scene.bin");
    let png = include_bytes!("../../../web/checks/fixtures/multi/albedo.png");
    let mut seen = Vec::new();
    let kind = parse_gltf_with_loader(scene, None, |uri| {
        seen.push(uri.to_string());
        match uri {
            "scene.bin" => Ok(bin.to_vec()),
            "albedo.png" => Ok(png.to_vec()),
            other => Err(terrane_core::TerraneError::Invalid(format!(
                "missing {other}"
            ))),
        }
    })
    .unwrap();
    assert_eq!(
        seen,
        vec!["albedo.png".to_string(), "scene.bin".to_string()]
    );
    match kind {
        MeshObjectKind::Gltf {
            vertices,
            triangles,
        } => {
            assert_eq!(vertices.len(), 3);
            assert_eq!(triangles.len(), 1);
        }
        other => panic!("expected gltf, got {other:?}"),
    }
    // Missing external image is a clear error.
    let missing = include_str!("../../../web/checks/fixtures/multi-missing-image.gltf");
    let err = parse_gltf_with_loader(missing, None, |uri| match uri {
        "scene.bin" => Ok(bin.to_vec()),
        other => Err(terrane_core::TerraneError::Invalid(format!(
            "missing {other}"
        ))),
    })
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("cannot read glTF image 0 'missing.png'"),
        "{err}"
    );
    // Path traversal and absolute URIs are refused before lookup.
    assert!(safe_gltf_uri("../outside.png").is_err());
    assert!(safe_gltf_uri("/etc/passwd").is_err());
    assert!(safe_gltf_uri("C:/tex.png").is_err());
    assert_eq!(safe_gltf_uri("./scene.bin").unwrap(), "scene.bin");
}
