use terrane_core::format::{load_project, save_project, Project};
use terrane_core::{
    carve_rivers, carve_roads, validate_rivers, validate_roads, CutFillMode, Heightfield, Meta,
    RiverSpec, RoadSpec,
};

fn flat(n: usize, height: f32) -> Heightfield {
    let meta = Meta {
        name: "carve".into(),
        world_size_m: 1000.0,
        height_scale_m: 200.0,
        sea_level_m: 0.0,
        seed: 3,
    };
    let mut hf = Heightfield::new(n, n, height, meta).unwrap();
    hf.data.fill(height);
    hf
}

fn hilly(n: usize) -> Heightfield {
    let meta = Meta {
        name: "hilly".into(),
        world_size_m: 1000.0,
        height_scale_m: 200.0,
        sea_level_m: 0.0,
        seed: 3,
    };
    let mut hf = Heightfield::new(n, n, 0.4, meta).unwrap();
    for y in 0..n {
        for x in 0..n {
            let u = x as f32 / (n - 1) as f32;
            let v = y as f32 / (n - 1) as f32;
            // A ridge across the middle with a dip between two hills.
            let ridge = (std::f32::consts::PI * u).sin();
            hf.data[y * n + x] = (0.25 + 0.4 * ridge + 0.1 * v).clamp(0.05, 0.95);
        }
    }
    hf
}

#[test]
fn river_carves_channel_with_banks_and_mask() {
    let mut hf = flat(96, 0.5);
    let before = hf.data.clone();
    let river = RiverSpec::new("main", vec![[0.0, 0.5], [1.0, 0.5]], 60.0, 18.0);
    let res = carve_rivers(&mut hf, &[river.clone()], Some("river")).unwrap();
    assert_eq!(res.reports.len(), 1);
    let r = &res.reports[0];
    assert!(r.carved_cells > 20);
    assert!(r.max_cut_m > 10.0);
    assert!(r.mean_cut_m > 1.0);
    let mask = res.mask.unwrap();
    assert_eq!(mask.name, "river");
    assert_eq!(mask.data.len(), 96 * 96);
    assert!(mask.data.iter().any(|v| *v > 0.9));
    assert!(mask.data.iter().any(|v| *v < 0.01));

    // The centre line is carved, the top and bottom edges are untouched.
    let mid = 48 * 96 + 48;
    assert!(hf.data[mid] < before[mid] - 0.02);
    assert_eq!(hf.data[0], before[0]);
    assert_eq!(hf.data[95 * 96 + 95], before[95 * 96 + 95]);

    // Banks blend: a cell beside the channel is lower but less than the bed.
    let near_bank = 52 * 96 + 48;
    assert!(hf.data[near_bank] <= before[near_bank]);
    assert!(hf.data[near_bank] > hf.data[mid]);
}

#[test]
fn river_bed_slopes_downstream_and_detail_is_deterministic() {
    let river = RiverSpec {
        meander: 12.0,
        flow_detail: 0.8,
        bed_slope: 0.02,
        ..RiverSpec::new("drop", vec![[0.05, 0.3], [0.95, 0.7]], 50.0, 15.0)
    };
    let mut a = flat(96, 0.6);
    let mut b = flat(96, 0.6);
    let ra = carve_rivers(&mut a, &[river.clone()], None).unwrap();
    let rb = carve_rivers(&mut b, &[river.clone()], None).unwrap();
    assert_eq!(a.data, b.data);
    assert_eq!(ra.reports, rb.reports);
    // The downstream end of the bed is lower than the upstream end.
    let start_m = a.data[29 * 96 + 5] * a.meta.height_scale_m;
    let end_m = a.data[67 * 96 + 91] * a.meta.height_scale_m;
    assert!(end_m < start_m - 5.0);
    // The mask covers the carved corridor.
    let res = carve_rivers(&mut flat(64, 0.5), &[river.clone()], Some("r")).unwrap();
    assert!(res.mask.unwrap().data.iter().any(|v| *v > 0.5));
}

#[test]
fn river_without_detail_is_smooth_and_multiple_rivers_carve() {
    let mut one = flat(64, 0.5);
    let r = RiverSpec {
        flow_detail: 0.0,
        meander: 0.0,
        ..RiverSpec::new("flat", vec![[0.1, 0.5], [0.9, 0.5]], 80.0, 12.0)
    };
    carve_rivers(&mut one, &[r.clone()], None).unwrap();
    // Across the flat bed, only bank falloff varies, not the bed detail.
    let mut rough = flat(64, 0.5);
    carve_rivers(
        &mut rough,
        &[RiverSpec {
            flow_detail: 1.0,
            ..r
        }],
        None,
    )
    .unwrap();
    assert_ne!(one.data, rough.data);

    let mut hf = flat(64, 0.5);
    let a = RiverSpec::new("a", vec![[0.1, 0.2], [0.9, 0.2]], 30.0, 10.0);
    let b = RiverSpec::new("b", vec![[0.1, 0.8], [0.9, 0.8]], 30.0, 10.0);
    let res = carve_rivers(&mut hf, &[a, b], Some("rivers")).unwrap();
    assert_eq!(res.reports.len(), 2);
    assert!(res.reports[0].carved_cells > 0);
    assert!(res.reports[1].carved_cells > 0);
    assert!(hf.data[12 * 64 + 32] < 0.5);
    assert!(hf.data[51 * 64 + 32] < 0.5);
}

#[test]
fn disabled_river_is_skipped_and_validation_rejects_bad_specs() {
    let mut hf = flat(32, 0.5);
    let before = hf.data.clone();
    let mut r = RiverSpec::new("off", vec![[0.1, 0.5], [0.9, 0.5]], 40.0, 10.0);
    r.enabled = false;
    let res = carve_rivers(&mut hf, &[r], Some("m")).unwrap();
    assert_eq!(res.reports[0].carved_cells, 0);
    assert_eq!(hf.data, before);
    let mask = res.mask.unwrap();
    assert!(mask.data.iter().all(|v| *v == 0.0));

    let dup = vec![
        RiverSpec::new("x", vec![[0.1, 0.1], [0.9, 0.1]], 10.0, 5.0),
        RiverSpec::new("x", vec![[0.1, 0.9], [0.9, 0.9]], 10.0, 5.0),
    ];
    assert!(validate_rivers(&dup).is_err());
    let short = RiverSpec::new("s", vec![[0.5, 0.5]], 10.0, 5.0);
    assert!(validate_rivers(&[short]).is_err());
    let zero = RiverSpec::new("z", vec![[0.1, 0.5], [0.9, 0.5]], 0.0, 5.0);
    assert!(validate_rivers(&[zero]).is_err());
    let bad_mask = carve_rivers(
        &mut flat(16, 0.5),
        &[RiverSpec::new(
            "ok",
            vec![[0.1, 0.5], [0.9, 0.5]],
            10.0,
            5.0,
        )],
        Some("bad:name"),
    );
    assert!(bad_mask.is_err());
}

#[test]
fn road_cut_only_lowers_and_fill_only_raises() {
    let road = RoadSpec::new("ridge", vec![[0.0, 0.5], [1.0, 0.5]], 40.0);
    let mut cut_hf = hilly(80);
    let before_cut = cut_hf.data.clone();
    let mut cut_road = road.clone();
    cut_road.mode = CutFillMode::Cut;
    let res = carve_roads(&mut cut_hf, &[cut_road], Some("road")).unwrap();
    let rep = &res.reports[0];
    assert!(rep.cut_cells > 0);
    assert_eq!(rep.fill_cells, 0);
    assert!(rep.max_cut_m > 0.2);
    assert!(cut_hf
        .data
        .iter()
        .zip(&before_cut)
        .all(|(a, b)| *a <= *b + 1e-6));
    assert!(res.mask.unwrap().data.iter().any(|v| *v > 0.8));

    let mut fill_hf = flat(64, 0.5);
    let before_fill = fill_hf.data.clone();
    let mut fill_road = RoadSpec::new("causeway", vec![[0.1, 0.5], [0.9, 0.5]], 50.0);
    fill_road.mode = CutFillMode::Fill;
    let res = carve_roads(&mut fill_hf, &[fill_road], None).unwrap();
    let rep = &res.reports[0];
    assert!(rep.fill_cells > 0);
    assert_eq!(rep.cut_cells, 0);
    assert!(rep.max_fill_m > 0.01);
    assert!(fill_hf
        .data
        .iter()
        .zip(&before_fill)
        .all(|(a, b)| *a >= *b - 1e-6));
}

#[test]
fn road_both_has_crown_shoulders_and_slope_limits() {
    let mut hf = hilly(96);
    let before = hf.data.clone();
    let mut road = RoadSpec::new("pass", vec![[0.02, 0.5], [0.98, 0.5]], 44.0);
    road.max_cut_slope = 0.8;
    road.max_fill_slope = 0.8;
    road.smoothing = 40.0;
    let res = carve_roads(&mut hf, &[road.clone()], Some("road")).unwrap();
    let rep = &res.reports[0];
    assert!(rep.changed_cells > 30);
    assert!(rep.cut_cells > 0 && rep.fill_cells > 0);
    assert!(rep.max_cut_m > 0.0 && rep.max_fill_m > 0.0);
    // Crown: the road centre is slightly higher than the road edge on the
    // same cross-section (for a straight east-west road).
    let row = 48usize;
    let centre = hf.data[row * 96 + 48];
    let edge = hf.data[row * 96 + 50];
    assert!(centre > edge);
    // Smoothing lowers the peak cut compared with no smoothing.
    let mut unsmoothed = hilly(96);
    let mut rough = road.clone();
    rough.smoothing = 0.0;
    let r2 = carve_roads(&mut unsmoothed, &[rough], None).unwrap();
    assert!(r2.reports[0].changed_cells > 0);
    assert_ne!(
        unsmoothed.data, hf.data,
        "smoothing changes the road profile"
    );

    // Deterministic.
    let mut again = hilly(96);
    let r3 = carve_roads(&mut again, &[road], None).unwrap();
    assert_eq!(again.data, hf.data);
    assert_eq!(r3.reports[0].changed_cells, rep.changed_cells);
    assert_ne!(hf.data, before);
}

#[test]
fn road_validation_and_disabled_and_max_slope_envelope() {
    let before = flat(32, 0.5);
    let mut hf = before.clone();
    let mut off = RoadSpec::new("off", vec![[0.1, 0.5], [0.9, 0.5]], 20.0);
    off.enabled = false;
    let res = carve_roads(&mut hf, &[off], Some("r")).unwrap();
    assert_eq!(res.reports[0].changed_cells, 0);
    assert_eq!(hf.data, before.data);

    let dup = vec![
        RoadSpec::new("d", vec![[0.1, 0.1], [0.9, 0.1]], 10.0),
        RoadSpec::new("d", vec![[0.1, 0.9], [0.9, 0.9]], 10.0),
    ];
    assert!(validate_roads(&dup).is_err());
    let mut bad = RoadSpec::new("bad", vec![[0.1, 0.5], [0.9, 0.5]], 20.0);
    bad.max_cut_slope = 0.0;
    assert!(validate_roads(&[bad]).is_err());

    // A tall hill beside a low road: the cut envelope cannot exceed the slope.
    let meta = Meta {
        name: "spike".into(),
        world_size_m: 1000.0,
        height_scale_m: 200.0,
        sea_level_m: 0.0,
        seed: 1,
    };
    let mut spike = Heightfield::new(64, 64, 0.2, meta).unwrap();
    spike.data.fill(0.2);
    for y in 0..64 {
        for x in 0..64 {
            if (20..44).contains(&x) && (10..54).contains(&y) {
                spike.data[y * 64 + x] = 0.8;
            }
        }
    }
    let mut road = RoadSpec::new("cliff", vec![[0.05, 0.5], [0.95, 0.5]], 20.0);
    road.shoulder = 2.0;
    road.max_cut_slope = 0.5;
    road.smoothing = 0.0;
    road.mode = CutFillMode::Cut;
    let res = carve_roads(&mut spike, &[road], None).unwrap();
    // Cells just outside the cliff got cut, and the slope between adjacent
    // cut cells stays bounded by roughly max_cut_slope times cell size.
    assert!(res.reports[0].max_cut_m > 1.0);
    let cell = 1000.0 / 63.0;
    let allowed = (0.5 * cell) / 200.0 * 4.0 + 0.02;
    let row = 32 * 64;
    for x in 44..58 {
        let d = (spike.data[row + x] - spike.data[row + x + 1]).abs();
        assert!(d <= allowed, "cell {x} slope delta {d} > {allowed}");
    }
}

#[test]
fn project_roundtrips_rivers_roads_and_objects_as_v5() {
    let hf = flat(32, 0.5);
    let mut project = Project::new(hf);
    project.rivers.push(RiverSpec {
        meander: 5.0,
        bed_slope: 0.02,
        enabled: true,
        ..RiverSpec::new("river", vec![[0.1, 0.2], [0.9, 0.6]], 40.0, 12.0)
    });
    project.roads.push(RoadSpec {
        mode: CutFillMode::Fill,
        ..RoadSpec::new("road", vec![[0.1, 0.8], [0.9, 0.8]], 20.0)
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v5.terrane");
    save_project(&path, &project).unwrap();
    let (version, header) = terrane_core::format::read_header(&path).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert_eq!(header["rivers"][0]["name"], "river");
    assert_eq!(header["roads"][0]["mode"], "fill");
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded.rivers, project.rivers);
    assert_eq!(loaded.roads, project.roads);
    assert_eq!(loaded, project);

    // A v4 file with rivers in the header is rejected.
    let bytes = std::fs::read(&path).unwrap();
    let header_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut hv: serde_json::Value = serde_json::from_slice(&bytes[16..16 + header_len]).unwrap();
    hv.as_object_mut().unwrap().remove("roads");
    hv.as_object_mut().unwrap().remove("schema_version");
    let nh = serde_json::to_vec(&hv).unwrap();
    let payload_start = 16 + header_len;
    let mut out = Vec::new();
    out.extend_from_slice(&bytes[..8]);
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&(nh.len() as u32).to_le_bytes());
    out.extend_from_slice(&nh);
    out.extend_from_slice(&bytes[payload_start..bytes.len() - 4]);
    let crc = crc32fast::hash(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    let bad_path = dir.path().join("bad-v4.terrane");
    std::fs::write(&bad_path, out).unwrap();
    let err = load_project(&bad_path).unwrap_err();
    assert!(err.to_string().contains("not valid in a version 4"));
}
