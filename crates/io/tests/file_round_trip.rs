//! 文件读写往返测试。用临时目录，不碰用户文件。

use lineto_doc::{ArrowEndpoint, Document, Element, ElementKind, ShapeKind, Style};
use lineto_geom::Rect;

#[test]
fn canvas_group_version_ten_round_trip_and_invalid_members()
-> Result<(), Box<dyn std::error::Error>> {
    let mut doc = lineto_io::json::from_str(include_str!("fixtures/v1.lto"))?;
    let original = lineto_io::json::to_string(&doc)?;
    let ids: Vec<_> = doc.elements().iter().map(|e| e.id).take(2).collect();
    let members = doc.elements_mut().group(&ids)?;
    let path = std::env::temp_dir().join(format!("lineto-group-{}.lto", std::process::id()));
    lineto_io::save(&path, &doc)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(text.contains("\"version\": 10"));
    let mut opened = lineto_io::open(&path)?;
    assert_eq!(opened.elements().group_of(ids[0]), Some(members.as_slice()));
    assert!(matches!(
        lineto_io::save_legacy(&path, &opened),
        Err(lineto_io::json::Error::UnsupportedDocumentStructure)
    ));
    assert_eq!(std::fs::read_to_string(&path)?, text);
    opened.elements_mut().ungroup(&ids)?;
    assert_eq!(lineto_io::json::to_string(&opened)?, original);
    std::fs::remove_file(path)?;

    let group = format!("[[{},{}]]", members[0].0, members[1].0);
    for invalid in [
        format!("[[{},{}]]", ids[0].0, ids[0].0),
        format!("[[{}]]", ids[0].0),
        format!("[[{},{}]]", ids[0].0, u64::MAX),
        format!("[{0},{0}]", &group[1..group.len() - 1]),
    ] {
        assert!(lineto_io::json::from_str(&text.replace(&group, &invalid)).is_err());
    }
    assert!(lineto_io::json::from_str(&text.replace("\"version\": 10", "\"version\": 9")).is_err());
    Ok(())
}

#[test]
fn group_and_outline_survive_portable_document_and_canvas_block()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{DocumentSettings, ElementId, ParentRelation};
    use lineto_geom::Point;
    let mut doc = lineto_io::json::from_str(include_str!("fixtures/v1.lto"))?;
    let ids = [ElementId(1), ElementId(2)];
    let outline = vec![Point::new(0., 0.), Point::new(1., 0.), Point::new(0.5, 1.)];
    doc.elements_mut()
        .restore_outline(ids[0], outline.clone())?;
    doc.elements_mut().group(&ids)?;
    doc.elements_mut().set_container(ids[1], Some(ids[0]))?;
    let check = |doc: &Document| {
        let elements = doc.elements();
        assert_eq!(elements.group_of(ids[0]), Some(ids.as_slice()));
        assert_eq!(elements.outline_vertices(ids[0]), Some(outline.as_slice()));
        assert_eq!(
            elements.parent_of(ids[1]),
            Some(ParentRelation::Container(ids[0]))
        );
    };
    let dir = std::env::temp_dir().join(format!("lineto-merged-codecs-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let library = lineto_io::blocks::BlockLibrary::new(dir.join("blocks"));
    library.save("混合画布块", &doc)?;
    check(&library.open("混合画布块")?);

    let layer = doc.elements_mut().create_layer("前景".into())?;
    doc.elements_mut().move_to_layer(&ids[..1], layer)?;
    let settings = DocumentSettings {
        background: Some([10, 20, 40, 0]),
        ..Default::default()
    };
    doc.set_settings(settings)
        .map_err(|_| "portable settings")?;
    let path = dir.join("portable.lto");
    lineto_io::save(&path, &doc)?;
    let bytes = std::fs::read(&path)?;
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let opened = lineto_io::open(&path)?;
    check(&opened);
    assert_eq!(opened.settings(), settings);
    assert_eq!(opened.elements().element_layer(ids[0]), layer);
    assert_eq!(opened.elements().element_layer(ids[1]), layer);
    assert_eq!(lineto_io::encode_document(&opened)?, bytes);
    check(&lineto_io::decode_document(&bytes)?);
    assert!(lineto_io::save_legacy(&path, &opened).is_err());
    assert_eq!(std::fs::read(&path)?, bytes);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn legacy_save_refuses_document_settings_without_replacing_existing_file()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::DocumentSettings;
    let path =
        std::env::temp_dir().join(format!("lineto-settings-guard-{}.lto", std::process::id()));
    let mut doc = Document::new();
    lineto_io::save_legacy(&path, &doc)?;
    let prior = std::fs::read(&path)?;
    let settings = DocumentSettings {
        background: Some([0, 0, 0, 0]),
        ..DocumentSettings::default()
    };
    assert!(doc.set_settings(settings).is_ok());
    assert!(matches!(
        lineto_io::save_legacy(&path, &doc),
        Err(lineto_io::json::Error::UnsupportedDocumentSettings)
    ));
    assert_eq!(std::fs::read(&path)?, prior);
    assert_eq!(
        lineto_io::open(&path)?.settings(),
        DocumentSettings::default()
    );
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn legacy_save_rejects_layer_and_container_state_without_overwriting_file()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::LayerId;
    let path =
        std::env::temp_dir().join(format!("lineto-structure-guard-{}.lto", std::process::id()));
    let mut doc = lineto_io::json::from_str(include_str!("fixtures/v1.lto"))?;
    assert_eq!(doc.elements().layers().len(), 1);
    assert!(
        doc.elements()
            .iter()
            .all(|e| doc.elements().element_layer(e.id) == LayerId::DEFAULT)
    );
    lineto_io::save_legacy(&path, &doc)?;
    let prior = std::fs::read(&path)?;
    let layer = doc.elements_mut().create_layer("无法用 v1 表达".into())?;
    assert!(matches!(
        lineto_io::save_legacy(&path, &doc),
        Err(lineto_io::json::Error::UnsupportedDocumentStructure)
    ));
    assert_eq!(std::fs::read(&path)?, prior);
    doc.elements_mut().remove_layer(layer)?;
    assert_eq!(lineto_io::json::to_string(&doc)?.as_bytes(), prior);
    let ids: Vec<_> = doc.elements().iter().map(|e| e.id).collect();
    let parent = doc
        .elements()
        .iter()
        .find(|e| e.is_shape())
        .ok_or("fixture has no shape")?
        .id;
    let child = ids
        .into_iter()
        .find(|id| *id != parent)
        .ok_or("fixture has one element")?;
    doc.elements_mut().set_container(child, Some(parent))?;
    assert!(matches!(
        lineto_io::save_legacy(&path, &doc),
        Err(lineto_io::json::Error::UnsupportedDocumentStructure)
    ));
    assert_eq!(std::fs::read(&path)?, prior);
    assert!(
        lineto_io::open(&path)?
            .elements()
            .container_links()
            .next()
            .is_none()
    );
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn save_then_open_restores_the_same_document() {
    let dir = std::env::temp_dir().join(format!("lineto-io-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let path = dir.join("round-trip.lto");

    let mut doc = Document::new();
    let shape = doc.alloc_id();
    doc.add(Element {
        id: shape,
        name: String::new(),
        kind: ElementKind::Shape {
            kind: ShapeKind::Terminator,
            bounds: Rect::new(10.0, 20.0, 170.0, 100.0),
            text: "开始".into(),
            text_runs: Vec::new(),
        },
        style: Style::default(),
        locked: false,
        z: 0,
    });
    let other = doc.alloc_id();
    doc.add(Element {
        id: other,
        name: String::new(),
        kind: ElementKind::Shape {
            kind: ShapeKind::Diamond,
            bounds: Rect::new(240.0, 20.0, 380.0, 140.0),
            text: "判断".into(),
            text_runs: Vec::new(),
        },
        style: Style::default(),
        locked: false,
        z: 1,
    });
    let arrow = doc.alloc_id();
    doc.add(Element {
        id: arrow,
        name: String::new(),
        kind: ElementKind::Arrow {
            start: ArrowEndpoint::Bound(shape),
            end: ArrowEndpoint::Bound(other),
            label: String::new(),
        },
        style: Style::default(),
        locked: false,
        z: 2,
    });

    // 旁边已有的文件不属于本次保存，内容和路径均须保留。
    let neighbor = path.with_extension("lto.tmp");
    std::fs::write(&neighbor, b"keep this file").expect("创建同名旁文件");
    lineto_io::save(&path, &doc).expect("保存");
    assert_eq!(std::fs::read(&neighbor).unwrap(), b"keep this file");

    let text = std::fs::read_to_string(&path).expect("读取兼容旧格式");
    assert!(text.contains("\"version\": 1"));
    let back = lineto_io::open(&path).expect("打开");
    let original: Vec<_> = doc.elements().iter().cloned().collect();
    let loaded: Vec<_> = back.elements().iter().cloned().collect();
    assert_eq!(original, loaded, "保存再打开应得到同一文档");
    let directory_target = dir.join("blocked.lto");
    std::fs::create_dir(&directory_target).expect("创建不能被文件替换的目录");
    assert!(lineto_io::save(&directory_target, &doc).is_err());
    assert!(directory_target.is_dir());
    assert_eq!(std::fs::read(&neighbor).unwrap(), b"keep this file");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        3,
        "只应留下两个文件和阻挡目录"
    );
    std::fs::remove_dir(directory_target).expect("移除空目录");

    let position = lineto_geom::Point::new(310.0, 20.0);
    let fixed = doc
        .elements()
        .fixed_endpoint_at(other, position)
        .expect("顶部锚定");
    let ElementKind::Arrow { end, .. } = &mut doc.elements_mut().get_mut(arrow).unwrap().kind
    else {
        panic!("预期箭头")
    };
    *end = fixed;
    assert!(
        doc.elements()
            .valid_arrow(ArrowEndpoint::Bound(shape), fixed)
    );
    lineto_io::save(&path, &doc).expect("保存固定位置");
    let text = std::fs::read_to_string(&path).expect("读取新版文件");
    assert!(text.contains("\"version\": 2"));
    let reopened = lineto_io::open(&path).expect("打开固定位置");
    assert_eq!(reopened.elements().get(arrow), doc.elements().get(arrow));
    assert_eq!(
        reopened
            .elements()
            .arrow_points(ArrowEndpoint::Bound(shape), fixed)
            .unwrap()
            .1,
        position
    );
    assert!(lineto_io::json::from_str(&text.replace("\"version\": 2", "\"version\": 1")).is_err());
    assert!(
        lineto_io::json::from_str(&text.replace(
            "\"direction\":{\"x\":0,\"y\":-1}",
            "\"direction\":{\"x\":0,\"y\":0}"
        ))
        .is_err()
    );
    assert!(lineto_io::json::from_str(&text.replace("\"bound\":1", "\"bound\":999")).is_err());

    std::fs::remove_file(&path).ok();
    std::fs::remove_file(&neighbor).ok();
    std::fs::remove_dir(&dir).ok();
}

#[test]
fn frozen_v1_to_v8_fixtures_preserve_semantics() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{BrushKind, ElementId, FontFamily};
    use lineto_geom::Point;
    use std::sync::Arc;

    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for version in 1..=8 {
        let path = fixtures.join(format!("v{version}.lto"));
        let doc = lineto_io::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let store = doc.elements();
        let first = store.get(ElementId(1)).ok_or("missing fixture element 1")?;
        let expected_ids: &[u64] = if matches!(version, 1 | 2 | 6 | 7) {
            &[1, 2]
        } else {
            &[1]
        };
        assert_eq!(
            store.iter().map(|item| item.id.0).collect::<Vec<_>>(),
            expected_ids
        );
        match version {
            1 | 2 => {
                assert!(matches!(&first.kind, ElementKind::Shape { text, .. } if text == "旧图"));
                assert!(!first.locked);
                let arrow = store.get(ElementId(2)).ok_or("missing fixture arrow")?;
                let expected_start = if version == 1 {
                    ArrowEndpoint::Bound(first.id)
                } else {
                    ArrowEndpoint::Fixed {
                        target: first.id,
                        direction: Point::new(1.0, 0.0),
                    }
                };
                assert!(matches!(arrow.kind, ElementKind::Arrow { start, end, .. }
                    if start == expected_start && end == ArrowEndpoint::Free(Point::new(140.0, 32.0))));
            }
            3 => assert_eq!(
                first.style.font_family,
                FontFamily::Installed("Fixture Sans".into())
            ),
            4 | 5 => {
                assert!(matches!(&first.kind, ElementKind::Stroke { points }
                    if points == &[Point::ORIGIN, Point::new(15.0, 7.0), Point::new(30.0, 0.0)]));
                assert_eq!(first.locked, version == 4);
                if version == 5 {
                    assert_eq!(first.style.brush.kind, BrushKind::Highlighter);
                    assert_eq!(first.style.brush.smoothing, 80);
                    assert_eq!(first.style.brush.pressure, 0);
                    assert_eq!(first.style.stroke, [12, 34, 56, 127]);
                }
            }
            6 => {
                let second = store.get(ElementId(2)).ok_or("missing fixture image")?;
                let (ElementKind::Image { data: a, .. }, ElementKind::Image { data: b, .. }) =
                    (&first.kind, &second.kind)
                else {
                    return Err("expected two images".into());
                };
                assert_eq!(a.size(), [1, 1]);
                assert_eq!(a.rgba(), [23, 42, 99, 128]);
                assert!(Arc::ptr_eq(a, b), "equal image resource must be shared");
            }
            7 => {
                let member = store
                    .get(ElementId(2))
                    .ok_or("missing fixture frame member")?;
                assert_eq!(
                    store.frame_of(member.id),
                    Some((first.id, Rect::new(0.0, 0.0, 56.0, 96.0)))
                );
                assert_eq!(
                    store.visible_bounds(member),
                    Some(Rect::new(0.0, 0.0, 56.0, 64.0))
                );
            }
            8 => assert!(
                matches!(&first.kind, ElementKind::Webpage { source: lineto_doc::WebpageSource::Url { url, direct: false }, bounds }
                if url == "https://example.invalid/diagram" && *bounds == Rect::new(0.0, 0.0, 240.0, 160.0))
            ),
            _ => unreachable!(),
        }
        let encoded = lineto_io::json::to_string(&doc)?;
        assert!(
            encoded.starts_with(&format!("{{\n  \"version\": {version},")),
            "v{version} version selection changed"
        );
        let reopened = lineto_io::json::from_str(&encoded)?;
        assert!(
            store.iter().eq(reopened.elements().iter()),
            "v{version} round trip changed content or order"
        );
    }
    Ok(())
}

#[test]
fn v9_webpage_sources_round_trip_without_fetching_them() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::WebpageSource;
    let json = r#"{"version":9,"elements":[
        {"id":7,"kind":{"webpage":{"bounds":{"min_x":0,"min_y":0,"max_x":240,"max_y":160},"url":"https://example.invalid/v9","direct":true}}},
        {"id":9,"kind":{"webpage":{"bounds":{"min_x":250,"min_y":0,"max_x":490,"max_y":160},"html":"<p>静态网页</p>"}}}
    ]}"#;
    let path = std::env::temp_dir().join(format!("lineto-v9-{}.lto", std::process::id()));
    std::fs::write(&path, json)?;
    let doc = lineto_io::open(&path)?;
    let elements: Vec<_> = doc.elements().iter().collect();
    assert_eq!(elements.iter().map(|e| e.id.0).collect::<Vec<_>>(), [7, 9]);
    assert!(
        matches!(&elements[0].kind, ElementKind::Webpage { source: WebpageSource::Url { url, direct: true }, .. } if url == "https://example.invalid/v9")
    );
    assert!(
        matches!(&elements[1].kind, ElementKind::Webpage { source: WebpageSource::Html(html), .. } if html.as_ref() == "<p>静态网页</p>")
    );
    let saved = path.with_extension("copy.lto");
    lineto_io::save(&saved, &doc)?;
    assert!(std::fs::read_to_string(&saved)?.starts_with("{\n  \"version\": 9,"));
    assert!(
        doc.elements()
            .iter()
            .eq(lineto_io::open(&saved)?.elements().iter())
    );
    assert_eq!(std::fs::read_to_string(&path)?, json);
    std::fs::remove_file(saved)?;
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn opening_a_missing_file_reports_an_error() {
    let path = std::env::temp_dir().join("lineto-does-not-exist-xyz.lto");
    let result = lineto_io::open(&path);
    assert!(result.is_err(), "打开不存在的文件应返回错误而不是 panic");
}

#[test]
fn settings_round_trip_protects_invalid_and_externally_changed_files()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_io::settings::{BrushPanelPosition, Preferences, SettingsFile};
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("settings-io-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("settings.toml");
    let backup = path.with_extension("toml.invalid.bak");
    let lock = path.with_extension("lock");
    let mut store = SettingsFile::open(path.clone());
    assert_eq!(store.load()?, Preferences::default());
    assert!(store.reload().is_err_and(|err| err.contains("不存在")));
    let partial = "[canvas]\ngrid_spacing = 24\nsnap_radius = 0\n[text]\nfont = \"Noto Sans SC\"";
    let parsed = Preferences::parse(partial)?;
    assert_eq!(parsed.shortcuts, Preferences::default().shortcuts);
    assert_eq!(parsed.canvas.grid_spacing, 24.0);
    assert_eq!(parsed.canvas.snap_radius, 0.0);
    assert_eq!(parsed.canvas.brush_panel_position, BrushPanelPosition::Left);
    assert_eq!(parsed.arrows, Preferences::default().arrows);
    let mut parsed = parsed;
    parsed.canvas.brush_panel_position = BrushPanelPosition::Right;
    parsed.tool_keys.arrow = '3';
    parsed.tool_keys.pen = Some('G');
    parsed.tool_keys.eraser = Some('8');
    parsed.shortcuts.colors.clear();
    parsed.shortcuts.stroke_widths.clear();
    parsed.shortcuts.font_sizes.clear();
    store.save(&parsed, false)?;
    assert_eq!(SettingsFile::open(path.clone()).load()?, parsed);
    let legacy = Preferences::parse("[tool_keys]\narrow = \"P\"\ntext = \"E\"")?;
    assert_eq!((legacy.tool_keys.arrow, legacy.tool_keys.text), ('P', 'E'));
    assert_eq!(legacy.tool_keys.pen, None);
    assert_eq!(legacy.tool_keys.eraser, None);
    let distinct: std::collections::HashSet<_> = legacy.tool_keys.keys().into_iter().collect();
    assert_eq!(distinct.len(), 8);

    let broken = "[canvas]\ngrid_spacing = nan";
    std::fs::write(&path, broken)?;
    assert!(store.save(&parsed, false).is_err());
    assert!(store.load().is_err_and(|err| err.contains("grid_spacing")));
    assert!(store.save(&parsed, false).is_err());
    assert_eq!(std::fs::read_to_string(&path)?, broken);
    store.save(&Preferences::default(), true)?;
    assert_eq!(std::fs::read_to_string(backup.clone())?, broken);
    assert_eq!(
        SettingsFile::open(path.clone()).load()?,
        Preferences::default()
    );
    let other_broken = "[canvas]\nsnap_radius = -1";
    let second_backup = path.with_extension("toml.invalid.1.bak");
    std::fs::write(&path, other_broken)?;
    assert!(store.load().is_err());
    store.save(&Preferences::default(), true)?;
    assert_eq!(std::fs::read_to_string(&backup)?, broken);
    assert_eq!(std::fs::read_to_string(&second_backup)?, other_broken);

    std::fs::remove_file(path)?;
    std::fs::create_dir(store.path())?;
    assert!(
        store
            .reload()
            .is_err_and(|err| err.contains("不是普通文件"))
    );
    std::fs::remove_dir(store.path())?;
    std::fs::remove_file(backup)?;
    std::fs::remove_file(second_backup)?;
    std::fs::remove_file(lock)?;
    std::fs::remove_dir(folder)?;
    Ok(())
}

#[test]
fn settings_reject_invalid_types_ranges_and_shape_sizes() {
    use lineto_io::settings::{MAX_SHORTCUTS, Preferences};
    let too_many = vec!["14"; MAX_SHORTCUTS + 1].join(", ");
    let error = Preferences::parse(&format!("[shortcuts]\nfont_sizes = [{too_many}]"))
        .expect_err("超过数量上限的快捷预设");
    assert!(error.contains("shortcuts.font_sizes"));
    for (source, field) in [
        ("version = 2", "版本"),
        (
            "system_fonts = [\"a\", \"b\", \"c\", \"d\", \"e\", \"f\"]",
            "system_fonts",
        ),
        ("[canvas]\nwheel_zoom_speed = inf", "wheel_zoom_speed"),
        ("[canvas]\npaste_offset = -1", "paste_offset"),
        ("[shapes.sizes]\ncircle = [100, 120]", "circle"),
        ("[shapes]\nfill = [256, 0, 0, 0]", "fill"),
        ("[arrows]\nline = \"unsupported\"", "line"),
        ("[shortcuts]\nfont_sizes = [100]", "shortcuts.font_sizes"),
        ("[tool_keys]\narrow = \"!\"", "英文字母"),
        ("[tool_keys]\narrow = \"T\"", "分给多个工具"),
        (
            "[shortcuts]\nstroke_widths = [0]",
            "shortcuts.stroke_widths",
        ),
    ] {
        assert!(
            Preferences::parse(source).is_err_and(|reason| reason.contains(field)),
            "{source}"
        );
    }
}

#[test]
fn portable_container_keeps_binary_images_settings_and_stable_relations()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{
        DocumentGrid, DocumentLayer, DocumentSettings, ElementId, LayerId, ParentRelation,
    };
    use lineto_geom::Point;
    use std::{fs, sync::Arc};

    let dir = std::env::temp_dir().join(format!("lineto-portable-{}", std::process::id()));
    let moved = dir.join("moved");
    fs::create_dir_all(&moved)?;
    let original = dir.join("scene.lto");
    let copy = moved.join("standalone.lto");
    let mut doc = lineto_io::json::from_str(include_str!("fixtures/v6.lto"))?;
    let a = ElementId(1);
    let b = ElementId(2);
    let layer = LayerId((1 << 53) + 7);
    let settings = DocumentSettings {
        page: Some(Rect::new(-1.0, 2.0, 480.0, 320.0)),
        background: Some([10, 20, 30, 0]),
        grid: Some(DocumentGrid {
            origin: Point::new(3.0, -4.0),
            spacing: 17.5,
        }),
    };
    doc.set_settings(settings).map_err(|_| "fixture settings")?;
    let mut layers = doc.elements().layers().to_vec();
    layers.insert(
        0,
        DocumentLayer {
            id: layer,
            name: "隐藏图层".into(),
            visible: false,
            locked: true,
        },
    );
    doc.elements_mut().restore_persisted_structure(
        layers.clone(),
        &[(a, layer), (b, layer)],
        &[(b, a)],
    )?;
    lineto_io::save(&original, &doc)?;
    let bytes = fs::read(&original)?;
    assert_eq!(lineto_io::encode_document(&doc)?, bytes);
    let buffered = lineto_io::decode_document(&bytes)?;
    assert_eq!(buffered.settings(), settings);
    assert_eq!(buffered.elements().layers(), layers);
    assert_eq!(
        buffered.elements().parent_of(b),
        Some(ParentRelation::Container(a))
    );
    assert!(doc.elements().iter().eq(buffered.elements().iter()));
    assert!(bytes.starts_with(b"PK\x03\x04"));
    assert!(!bytes.windows(11).any(|p| p == b"data:image/"));
    let png_sig = b"\x89PNG\r\n\x1a\n";
    assert_eq!(
        bytes
            .windows(png_sig.len())
            .filter(|p| p == png_sig)
            .count(),
        1
    );
    lineto_io::save(&copy, &doc)?;
    assert_eq!(fs::read(&copy)?, bytes);
    fs::remove_file(copy)?;
    let copy = moved.join("standalone.lto");
    fs::rename(&original, &copy)?;
    let reopened = lineto_io::open(&copy)?;
    assert_eq!(reopened.settings(), settings);
    assert_eq!(reopened.elements().layers(), layers);
    assert_eq!(reopened.elements().element_layer(b), layer);
    assert_eq!(
        reopened.elements().parent_of(b),
        Some(ParentRelation::Container(a))
    );
    assert!(doc.elements().iter().eq(reopened.elements().iter()));
    let image = |id| match reopened.elements().get(id).map(|e| &e.kind) {
        Some(ElementKind::Image { data, .. }) => Ok(data),
        _ => Err("image missing"),
    };
    assert!(Arc::ptr_eq(image(a)?, image(b)?));
    // Corrupt only the resource payload; the manifest and entry table are still readable.
    let mut broken = bytes;
    let offset = broken
        .windows(png_sig.len())
        .position(|p| p == png_sig)
        .ok_or("PNG missing")?;
    broken[offset + 12] ^= 1;
    fs::write(&original, broken)?;
    assert!(lineto_io::open(&original).is_err());
    assert_eq!(lineto_io::open(&copy)?.settings(), settings);
    fs::remove_file(original)?;
    fs::remove_file(copy)?;
    fs::remove_dir(moved)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn fixed_seed_document_corpus_round_trips_or_refuses_truncated_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{DocumentLayer, DocumentSettings, ElementId, LayerId, ParentRelation};
    let mut seed = 170018_u32;
    for case in 0..32_u64 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let portable = case % 2 == 0;
        let fixture: &[u8] = if portable {
            include_bytes!("fixtures/v6.lto")
        } else {
            include_bytes!("fixtures/v2.lto")
        };
        let mut doc = lineto_io::decode_document(fixture)?;
        let a = ElementId(1);
        let b = ElementId(2);
        let layer = LayerId((1 << 53) + case + 1);
        if portable {
            let pixel = seed.to_be_bytes();
            doc.set_settings(DocumentSettings {
                background: Some(pixel),
                ..Default::default()
            })
            .map_err(|_| "valid generated background")?;
            let mut layers = doc.elements().layers().to_vec();
            layers.push(DocumentLayer {
                id: layer,
                name: format!("资源 {case}"),
                visible: seed & (1 << 8) != 0,
                locked: seed & (1 << 9) != 0,
            });
            doc.elements_mut().restore_persisted_structure(
                layers,
                &[(a, layer), (b, layer)],
                &[(b, a)],
            )?;
        } else {
            let shape = doc
                .elements_mut()
                .get_mut(a)
                .ok_or("legacy shape missing")?;
            let ElementKind::Shape { text, .. } = &mut shape.kind else {
                return Err("legacy fixture kind changed".into());
            };
            *text = format!("中文 {case} {seed}\n\"🧪\\");
        }
        let bytes = lineto_io::encode_document(&doc)?;
        assert!(bytes.len() < 4096);
        assert_eq!(bytes.starts_with(b"PK\x03\x04"), portable);
        let decoded = lineto_io::decode_document(&bytes)?;
        assert_eq!(decoded.settings(), doc.settings());
        assert_eq!(decoded.elements().layers(), doc.elements().layers());
        assert!(decoded.elements().iter().eq(doc.elements().iter()));
        if portable {
            assert_eq!(decoded.elements().element_layer(b), layer);
            assert_eq!(
                decoded.elements().parent_of(b),
                Some(ParentRelation::Container(a))
            );
        }
        assert_eq!(lineto_io::encode_document(&decoded)?, bytes);
        let prefix = 1 + (seed as usize % (bytes.len() - 3));
        assert!(
            lineto_io::decode_document(&bytes[..prefix]).is_err(),
            "case {case}"
        );
    }
    Ok(())
}

#[test]
fn guarded_save_preserves_last_good_bytes_and_refuses_external_changes()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_io::storage::{Error, load, observe, save_guarded};
    use std::fs;
    let dir = std::env::temp_dir().join(format!("lineto-guarded-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let formal = dir.join("formal.lto");
    let backup = dir.join("previous.lto");
    let legacy = include_bytes!("fixtures/v1.lto");
    fs::write(&formal, legacy)?;
    let (mut document, expected) = load(&formal)?;
    let mut settings = document.settings();
    settings.background = Some([1, 2, 3, 0]);
    document
        .set_settings(settings)
        .map_err(|_| "fixture settings")?;
    assert!(save_guarded(&formal, &document, &expected, &dir).is_err());
    assert_eq!(fs::read(&formal)?, legacy);
    let written = save_guarded(&formal, &document, &expected, &backup)?;
    assert_eq!(written, observe(&formal)?);
    assert_eq!(fs::read(&backup)?, legacy);
    assert_eq!(lineto_io::open(&formal)?.settings(), settings);
    fs::write(&formal, include_bytes!("fixtures/v2.lto"))?;
    assert!(matches!(
        save_guarded(&formal, &document, &written, &backup),
        Err(Error::Changed)
    ));
    assert_eq!(fs::read(&formal)?, include_bytes!("fixtures/v2.lto"));
    assert_eq!(fs::read(&backup)?, legacy);
    let missing = dir.join("new.lto");
    let absent = observe(&missing)?;
    fs::write(&missing, legacy)?;
    assert!(matches!(
        save_guarded(&missing, &document, &absent, &backup),
        Err(Error::Changed)
    ));
    assert_eq!(fs::read(&missing)?, legacy);
    assert_eq!(fs::read_dir(&dir)?.count(), 3);
    fs::remove_file(formal)?;
    fs::remove_file(backup)?;
    fs::remove_file(missing)?;
    fs::remove_dir(dir)?;
    Ok(())
}
