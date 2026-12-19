//! 文件读写往返测试。用临时目录，不碰用户文件。

use lineto_doc::{ArrowEndpoint, Document, Element, ElementKind, ShapeKind, Style};
use lineto_geom::Rect;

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
        z: 2,
    });

    lineto_io::save(&path, &doc).expect("保存");

    // 临时文件不能在成功后被留下。
    assert!(
        !path.with_extension("lto.tmp").exists(),
        "保存成功后不应残留临时文件"
    );

    let back = lineto_io::open(&path).expect("打开");
    let original: Vec<_> = doc.elements().iter().cloned().collect();
    let loaded: Vec<_> = back.elements().iter().cloned().collect();
    assert_eq!(original, loaded, "保存再打开应得到同一文档");

    std::fs::remove_file(&path).ok();
    std::fs::remove_dir(&dir).ok();
}

#[test]
fn opening_a_missing_file_reports_an_error() {
    let path = std::env::temp_dir().join("lineto-does-not-exist-xyz.lto");
    let result = lineto_io::open(&path);
    assert!(result.is_err(), "打开不存在的文件应返回错误而不是 panic");
}
