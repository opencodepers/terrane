//! Incremental hydraulic erosion returns the same terrain and maps as one call.

use terrane_core::{erode_hydraulic, ErosionParams, Heightfield, HydraulicErosion, Meta};

fn sample_params(wave_size: u32) -> ErosionParams {
    ErosionParams {
        droplets: 1_500,
        seed: 11,
        wave_size,
        ..ErosionParams::default()
    }
}

#[test]
fn chunked_erosion_matches_one_call() {
    let mut base = Heightfield::new(64, 64, 0.5, Meta::default()).unwrap();
    for (i, v) in base.data.iter_mut().enumerate() {
        *v = ((i % 37) as f32 * 0.13).sin() * 0.5 + 0.5;
    }
    let params = sample_params(200);

    let mut once = base.clone();
    let report_once = erode_hydraulic(&mut once, &params).unwrap();

    let mut chunked = base.clone();
    let mut run = HydraulicErosion::new(&chunked, &params, None).unwrap();
    let mut progress = run.progress();
    assert_eq!(progress.droplets_done, 0);
    assert_eq!(progress.droplets_total, 1_500);
    assert_eq!(progress.waves_total, 8);
    assert!(!progress.finished);
    let mut seen = vec![progress.droplets_done];
    let mut waves = 0;
    while !progress.finished {
        progress = run.advance(&mut chunked, 1).unwrap();
        waves += 1;
        assert!(progress.droplets_done >= *seen.last().unwrap());
        assert!(progress.waves_done <= progress.waves_total);
        seen.push(progress.droplets_done);
    }
    assert_eq!(waves, 8);
    assert_eq!(progress.droplets_done, 1_500);
    assert_eq!(*seen.last().unwrap(), 1_500);
    let report_chunked = run.finish(&mut chunked).unwrap();

    assert_eq!(report_once, report_chunked);
    assert_eq!(once.data, chunked.data);
    assert_eq!(once.maps.erosion, chunked.maps.erosion);
    assert_eq!(once.maps.deposition, chunked.maps.deposition);
    assert_eq!(once.maps.flow, chunked.maps.flow);
    assert_eq!(once.maps.wetness, chunked.maps.wetness);
}

#[test]
fn finish_refuses_an_unfinished_run() {
    let mut hf = Heightfield::new(32, 32, 0.5, Meta::default()).unwrap();
    let params = sample_params(500);
    let mut run = HydraulicErosion::new(&hf, &params, None).unwrap();
    run.advance(&mut hf, 1).unwrap();
    assert!(run.finish(&mut hf).is_err());
}
