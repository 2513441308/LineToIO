//! 实体存储。
//!
//! 除尾块外每块固定长度。快照共享图元块和编号索引，写入时只分离受影响的数据。

use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, OnceLock};

use lineto_geom::Rect;

const BLOCK: usize = 64;

use crate::{ArrowEndpoint, Element, ElementId, ElementKind};

#[derive(Debug, Default)]
struct BlockRelations {
    frames: Vec<(ElementId, Rect)>,
    owners: HashMap<ElementId, (ElementId, Rect)>,
    inbound: HashMap<ElementId, Vec<ElementId>>,
}

#[derive(Debug, Default)]
struct Block {
    elements: Vec<Element>,
    relations: OnceLock<BlockRelations>,
}

impl Clone for Block {
    fn clone(&self) -> Self {
        Self {
            elements: self.elements.clone(),
            relations: OnceLock::new(),
        }
    }
}

impl Deref for Block {
    type Target = Vec<Element>;

    fn deref(&self) -> &Self::Target {
        &self.elements
    }
}

impl DerefMut for Block {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.relations.take();
        &mut self.elements
    }
}

impl Block {
    fn relations(&self) -> &BlockRelations {
        self.relations.get_or_init(|| {
            let mut relations = BlockRelations::default();
            for e in &self.elements {
                match &e.kind {
                    ElementKind::Frame { bounds, members } => {
                        relations.frames.push((e.id, *bounds));
                        for &member in members {
                            relations.owners.insert(member, (e.id, *bounds));
                        }
                    }
                    ElementKind::Arrow { start, end, .. } => {
                        for target in [start.binding(), end.binding()].into_iter().flatten() {
                            let arrows = relations.inbound.entry(target).or_default();
                            if arrows.last() != Some(&e.id) {
                                arrows.push(e.id);
                            }
                        }
                    }
                    _ => {}
                }
            }
            relations
        })
    }
}

/// 按绘制顺序保存的元素集合。
#[derive(Clone, Debug, Default)]
pub struct ElementStore {
    blocks: Vec<Arc<Block>>,
    pub(crate) structure: Arc<crate::structure::Structure>,
    index: Arc<HashMap<ElementId, usize>>,
    /// 共享起点的运行时成员关系，只用于当前文档会话，不写入 `.lto`。
    shared_start_arrows: HashSet<ElementId>,
}

impl ElementStore {
    pub fn new() -> Self {
        ElementStore::default()
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Element> {
        self.blocks.iter().flat_map(|block| block.iter())
    }

    /// 反向迭代：最后绘制的最在上层，命中测试从它开始。
    pub fn iter_rev(&self) -> impl Iterator<Item = &Element> {
        self.blocks
            .iter()
            .rev()
            .flat_map(|block| block.iter().rev())
    }

    pub fn get(&self, id: ElementId) -> Option<&Element> {
        let i = self.position(id)?;
        Some(&self.blocks[i / BLOCK][i % BLOCK])
    }

    pub fn get_mut(&mut self, id: ElementId) -> Option<&mut Element> {
        let i = *self.index.get(&id)?;
        Some(&mut Arc::make_mut(&mut self.blocks[i / BLOCK])[i % BLOCK])
    }

    /// 插入或替换元素，保持绘制顺序稳定。
    pub fn insert(&mut self, element: Element) {
        let id = element.id;
        if let Some(existing) = self.get_mut(id) {
            *existing = element;
        } else {
            let i = self.len();
            if i.is_multiple_of(BLOCK) {
                self.blocks.push(Arc::new(Block::default()));
            }
            Arc::make_mut(&mut self.blocks[i / BLOCK]).push(element);
            Arc::make_mut(&mut self.index).insert(id, i);
        }
        // 新写入或替换的元素必须重新通过显式登记才能成为共享成员。
        self.shared_start_arrows.remove(&id);
        self.retain_valid_shared_members();
    }

    /// 将箭头登记为共享起点组成员。只有以 `Fixed` 为起点且源形状存在的箭头可以登记。
    pub fn mark_shared_arrow_start(&mut self, id: ElementId) {
        if self.shared_member_is_valid(id) {
            self.shared_start_arrows.insert(id);
        } else {
            self.shared_start_arrows.remove(&id);
        }
    }

    /// 取消某个箭头的共享起点身份，例如用户主动拖动该箭头之后。
    pub fn clear_shared_arrow_start(&mut self, id: ElementId) {
        self.shared_start_arrows.remove(&id);
    }

    /// 查询当前文档会话中的运行时共享起点成员。
    pub fn arrow_start_is_shared(&self, id: ElementId) -> bool {
        self.shared_start_arrows.contains(&id) && self.shared_member_is_valid(id)
    }

    /// 成员必须仍是有效箭头，起点引用真实存在的 Shape。
    fn shared_member_is_valid(&self, id: ElementId) -> bool {
        let Some(element) = self.get(id) else {
            return false;
        };
        let ElementKind::Arrow {
            start: ArrowEndpoint::Fixed { target, .. },
            ..
        } = &element.kind
        else {
            return false;
        };
        matches!(
            self.get(*target).map(|source| &source.kind),
            Some(ElementKind::Shape { .. })
        )
    }

    /// 清掉因替换、删除源形状或历史外部修改留下的悬空成员。
    fn retain_valid_shared_members(&mut self) {
        if self.shared_start_arrows.is_empty() {
            return;
        }
        let stale: Vec<ElementId> = self
            .shared_start_arrows
            .iter()
            .copied()
            .filter(|&id| !self.shared_member_is_valid(id))
            .collect();
        for id in stale {
            self.shared_start_arrows.remove(&id);
        }
    }

    #[cfg(test)]
    fn shared_members_are_consistent(&self) -> bool {
        self.shared_start_arrows
            .iter()
            .all(|&id| self.shared_member_is_valid(id))
    }

    /// IDs at differing positions in two snapshots. Shared blocks are skipped;
    /// equal records at the same position inside detached blocks are skipped too.
    /// A position can contribute both its old and its new ID.
    pub fn changed_block_ids<'a>(
        &'a self,
        other: &'a Self,
    ) -> impl Iterator<Item = ElementId> + 'a {
        (0..self.blocks.len().max(other.blocks.len()))
            .filter_map(move |index| {
                let a = self.blocks.get(index);
                let b = other.blocks.get(index);
                if matches!((a, b), (Some(a), Some(b)) if Arc::ptr_eq(a, b)) {
                    return None;
                }
                Some((
                    a.map_or(&[][..], |block| block.elements.as_slice()),
                    b.map_or(&[][..], |block| block.elements.as_slice()),
                ))
            })
            .flat_map(|(a, b)| {
                (0..a.len().max(b.len())).flat_map(move |i| {
                    let (a, b) = (a.get(i), b.get(i));
                    if a == b {
                        [None, None]
                    } else if a.zip(b).is_some_and(|(a, b)| a.id == b.id) {
                        [a.map(|e| e.id), None]
                    } else {
                        [a.map(|e| e.id), b.map(|e| e.id)]
                    }
                    .into_iter()
                    .flatten()
                })
            })
    }

    pub fn changed_shared_starts<'a>(
        &'a self,
        other: &'a Self,
    ) -> impl Iterator<Item = ElementId> + 'a {
        self.shared_start_arrows
            .symmetric_difference(&other.shared_start_arrows)
            .copied()
    }

    pub fn position(&self, id: ElementId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// 调整绘制位置，只更新移动区间内的索引。
    pub fn move_to(&mut self, id: ElementId, to: usize) {
        let Some(from) = self.position(id) else {
            return;
        };
        if to >= self.len() || from == to {
            return;
        }
        let item = Arc::make_mut(&mut self.blocks[from / BLOCK]).remove(from % BLOCK);
        self.shift_gap(from / BLOCK, to / BLOCK);
        Arc::make_mut(&mut self.blocks[to / BLOCK]).insert(to % BLOCK, item);
        self.reindex(from.min(to), from.max(to));
    }

    // 把缺口移到目标块。每经过一个边界只借用相邻块的一项，保持全局顺序。
    fn shift_gap(&mut self, from: usize, to: usize) {
        for i in from..to {
            let next = Arc::make_mut(&mut self.blocks[i + 1]).remove(0);
            Arc::make_mut(&mut self.blocks[i]).push(next);
        }
        for i in (to..from).rev() {
            let prev = Arc::make_mut(&mut self.blocks[i]).remove(BLOCK - 1);
            Arc::make_mut(&mut self.blocks[i + 1]).insert(0, prev);
        }
    }

    fn reindex(&mut self, start: usize, end: usize) {
        let index = Arc::make_mut(&mut self.index);
        for i in start..=end {
            index.insert(self.blocks[i / BLOCK][i % BLOCK].id, i);
        }
    }

    pub fn remove(&mut self, id: ElementId) -> Option<Element> {
        let i = self.position(id)?;
        self.set_frame_owner(id, None);
        if self.has_extended_structure()
            || self.group_of(id).is_some()
            || self.outline_vertices(id).is_some()
        {
            Arc::make_mut(&mut self.structure).forget(id);
        }
        let removed = Arc::make_mut(&mut self.blocks[i / BLOCK]).remove(i % BLOCK);
        let last = self.blocks.len() - 1;
        self.shift_gap(i / BLOCK, last);
        if self.blocks[last].is_empty() {
            self.blocks.pop();
        }
        self.shared_start_arrows.remove(&id);
        Arc::make_mut(&mut self.index).remove(&id);
        if i < self.len() {
            self.reindex(i, self.len() - 1);
        }
        self.retain_valid_shared_members();
        Some(removed)
    }

    /// Returns arrows referring to the target, in document order.
    pub fn arrows_bound_to(&self, target: ElementId) -> impl Iterator<Item = ElementId> + '_ {
        self.blocks
            .iter()
            .filter_map(move |block| block.relations().inbound.get(&target))
            .flatten()
            .copied()
    }

    pub fn frames_topmost_first(&self) -> impl Iterator<Item = (ElementId, Rect)> + '_ {
        self.blocks
            .iter()
            .rev()
            .flat_map(|block| block.relations().frames.iter().rev().copied())
    }

    pub fn frame_of(&self, id: ElementId) -> Option<(ElementId, Rect)> {
        self.blocks
            .iter()
            .rev()
            .find_map(|block| block.relations().owners.get(&id).copied())
    }

    /// Effective clip: a nested container inherits a legacy frame's rectangle.
    /// `frame_of` remains the direct ownership lookup used by frame editing.
    pub fn clip_of(&self, mut id: ElementId) -> Option<Rect> {
        while let Some(parent) = self.container_of(id) {
            id = parent;
        }
        self.frame_of(id).map(|(_, bounds)| bounds)
    }

    pub fn frame_clips(&self) -> HashMap<ElementId, Rect> {
        let mut clips: HashMap<_, _> = self
            .blocks
            .iter()
            .flat_map(|block| block.relations().owners.iter())
            .map(|(&id, &(_, bounds))| (id, bounds))
            .collect();
        if !clips.is_empty() {
            for (id, _) in self.container_links() {
                if let Some(clip) = self.clip_of(id) {
                    clips.insert(id, clip);
                }
            }
        }
        clips
    }

    pub fn set_frame_owner(&mut self, id: ElementId, owner: Option<ElementId>) {
        if let Some(owner) = owner
            && (self.container_of(id).is_some()
                || self.element_layer(id) != self.element_layer(owner)
                || !self
                    .get(id)
                    .is_some_and(|element| !matches!(element.kind, ElementKind::Frame { .. }))
                || !self
                    .get(owner)
                    .is_some_and(|element| matches!(element.kind, ElementKind::Frame { .. })))
        {
            return;
        }
        let previous = self.frame_of(id).map(|(id, _)| id);
        if previous == owner {
            return;
        }
        if let Some(previous) = previous
            && let Some(Element {
                kind: ElementKind::Frame { members, .. },
                ..
            }) = self.get_mut(previous)
        {
            members.retain(|&member| member != id);
        }
        if let Some(owner) = owner
            && let Some(Element {
                kind: ElementKind::Frame { members, .. },
                ..
            }) = self.get_mut(owner)
        {
            members.push(id);
        }
    }

    pub fn valid_frames(&self) -> bool {
        let mut seen = HashSet::new();
        self.iter().all(|element| match &element.kind {
            ElementKind::Frame { members, .. } => members.iter().all(|&id| {
                seen.insert(id)
                    && self
                        .get(id)
                        .is_some_and(|member| !matches!(member.kind, ElementKind::Frame { .. }))
            }),
            _ => true,
        })
    }

    /// 单个元素裁切前的包围盒（含箭头绕行段）。
    pub fn content_bounds(&self, element: &Element) -> Option<lineto_geom::Rect> {
        match element.kind {
            crate::ElementKind::Arrow { start, end, .. } => self
                .arrow_route_for(element.id, start, end)?
                .into_iter()
                .map(|p| lineto_geom::Rect::from_points(p, p))
                .reduce(lineto_geom::Rect::union),
            _ => Some(element.bounds()),
        }
    }

    pub fn visible_bounds(&self, element: &Element) -> Option<lineto_geom::Rect> {
        let bounds = self.content_bounds(element)?;
        match self.clip_of(element.id) {
            Some(clip) => bounds.intersection(clip),
            None => Some(bounds),
        }
    }

    /// 所有元素的包围盒，空集合返回 `None`。
    pub fn bounds(&self) -> Option<lineto_geom::Rect> {
        let clips = self.frame_clips();
        let mut bounds = self.iter().filter_map(|element| {
            let bounds = self.content_bounds(element)?;
            match clips.get(&element.id) {
                Some(clip) => bounds.intersection(*clip),
                None => Some(bounds),
            }
        });
        let first = bounds.next()?;
        Some(bounds.fold(first, |acc, rect| acc.union(rect)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, ElementKind, ShapeKind, Style};
    use lineto_geom::{Point, Rect};

    #[test]
    fn block_snapshots_keep_order_and_detach_only_changed_data() {
        let mut doc = Document::new();
        let mut ids = Vec::new();
        for i in 0..=BLOCK * 3 {
            let id = doc.alloc_id();
            ids.push(id);
            doc.add(Element {
                id,
                name: i.to_string(),
                kind: ElementKind::Stroke {
                    points: vec![Point::new(i as f64, 0.)],
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        let snapshot = doc.clone();
        let store = doc.elements_mut();
        if let Some(e) = store.get_mut(ids[BLOCK]) {
            e.locked = true;
        }
        assert!(store.get(ids[BLOCK]).is_some_and(|e| e.locked));
        assert!(
            snapshot
                .elements()
                .get(ids[BLOCK])
                .is_some_and(|e| !e.locked)
        );
        assert!(
            store
                .changed_block_ids(snapshot.elements())
                .eq([ids[BLOCK]])
        );
        assert!(Arc::ptr_eq(&store.index, &snapshot.elements().index));
        for (i, b) in store.blocks.iter().enumerate() {
            assert_eq!(Arc::ptr_eq(b, &snapshot.elements().blocks[i]), i != 1);
        }
        for (a, b) in [
            (0, BLOCK * 3),
            (BLOCK * 3, BLOCK - 1),
            (BLOCK, BLOCK + 1),
            (BLOCK * 2, 0),
        ] {
            let id = ids.remove(a);
            ids.insert(b, id);
            store.move_to(id, b);
            assert!(store.iter().map(|e| e.id).eq(ids.iter().copied()));
        }
        while !ids.is_empty() {
            let id = ids.remove(ids.len() / 3);
            assert_eq!(store.remove(id).map(|e| e.id), Some(id));
            assert!(store.iter_rev().map(|e| e.id).eq(ids.iter().rev().copied()));
            for (i, &id) in ids.iter().enumerate() {
                assert_eq!(store.position(id), Some(i));
                assert_eq!(store.get(id).map(|e| e.id), Some(id));
            }
        }
        assert!(store.is_empty());
        assert!(
            snapshot
                .elements()
                .iter()
                .enumerate()
                .all(|(i, e)| e.name == i.to_string())
        );
        assert_eq!(snapshot.elements().len(), BLOCK * 3 + 1);
    }

    #[test]
    fn reverse_relations_match_records_across_block_changes_and_snapshots() {
        let mut store = ElementStore::new();
        let id = |n| ElementId(n as u64 + 1);
        let first = id(0);
        let second = id(1);
        let lower = id(2);
        let upper = id(BLOCK);
        let arrow_a = id(BLOCK - 1);
        let arrow_b = id(BLOCK + 1);
        let small = Rect::new(0.0, 0.0, 1.0, 1.0);
        let large = Rect::new(-1.0, -1.0, 2.0, 2.0);
        for n in 0..=BLOCK + 1 {
            let kind = if n == BLOCK - 1 || n == BLOCK + 1 {
                ElementKind::Arrow {
                    start: ArrowEndpoint::Bound(first),
                    end: ArrowEndpoint::Fixed {
                        target: first,
                        direction: Point::new(1.0, 0.0),
                    },
                    label: String::new(),
                }
            } else if n == 2 || n == BLOCK {
                // Deliberate duplicate owner: old lookups pick the topmost frame.
                ElementKind::Frame {
                    bounds: if n == 2 { small } else { large },
                    members: vec![second],
                }
            } else {
                ElementKind::Stroke {
                    points: vec![Point::new(0.0, 0.0)],
                }
            };
            store.insert(Element {
                id: id(n),
                name: String::new(),
                kind,
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        let check = |s: &ElementStore| {
            for target in [first, second] {
                let expected = s.iter().filter_map(|e| match e.kind {
                    ElementKind::Arrow { start, end, .. }
                        if start.binding() == Some(target) || end.binding() == Some(target) =>
                    {
                        Some(e.id)
                    }
                    _ => None,
                });
                assert!(s.arrows_bound_to(target).eq(expected));
                let expected_owner = s.iter_rev().find_map(|e| match &e.kind {
                    ElementKind::Frame { bounds, members } if members.contains(&target) => {
                        Some((e.id, *bounds))
                    }
                    _ => None,
                });
                assert_eq!(s.frame_of(target), expected_owner);
                assert_eq!(
                    s.frame_clips().get(&target).copied(),
                    expected_owner.map(|(_, bounds)| bounds)
                );
            }
        };
        check(&store); // Warm the summaries before any mutation.
        let snapshot = store.clone();
        store.move_to(arrow_b, 1);
        assert!(store.arrows_bound_to(first).eq([arrow_b, arrow_a]));
        if let Some(Element {
            kind: ElementKind::Arrow { start, end, .. },
            ..
        }) = store.get_mut(arrow_a)
        {
            *start = ArrowEndpoint::Bound(second);
            *end = ArrowEndpoint::Free(Point::new(0.0, 10.0));
        }
        store.move_to(upper, 0);
        assert_eq!(store.frame_of(second), Some((lower, small)));
        check(&store);
        store.remove(lower);
        assert_eq!(store.frame_of(second), Some((upper, large)));
        check(&store);
        check(&snapshot);
        assert!(snapshot.arrows_bound_to(first).eq([arrow_a, arrow_b]));
    }

    #[test]
    fn connected_bounds_use_resolved_endpoints_and_follow_shapes() {
        for x in [100.0, -1000.0] {
            let mut doc = Document::new();
            let a = doc.alloc_id();
            let b = doc.alloc_id();
            for (id, x) in [(a, x), (b, x + 300.0)] {
                doc.add(Element {
                    id,
                    name: String::new(),
                    kind: ElementKind::Shape {
                        kind: ShapeKind::Rect,
                        bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
                        text: String::new(),
                        text_runs: Vec::new(),
                    },
                    style: Style::default(),
                    locked: false,
                    z: 0,
                });
            }
            let arrow = doc.alloc_id();
            doc.add(Element {
                id: arrow,
                name: String::new(),
                kind: ElementKind::Arrow {
                    start: crate::ArrowEndpoint::Bound(a),
                    end: crate::ArrowEndpoint::Bound(b),
                    label: String::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
            assert_eq!(
                doc.elements().bounds(),
                Some(Rect::new(x, 100.0, x + 440.0, 164.0))
            );
            if let Some(Element {
                kind: ElementKind::Shape { bounds, .. },
                ..
            }) = doc.elements_mut().get_mut(a)
            {
                bounds.min_y += 200.0;
                bounds.max_y += 200.0;
            }
            assert_eq!(
                doc.elements().bounds(),
                Some(Rect::new(x, 100.0, x + 440.0, 364.0))
            );
            doc.delete(a);
            assert_eq!(
                doc.elements().bounds(),
                Some(Rect::new(x + 300.0, 100.0, x + 440.0, 164.0))
            );
            doc.delete(b);
            assert_eq!(doc.elements().bounds(), None);
        }
    }
    #[test]
    fn vertical_reverse_and_resized_connections_use_real_outlines() {
        let mut d = Document::new();
        let a = d.alloc_id();
        let b = d.alloc_id();
        for (id, kind, bounds) in [
            (a, ShapeKind::Ellipse, Rect::new(100.0, 100.0, 244.0, 204.0)),
            (b, ShapeKind::Diamond, Rect::new(102.0, 350.0, 242.0, 470.0)),
        ] {
            d.add(Element {
                id,
                name: String::new(),
                kind: ElementKind::Shape {
                    kind,
                    bounds,
                    text: String::new(),
                    text_runs: Vec::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        let resolved = |store: &ElementStore, a, b| {
            store
                .arrow_points(
                    crate::ArrowEndpoint::Bound(a),
                    crate::ArrowEndpoint::Bound(b),
                )
                .unwrap_or((
                    Point::new(f64::NAN, f64::NAN),
                    Point::new(f64::NAN, f64::NAN),
                ))
        };
        assert_eq!(
            resolved(d.elements(), a, b),
            (Point::new(172.0, 204.0), Point::new(172.0, 350.0))
        );
        assert_eq!(
            resolved(d.elements(), b, a),
            (Point::new(172.0, 350.0), Point::new(172.0, 204.0))
        );
        if let Some(Element {
            kind: ElementKind::Shape { bounds, .. },
            ..
        }) = d.elements_mut().get_mut(a)
        {
            *bounds = Rect::new(100.0, 100.0, 244.0, 300.0);
        }
        assert_eq!(
            resolved(d.elements(), a, b),
            (Point::new(172.0, 300.0), Point::new(172.0, 350.0))
        );
        if let Some(Element {
            kind: ElementKind::Shape { bounds, .. },
            ..
        }) = d.elements_mut().get_mut(b)
        {
            *bounds = Rect::new(102.0, 140.0, 242.0, 260.0);
        }
        let (start, end) = resolved(d.elements(), a, b);
        assert_eq!(start, end);
        assert!(start.x.is_finite() && start.y.is_finite());
    }

    #[test]
    fn shared_member_metadata_is_cleaned_on_replace_remove_and_invalid_mark() {
        let mut doc = Document::new();
        let mut add_shape = |bounds: Rect| {
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: String::new(),
                kind: ElementKind::Shape {
                    kind: ShapeKind::Rect,
                    bounds,
                    text: String::new(),
                    text_runs: Vec::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
            id
        };
        let source = add_shape(Rect::new(0.0, 0.0, 200.0, 100.0));
        let target = add_shape(Rect::new(400.0, 0.0, 500.0, 100.0));
        let fixed = ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(1.0, 0.0),
        };
        let mut arrows = Vec::new();
        for _ in 0..2 {
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: String::new(),
                kind: ElementKind::Arrow {
                    start: fixed,
                    end: ArrowEndpoint::Bound(target),
                    label: String::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
            doc.elements_mut().mark_shared_arrow_start(id);
            arrows.push(id);
        }
        assert!(doc.elements().shared_members_are_consistent());
        assert!(doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(doc.elements().arrow_start_is_shared(arrows[1]));

        // 用普通 Fixed 箭头替换同编号元素时，旧共享登记必须清除。
        doc.add(Element {
            id: arrows[1],
            name: String::new(),
            kind: ElementKind::Arrow {
                start: ArrowEndpoint::Fixed {
                    target: source,
                    direction: Point::new(0.0, 1.0),
                },
                end: ArrowEndpoint::Bound(target),
                label: String::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        assert!(!doc.elements().arrow_start_is_shared(arrows[1]));
        assert!(doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(doc.elements().shared_members_are_consistent());

        // 直接删除源形状时，引用它的运行时成员不能残留。
        doc.elements_mut().mark_shared_arrow_start(arrows[1]);
        assert!(doc.elements().shared_members_are_consistent());
        assert!(doc.elements_mut().remove(source).is_some());
        assert!(!doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(!doc.elements().arrow_start_is_shared(arrows[1]));
        assert!(doc.elements().shared_members_are_consistent());

        // 源形状不存在时再次登记也必须被拒绝，不能留下悬空成员。
        doc.elements_mut().mark_shared_arrow_start(arrows[0]);
        assert!(!doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(doc.elements().shared_members_are_consistent());
    }
}
