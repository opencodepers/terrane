use terrane_core::generator::{FbmParams, Generator};
use terrane_core::{
    erode_hydraulic, erode_thermal, generate, strata_hardness, ErosionParams, Heightfield, Meta,
    ThermalParams,
};

fn meta() -> Meta {
    Meta {
        name: "ero".into(),
        world_size_m: 1000.0,
        height_scale_m: 400.0,
        sea_level_m: 0.0,
        seed: 21,
    }
}

fn with_threads<T: Send>(n: usize, f: impl FnOnce() -> T + Send) -> T {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(n)
        .build()
        .unwrap();
    pool.install(f)
}

fn terrain(w: usize, h: usize) -> Heightfield {
    let gen = Generator::Fbm(FbmParams {
        seed: 7,
        frequency: 3.0,
        octaves: 7,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    });
    generate(&gen, &[], w, h, meta()).unwrap()
}

fn small_params() -> ErosionParams {
    ErosionParams {
        droplets: 4000,
        brush_radius: 1.5,
        max_steps: 40,
        wave_size: 64,
        seed: 3,
        ..ErosionParams::default()
    }
}

#[test]
fn hydraulic_erosion_creates_all_maps() {
    let mut hf = terrain(64, 64);
    let before = hf.data.clone();
    let report = erode_hydraulic(&mut hf, &small_params()).unwrap();
    assert_eq!(report.droplets, 4000);
    assert!(report.waves >= 62);
    assert!(report.eroded_cells > 0);
    assert!(report.deposited_cells > 0);
    assert!(report.max_erosion > 0.0);
    assert!(report.max_deposition > 0.0);
    assert_ne!(hf.data, before);
    assert_eq!(hf.maps.erosion.len(), 64 * 64);
    assert_eq!(hf.maps.deposition.len(), 64 * 64);
    assert_eq!(hf.maps.flow.len(), 64 * 64);
    assert_eq!(hf.maps.wetness.len(), 64 * 64);
    hf.validate().unwrap();
}

#[test]
fn hydraulic_erosion_is_deterministic_across_thread_counts() {
    let params = small_params();
    let a = with_threads(1, || {
        let mut hf = terrain(64, 64);
        erode_hydraulic(&mut hf, &params).unwrap();
        hf
    });
    let b = with_threads(4, || {
        let mut hf = terrain(64, 64);
        erode_hydraulic(&mut hf, &params).unwrap();
        hf
    });
    assert_eq!(a.data, b.data);
    assert_eq!(a.maps, b.maps);
}

#[test]
fn hydraulic_erosion_same_seed_same_result_and_new_seed_differs() {
    let mut a = terrain(64, 64);
    let mut b = terrain(64, 64);
    let mut c = terrain(64, 64);
    erode_hydraulic(&mut a, &small_params()).unwrap();
    erode_hydraulic(&mut b, &small_params()).unwrap();
    let mut other = small_params();
    other.seed = 444;
    erode_hydraulic(&mut c, &other).unwrap();
    assert_eq!(a.data, b.data);
    assert_eq!(a.maps, b.maps);
    assert_ne!(a.data, c.data);
}

#[test]
fn hydraulic_maps_are_non_negative_and_wetness_normalized() {
    let mut hf = terrain(64, 64);
    erode_hydraulic(&mut hf, &small_params()).unwrap();
    assert!(hf.data.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(hf.maps.erosion.iter().all(|&v| v >= 0.0));
    assert!(hf.maps.deposition.iter().all(|&v| v >= 0.0));
    assert!(hf.maps.flow.iter().all(|&v| v >= 0.0));
    assert!(hf.maps.flow.iter().any(|&v| v > 0.0));
    assert!(hf.maps.wetness.iter().all(|&v| (0.0..=1.0).contains(&v)));
    assert!(hf.maps.wetness.iter().any(|&v| v > 0.0));
}

#[test]
fn hydraulic_erosion_on_flat_field_does_not_panic() {
    let mut hf = Heightfield::new(32, 32, 0.5, meta()).unwrap();
    let mut params = small_params();
    params.droplets = 500;
    let report = erode_hydraulic(&mut hf, &params).unwrap();
    assert_eq!(report.droplets, 500);
    assert!(hf.data.iter().all(|v| v.is_finite()));
}

#[test]
fn erosion_params_validation_messages() {
    let base = ErosionParams::default();
    let mut p = base.clone();
    p.droplets = 0;
    assert!(p.validate().is_err());
    let mut p = base.clone();
    p.inertia = 1.5;
    assert!(p.validate().unwrap_err().to_string().contains("inertia"));
    let mut p = base.clone();
    p.capacity = 0.0;
    assert!(p.validate().unwrap_err().to_string().contains("capacity"));
    let mut p = base.clone();
    p.evaporation = 1.5;
    assert!(p
        .validate()
        .unwrap_err()
        .to_string()
        .contains("evaporation"));
    let mut p = base.clone();
    p.brush_radius = 0.1;
    assert!(p
        .validate()
        .unwrap_err()
        .to_string()
        .contains("brush_radius"));
    let mut p = base.clone();
    p.seed = 0;
    assert!(p.validate().is_ok());
}

#[test]
fn thermal_erosion_on_flat_field_does_nothing() {
    let mut hf = Heightfield::new(32, 32, 0.5, meta()).unwrap();
    let before = hf.data.clone();
    let report = erode_thermal(&mut hf, &ThermalParams::default(), None).unwrap();
    assert_eq!(report.moved_cells, 0);
    assert_eq!(hf.data, before);
}

#[test]
fn thermal_erosion_relaxes_a_peak() {
    let mut hf = Heightfield::new(32, 32, 0.0, meta()).unwrap();
    let c = hf.idx(16, 16);
    hf.data[c] = 1.0;
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let idx = hf.idx((16 + dx) as usize, (16 + dy) as usize);
        hf.data[idx] = 0.4;
    }
    let before_sum: f32 = hf.data.iter().sum();
    let before_max = hf.min_max().1;
    let report = erode_thermal(
        &mut hf,
        &ThermalParams {
            talus_angle_deg: 20.0,
            iterations: 30,
            rate: 0.5,
        },
        None,
    )
    .unwrap();
    assert!(report.moved_cells > 0);
    assert!(report.max_change > 0.0);
    assert!(hf.min_max().1 < before_max);
    let after_sum: f32 = hf.data.iter().sum();
    assert!((before_sum - after_sum).abs() < 1e-4);
}

#[test]
fn thermal_hardness_changes_the_result() {
    let mut soft = Heightfield::new(24, 24, 0.0, meta()).unwrap();
    let mut hard = soft.clone();
    for hf in [&mut soft, &mut hard] {
        for y in 6..18 {
            for x in 6..18 {
                let i = hf.idx(x, y);
                hf.data[i] = 0.8;
            }
        }
    }
    let params = ThermalParams {
        talus_angle_deg: 30.0,
        iterations: 10,
        rate: 0.5,
    };
    let hardness_soft = vec![0.0; 24 * 24];
    let hardness_hard = vec![1.0; 24 * 24];
    erode_thermal(&mut soft, &params, Some(&hardness_soft)).unwrap();
    erode_thermal(&mut hard, &params, Some(&hardness_hard)).unwrap();
    let peak_soft = soft.get(10, 10);
    let peak_hard = hard.get(10, 10);
    assert!(
        peak_hard > peak_soft,
        "hard rock should relax less: {peak_hard} vs {peak_soft}"
    );
}

#[test]
fn thermal_erosion_is_deterministic_across_thread_counts() {
    let mut base = terrain(64, 64);
    let hardness = strata_hardness(&base, 6, 9).unwrap();
    let params = ThermalParams {
        talus_angle_deg: 30.0,
        iterations: 12,
        rate: 0.5,
    };
    let a = with_threads(1, || {
        let mut hf = base.clone();
        erode_thermal(&mut hf, &params, Some(&hardness)).unwrap();
        hf
    });
    let b = with_threads(4, || {
        let mut hf = base.clone();
        erode_thermal(&mut hf, &params, Some(&hardness)).unwrap();
        hf
    });
    assert_eq!(a.data, b.data);
    base.data.clear();
}

#[test]
fn thermal_rejects_wrong_hardness_size() {
    let mut hf = terrain(32, 32);
    let err = erode_thermal(&mut hf, &ThermalParams::default(), Some(&[0.5; 5])).unwrap_err();
    assert!(err.to_string().contains("hardness map"));
}

#[test]
fn thermal_params_validation() {
    let p = ThermalParams {
        talus_angle_deg: 90.0,
        ..Default::default()
    };
    assert!(p.validate().is_err());
    let p = ThermalParams {
        rate: 2.0,
        ..Default::default()
    };
    assert!(p.validate().is_err());
    let p = ThermalParams {
        iterations: 100_000,
        ..Default::default()
    };
    assert!(p.validate().is_err());
}

#[test]
fn strata_hardness_is_normalized_and_deterministic() {
    let hf = terrain(48, 48);
    let a = strata_hardness(&hf, 8, 123).unwrap();
    let b = strata_hardness(&hf, 8, 123).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 48 * 48);
    assert!(a.iter().all(|&v| (0.0..=1.0).contains(&v)));
    let (min, max) = a
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    assert!(max - min > 0.1);
    assert!(strata_hardness(&hf, 0, 1).is_err());
}
