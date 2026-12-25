use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lineto_doc::{ArrowEndpoint, Document, Element, ElementId, ElementKind, ShapeKind, Style};
use lineto_engine::{
    Command, CommandOutcome, HitTolerance, QueryIndex, Session, ShapeHitMode, elements_in_marquee,
    hit_test, snap_shape_at, strokes_in_sweep,
};
use lineto_geom::{Point, Rect, Segment};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryFixture {
    Sparse,
    Dense,
    Long,
}

impl QueryFixture {
    fn label(self) -> &'static str {
        match self {
            Self::Sparse => "sparse",
            Self::Dense => "dense",
            Self::Long => "long",
        }
    }

    fn document(self, size: usize) -> Document {
        if self == Self::Sparse {
            return fixture(size);
        }
        let mut doc = Document::new();
        for i in 0..size {
            let at = origin(i);
            let kind = match self {
                Self::Long if i % 8 == 7 => ElementKind::Arrow {
                    start: ArrowEndpoint::Bound(ElementId(i as u64 - 2)),
                    end: ArrowEndpoint::Free(Point::new(at.x - 15_000.0, at.y + 74.0)),
                    label: String::new(),
                },
                Self::Long if i % 8 == 6 => ElementKind::Stroke {
                    points: (0..40)
                        .map(|n| Point::new(at.x - f64::from(n) * 27.0, at.y + f64::from(n % 5)))
                        .collect(),
                },
                _ => {
                    let x = if self == Self::Dense {
                        ((i / 4) % 4) as f64 * 10.0
                    } else {
                        at.x
                    };
                    let y = if self == Self::Dense {
                        (i % 4) as f64 * 8.0
                    } else {
                        at.y
                    };
                    ElementKind::Shape {
                        kind: ShapeKind::Rect,
                        bounds: Rect::new(x, y, x + 80.0, y + 60.0),
                        text: String::new(),
                        text_runs: Vec::new(),
                    }
                }
            };
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: String::new(),
                kind,
                style: Style::default(),
                locked: false,
                z: i as u32,
            });
        }
        doc
    }

    fn sample(self, i: usize) -> Point {
        let at = origin(i);
        match self {
            Self::Sparse => Point::new(at.x + 40.0, at.y + 30.0),
            Self::Dense => Point::new((i % 250) as f64 * 0.5, (i % 180) as f64 * 0.5),
            Self::Long => Point::new(
                at.x + (i % 4) as f64 * 20.0 + 20.0,
                at.y + (i % 5) as f64 * 15.0,
            ),
        }
    }
}

fn run_index_comparison(size: usize, workload: QueryFixture) -> Result<(), &'static str> {
    let mut session = Session::new();
    session.load(workload.document(size));
    let tolerance = HitTolerance::default();
    let report =
        |name: &str, times| report(size, &format!("{}_{name}", workload.label()), times, None);
    let mut builds = Vec::new();
    for _ in 0..9 {
        let now = Instant::now();
        let index = QueryIndex::build(black_box(&session)).ok_or("fixture exceeds index budget")?;
        builds.push(now.elapsed());
        black_box(index);
    }
    report("index_build", builds);
    let index = QueryIndex::build(&session).ok_or("index unavailable")?;
    let mut indexed_times: [Vec<Duration>; 4] = std::array::from_fn(|_| Vec::new());
    let mut full_times = indexed_times.clone();
    for sample in 0..QUERY_COUNT {
        let i = sample * 499 % size;
        let center = workload.sample(i);
        let area = Rect::new(
            center.x - 65.0,
            center.y - 65.0,
            center.x + 65.0,
            center.y + 65.0,
        );
        let sweep = Segment::new(
            Point::new(center.x - 55.0, center.y - 15.0),
            Point::new(center.x + 55.0, center.y + 15.0),
        );
        let timed = |start: Instant| start.elapsed();
        let mut run = |indexed| {
            let now = Instant::now();
            let hit = if indexed {
                index.hit_test(
                    &session,
                    black_box(center),
                    &tolerance,
                    ShapeHitMode::Bounds,
                )
            } else {
                hit_test(black_box(session.doc()), black_box(center), &tolerance)
            };
            let hit_time = timed(now);
            let now = Instant::now();
            let snap = if indexed {
                index.snap_shape_at(&session, black_box(center), HIT_TOLERANCE)
            } else {
                snap_shape_at(black_box(session.doc()), black_box(center), HIT_TOLERANCE)
            };
            let snap_time = timed(now);
            let now = Instant::now();
            let marquee = if indexed {
                index.elements_in_marquee(&session, black_box(area))
            } else {
                elements_in_marquee(black_box(session.doc()), black_box(area))
            };
            let marquee_time = timed(now);
            let now = Instant::now();
            let erase = if indexed {
                index.strokes_in_sweep(&session, black_box(sweep), 4.0, |_| false)
            } else {
                strokes_in_sweep(black_box(session.doc()), black_box(sweep), 4.0, |_| false)
            };
            let times = [hit_time, snap_time, marquee_time, timed(now)];
            let target = if indexed {
                &mut indexed_times
            } else {
                &mut full_times
            };
            for (samples, time) in target.iter_mut().zip(times) {
                samples.push(time);
            }
            (hit, snap, marquee, erase)
        };
        let first = sample % 2 == 0;
        let results = run(first);
        assert_eq!(results, run(!first));
        if workload == QueryFixture::Sparse {
            let id = ElementId(i as u64 + 1);
            assert_eq!((results.0, results.1), (Some(id), Some(id)));
            assert!(results.2.contains(&id));
        }
    }
    for ((label, full), indexed) in ["hit", "snap", "marquee", "erase"]
        .into_iter()
        .zip(full_times)
        .zip(indexed_times)
    {
        report(&format!("{label}_full"), full);
        report(&format!("{label}_indexed"), indexed);
    }
    let mut rebuilds = Vec::new();
    for _ in 0..9 {
        let outcome = session.execute(Command::Translate {
            ids: vec![ElementId(5)],
            dx: 1.0,
            dy: 1.0,
        });
        assert!(matches!(outcome, CommandOutcome::Applied { .. }));
        assert!(!index.is_current(&session));
        let point = workload.sample(4);
        let full = hit_test(session.doc(), point, &tolerance);
        assert_eq!(
            index.hit_test(&session, point, &tolerance, ShapeHitMode::Bounds),
            full
        );
        let now = Instant::now();
        let rebuilt = QueryIndex::build(black_box(&session)).ok_or("rebuild unavailable")?;
        rebuilds.push(now.elapsed());
        assert_eq!(
            rebuilt.hit_test(&session, point, &tolerance, ShapeHitMode::Bounds),
            full
        );
    }
    report("index_rebuild", rebuilds);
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

fn mixed_fixture(size: usize, image: std::sync::Arc<lineto_doc::RasterImage>) -> Document {
    let mut doc = fixture(size);
    let ids: Vec<_> = doc.elements().iter().map(|element| element.id).collect();
    for i in 1..size {
        let at = origin(i);
        let kind = match i % 7 {
            1 => ElementKind::Stroke {
                points: (0..96)
                    .map(|p| Point::new(at.x + p as f64 * 0.78, at.y + 24.0 + f64::from(p % 9)))
                    .collect(),
            },
            2 => ElementKind::Arrow {
                start: ArrowEndpoint::Bound(ids[0]),
                end: ArrowEndpoint::Free(Point::new(at.x + 12.0, at.y + 7.0)),
                label: String::new(),
            },
            3 => ElementKind::Text {
                bounds: Rect::new(at.x, at.y, at.x + 80.0, at.y + 60.0),
                text: "审批意见：检查与确认".into(),
                text_runs: Vec::new(),
            },
            4 => ElementKind::Image {
                bounds: Rect::new(at.x, at.y, at.x + 60.0, at.y + 60.0),
                data: image.clone(),
            },
            _ => continue,
        };
        // Keep only one arrow bound to the edited source; the others exercise route compilation.
        let kind = if i != 2
            && let ElementKind::Arrow { end, label, .. } = kind
        {
            ElementKind::Arrow {
                start: ArrowEndpoint::Free(at),
                end,
                label,
            }
        } else {
            kind
        };
        if let Some(element) = doc.elements_mut().get_mut(ids[i]) {
            element.kind = kind;
        }
    }
    doc
}

fn scene_comparison(size: usize) -> Result<(), Box<dyn std::error::Error>> {
    use lineto_render::Scene;
    let image = std::sync::Arc::new(
        lineto_doc::RasterImage::new("fixture".into(), 1, 1, vec![40, 64, 92, 144])
            .ok_or("image fixture")?,
    );
    let mut session = Session::new();
    session.load(mixed_fixture(size, image));
    let mut cached = Scene::from_document(session.doc());
    let mut full = Vec::new();
    let mut incremental = Vec::new();
    for i in 0..25 {
        if !matches!(
            session.execute(Command::Translate {
                ids: vec![ElementId(1)],
                dx: if i % 2 == 0 { 1.0 } else { -1.0 },
                dy: 0.0
            }),
            CommandOutcome::Applied { .. }
        ) {
            return Err("local edit rejected".into());
        }
        let change = session.last_change().ok_or("no change receipt")?;
        let measure_full = || {
            let now = Instant::now();
            let scene = black_box(Scene::from_document(session.doc()));
            (scene, now.elapsed())
        };
        let mut measure_update = || {
            let now = Instant::now();
            let compiled = cached.update_from_document(session.doc(), &change.invalidated);
            (compiled, now.elapsed())
        };
        let ((scene, all), (compiled, delta)) = if i % 2 == 0 {
            (measure_full(), measure_update())
        } else {
            let short = measure_update();
            (measure_full(), short)
        };
        assert_eq!(compiled, 2);
        assert_eq!(cached, scene);
        full.push(all);
        incremental.push(delta);
    }
    report(size, "scene_full_compile", full, None);
    report(
        size,
        "scene_incremental_compile_2",
        incremental,
        Some(cached.owned_heap_bytes() as u64),
    );
    Ok(())
}

fn storage_comparison(size: usize, dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use lineto_io::{
        recovery::{RecoveryId, Store},
        storage,
    };
    let legacy_doc = fixture(size);
    let mut portable_doc = legacy_doc.clone();
    let mut settings = portable_doc.settings();
    settings.background = Some([255, 255, 255, 0]);
    portable_doc
        .set_settings(settings)
        .map_err(|_| "invalid benchmark settings")?;
    let legacy = dir.join(format!("legacy-{size}.lto"));
    let portable = dir.join(format!("portable-{size}.lto"));
    let store = Store::new(dir.join("recovery"));
    let group = RecoveryId::new();
    lineto_io::save(&legacy, &legacy_doc)?;
    lineto_io::save(&portable, &portable_doc)?;
    let mut version = storage::observe(&portable)?;
    let mut legacy_save = Vec::new();
    let mut guarded_save = Vec::new();
    let mut checkpoint = Vec::new();
    let mut reopen = Vec::new();
    for _ in 0..SAVE_COUNT {
        let start = Instant::now();
        lineto_io::save(&legacy, &legacy_doc)?;
        legacy_save.push(start.elapsed());
        let start = Instant::now();
        version = store.save(&portable, &portable_doc, &version)?;
        guarded_save.push(start.elapsed());
        let start = Instant::now();
        store.checkpoint(group, &portable_doc)?;
        checkpoint.push(start.elapsed());
        let start = Instant::now();
        let doc = lineto_io::open(&portable)?;
        reopen.push(start.elapsed());
        assert_eq!(doc.settings(), settings);
        assert!(doc.elements().iter().eq(legacy_doc.elements().iter()));
    }
    let copy = store
        .latest(RecoveryId::new())?
        .into_iter()
        .next()
        .ok_or("checkpoint missing")?;
    assert!(
        store
            .preview(&copy)?
            .elements()
            .iter()
            .eq(legacy_doc.elements().iter())
    );
    let length = version.len();
    report(
        size,
        "legacy_save",
        legacy_save,
        Some(std::fs::metadata(legacy)?.len()),
    );
    report(size, "portable_guarded", guarded_save, length);
    report(
        size,
        "portable_checkpoint",
        checkpoint,
        Some(copy.byte_len()),
    );
    report(size, "portable_reopen", reopen, length);
    Ok(())
}

fn memory_workload(args: &[std::ffi::OsString]) -> Result<(), Box<dyn std::error::Error>> {
    let size: usize = args[0].to_str().ok_or("invalid size")?.parse()?;
    if !SIZES.contains(&size) {
        return Err("size must be 1000, 10000 or 50000".into());
    }
    match args[1].to_str() {
        Some("build" | "history") => {
            let mut session = Session::new();
            session.load(fixture(size));
            if args[1] == "history" {
                for _ in 0..EDIT_COUNT {
                    assert!(matches!(
                        session.execute(Command::Translate {
                            ids: vec![ElementId(1)],
                            dx: 1.,
                            dy: 0.,
                        }),
                        CommandOutcome::Applied { .. }
                    ));
                }
                assert_eq!(
                    session
                        .doc()
                        .elements()
                        .get(ElementId(1))
                        .ok_or("first shape")?
                        .bounds()
                        .min_x,
                    EDIT_COUNT as f64
                );
                for _ in 0..EDIT_COUNT {
                    session.undo();
                }
                assert!(!session.has_unsaved_changes() && !session.history().can_undo());
                assert_eq!(
                    session
                        .doc()
                        .elements()
                        .get(ElementId(1))
                        .ok_or("first shape")?
                        .bounds()
                        .min_x,
                    0.
                );
            }
            println!("{size},{}", session.doc().elements().len());
        }
        Some("mixed-build" | "mixed-save") if args.len() == 4 => {
            let image = lineto_io::raster::open(Path::new(&args[2]))?;
            let mut doc = mixed_fixture(size, image);
            let mut settings = doc.settings();
            settings.background = Some([255, 255, 255, 0]);
            doc.set_settings(settings)
                .map_err(|_| "invalid benchmark settings")?;
            if args[1] == "mixed-save" {
                let output = Path::new(&args[3]);
                lineto_io::save(output, &doc)?;
                println!("{size},{}", std::fs::metadata(output)?.len());
            } else {
                println!("{size},{}", doc.elements().len());
            }
        }
        _ => return Err("expected build/history or mixed-build/mixed-save IMAGE OUTPUT".into()),
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if cfg!(debug_assertions) {
        return Err("run the baseline with cargo run --release".into());
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--memory") {
        if args.len() < 3 {
            return Err("expected --memory SIZE WORKLOAD".into());
        }
        return memory_workload(&args[1..]);
    }
    if std::env::args_os().any(|arg| arg == "--scene") {
        println!("elements,operation,samples,p50_us,p95_us,scene_owned_heap_bytes");
        for size in SIZES {
            scene_comparison(size)?;
        }
        return Ok(());
    }
    if std::env::args_os().any(|arg| arg == "--query-index") {
        println!("elements,operation,samples,p50_us,p95_us,file_bytes");
        for size in SIZES {
            for workload in [
                QueryFixture::Sparse,
                QueryFixture::Dense,
                QueryFixture::Long,
            ] {
                run_index_comparison(size, workload)?;
            }
        }
        return Ok(());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
    std::fs::create_dir_all(&root)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = root.join(format!("foundation-bench-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&dir)?;
    println!("elements,operation,samples,p50_us,p95_us,file_bytes");
    let storage_only = std::env::args_os().any(|arg| arg == "--storage");
    for size in SIZES {
        if storage_only {
            storage_comparison(size, &dir)?;
        } else {
            run(size, &dir)?;
        }
    }
    if storage_only {
        std::fs::remove_dir_all(dir)?;
    } else {
        std::fs::remove_dir(dir)?;
    }
    Ok(())
}
