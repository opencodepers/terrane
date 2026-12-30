use terrane_core::brush::{apply_brush, BrushStroke, BrushTool};
use terrane_core::{Heightfield, Meta};

fn flat(w: usize, h: usize, fill: f32) -> Heightfield {
    Heightfield::new(
        w,
        h,
        fill,
        Meta {
            name: "brush".into(),
            ..Meta::default()
        },
    )
    .unwrap()
}

fn bits(hf: &Heightfield) -> Vec<u32> {
    hf.data.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn raise_has_smooth_falloff_peak_at_center_and_is_deterministic() {
    let stroke = BrushStroke {
        tool: BrushTool::Raise,
        x: 0.5,
        y: 0.5,
        radius: 0.25,
        strength: 1.0,
        target: None,
    };
    let mut a = flat(65, 65, 0.5);
    let report = apply_brush(&mut a, &stroke).unwrap();
    assert!(report.changed_cells > 10);
    assert!(report.max_delta > 0.2 && report.max_delta <= 0.25 + 1e-6);
    let center = a.get(32, 32);
    let near = a.get(40, 32);
    assert!((center - 0.75).abs() < 1e-6, "center {center}");
    assert!(near > 0.5 && near < center);
    assert_eq!(a.get(0, 0), 0.5);
    assert_eq!(a.get(64, 64), 0.5);
    let mut b = flat(65, 65, 0.5);
    apply_brush(&mut b, &stroke).unwrap();
    assert_eq!(bits(&a), bits(&b));
}

#[test]
fn lower_decreases_heights_and_clamps_at_zero() {
    let mut hf = flat(64, 64, 0.05);
    let stroke = BrushStroke {
        tool: BrushTool::Lower,
        x: 0.5,
        y: 0.5,
        radius: 0.4,
        strength: 1.0,
        target: None,
    };
    let report = apply_brush(&mut hf, &stroke).unwrap();
    assert!(report.max_delta > 0.0);
    assert_eq!(hf.get(32, 32), 0.0);
    assert!(hf.get(20, 32) < 0.05);
    assert_eq!(hf.get(0, 0), 0.05);
    assert!(hf.data.iter().all(|v| (0.0..=1.0).contains(v)));
}

#[test]
fn smooth_lowers_a_spike_and_raises_its_neighbours() {
    let mut hf = flat(65, 65, 0.5);
    hf.data[32 * 65 + 32] = 1.0;
    let before_neighbour = hf.get(33, 32);
    let stroke = BrushStroke {
        tool: BrushTool::Smooth,
        x: 32.0 / 64.0,
        y: 32.0 / 64.0,
        radius: 0.3,
        strength: 1.0,
        target: None,
    };
    apply_brush(&mut hf, &stroke).unwrap();
    let center = hf.get(32, 32);
    assert!(center < 1.0 && center > 0.5, "center {center}");
    assert!(hf.get(33, 32) > before_neighbour);
    // Cells far outside the brush stay unchanged.
    assert_eq!(hf.get(0, 0), 0.5);
}

#[test]
fn flatten_moves_toward_target_and_uses_mean_when_no_target() {
    let mut hf = flat(65, 65, 0.5);
    for (i, v) in hf.data.iter_mut().enumerate() {
        *v = 0.2 + 0.6 * (i % 65) as f32 / 64.0;
    }
    let before = hf.get(32, 32);
    let stroke = BrushStroke {
        tool: BrushTool::Flatten,
        x: 0.5,
        y: 0.5,
        radius: 0.25,
        strength: 1.0,
        target: Some(0.3),
    };
    apply_brush(&mut hf, &stroke).unwrap();
    let after = hf.get(32, 32);
    assert!(after < before);
    assert!((after - 0.3).abs() < 0.05, "after {after}");
    assert_eq!(hf.get(0, 0), 0.2);

    // Zero strength changes nothing.
    let mut zero = flat(32, 32, 0.5);
    let before_bits = bits(&zero);
    apply_brush(
        &mut zero,
        &BrushStroke {
            tool: BrushTool::Raise,
            x: 0.5,
            y: 0.5,
            radius: 0.5,
            strength: 0.0,
            target: None,
        },
    )
    .unwrap();
    assert_eq!(bits(&zero), before_bits);

    // No target: flatten pulls the center toward the mean under the brush.
    let mut mean_hf = flat(65, 65, 0.5);
    mean_hf.data[32 * 65 + 32] = 1.0;
    apply_brush(
        &mut mean_hf,
        &BrushStroke {
            tool: BrushTool::Flatten,
            x: 0.5,
            y: 0.5,
            radius: 0.2,
            strength: 1.0,
            target: None,
        },
    )
    .unwrap();
    assert!(mean_hf.get(32, 32) < 1.0 && mean_hf.get(32, 32) > 0.5);
}

#[test]
fn brush_validation_rejects_bad_parameters() {
    let mut hf = flat(32, 32, 0.5);
    let bad = [
        BrushStroke {
            radius: 0.0,
            ..BrushStroke::default()
        },
        BrushStroke {
            radius: 2.0,
            ..BrushStroke::default()
        },
        BrushStroke {
            strength: 1.5,
            ..BrushStroke::default()
        },
        BrushStroke {
            x: -0.1,
            ..BrushStroke::default()
        },
        BrushStroke {
            y: 1.2,
            ..BrushStroke::default()
        },
        BrushStroke {
            target: Some(2.0),
            ..BrushStroke::default()
        },
    ];
    for stroke in bad {
        let err = apply_brush(&mut hf, &stroke).unwrap_err().to_string();
        assert!(err.contains("brush"), "{err}");
    }
    assert!(BrushTool::parse("smooth").is_ok());
    assert!(BrushTool::parse("melt").is_err());
}

#[test]
fn erode_brush_simulates_erosion_inside_the_footprint_and_writes_maps() {
    // A sloped ramp so material can move downhill under the brush.
    let mut hf = flat(65, 65, 0.0);
    for y in 0..65 {
        for x in 0..65 {
            hf.data[y * 65 + x] = 0.2 + 0.6 * (x as f32 / 64.0);
        }
    }
    let outer_before: Vec<f32> = (0..65)
        .flat_map(|y| (0..65).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let dx = (x as f32 - 32.0) / (0.2 * 64.0);
            let dy = (y as f32 - 32.0) / (0.2 * 64.0);
            (dx * dx + dy * dy).sqrt() >= 1.0
        })
        .map(|(x, y)| hf.get(x, y))
        .collect();
    let stroke = BrushStroke {
        tool: BrushTool::Erode,
        x: 0.5,
        y: 0.5,
        radius: 0.2,
        strength: 1.0,
        target: None,
    };
    let report = apply_brush(&mut hf, &stroke).unwrap();
    assert_eq!(report.tool, "erode");
    assert!(report.affected_cells > 20);
    assert!(report.changed_cells > 0, "erosion brush changed nothing");
    assert!(report.max_delta > 1e-4, "max delta {}", report.max_delta);
    assert_eq!(hf.maps.erosion.len(), hf.cells());
    assert_eq!(hf.maps.deposition.len(), hf.cells());
    // All four map planes exist so a saved project keeps the erosion and
    // deposition layers (the .terrane encoder writes maps only when all four
    // planes are present).
    assert_eq!(hf.maps.flow.len(), hf.cells());
    assert_eq!(hf.maps.wetness.len(), hf.cells());
    let project = terrane_core::Project::new(hf.clone());
    let bytes = terrane_core::encode_project(&project).unwrap();
    let saved = terrane_core::format::parse_project(&bytes).unwrap();
    assert_eq!(saved.heightfield.maps.erosion, hf.maps.erosion);
    assert_eq!(saved.heightfield.maps.deposition, hf.maps.deposition);
    assert!(
        hf.maps.erosion.iter().any(|&v| v > 0.0),
        "no erosion written"
    );
    assert!(
        hf.maps.deposition.iter().any(|&v| v > 0.0),
        "no deposition written"
    );
    // Mass is roughly conserved: erosion removed what deposition received.
    let er: f32 = hf.maps.erosion.iter().sum();
    let dep: f32 = hf.maps.deposition.iter().sum();
    assert!(
        (er - dep).abs() <= er * 1e-3 + 1e-6,
        "erosion {er} deposition {dep}"
    );
    // Cells outside the brush footprint are untouched (heights and maps).
    let mut i = 0;
    for y in 0..65 {
        for x in 0..65 {
            let dx = (x as f32 - 32.0) / (0.2 * 64.0);
            let dy = (y as f32 - 32.0) / (0.2 * 64.0);
            if (dx * dx + dy * dy).sqrt() >= 1.0 {
                assert_eq!(
                    hf.get(x, y),
                    outer_before[i],
                    "outside cell ({x},{y}) changed"
                );
                assert_eq!(hf.maps.erosion[y * 65 + x], 0.0);
                assert_eq!(hf.maps.deposition[y * 65 + x], 0.0);
                i += 1;
            }
        }
    }
    assert!(hf.data.iter().all(|v| (0.0..=1.0).contains(v)));

    // Deterministic: the same stroke on the same input gives identical bits.
    let mut a = flat(33, 33, 0.0);
    for y in 0..33 {
        for x in 0..33 {
            a.data[y * 33 + x] = 0.1 + 0.8 * (y as f32 / 32.0);
        }
    }
    let mut b = a.clone();
    apply_brush(&mut a, &stroke).unwrap();
    apply_brush(&mut b, &stroke).unwrap();
    assert_eq!(bits(&a), bits(&b));
    assert_eq!(a.maps.erosion, b.maps.erosion);
    assert_eq!(a.maps.deposition, b.maps.deposition);

    // A second dab accumulates in the maps instead of clearing them.
    let er_before: f32 = a.maps.erosion.iter().sum();
    apply_brush(&mut a, &stroke).unwrap();
    let er_after: f32 = a.maps.erosion.iter().sum();
    assert!(er_after > er_before, "erosion map did not accumulate");

    // Zero strength changes nothing.
    let mut zero = flat(32, 32, 0.0);
    for x in 0..32 {
        zero.data[x] = x as f32 / 31.0;
    }
    let before_bits = bits(&zero);
    let rep = apply_brush(
        &mut zero,
        &BrushStroke {
            tool: BrushTool::Erode,
            x: 0.5,
            y: 0.5,
            radius: 0.5,
            strength: 0.0,
            target: None,
        },
    )
    .unwrap();
    assert_eq!(rep.changed_cells, 0);
    assert_eq!(bits(&zero), before_bits);
    assert!(BrushTool::parse("erode").is_ok());
    assert!(BrushTool::parse("simulate").is_ok());
    assert!(BrushTool::parse("melt").is_err());
}
