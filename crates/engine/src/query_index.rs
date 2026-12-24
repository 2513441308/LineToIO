//! Bounded broad phase for one immutable session snapshot. The exact query
//! predicates and their ordering remain the same as the full-scan entrypoints.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use lineto_doc::{Element, ElementId, ElementKind, ElementStore};
use lineto_geom::{Point, Rect, Segment};
use lineto_log::DocVersion;

use crate::{HitTolerance, MarqueeMode, Session, SessionId, ShapeHitMode};

const CELL_SIZE: f64 = 128.0;
const MAX_ELEMENT_CELLS: u64 = 64;
const MAX_QUERY_CELLS: u64 = 1024;
const MAX_POSTINGS: usize = 1_000_000;

type Cell = (i32, i32);
type Slot = (usize, ElementId);

/// An optional acceleration structure, not another source of document truth.
/// Any stale snapshot or query outside the bounded grid uses the full scan.
#[derive(Debug)]
pub struct QueryIndex {
    session: SessionId,
    version: DocVersion,
    cells: HashMap<Cell, Vec<Slot>>,
    overflow: Vec<Slot>,
    clips: HashMap<ElementId, Rect>,
}

impl QueryIndex {
    pub fn build(session: &Session) -> Option<Self> {
        let store = session.doc().elements();
        let mut index = Self {
            session: session.id(),
            version: session.doc_version(),
            cells: HashMap::new(),
            overflow: Vec::new(),
            clips: store.frame_clips(),
        };
        let mut postings = 0;
        for (order, element) in store.visible_in_draw_order().enumerate() {
            let slot = (order, element.id);
            let Some(span) = envelope(store, element)
                .and_then(CellSpan::new)
                .filter(|span| span.fits(MAX_ELEMENT_CELLS))
            else {
                index.overflow.push(slot);
                continue;
            };
            postings += span.count()? as usize;
            if postings > MAX_POSTINGS {
                return None;
            }
            for cell in span.iter() {
                index.cells.entry(cell).or_default().push(slot);
            }
        }
        Some(index)
    }

    pub fn is_current(&self, session: &Session) -> bool {
        self.session == session.id() && self.version == session.doc_version()
    }

    pub fn hit_test(
        &self,
        session: &Session,
        point: Point,
        tolerance: &HitTolerance,
        shapes: ShapeHitMode,
    ) -> Option<ElementId> {
        let margin = match shapes {
            ShapeHitMode::Bounds => 0.0,
            ShapeHitMode::Outline { margin } => margin,
        };
        let extras = [
            margin,
            tolerance.arrow,
            tolerance.stroke,
            tolerance.frame_edge,
            tolerance.frame_title,
        ];
        if let Some(radius) = max_tolerance(&extras)
            && let Some(candidates) = self.candidates(session, outset(point_rect(point), radius))
        {
            let elements = session.doc().elements();
            return crate::hit::hit_candidates(
                elements,
                by_slot(elements, candidates.into_iter().rev()).map(|(_, e)| e),
                |id| self.clips.get(&id).copied(),
                point,
                tolerance,
                shapes,
            );
        }
        crate::hit_test_with_shape_mode(session.doc(), point, tolerance, shapes)
    }

    pub fn elements_in_marquee(&self, session: &Session, area: Rect) -> Vec<ElementId> {
        self.elements_in_marquee_with_mode(session, area, MarqueeMode::Bounds)
    }

    pub fn elements_in_marquee_with_mode(
        &self,
        session: &Session,
        area: Rect,
        mode: MarqueeMode,
    ) -> Vec<ElementId> {
        let Some(candidates) = self.candidates(session, area) else {
            return crate::elements_in_marquee_with_mode(session.doc(), area, mode);
        };
        let elements = session.doc().elements();
        crate::hit::marquee_candidates(
            elements,
            by_slot(elements, candidates).map(|(_, e)| e),
            |id| self.clips.get(&id).copied(),
            area,
            mode,
        )
    }

    pub fn strokes_in_sweep(
        &self,
        session: &Session,
        sweep: Segment,
        tolerance: f64,
        already_hit: impl Fn(ElementId) -> bool,
    ) -> Vec<ElementId> {
        let bounds = Rect::from_points(sweep.start, sweep.end);
        if [sweep.start.x, sweep.start.y, sweep.end.x, sweep.end.y]
            .into_iter()
            .all(f64::is_finite)
            && let Some(radius) = max_tolerance(&[tolerance])
            && let Some(candidates) = self.candidates(session, outset(bounds, radius))
        {
            return crate::hit::sweep_candidates(
                session.doc().elements(),
                by_slot(session.doc().elements(), candidates).map(|(_, e)| e),
                sweep,
                tolerance,
                already_hit,
            );
        }
        crate::strokes_in_sweep(session.doc(), sweep, tolerance, already_hit)
    }

    pub fn snap_shape_at(
        &self,
        session: &Session,
        point: Point,
        threshold: f64,
    ) -> Option<ElementId> {
        if let Some(radius) = max_tolerance(&[threshold])
            && let Some(candidates) = self.candidates(session, outset(point_rect(point), radius))
        {
            return crate::snap::snap_in_candidates(
                by_slot(session.doc().elements(), candidates),
                point,
                threshold,
            );
        }
        crate::snap_shape_at(session.doc(), point, threshold)
    }

    fn candidates(&self, session: &Session, area: Rect) -> Option<Vec<Slot>> {
        if !self.is_current(session) {
            return None;
        }
        let span = CellSpan::new(area)?.neighbor_margin()?;
        if !span.fits(MAX_QUERY_CELLS) {
            return None;
        }
        // Walking and sorting many duplicate postings in a dense region
        // can cost more than scanning the source once.
        let posting_budget = (session.doc().elements().len() / 2).max(32);
        if self.overflow.len() > posting_budget {
            return None;
        }
        let mut slots = self.overflow.clone();
        for cell in span.iter() {
            if let Some(entries) = self.cells.get(&cell) {
                if slots.len().saturating_add(entries.len()) > posting_budget {
                    return None;
                }
                slots.extend(entries);
            }
        }
        slots.sort_unstable();
        slots.dedup();
        Some(slots)
    }
}

fn by_slot(
    store: &ElementStore,
    slots: impl IntoIterator<Item = Slot>,
) -> impl Iterator<Item = (usize, &Element)> {
    slots
        .into_iter()
        .filter_map(move |(order, id)| store.get(id).map(|element| (order, element)))
}

fn max_tolerance(values: &[f64]) -> Option<f64> {
    values
        .iter()
        .all(|&value| value.is_finite() && value >= 0.0)
        .then(|| values.iter().copied().fold(0.0, f64::max))
}

fn point_rect(point: Point) -> Rect {
    Rect::new(point.x, point.y, point.x, point.y)
}

fn outset(rect: Rect, amount: f64) -> Rect {
    Rect::new(
        rect.min_x - amount,
        rect.min_y - amount,
        rect.max_x + amount,
        rect.max_y + amount,
    )
}

fn envelope(store: &ElementStore, element: &Element) -> Option<Rect> {
    let mut bounds = store.content_bounds(element)?;
    if let ElementKind::Stroke { points } = &element.kind {
        let mut valid = true;
        // Include original points (marquee and closed fill), as well as the
        // actual sampled centers and widest pressure radius (hit and sweep).
        let mut max_radius: f64 = 0.0;
        lineto_doc::stroke_samples(points, element.style.brush, |point, pressure| {
            let radius = f64::from(element.style.stroke_width * pressure) * 0.5;
            valid &= point.x.is_finite() && point.y.is_finite() && radius.is_finite();
            bounds = bounds.union(point_rect(point));
            max_radius = max_radius.max(radius);
        });
        if !valid || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return None;
        }
        bounds = outset(bounds, max_radius);
    }
    Some(bounds)
}

struct CellSpan {
    x: RangeInclusive<i32>,
    y: RangeInclusive<i32>,
}

impl CellSpan {
    fn new(bounds: Rect) -> Option<Self> {
        let cell = |coord: f64| {
            let scaled = (coord / CELL_SIZE).floor();
            (scaled.is_finite() && scaled >= f64::from(i32::MIN) && scaled <= f64::from(i32::MAX))
                .then_some(scaled as i32)
        };
        let (left, top, right, bottom) = (
            cell(bounds.min_x)?,
            cell(bounds.min_y)?,
            cell(bounds.max_x)?,
            cell(bounds.max_y)?,
        );
        (bounds.min_x <= bounds.max_x && bounds.min_y <= bounds.max_y).then_some(Self {
            x: left..=right,
            y: top..=bottom,
        })
    }

    fn neighbor_margin(&self) -> Option<Self> {
        // Avoid dropping exact hits that round onto the next grid cell at a
        // tolerance boundary; the exact predicates still reject false positives.
        let expand = |axis: &RangeInclusive<i32>| -> Option<RangeInclusive<i32>> {
            Some(axis.start().checked_sub(1)?..=axis.end().checked_add(1)?)
        };
        Some(Self {
            x: expand(&self.x)?,
            y: expand(&self.y)?,
        })
    }

    fn count(&self) -> Option<u64> {
        let len = |axis: &RangeInclusive<i32>| {
            (i64::from(*axis.end()) - i64::from(*axis.start()) + 1) as u64
        };
        len(&self.x).checked_mul(len(&self.y))
    }

    fn fits(&self, limit: u64) -> bool {
        self.count().is_some_and(|count| count <= limit)
    }

    fn iter(&self) -> impl Iterator<Item = Cell> + '_ {
        self.x
            .clone()
            .flat_map(|x| self.y.clone().map(move |y| (x, y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, CommandOutcome};
    use lineto_doc::{ArrowEndpoint, Document, ShapeKind, Style};

    fn add(doc: &mut Document, kind: ElementKind, style: Style, locked: bool) -> ElementId {
        let id = doc.alloc_id();
        doc.add(Element {
            id,
            name: String::new(),
            kind,
            style,
            locked,
            z: 0,
        });
        id
    }

    fn shape(doc: &mut Document, kind: ShapeKind, bounds: Rect) -> ElementId {
        add(
            doc,
            ElementKind::Shape {
                kind,
                bounds,
                text: String::new(),
                text_runs: Vec::new(),
            },
            Style::default(),
            false,
        )
    }

    fn compare_queries(
        session: &Session,
        index: &QueryIndex,
        points: impl IntoIterator<Item = Point>,
    ) {
        let doc = session.doc();
        for point in points {
            let tolerance = HitTolerance::default();
            for mode in [ShapeHitMode::Bounds, ShapeHitMode::Outline { margin: 3.0 }] {
                assert_eq!(
                    index.hit_test(session, point, &tolerance, mode),
                    crate::hit_test_with_shape_mode(doc, point, &tolerance, mode),
                    "point={point:?} mode={mode:?}"
                );
            }
            let area = outset(point_rect(point), 24.0);
            assert_eq!(
                index.elements_in_marquee(session, area),
                crate::elements_in_marquee(doc, area),
                "area={area:?}"
            );
            assert_eq!(
                index.elements_in_marquee_with_mode(session, area, MarqueeMode::Geometry),
                crate::elements_in_marquee_with_mode(doc, area, MarqueeMode::Geometry)
            );
            let sweep = Segment::new(
                Point::new(point.x - 8.0, point.y - 20.0),
                Point::new(point.x + 12.0, point.y + 20.0),
            );
            assert_eq!(
                index.strokes_in_sweep(session, sweep, 4.0, |_| false),
                crate::strokes_in_sweep(doc, sweep, 4.0, |_| false),
                "sweep={sweep:?}"
            );
            assert_eq!(
                index.snap_shape_at(session, point, 14.0),
                crate::snap_shape_at(doc, point, 14.0),
                "snap point={point:?}"
            );
        }
    }

    #[test]
    fn indexed_queries_agree_at_cells_clips_strokes_and_long_connections()
    -> Result<(), &'static str> {
        let mut doc = Document::new();
        let lower = shape(
            &mut doc,
            ShapeKind::Rect,
            Rect::new(-150.0, -80.0, 150.0, 80.0),
        );
        let upper = shape(
            &mut doc,
            ShapeKind::Diamond,
            Rect::new(-130.0, -70.0, 145.0, 70.0),
        );
        add(
            &mut doc,
            ElementKind::Frame {
                bounds: Rect::new(-135.0, -90.0, 0.0, 99.0),
                members: vec![upper],
            },
            Style::default(),
            false,
        );
        let far = shape(
            &mut doc,
            ShapeKind::Rect,
            Rect::new(22_000.0, -40.0, 22_200.0, 40.0),
        );
        let arrow = add(
            &mut doc,
            ElementKind::Arrow {
                start: ArrowEndpoint::Bound(lower),
                end: ArrowEndpoint::Bound(far),
                label: String::new(),
            },
            Style::default(),
            false,
        );
        let stroke_style = Style {
            stroke_width: 14.0,
            ..Style::default()
        };
        let long = |y| ElementKind::Stroke {
            points: vec![
                Point::new(2.0, y),
                Point::new(256.0, y),
                Point::new(384.0, y + 10.0),
            ],
        };
        let unlocked = add(&mut doc, long(130.0), stroke_style.clone(), false);
        add(&mut doc, long(145.0), stroke_style, true);
        let mut seed = 91_u64;
        for n in 0..512 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let x = 750.0 + ((seed >> 32) % 4096) as f64;
            let y = 300.0 + ((seed >> 48) % 4096) as f64;
            shape(
                &mut doc,
                if n % 2 == 0 {
                    ShapeKind::Ellipse
                } else {
                    ShapeKind::Rect
                },
                Rect::new(x, y, x + 95.0, y + 42.0),
            );
        }
        let mut session = Session::new();
        session.load(doc);
        let index = QueryIndex::build(&session).ok_or("bounded index")?;
        assert!(
            index.overflow.iter().any(|&(_, id)| id == arrow),
            "long route uses overflow"
        );
        let tolerance = HitTolerance::default();
        assert_eq!(
            index.hit_test(
                &session,
                Point::new(64.0, 0.0),
                &tolerance,
                ShapeHitMode::Bounds
            ),
            Some(lower)
        );
        assert_eq!(
            index.hit_test(
                &session,
                Point::new(11_000.0, 0.0),
                &tolerance,
                ShapeHitMode::Bounds
            ),
            Some(arrow)
        );
        let sweep = Segment::new(Point::new(128.0, 120.0), Point::new(128.0, 160.0));
        assert_eq!(
            index.strokes_in_sweep(&session, sweep, 1.0, |_| false),
            vec![unlocked]
        );
        assert!(
            index
                .strokes_in_sweep(&session, sweep, 1.0, |id| id == unlocked)
                .is_empty()
        );
        let sparse = index
            .candidates(&session, point_rect(Point::new(780.0, 780.0)))
            .ok_or("indexed")?;
        assert!(
            sparse.len() < 40,
            "the test exercises pruning, not a full-scan stub"
        );
        let points = [
            Point::new(-128.0, -77.0),
            Point::new(0.0, 0.0),
            Point::new(64.0, 0.0),
            Point::new(11_000.0, 0.0),
            Point::new(129.0, 128.0),
        ];
        compare_queries(&session, &index, points);
        compare_queries(
            &session,
            &index,
            (0..700).map(|n| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                Point::new(
                    ((seed >> 32) % 5200) as f64 - 250.0,
                    if n % 3 == 0 {
                        137.0
                    } else {
                        ((seed >> 48) % 4500) as f64 - 250.0
                    },
                )
            }),
        );
        let huge = Rect::new(-1e300, -1e300, 1e300, 1e300);
        assert!(index.candidates(&session, huge).is_none());
        assert_eq!(
            index.elements_in_marquee(&session, huge),
            crate::elements_in_marquee(session.doc(), huge)
        );
        Ok(())
    }

    #[test]
    fn moved_targets_refresh_arrow_envelopes_and_dense_queries_fall_back()
    -> Result<(), &'static str> {
        let mut doc = Document::new();
        let left = shape(
            &mut doc,
            ShapeKind::Rect,
            Rect::new(20.0, -20.0, 100.0, 20.0),
        );
        let right = shape(
            &mut doc,
            ShapeKind::Rect,
            Rect::new(420.0, -20.0, 500.0, 20.0),
        );
        let route = add(
            &mut doc,
            ElementKind::Arrow {
                start: ArrowEndpoint::Bound(left),
                end: ArrowEndpoint::Bound(right),
                label: String::new(),
            },
            Style::default(),
            false,
        );
        let mut last = left;
        for _ in 0..100 {
            last = shape(
                &mut doc,
                ShapeKind::Rect,
                Rect::new(20_032.0, 0.0, 20_044.0, 12.0),
            );
        }
        let mut session = Session::new();
        session.load(doc);
        let index = QueryIndex::build(&session).ok_or("bounded index")?;
        let dense = Point::new(20_040.0, 6.0);
        let tolerance = HitTolerance::default();
        assert!(index.candidates(&session, point_rect(dense)).is_none());
        assert_eq!(
            index.hit_test(&session, dense, &tolerance, ShapeHitMode::Bounds),
            Some(last)
        );
        let old_pos = Point::new(220.0, 0.0);
        let new_pos = Point::new(220.0, 700.0);
        assert_eq!(
            index.hit_test(&session, old_pos, &tolerance, ShapeHitMode::Bounds),
            Some(route)
        );
        assert!(
            index
                .candidates(&session, point_rect(new_pos))
                .is_some_and(|ids| ids.is_empty())
        );
        assert!(matches!(
            session.execute(Command::Translate {
                ids: vec![left, right],
                dx: 0.0,
                dy: 700.0
            }),
            CommandOutcome::Applied { .. }
        ));
        assert_eq!(
            index.hit_test(&session, new_pos, &tolerance, ShapeHitMode::Bounds),
            Some(route)
        );
        let rebuilt = QueryIndex::build(&session).ok_or("rebuilt index")?;
        assert!(
            rebuilt
                .candidates(&session, point_rect(new_pos))
                .is_some_and(|ids| ids.iter().any(|&(_, id)| id == route))
        );
        compare_queries(&session, &rebuilt, [old_pos, new_pos, dense]);
        Ok(())
    }

    #[test]
    fn stale_index_uses_full_scan_through_undo_redo_and_document_replacement()
    -> Result<(), &'static str> {
        let mut doc = Document::new();
        let bounds = Rect::new(10.0, 10.0, 90.0, 90.0);
        let lower = shape(&mut doc, ShapeKind::Rect, bounds);
        let upper = shape(&mut doc, ShapeKind::Rect, bounds);
        let mut session = Session::new();
        session.load(doc);
        let index = QueryIndex::build(&session).ok_or("bounded index")?;
        let center = bounds.center();
        let tol = HitTolerance::default();
        let indexed_hit =
            |session: &Session| index.hit_test(session, center, &tol, ShapeHitMode::Bounds);
        assert_eq!(indexed_hit(&session), Some(upper));
        assert_eq!(
            session.execute(Command::MoveLayer { id: lower, to: 1 }),
            CommandOutcome::Applied {
                changed: vec![lower]
            }
        );
        assert!(!index.is_current(&session));
        assert_eq!(indexed_hit(&session), Some(lower));
        compare_queries(&session, &index, [center]);
        session.undo();
        assert!(index.is_current(&session));
        assert_eq!(indexed_hit(&session), Some(upper));
        session.redo();
        assert_eq!(indexed_hit(&session), Some(lower));
        session.execute(Command::Delete { ids: vec![lower] });
        assert_eq!(indexed_hit(&session), Some(upper));
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds,
            style: Style::default(),
        });
        let added = session.selection().ids()[0];
        assert_eq!(indexed_hit(&session), Some(added));
        let changed = QueryIndex::build(&session).ok_or("bounded post-edit index")?;
        compare_queries(&session, &changed, [center]);
        let mut other = Session::new();
        other.load(Document::new());
        assert!(!index.is_current(&other));
        assert_eq!(indexed_hit(&other), None);
        session.load(Document::new());
        assert!(!index.is_current(&session));
        assert_eq!(indexed_hit(&session), None);
        Ok(())
    }
}
