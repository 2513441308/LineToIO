use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lineto_doc::{Document, Element, ElementId, ElementKind, ShapeKind, Style};
use lineto_engine::{
    Command, CommandOutcome, HitTolerance, QueryIndex, Session, ShapeHitMode, elements_in_marquee,
    hit_test, snap_shape_at,
};
use lineto_geom::{Point, Rect};

const SIZES: [usize; 3] = [1_000, 10_000, 50_000];
const COLS: usize = 250;
const QUERY_COUNT: usize = 101;
const EDIT_COUNT: usize = 200;
const SAVE_COUNT: usize = 9;
const HIT_TOLERANCE: f64 = 4.0;

fn origin(index: usize) -> Point {
    Point::new((index % COLS) as f64 * 100.0, (index / COLS) as f64 * 100.0)
}

fn fixture(size: usize) -> Document {
    let mut doc = Document::new();
    for i in 0..size {
        let id = doc.alloc_id();
        let at = origin(i);
        doc.add(Element {
            id,
            name: format!("baseline-{}", id.0),
            kind: ElementKind::Shape {
                kind: ShapeKind::Rect,
                bounds: Rect::new(at.x, at.y, at.x + 80.0, at.y + 60.0),
                text: String::new(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: i as u32,
        });
    }
    doc
}

fn report(size: usize, op: &str, mut samples: Vec<Duration>, bytes: Option<u64>) {
    samples.sort_unstable();
    let us = |percentile: usize| {
        let rank = (samples.len() * percentile).div_ceil(100);
        samples[rank - 1].as_secs_f64() * 1e6
    };
    let bytes = bytes.map(|n| n.to_string()).unwrap_or_default();
    println!(
        "{size},{op},{},{:.3},{:.3},{bytes}",
        samples.len(),
        us(50),
        us(95)
    );
}

fn run_index_comparison(size: usize, session: &Session) -> Result<(), &'static str> {
    let tolerance = HitTolerance::default();
    let mut builds = Vec::new();
    for _ in 0..9 {
        let now = Instant::now();
        let index = QueryIndex::build(black_box(session))
            .ok_or("rectangle fixture exceeds index budget")?;
        builds.push(now.elapsed());
        black_box(index);
    }
    report(size, "index_build", builds, None);
    let index = QueryIndex::build(session).ok_or("index unavailable")?;
    let mut hit_full = Vec::new();
    let mut hit_indexed = Vec::new();
    let mut snap_full = Vec::new();
    let mut snap_indexed = Vec::new();
    let mut marquee_full = Vec::new();
    let mut marquee_indexed = Vec::new();
    for sample in 0..QUERY_COUNT {
        let i = sample * 499 % size;
        let at = origin(i);
        let center = Point::new(at.x + 40.0, at.y + 30.0);
        let area = Rect::new(at.x - 105.0, at.y - 105.0, at.x + 105.0, at.y + 105.0);
        let expected = Some(ElementId(i as u64 + 1));
        let mut pair = |indexed| {
            let now = Instant::now();
            let hit = if indexed {
                index.hit_test(session, black_box(center), &tolerance, ShapeHitMode::Bounds)
            } else {
                hit_test(black_box(session.doc()), black_box(center), &tolerance)
            };
            let hit_time = now.elapsed();
            let now = Instant::now();
            let snap = if indexed {
                index.snap_shape_at(session, black_box(center), HIT_TOLERANCE)
            } else {
                snap_shape_at(black_box(session.doc()), black_box(center), HIT_TOLERANCE)
            };
            let snap_time = now.elapsed();
            let now = Instant::now();
            let marquee = if indexed {
                index.elements_in_marquee(session, black_box(area))
            } else {
                elements_in_marquee(black_box(session.doc()), black_box(area))
            };
            let marquee_time = now.elapsed();
            assert_eq!(hit, expected);
            assert_eq!(snap, expected);
            assert!(marquee.contains(&ElementId(i as u64 + 1)));
            if indexed {
                hit_indexed.push(hit_time);
                snap_indexed.push(snap_time);
                marquee_indexed.push(marquee_time);
            } else {
                hit_full.push(hit_time);
                snap_full.push(snap_time);
                marquee_full.push(marquee_time);
            }
            marquee
        };
        let first = sample % 2 == 0;
        let a = pair(first);
        let b = pair(!first);
        assert_eq!(a, b);
    }
    for (label, samples) in [
        ("hit_full", hit_full),
        ("hit_indexed", hit_indexed),
        ("snap_full", snap_full),
        ("snap_indexed", snap_indexed),
        ("marquee_full", marquee_full),
        ("marquee_indexed", marquee_indexed),
    ] {
        report(size, label, samples, None);
    }
    Ok(())
}

fn run(size: usize, dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new();
    session.load(fixture(size));
    let doc = session.doc();
    let tolerance = HitTolerance::default();
    let warmup = Point::new(40.0, 30.0);
    assert_eq!(hit_test(doc, warmup, &tolerance), Some(ElementId(1)));
    assert_eq!(
        snap_shape_at(doc, warmup, HIT_TOLERANCE),
        Some(ElementId(1))
    );

    let mut hits = Vec::new();
    let mut snaps = Vec::new();
    for sample in 0..QUERY_COUNT {
        let i = sample * 499 % size;
        let at = origin(i);
        let center = Point::new(at.x + 40.0, at.y + 30.0);
        let expected = Some(ElementId(i as u64 + 1));
        let now = Instant::now();
        let result = hit_test(black_box(doc), black_box(center), &tolerance);
        hits.push(now.elapsed());
        assert_eq!(result, expected);
        let now = Instant::now();
        let result = snap_shape_at(black_box(doc), black_box(center), HIT_TOLERANCE);
        snaps.push(now.elapsed());
        assert_eq!(result, expected);
    }
    report(size, "hit_test", hits, None);
    report(size, "snap_shape", snaps, None);

    let id = ElementId(1);
    let bounds = |s: &Session| s.doc().elements().get(id).map(Element::bounds);
    let original = bounds(&session).ok_or("first element missing")?;
    let mut edits = Vec::new();
    let mut undos = Vec::new();
    for _ in 0..EDIT_COUNT {
        let command = Command::Translate {
            ids: vec![id],
            dx: 1.0,
            dy: 0.0,
        };
        let now = Instant::now();
        let result = session.execute(command);
        edits.push(now.elapsed());
        assert!(matches!(result, CommandOutcome::Applied { .. }));
    }
    assert_eq!(
        bounds(&session).map(|b| b.min_x),
        Some(original.min_x + EDIT_COUNT as f64)
    );
    for _ in 0..EDIT_COUNT {
        let now = Instant::now();
        session.undo();
        undos.push(now.elapsed());
    }
    assert_eq!(bounds(&session), Some(original));
    assert!(!session.has_unsaved_changes());
    assert!(!session.history().can_undo());
    report(size, "translate", edits, None);
    report(size, "undo", undos, None);

    let file = dir.join(format!("rects-{size}.lto"));
    lineto_io::save(&file, session.doc())?;
    let mut saves = Vec::new();
    for _ in 0..SAVE_COUNT {
        let now = Instant::now();
        lineto_io::save(&file, session.doc())?;
        saves.push(now.elapsed());
    }
    let reopened = lineto_io::open(&file)?;
    assert!(
        session
            .doc()
            .elements()
            .iter()
            .eq(reopened.elements().iter())
    );
    report(
        size,
        "save_replace",
        saves,
        Some(std::fs::metadata(&file)?.len()),
    );
    std::fs::remove_file(file)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if cfg!(debug_assertions) {
        return Err("run the baseline with cargo run --release".into());
    }
    if std::env::args_os().any(|arg| arg == "--query-index") {
        println!("elements,operation,samples,p50_us,p95_us,file_bytes");
        for size in SIZES {
            let mut session = Session::new();
            session.load(fixture(size));
            run_index_comparison(size, &session)?;
        }
        return Ok(());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
    std::fs::create_dir_all(&root)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = root.join(format!("foundation-bench-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&dir)?;
    println!("elements,operation,samples,p50_us,p95_us,file_bytes");
    for size in SIZES {
        run(size, &dir)?;
    }
    std::fs::remove_dir(dir)?;
    Ok(())
}
