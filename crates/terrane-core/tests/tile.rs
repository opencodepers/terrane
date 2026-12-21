use std::fs;
use tempfile::tempdir;
use terrane_core::generator::{Generator, Op, Operand, Pipeline};
use terrane_core::heightfield::{Heightfield, Maps, Meta};
use terrane_core::tile::{
    build_tile_set, combine_heightfield_tiles, load_manifest, load_tiles_from_dir,
    split_heightfield_tiles, validate_layout, write_tile_set, TILE_MANIFEST_FILE,
};

fn meta() -> Meta {
    Meta {
        name: "tiled test".into(),
        world_size_m: 4096.0,
        height_scale_m: 800.0,
        sea_level_m: 0.0,
        seed: 11,
    }
}

fn simple_pipeline() -> Pipeline {
    let base = Generator::Fbm(terrane_core::generator::FbmParams {
        seed: 11,
        frequency: 2.6,
        octaves: 6,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    });
    let ridge = Generator::Ridged(terrane_core::generator::RidgedParams {
        seed: 38,
        frequency: 3.2,
        octaves: 5,
        lacunarity: 2.1,
        gain: 0.52,
        offset: 0.0,
    });
    Pipeline {
        generator: base,
        operations: vec![
            Op::Blend {
                layer: Operand::Generator { generator: ridge },
                amount: 0.42,
            },
            Op::Curve {
                points: vec![
                    [0.0, 0.0],
                    [0.3, 0.24],
                    [0.55, 0.58],
                    [0.78, 0.86],
                    [1.0, 1.0],
                ],
            },
            Op::Levels {
                in_low: 0.05,
                in_high: 0.95,
                gamma: 1.1,
                out_low: 0.0,
                out_high: 1.0,
            },
        ],
    }
}

#[test]
fn tiled_build_equals_single_grid_bit_for_bit_without_autolevel() {
    let pipeline = simple_pipeline();
    let m = meta().clone();
    let full = {
        let mut full = m.clone();
        full.name = "tiled test".into();
        pipeline.run(96, 64, full).unwrap()
    };
    let dir = tempdir().unwrap();
    let manifest = build_tile_set(&pipeline, 3, 2, 32, 32, m.clone(), dir.path(), "tile").unwrap();
    assert_eq!(manifest.format, "terrane-tiles");
    assert_eq!(manifest.version, 1);
    assert_eq!((manifest.cols, manifest.rows), (3, 2));
    assert_eq!((manifest.world_width, manifest.world_height), (96, 64));
    assert_eq!(manifest.tiles.len(), 6);
    assert_eq!(manifest.tiles[0].file, "tile_r0_c0.terrane");
    assert_eq!(manifest.tiles[5].file, "tile_r1_c2.terrane");
    assert!(dir.path().join(TILE_MANIFEST_FILE).exists());
    let (loaded_manifest, tiles) = load_tiles_from_dir(dir.path()).unwrap();
    assert_eq!(loaded_manifest, manifest);
    let combined = combine_heightfield_tiles(&tiles, 3, 2).unwrap();
    assert_eq!((combined.width, combined.height), (96, 64));
    assert_eq!(combined.data.len(), full.data.len());
    let mut max_diff = 0.0f32;
    for (a, b) in combined.data.iter().zip(full.data.iter()) {
        max_diff = max_diff.max((a - b).abs());
    }
    assert_eq!(
        max_diff, 0.0,
        "tiled build must match the full grid exactly"
    );
}

#[test]
fn tile_borders_have_no_crack_or_step() {
    let pipeline = simple_pipeline();
    let m = meta().clone();
    let dir = tempdir().unwrap();
    build_tile_set(&pipeline, 2, 2, 48, 48, m.clone(), dir.path(), "t").unwrap();
    let (_, tiles) = load_tiles_from_dir(dir.path()).unwrap();
    let world = combine_heightfield_tiles(&tiles, 2, 2).unwrap();
    // A crack or extra step would make the cross-seam difference differ from
    // the same boundary in a single full-world run. Every seam pair must match
    // the full grid exactly.
    let full = pipeline.run(96, 96, m.clone()).unwrap();
    let w = world.width;
    for y in 0..world.height {
        let seam_tiled = world.data[y * w + 48] - world.data[y * w + 47];
        let seam_full = full.data[y * w + 48] - full.data[y * w + 47];
        assert_eq!(
            seam_tiled.to_bits(),
            seam_full.to_bits(),
            "vertical seam step at row {y}"
        );
        assert_eq!(
            world.data[y * w + 47].to_bits(),
            full.data[y * w + 47].to_bits()
        );
        assert_eq!(
            world.data[y * w + 48].to_bits(),
            full.data[y * w + 48].to_bits()
        );
    }
    for x in 0..world.width {
        let seam_tiled = world.data[48 * w + x] - world.data[47 * w + x];
        let seam_full = full.data[48 * w + x] - full.data[47 * w + x];
        assert_eq!(
            seam_tiled.to_bits(),
            seam_full.to_bits(),
            "horizontal seam step at column {x}"
        );
        assert_eq!(
            world.data[47 * w + x].to_bits(),
            full.data[47 * w + x].to_bits()
        );
        assert_eq!(
            world.data[48 * w + x].to_bits(),
            full.data[48 * w + x].to_bits()
        );
    }
    // Direct check against the global evaluator at border cells.
    let left = pipeline
        .tiled_heightfield(96, 96, 0, 0, 48, 96, m.clone())
        .unwrap();
    for y in 0..96 {
        assert_eq!(left.data[y * 48 + 47], world.data[y * 96 + 47]);
        assert_eq!(
            left.data[y * 48 + 47],
            tiles[(y / 48) * 2].data[(y % 48) * 48 + 47]
        );
    }
}

#[test]
fn tiled_build_is_deterministic() {
    let pipeline = simple_pipeline();
    let m = meta().clone();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    build_tile_set(&pipeline, 2, 3, 32, 32, m.clone(), a.path(), "d").unwrap();
    build_tile_set(&pipeline, 2, 3, 32, 32, m, b.path(), "d").unwrap();
    assert_eq!(
        fs::read(a.path().join("tiles.json")).unwrap(),
        fs::read(b.path().join("tiles.json")).unwrap()
    );
    for row in 0..3 {
        for col in 0..2 {
            let name = format!("d_r{row}_c{col}.terrane");
            assert_eq!(
                fs::read(a.path().join(&name)).unwrap(),
                fs::read(b.path().join(&name)).unwrap(),
                "tile {name} differs between runs"
            );
        }
    }
}

#[test]
fn autolevel_tiles_are_seamless_and_consistent() {
    let mut pipeline = simple_pipeline();
    pipeline.operations.push(Op::AutoLevel {
        low_percentile: 0.5,
        high_percentile: 99.5,
    });
    let m = meta();
    let dir = tempdir().unwrap();
    build_tile_set(&pipeline, 2, 2, 48, 48, m.clone(), dir.path(), "a").unwrap();
    let (_, tiles) = load_tiles_from_dir(dir.path()).unwrap();
    let world = combine_heightfield_tiles(&tiles, 2, 2).unwrap();
    // All four tiles use the same global percentiles, so values at the seam
    // come from one continuous function.
    let single = pipeline
        .tiled_heightfield(96, 96, 0, 0, 96, 96, m.clone())
        .unwrap();
    let mut max_diff = 0.0f32;
    for (a, b) in world.data.iter().zip(single.data.iter()) {
        max_diff = max_diff.max((a - b).abs());
    }
    assert_eq!(
        max_diff, 0.0,
        "AutoLevel stretch must be shared by all tiles"
    );
    // Rebuild: deterministic.
    let dir2 = tempdir().unwrap();
    build_tile_set(&pipeline, 2, 2, 48, 48, m, dir2.path(), "a").unwrap();
    assert_eq!(
        fs::read(dir.path().join("a_r1_c1.terrane")).unwrap(),
        fs::read(dir2.path().join("a_r1_c1.terrane")).unwrap()
    );
}

fn mapped_heightfield(w: usize, h: usize) -> Heightfield {
    let data: Vec<f32> = (0..w * h)
        .map(|i| ((i * 37 % 1000) as f32 / 999.0).sqrt())
        .collect();
    let mut hf = Heightfield::from_data(w, h, data, meta()).unwrap();
    let cells = w * h;
    hf.maps = Maps {
        erosion: (0..cells).map(|i| (i % 13) as f32 * 0.01).collect(),
        deposition: (0..cells).map(|i| (i % 7) as f32 * 0.02).collect(),
        flow: (0..cells).map(|i| (i % 29) as f32 * 1.5).collect(),
        wetness: (0..cells).map(|i| (i % 5) as f32 / 5.0).collect(),
        sediment: Vec::new(),
    };
    hf.maps.sediment =
        terrane_core::sediment_map(&hf.maps.erosion, &hf.maps.deposition, &hf.maps.flow, cells);
    hf.validate().unwrap();
    hf
}

#[test]
fn split_then_combine_roundtrips_heights_and_maps() {
    let hf = mapped_heightfield(64, 48);
    let (tw, th, tiles) = split_heightfield_tiles(&hf, 4, 3).unwrap();
    assert_eq!((tw, th), (16, 16));
    assert_eq!(tiles.len(), 12);
    assert_eq!(tiles.len(), 4 * 3);
    for (i, t) in tiles.iter().enumerate() {
        assert_eq!((t.width, t.height), (16, 16));
        assert_eq!(t.meta, hf.meta);
        assert!(!t.maps.is_empty());
        let _ = i;
    }
    let dir = tempdir().unwrap();
    let manifest =
        write_tile_set(dir.path(), "split", 4, 3, tw, th, hf.meta.clone(), &tiles).unwrap();
    let (loaded_manifest, loaded) = load_tiles_from_dir(dir.path()).unwrap();
    assert_eq!(loaded_manifest, manifest);
    assert_eq!(manifest.tiles[1].file, "split_r0_c1.terrane");
    assert_eq!(manifest.tiles[4].file, "split_r1_c0.terrane");
    assert_eq!(manifest.world_width, 64);
    assert_eq!(manifest.world_height, 48);
    assert!(manifest.tiles.iter().all(|t| t.has_maps));
    let combined = combine_heightfield_tiles(&loaded, 4, 3).unwrap();
    assert_eq!(combined.width, 64);
    assert_eq!(combined.height, 48);
    for (a, b) in combined.data.iter().zip(hf.data.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    for (label, ca, cb) in [
        ("erosion", &combined.maps.erosion, &hf.maps.erosion),
        ("deposition", &combined.maps.deposition, &hf.maps.deposition),
        ("flow", &combined.maps.flow, &hf.maps.flow),
        ("wetness", &combined.maps.wetness, &hf.maps.wetness),
    ] {
        assert_eq!(ca.len(), cb.len(), "{label} length");
        for (a, b) in ca.iter().zip(cb.iter()) {
            assert_eq!(a.to_bits(), b.to_bits(), "{label} value");
        }
    }
}

#[test]
fn split_and_combine_without_maps_and_error_cases() {
    let hf = Heightfield::from_data(
        32,
        32,
        (0..1024).map(|i| i as f32 / 1023.0).collect(),
        meta(),
    )
    .unwrap();
    let (tw, th, tiles) = split_heightfield_tiles(&hf, 2, 2).unwrap();
    assert_eq!((tw, th), (16, 16));
    let joined = combine_heightfield_tiles(&tiles, 2, 2).unwrap();
    assert_eq!(joined.data, hf.data);
    assert!(joined.maps.is_empty());
    // Non-divisible dimensions are rejected with a clear error.
    let err = split_heightfield_tiles(&hf, 3, 2).unwrap_err();
    assert!(err.to_string().contains("does not divide evenly"), "{err}");
    // Tiles below the 16x16 minimum are rejected.
    let err = split_heightfield_tiles(&hf, 4, 4).unwrap_err();
    assert!(err.to_string().contains("too small"), "{err}");
    // Total tiled world cannot exceed the v5 format limit of 8192.
    let err = validate_layout(9, 1, 1024, 1024).unwrap_err();
    assert!(err.to_string().contains("too large"), "{err}");
    assert!(validate_layout(8, 8, 1024, 1024).is_ok());
    assert!(validate_layout(0, 2, 32, 32).is_err());
    // Manifest validation: wrong tile count and wrong order.
    let dir = tempdir().unwrap();
    let manifest = write_tile_set(dir.path(), "e", 2, 2, tw, th, hf.meta.clone(), &tiles).unwrap();
    let raw = fs::read_to_string(dir.path().join(TILE_MANIFEST_FILE)).unwrap();
    let bad = raw.replace("\"cols\": 2", "\"cols\": 3");
    fs::write(dir.path().join(TILE_MANIFEST_FILE), bad).unwrap();
    assert!(load_manifest(dir.path()).is_err());
    // Restore valid manifest, then corrupt a tile's manifest entry size.
    fs::write(
        dir.path().join(TILE_MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let mut wrong = manifest.clone();
    wrong.tiles.swap(0, 1);
    fs::write(
        dir.path().join(TILE_MANIFEST_FILE),
        serde_json::to_string_pretty(&wrong).unwrap(),
    )
    .unwrap();
    assert!(load_manifest(dir.path()).is_err());
}

#[test]
fn combine_rejects_mismatched_tiles() {
    let a = Heightfield::new(16, 16, 0.2, meta()).unwrap();
    let b = Heightfield::new(16, 16, 0.3, meta()).unwrap();
    let joined = combine_heightfield_tiles(&[a.clone(), b], 2, 1).unwrap();
    assert_eq!((joined.width, joined.height), (32, 16));
    let small = Heightfield::new(16, 16, 0.1, meta()).unwrap();
    let err = combine_heightfield_tiles(&[a.clone()], 2, 1).unwrap_err();
    assert!(err.to_string().contains("expected 2x1"), "{err}");
    let mut mapped = small;
    mapped.maps = Maps {
        erosion: vec![0.0; 256],
        deposition: vec![0.0; 256],
        flow: vec![0.0; 256],
        wetness: vec![0.0; 256],
        sediment: vec![0.0; 256],
    };
    let err = combine_heightfield_tiles(&[a, mapped], 2, 1).unwrap_err();
    assert!(err.to_string().contains("no erosion maps"), "{err}");
    assert!(validate_layout(2, 2, 16, 16).is_ok());
}
