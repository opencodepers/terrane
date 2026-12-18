use terrane_core::presets::{
    self, erosion_preset, list, preset, EROSION_PRESET_NAMES, PRESET_NAMES,
};

#[test]
fn all_terrain_presets_build_and_validate() {
    assert_eq!(list().len(), 5);
    for name in PRESET_NAMES {
        let p = preset(name, None).unwrap();
        assert_eq!(p.name, name);
        assert!(!p.description.is_empty());
        p.pipeline.validate().unwrap();
        assert!(p.erosion.is_some());
        assert!(p.thermal.is_some());
        p.meta.validate().unwrap();
        assert!(p.meta.height_scale_m > 0.0);
    }
}

#[test]
fn preset_metadata_is_sea_ready_for_island() {
    let island = preset("island", None).unwrap();
    assert!(island.meta.sea_level_m > 0.0);
    assert!(island.meta.sea_level() > 0.15);
    let dunes = preset("dunes", None).unwrap();
    assert_eq!(dunes.meta.sea_level_m, 0.0);
}

#[test]
fn preset_seed_override_changes_generator_field() {
    let a = preset("alpine", Some(100)).unwrap();
    let b = preset("alpine", Some(101)).unwrap();
    let ha = a.pipeline.run(64, 64, a.meta.clone()).unwrap();
    let hb = b.pipeline.run(64, 64, b.meta.clone()).unwrap();
    assert_ne!(ha.data, hb.data);
    let a2 = preset("alpine", Some(100)).unwrap();
    let ha2 = a2.pipeline.run(64, 64, a2.meta.clone()).unwrap();
    assert_eq!(ha.data, ha2.data);
}

#[test]
fn erosion_presets_validate_for_every_name() {
    for name in EROSION_PRESET_NAMES {
        let e = erosion_preset(name, 3).unwrap();
        e.validate().unwrap();
        assert_eq!(e.seed, 3);
        assert!(e.droplets > 0);
    }
}

#[test]
fn unknown_preset_names_give_clear_errors() {
    let err = preset("volcano", None).unwrap_err();
    assert!(err.to_string().contains("unknown preset 'volcano'"));
    let err = erosion_preset("volcano", 1).unwrap_err();
    assert!(err.to_string().contains("unknown erosion preset"));
}

#[test]
fn presets_serialize_as_json() {
    for name in PRESET_NAMES {
        let p = preset(name, None).unwrap();
        let text = serde_json::to_string(&p.pipeline).unwrap();
        let back: terrane_core::Pipeline = serde_json::from_str(&text).unwrap();
        assert_eq!(p.pipeline, back);
    }
}

#[test]
fn island_preset_has_water_and_land() {
    let p = preset("island", None).unwrap();
    let hf = p.pipeline.run(96, 96, p.meta.clone()).unwrap();
    let sea = p.meta.sea_level();
    let under = hf.data.iter().filter(|&&v| v < sea).count();
    let over = hf.data.iter().filter(|&&v| v >= sea).count();
    assert!(under > 100, "island should have sea");
    assert!(over > 100, "island should have land");
}

#[test]
fn presets_list_helpers_are_consistent() {
    let names: Vec<&str> = list().iter().map(|p| p.name).collect();
    assert_eq!(names, PRESET_NAMES.to_vec());
    assert_eq!(presets::PRESET_NAMES.len(), 5);
}
