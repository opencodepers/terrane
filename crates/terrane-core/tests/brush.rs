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
