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
fn opening_a_missing_file_reports_an_error() {
    let path = std::env::temp_dir().join("lineto-does-not-exist-xyz.lto");
    let result = lineto_io::open(&path);
    assert!(result.is_err(), "打开不存在的文件应返回错误而不是 panic");
}
