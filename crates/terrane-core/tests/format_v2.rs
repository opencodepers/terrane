use std::path::PathBuf;
use terrane_core::format::{
    self, load_project, migrate_file, parse_project, read_header, save_project, Project,
    FORMAT_VERSION, SCHEMA_VERSION,
};
use terrane_core::{Heightfield, MaskLayer, Meta, SplatMap};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn tiny_project() -> Project {
    let meta = Meta {
        name: "schema-v2".into(),
        world_size_m: 1024.0,
        height_scale_m: 300.0,
        sea_level_m: 2.0,
        seed: 17,
    };
    let n = 16 * 16;
    let data: Vec<f32> = (0..n)
        .map(|i| (i as f32 * 0.05).sin() * 0.25 + 0.5)
        .collect();
    let hf = Heightfield::from_data(16, 16, data, meta).unwrap();
    Project::new(hf)
}

/// Rewrite the JSON header of a saved `.terrane` file, keeping the payload and
/// recomputing the CRC32. `edit` receives the parsed header object.
fn rewrite_header(
    bytes: &[u8],
    edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) -> Vec<u8> {
    let header_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut value: serde_json::Value = serde_json::from_slice(&bytes[16..16 + header_len]).unwrap();
    edit(value.as_object_mut().unwrap());
    let new_header = serde_json::to_vec(&value).unwrap();
    let mut out = Vec::new();
    out.extend_from_slice(&bytes[..8]);
    out.extend_from_slice(&bytes[8..12]);
    out.extend_from_slice(&(new_header.len() as u32).to_le_bytes());
    out.extend_from_slice(&new_header);
    out.extend_from_slice(&bytes[16 + header_len..bytes.len() - 4]);
    let crc = crc32fast::hash(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    out
}

#[test]
fn saved_v1_to_v5_fixtures_load_and_migrate_to_schema_v2() {
    let dir = tempfile::tempdir().unwrap();
    for v in 1..=5u32 {
        let src = fixture(&format!("v{v}.terrane"));
        let bytes = std::fs::read(&src).unwrap();
        let (version, header) = read_header(&src).unwrap();
        assert_eq!(version, v, "fixture v{v}");
        assert!(header.get("schema_version").is_none());
        assert_eq!(header["format"], "terrane");
        let before = load_project(&src).unwrap();
        assert_eq!(before.heightfield.width, 16);
        assert_eq!(before.heightfield.height, 16);
        assert_eq!(before.graph.is_some(), v >= 2, "fixture v{v} graph");
        assert_eq!(
            before.masks.len(),
            if v >= 3 { 1 } else { 0 },
            "fixture v{v} masks"
        );
        if v >= 3 {
            assert_eq!(before.masks[0].name, "ridge");
        }
        // Raw parse and file load agree.
        assert_eq!(parse_project(&bytes).unwrap(), before);

        let out = dir.path().join(format!("migrated-v{v}.terrane"));
        let report = migrate_file(&src, Some(&out)).unwrap();
        assert_eq!(report.from_version, v);
        assert_eq!(report.from_schema, None);
        assert_eq!(report.to_version, FORMAT_VERSION);
        assert_eq!(report.to_schema, SCHEMA_VERSION);
        assert_eq!(report.to_version, FORMAT_VERSION);
        assert_eq!(report.to_schema, 2);
        assert!(report.migrated);
        let (new_version, new_header) = read_header(&out).unwrap();
        assert_eq!(new_version, FORMAT_VERSION);
        assert_eq!(new_header["schema_version"], 2);
        assert_eq!(load_project(&out).unwrap(), before);
    }
}

#[test]
fn in_place_migration_rewrites_old_file_and_second_run_is_noop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v1.terrane");
    std::fs::copy(fixture("v1.terrane"), &path).unwrap();
    let before = load_project(&path).unwrap();
    let first = migrate_file(&path, None).unwrap();
    assert!(first.migrated);
    assert_eq!(first.from_version, 1);
    assert_eq!(read_header(&path).unwrap().0, FORMAT_VERSION);
    assert_eq!(load_project(&path).unwrap(), before);
    let second = migrate_file(&path, None).unwrap();
    assert!(!second.migrated);
    assert_eq!(second.from_version, FORMAT_VERSION);
    assert_eq!(second.from_schema, Some(2));
    assert!(!dir.path().join("v1.terrane.migrating").exists());
}

#[test]
fn v2_header_advertises_schema_version_and_is_byte_deterministic() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.terrane");
    let b = dir.path().join("b.terrane");
    let project = tiny_project();
    save_project(&a, &project).unwrap();
    save_project(&b, &project).unwrap();
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    let (version, header) = read_header(&a).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert_eq!(header["schema_version"], 2);
}

#[test]
fn unknown_additive_v2_header_fields_are_ignored_and_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.terrane");
    save_project(&src, &tiny_project()).unwrap();
    let bytes = rewrite_header(&std::fs::read(&src).unwrap(), |h| {
        h.insert(
            "vendor_extension".into(),
            serde_json::json!({"note": "keep me"}),
        );
        h.insert("future_flag".into(), serde_json::json!(true));
    });
    let path = dir.path().join("extra.terrane");
    std::fs::write(&path, &bytes).unwrap();
    let project = load_project(&path).unwrap();
    assert_eq!(project.extra_header.len(), 2);
    assert_eq!(project.extra_header["vendor_extension"]["note"], "keep me");

    // Migration / re-save keeps additive fields this build does not know.
    let out = dir.path().join("extra-migrated.terrane");
    let report = migrate_file(&path, Some(&out)).unwrap();
    assert_eq!(report.preserved_extra_fields, 2);
    let (_, header) = read_header(&out).unwrap();
    assert_eq!(header["schema_version"], 2);
    assert_eq!(header["vendor_extension"]["note"], "keep me");
    assert_eq!(header["future_flag"], true);
    assert_eq!(load_project(&out).unwrap().extra_header.len(), 2);
}

#[test]
fn envelope_version_6_requires_schema_version_2() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.terrane");
    save_project(&src, &tiny_project()).unwrap();
    let bytes = std::fs::read(&src).unwrap();

    let missing = rewrite_header(&bytes, |h| {
        h.remove("schema_version");
    });
    let err = parse_project(&missing).unwrap_err().to_string();
    assert!(err.contains("missing schema_version"), "{err}");

    let wrong = rewrite_header(&bytes, |h| {
        h.insert("schema_version".into(), serde_json::json!(3));
    });
    let err = parse_project(&wrong).unwrap_err().to_string();
    assert!(
        err.contains("unsupported project schema version 3"),
        "{err}"
    );
    assert!(err.contains("reads schema version 2"), "{err}");

    let old_with_schema = rewrite_header(&bytes, |h| {
        h.insert("format".into(), serde_json::json!("terrane"));
    });
    // Same file is valid; changing only the envelope to version 5 with a
    // schema_version field present must be refused as inconsistent.
    let mut mixed = old_with_schema;
    mixed[8..12].copy_from_slice(&5u32.to_le_bytes());
    let end = mixed.len() - 4;
    let crc = crc32fast::hash(&mixed[..end]);
    mixed[end..].copy_from_slice(&crc.to_le_bytes());
    let err = parse_project(&mixed).unwrap_err().to_string();
    assert!(
        err.contains("schema_version 2 is not valid in envelope version 5"),
        "{err}"
    );
}

#[test]
fn strict_v2_validation_still_rejects_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.terrane");
    save_project(&src, &tiny_project()).unwrap();
    let bytes = std::fs::read(&src).unwrap();
    let bad_format = rewrite_header(&bytes, |h| {
        h.insert("format".into(), serde_json::json!("terrane-other"));
    });
    assert!(parse_project(&bad_format)
        .unwrap_err()
        .to_string()
        .contains("unexpected header format"));

    let bad_size = rewrite_header(&bytes, |h| {
        h.insert("width".into(), serde_json::json!(0));
    });
    assert!(parse_project(&bad_size)
        .unwrap_err()
        .to_string()
        .contains("invalid grid size"));

    let mut corrupt = bytes.clone();
    let n = corrupt.len();
    corrupt[n - 8] ^= 0xFF;
    assert!(parse_project(&corrupt)
        .unwrap_err()
        .to_string()
        .contains("checksum mismatch"));

    let (version, _) = read_header(&src).unwrap();
    assert_eq!(version, format::FORMAT_VERSION);
    assert!(format::SUPPORTED_VERSIONS.contains(&6));
}

#[test]
fn larger_v5_alpine_fixture_loads_and_migrates_with_graph_and_mask() {
    let src = fixture("v5-alpine.terrane");
    let (version, header) = read_header(&src).unwrap();
    assert_eq!(version, 5);
    assert!(header.get("schema_version").is_none());
    let project = load_project(&src).unwrap();
    assert_eq!(project.heightfield.width, 256);
    assert_eq!(project.heightfield.height, 256);
    assert_eq!(project.heightfield.meta.name, "v5 alpine");
    assert_eq!(project.masks.len(), 1);
    assert_eq!(project.masks[0].name, "ridge");
    let graph = project.graph.as_ref().expect("v5 fixture has a graph");
    assert_eq!(graph.nodes.len(), 6);
    assert_eq!(graph.connections.len(), 5);
    assert!(graph
        .nodes
        .iter()
        .any(|n| matches!(n.kind, terrane_core::NodeKind::Process { .. })));
    assert!(graph
        .nodes
        .iter()
        .any(|n| matches!(n.kind, terrane_core::NodeKind::Plugin { .. })));

    let dir = tempfile::tempdir().unwrap();
    let in_place = dir.path().join("v5-alpine.terrane");
    std::fs::copy(&src, &in_place).unwrap();
    let report = migrate_file(&in_place, None).unwrap();
    assert_eq!(report.from_version, 5);
    assert_eq!(report.from_schema, None);
    assert_eq!(report.to_version, FORMAT_VERSION);
    assert_eq!(report.to_schema, 2);
    assert!(report.migrated);
    assert_eq!(report.preserved_extra_fields, 0);
    let (new_version, new_header) = read_header(&in_place).unwrap();
    assert_eq!(new_version, FORMAT_VERSION);
    assert_eq!(new_header["schema_version"], 2);
    let after = load_project(&in_place).unwrap();
    assert_eq!(after, project);
    assert_eq!(after.heightfield.data, project.heightfield.data);
    assert_eq!(after.masks[0].data, project.masks[0].data);
}

#[test]
fn envelope_6_old_file_without_masks_migrates_and_masks_splat_round_trip_in_envelope_7() {
    let dir = tempfile::tempdir().unwrap();
    // 1. An old envelope-6 file with no masks or splat: open, save, reopen.
    let old_src = dir.path().join("old-v6.terrane");
    save_project(&old_src, &tiny_project()).unwrap();
    let mut old_bytes = std::fs::read(&old_src).unwrap();
    old_bytes[8..12].copy_from_slice(&6u32.to_le_bytes());
    let end = old_bytes.len() - 4;
    let crc = crc32fast::hash(&old_bytes[..end]);
    old_bytes[end..].copy_from_slice(&crc.to_le_bytes());
    let old_path = dir.path().join("envelope6.terrane");
    std::fs::write(&old_path, &old_bytes).unwrap();
    let (version, header) = read_header(&old_path).unwrap();
    assert_eq!(version, 6);
    assert!(header.get("masks").is_none());
    assert!(header.get("splat").is_none());
    let opened = load_project(&old_path).unwrap();
    assert!(opened.masks.is_empty());
    assert!(opened.splat.is_none());
    let resaved = dir.path().join("resaved.terrane");
    save_project(&resaved, &opened).unwrap();
    assert_eq!(read_header(&resaved).unwrap().0, 7);
    let reopened = load_project(&resaved).unwrap();
    assert_eq!(reopened.masks, opened.masks);
    assert_eq!(reopened.splat, opened.splat);
    assert_eq!(reopened.heightfield.data, opened.heightfield.data);

    // 2. Masks and splat weights written as envelope 7 keep their exact bytes.
    let mut project = tiny_project();
    let cells = project.heightfield.cells();
    project.masks = vec![
        MaskLayer::filled("ridge", 16, 16, 0.4),
        MaskLayer::filled("valley", 16, 16, 0.25),
    ];
    let mut splat = SplatMap::new(vec!["grass".into(), "rock".into(), "sand".into()], cells);
    splat
        .assign_from_mask("rock", Some(&project.masks[0].data), 1.0, false)
        .unwrap();
    splat
        .assign_from_mask("sand", Some(&project.masks[1].data), 0.5, false)
        .unwrap();
    project.splat = Some(splat);
    project.materials =
        terrane_core::default_material_layers(&project.splat.as_ref().unwrap().materials);
    let saved = dir.path().join("masks-splat.terrane");
    save_project(&saved, &project).unwrap();
    let (version, header) = read_header(&saved).unwrap();
    assert_eq!(version, 7);
    assert_eq!(header["schema_version"], 2);
    assert_eq!(header["masks"], serde_json::json!(["ridge", "valley"]));
    assert_eq!(
        header["splat"]["materials"],
        serde_json::json!(["grass", "rock", "sand"])
    );
    assert!(header["channels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c == "mask:ridge"));
    assert!(header["channels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c == "splat:sand"));
    let back = load_project(&saved).unwrap();
    assert_eq!(back.masks.len(), 2);
    for (a, b) in back.masks.iter().zip(project.masks.iter()) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.data, b.data);
    }
    let bs = back.splat.unwrap();
    let ps = project.splat.as_ref().unwrap();
    assert_eq!(bs.materials, ps.materials);
    for (a, b) in bs.weights.iter().zip(ps.weights.iter()) {
        assert_eq!(a, b, "splat weights must survive byte-for-byte");
    }
}
