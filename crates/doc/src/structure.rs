//! Formal layers and typed, non-clipping containment. Legacy frames keep their own clipping rules.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

#[path = "groups.rs"]
mod groups;

use crate::{Element, ElementId, ElementKind, ElementStore};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayerId(pub u64);

impl LayerId {
    pub const DEFAULT: Self = Self(0);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLayer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

impl DocumentLayer {
    fn default_layer() -> Self {
        Self {
            id: LayerId::DEFAULT,
            name: "默认图层".into(),
            visible: true,
            locked: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentRelation {
    Frame(ElementId),
    Container(ElementId),
}

impl ParentRelation {
    pub fn id(self) -> ElementId {
        match self {
            Self::Frame(id) | Self::Container(id) => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Structure {
    pub(crate) outlines: BTreeMap<ElementId, Arc<[lineto_geom::Point]>>,
    groups: groups::Groups,
    layers: Vec<DocumentLayer>,
    next_layer: u64,
    membership: BTreeMap<ElementId, LayerId>,
    parents: BTreeMap<ElementId, ElementId>,
    children: BTreeMap<ElementId, BTreeSet<ElementId>>,
}

impl Default for Structure {
    fn default() -> Self {
        Self {
            outlines: BTreeMap::new(),
            groups: groups::Groups::default(),
            layers: vec![DocumentLayer::default_layer()],
            next_layer: 1,
            membership: BTreeMap::new(),
            parents: BTreeMap::new(),
            children: BTreeMap::new(),
        }
    }
}

impl Structure {
    fn link(&mut self, child: ElementId, parent: Option<ElementId>) {
        if let Some(old) = self.parents.remove(&child)
            && let Some(children) = self.children.get_mut(&old)
        {
            children.remove(&child);
            if children.is_empty() {
                self.children.remove(&old);
            }
        }
        if let Some(parent) = parent {
            self.parents.insert(child, parent);
            self.children.entry(parent).or_default().insert(child);
        }
    }

    pub(crate) fn forget(&mut self, id: ElementId) {
        self.outlines.remove(&id);
        self.groups.forget(id);
        self.membership.remove(&id);
        self.link(id, None);
        if let Some(children) = self.children.remove(&id) {
            for child in children {
                self.parents.remove(&child);
            }
        }
    }
}

fn name_valid(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control)
}

fn can_contain(element: &Element) -> bool {
    matches!(
        element.kind,
        ElementKind::Shape { .. }
            | ElementKind::Text { .. }
            | ElementKind::Image { .. }
            | ElementKind::Webpage { .. }
    )
}

fn validate_acyclic(parents: &BTreeMap<ElementId, ElementId>) -> Result<(), &'static str> {
    let mut finished = BTreeSet::new();
    let mut active = BTreeSet::new();
    let mut chain = Vec::new();
    for &child in parents.keys() {
        let mut at = child;
        while let Some(&parent) = parents.get(&at) {
            if finished.contains(&at) {
                break;
            }
            if !active.insert(at) {
                return Err("cyclic_parent");
            }
            chain.push(at);
            at = parent;
        }
        for id in chain.drain(..) {
            active.remove(&id);
            finished.insert(id);
        }
    }
    Ok(())
}

impl ElementStore {
    /// Install complete persisted layer and container metadata after loading the elements.
    /// Existing element and frame order are unchanged. Loading preserves locked layers
    /// without replaying editing commands. Invalid metadata leaves the store untouched.
    pub fn restore_persisted_structure(
        &mut self,
        layers: Vec<DocumentLayer>,
        assignments: &[(ElementId, LayerId)],
        container_links: &[(ElementId, ElementId)],
    ) -> Result<(), &'static str> {
        let mut layer_ids = BTreeSet::new();
        for layer in &layers {
            if !name_valid(&layer.name) {
                return Err("invalid_layer_name");
            }
            if !layer_ids.insert(layer.id) {
                return Err("duplicate_layer");
            }
        }
        if !layer_ids.contains(&LayerId::DEFAULT) {
            return Err("missing_default_layer");
        }
        let mut next = Structure {
            outlines: self.structure.outlines.clone(),
            groups: self.structure.groups.clone(),
            next_layer: layer_ids
                .last()
                .ok_or("missing_default_layer")?
                .0
                .saturating_add(1),
            layers,
            membership: BTreeMap::new(),
            parents: BTreeMap::new(),
            children: BTreeMap::new(),
        };
        for &(element, layer) in assignments {
            if self.get(element).is_none() || !layer_ids.contains(&layer) {
                return Err("invalid_layer_assignment");
            }
            if next.membership.insert(element, layer).is_some() {
                return Err("duplicate_layer_assignment");
            }
        }
        next.membership
            .retain(|_, layer| *layer != LayerId::DEFAULT);
        let layer_of = |id| {
            next.membership
                .get(&id)
                .copied()
                .unwrap_or(LayerId::DEFAULT)
        };
        if self
            .groups()
            .any(|group| group.iter().any(|&id| layer_of(id) != layer_of(group[0])))
        {
            return Err("cross_layer_group");
        }
        let mut framed = BTreeSet::new();
        for element in self.iter() {
            if let ElementKind::Frame { members, .. } = &element.kind {
                for &child in members {
                    if !self
                        .get(child)
                        .is_some_and(|e| !matches!(e.kind, ElementKind::Frame { .. }))
                        || !framed.insert(child)
                    {
                        return Err("invalid_frame");
                    }
                    if layer_of(child) != layer_of(element.id) {
                        return Err("cross_layer_parent");
                    }
                }
            }
        }
        for &(child, parent) in container_links {
            if !self
                .get(child)
                .is_some_and(|e| !matches!(e.kind, ElementKind::Frame { .. }))
                || !self.get(parent).is_some_and(can_contain)
            {
                return Err("invalid_container");
            }
            if framed.contains(&child) || next.parents.insert(child, parent).is_some() {
                return Err("multiple_parents");
            }
            if layer_of(child) != layer_of(parent) {
                return Err("cross_layer_parent");
            }
        }
        // Frames cannot be children in either relation. Only generic links can form cycles.
        validate_acyclic(&next.parents)?;
        for (&child, &parent) in &next.parents {
            next.children.entry(parent).or_default().insert(child);
        }
        self.structure = Arc::new(next);
        Ok(())
    }

    pub fn layers(&self) -> &[DocumentLayer] {
        &self.structure.layers
    }

    pub fn layer(&self, id: LayerId) -> Option<&DocumentLayer> {
        self.layers().iter().find(|layer| layer.id == id)
    }

    pub fn element_layer(&self, element: ElementId) -> LayerId {
        self.structure
            .membership
            .get(&element)
            .copied()
            .unwrap_or(LayerId::DEFAULT)
    }

    pub fn container_links(&self) -> impl Iterator<Item = (ElementId, ElementId)> + '_ {
        self.structure
            .parents
            .iter()
            .map(|(&child, &parent)| (child, parent))
    }

    pub fn layer_assignments(&self) -> impl Iterator<Item = (ElementId, LayerId)> + '_ {
        self.structure
            .membership
            .iter()
            .map(|(&element, &layer)| (element, layer))
    }

    pub fn shares_structure_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.structure, &other.structure)
    }

    /// Only the implicit, untouched layer and legacy frame relations fit v1–v8.
    pub fn has_extended_structure(&self) -> bool {
        !self.structure.parents.is_empty()
            || !self.structure.membership.is_empty()
            || self.layers() != [DocumentLayer::default_layer()]
    }

    pub fn create_layer(&mut self, name: String) -> Result<LayerId, &'static str> {
        if !name_valid(&name) {
            return Err("invalid_layer_name");
        }
        let next = self
            .structure
            .next_layer
            .checked_add(1)
            .ok_or("layer_ids_exhausted")?;
        let id = LayerId(self.structure.next_layer);
        let structure = Arc::make_mut(&mut self.structure);
        structure.next_layer = next;
        structure.layers.push(DocumentLayer {
            id,
            name,
            visible: true,
            locked: false,
        });
        Ok(id)
    }

    pub fn set_layer(&mut self, layer: DocumentLayer) -> Result<(), &'static str> {
        let Some(index) = self.layer_position(layer.id) else {
            return Err("missing_layer");
        };
        if !name_valid(&layer.name) {
            return Err("invalid_layer_name");
        }
        if self.layers()[index] == layer {
            return Err("unchanged");
        }
        Arc::make_mut(&mut self.structure).layers[index] = layer;
        Ok(())
    }

    pub fn layer_position(&self, id: LayerId) -> Option<usize> {
        self.layers().iter().position(|layer| layer.id == id)
    }

    pub fn reorder_layer(&mut self, id: LayerId, to: usize) -> Result<(), &'static str> {
        let from = self.layer_position(id).ok_or("missing_layer")?;
        if to >= self.layers().len() {
            return Err("invalid_layer_order");
        }
        if to == from {
            return Err("unchanged");
        }
        let layers = &mut Arc::make_mut(&mut self.structure).layers;
        let layer = layers.remove(from);
        layers.insert(to, layer);
        Ok(())
    }

    pub fn remove_layer(&mut self, id: LayerId) -> Result<(), &'static str> {
        if id == LayerId::DEFAULT {
            return Err("default_layer");
        }
        let index = self.layer_position(id).ok_or("missing_layer")?;
        if self.structure.membership.values().any(|&layer| layer == id) {
            return Err("layer_not_empty");
        }
        Arc::make_mut(&mut self.structure).layers.remove(index);
        Ok(())
    }

    pub fn container_of(&self, id: ElementId) -> Option<ElementId> {
        self.structure.parents.get(&id).copied()
    }

    pub fn parent_of(&self, id: ElementId) -> Option<ParentRelation> {
        self.container_of(id)
            .map(ParentRelation::Container)
            .or_else(|| {
                self.frame_of(id)
                    .map(|(frame, _)| ParentRelation::Frame(frame))
            })
    }

    pub fn children_of(&self, id: ElementId) -> impl Iterator<Item = ElementId> + '_ {
        let frame_members = self
            .get(id)
            .and_then(|e| match &e.kind {
                ElementKind::Frame { members, .. } => Some(members.as_slice()),
                _ => None,
            })
            .unwrap_or(&[]);
        frame_members.iter().copied().chain(
            self.structure
                .children
                .get(&id)
                .into_iter()
                .flatten()
                .copied(),
        )
    }

    /// Breadth-first expansion preserves the caller's roots and never visits an object twice.
    pub fn with_descendants(&self, roots: &[ElementId]) -> Vec<ElementId> {
        self.expand_relationships(roots, false)
    }

    pub fn groups_with_descendants(&self, roots: &[ElementId]) -> Vec<ElementId> {
        self.expand_relationships(roots, true)
    }

    fn expand_relationships(&self, roots: &[ElementId], include_groups: bool) -> Vec<ElementId> {
        let mut queue: VecDeque<_> = roots.iter().copied().collect();
        let mut seen = BTreeSet::new();
        let mut groups_seen = BTreeSet::new();
        let mut result = Vec::new();
        while let Some(id) = queue.pop_front() {
            if seen.insert(id) {
                result.push(id);
                queue.extend(self.children_of(id));
                if include_groups
                    && let Some(group) = self.group_of(id)
                    && groups_seen.insert(group[0])
                {
                    queue.extend(group.iter().copied());
                }
            }
        }
        result
    }

    /// The existing object is the container anchor; no implicit clipping or new shape kind.
    pub fn set_container(
        &mut self,
        child: ElementId,
        parent: Option<ElementId>,
    ) -> Result<(), &'static str> {
        self.set_container_impl(child, parent, true)
    }

    fn set_container_impl(
        &mut self,
        child: ElementId,
        parent: Option<ElementId>,
        check_locks: bool,
    ) -> Result<(), &'static str> {
        let child_element = self.get(child).ok_or("missing_target")?;
        if self.container_of(child) == parent {
            return Err("unchanged");
        }
        if check_locks && self.is_locked(child) {
            return Err("locked");
        }
        if let Some(parent) = parent {
            let parent_element = self.get(parent).ok_or("missing_target")?;
            if !can_contain(parent_element)
                || matches!(child_element.kind, ElementKind::Frame { .. })
            {
                return Err("invalid_container");
            }
            if self.parent_of(child).is_some() {
                return Err("multiple_parents");
            }
            if self.element_layer(child) != self.element_layer(parent) {
                return Err("cross_layer_parent");
            }
            if check_locks && self.is_locked(parent) {
                return Err("locked");
            }
            let mut at = Some(parent);
            while let Some(id) = at {
                if id == child {
                    return Err("cyclic_parent");
                }
                at = self.parent_of(id).map(ParentRelation::id);
            }
        }
        Arc::make_mut(&mut self.structure).link(child, parent);
        Ok(())
    }

    /// Moves complete subtrees. Moving a child alone cannot tear its parent edge.
    pub fn move_to_layer(
        &mut self,
        roots: &[ElementId],
        destination: LayerId,
    ) -> Result<Vec<ElementId>, &'static str> {
        if self.layer(destination).ok_or("missing_layer")?.locked {
            return Err("locked_layer");
        }
        if roots.is_empty() {
            return Err("missing_target");
        }
        let targets = self.groups_with_descendants(roots);
        let selected: BTreeSet<_> = targets.iter().copied().collect();
        for &id in &targets {
            if self.get(id).is_none() {
                return Err("missing_target");
            }
            if self.is_locked(id) {
                return Err("locked");
            }
            if self.parent_of(id).is_some_and(|parent| {
                let parent = parent.id();
                !selected.contains(&parent) && self.element_layer(parent) != destination
            }) {
                return Err("cross_layer_parent");
            }
        }
        let changed: Vec<_> = targets
            .into_iter()
            .filter(|&id| self.element_layer(id) != destination)
            .collect();
        if changed.is_empty() {
            return Err("unchanged");
        }
        let membership = &mut Arc::make_mut(&mut self.structure).membership;
        for &id in &changed {
            if destination == LayerId::DEFAULT {
                membership.remove(&id);
            } else {
                membership.insert(id, destination);
            }
        }
        Ok(changed)
    }

    /// Restore relationship metadata for a complete fragment of newly inserted objects.
    /// Preserve the source object flags; ordinary editing still honors those locks.
    pub fn restore_fragment_structure(
        &mut self,
        ids: &[ElementId],
        links: &[(ElementId, ElementId)],
        layer: LayerId,
    ) -> Result<(), &'static str> {
        if self.layer(layer).is_none() {
            return Err("missing_layer");
        }
        if layer == LayerId::DEFAULT && links.is_empty() {
            return self
                .valid_relationships()
                .then_some(())
                .ok_or("invalid_relationships");
        }
        let mut next = self.clone();
        let ids: BTreeSet<_> = ids.iter().copied().collect();
        for &id in &ids {
            if self.get(id).is_none() {
                return Err("missing_target");
            }
            if layer != LayerId::DEFAULT {
                Arc::make_mut(&mut next.structure)
                    .membership
                    .insert(id, layer);
            }
        }
        for &(child, parent) in links {
            if !ids.contains(&child) || !ids.contains(&parent) {
                return Err("invalid_container");
            }
            next.set_container_impl(child, Some(parent), false)?;
        }
        if !next.valid_relationships() {
            return Err("invalid_relationships");
        }
        *self = next;
        Ok(())
    }

    pub fn valid_relationships(&self) -> bool {
        self.valid_frames()
            && self
                .layer_assignments()
                .all(|(id, layer)| self.get(id).is_some() && self.layer(layer).is_some())
            && self.container_links().all(|(child, parent)| {
                self.get(child)
                    .is_some_and(|e| !matches!(e.kind, ElementKind::Frame { .. }))
                    && self.get(parent).is_some_and(can_contain)
                    && self.frame_of(child).is_none()
                    && self.element_layer(child) == self.element_layer(parent)
            })
            && (!self.has_extended_structure()
                || self.frames_topmost_first().all(|(frame, _)| {
                    self.children_of(frame)
                        .all(|child| self.element_layer(child) == self.element_layer(frame))
                }))
    }

    pub fn layer_is_visible(&self, id: ElementId) -> bool {
        self.layer(self.element_layer(id))
            .is_some_and(|layer| layer.visible)
    }

    pub fn is_visible(&self, element: &Element) -> bool {
        self.layer_is_visible(element.id)
            && match element.kind {
                ElementKind::Arrow { start, end, .. } => [start, end]
                    .into_iter()
                    .filter_map(|end| end.binding())
                    .all(|id| self.layer_is_visible(id)),
                _ => true,
            }
    }

    /// Layer locks prohibit editing; a generic container's object lock protects descendants.
    /// A legacy frame lock keeps its original non-inheriting behavior.
    pub fn is_locked(&self, id: ElementId) -> bool {
        self.get(id).is_some_and(|e| e.locked) || self.has_inherited_lock(id)
    }

    pub fn has_inherited_lock(&self, id: ElementId) -> bool {
        if self
            .layer(self.element_layer(id))
            .is_some_and(|layer| layer.locked)
        {
            return true;
        }
        let mut current = self.container_of(id);
        while let Some(id) = current {
            if self.get(id).is_some_and(|element| element.locked) {
                return true;
            }
            current = self.container_of(id);
        }
        false
    }

    /// A stable visible sequence, without sorting ordinary single-layer documents.
    pub fn visible_in_draw_order(&self) -> impl DoubleEndedIterator<Item = &Element> {
        let mut sorted = Vec::new();
        let direct = match self.layers() {
            [layer] => layer.visible.then(|| self.iter()),
            _ => {
                sorted.extend(self.iter().filter(|element| self.is_visible(element)));
                sorted.sort_by_key(|e| self.layer_position(self.element_layer(e.id)));
                None
            }
        };
        direct.into_iter().flatten().chain(sorted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, ShapeKind, Style};
    use lineto_geom::Rect;

    fn shape(doc: &mut Document) -> ElementId {
        let id = doc.alloc_id();
        doc.add(Element {
            id,
            name: String::new(),
            kind: ElementKind::Shape {
                kind: ShapeKind::Rect,
                bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
                text: String::new(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        id
    }

    #[test]
    fn persisted_structure_preserves_order_ids_and_locked_layers() -> Result<(), &'static str> {
        let mut doc = Document::new();
        let root = shape(&mut doc);
        let child = shape(&mut doc);
        let layer = DocumentLayer {
            id: LayerId((1 << 53) + 1),
            name: "锁定的隐藏图层".into(),
            visible: false,
            locked: true,
        };
        let layers = vec![layer.clone(), DocumentLayer::default_layer()];
        let store = doc.elements_mut();
        store.restore_persisted_structure(
            layers.clone(),
            &[(root, layer.id), (child, layer.id)],
            &[(child, root)],
        )?;
        assert_eq!(store.layers(), layers);
        assert_eq!(store.element_layer(child), layer.id);
        assert_eq!(
            store.parent_of(child),
            Some(ParentRelation::Container(root))
        );
        assert!(store.is_locked(root));
        assert!(store.visible_in_draw_order().next().is_none());
        assert_eq!(
            store.create_layer("新图层".into())?,
            LayerId(layer.id.0 + 1)
        );
        Ok(())
    }

    #[test]
    fn persisted_structure_rejects_invalid_bulk_edits_atomically() -> Result<(), &'static str> {
        let mut doc = Document::new();
        let a = shape(&mut doc);
        let b = shape(&mut doc);
        let c = shape(&mut doc);
        let store = doc.elements_mut();
        let layer = store.create_layer("既有图层".into())?;
        store.move_to_layer(&[c], layer)?;
        let old = store.clone();
        let layers = store.layers().to_vec();
        assert_eq!(
            store.restore_persisted_structure(layers.clone(), &[], &[(a, b), (b, a)],),
            Err("cyclic_parent")
        );
        assert_eq!(
            store.restore_persisted_structure(layers.clone(), &[(b, layer)], &[(a, b)],),
            Err("cross_layer_parent")
        );
        assert_eq!(
            store.restore_persisted_structure(
                layers.clone(),
                &[(b, LayerId::DEFAULT), (b, layer)],
                &[],
            ),
            Err("duplicate_layer_assignment")
        );
        assert_eq!(
            store.restore_persisted_structure(layers.clone(), &[], &[(a, b), (a, c)],),
            Err("multiple_parents")
        );
        assert_eq!(
            store.restore_persisted_structure(vec![layers[1].clone()], &[], &[],),
            Err("missing_default_layer")
        );
        assert!(store.shares_structure_with(&old));
        assert_eq!(store.element_layer(c), layer);
        assert_eq!(store.container_of(a), None);
        Ok(())
    }

    #[test]
    fn persisted_structure_validates_frames_and_deep_container_chains() -> Result<(), &'static str>
    {
        let mut doc = Document::new();
        let ids: Vec<_> = (0..2048).map(|_| shape(&mut doc)).collect();
        let (&leaf, &root) = (ids.first().ok_or("leaf")?, ids.last().ok_or("root")?);
        let frame = doc.alloc_id();
        let clip = Rect::new(0.0, 0.0, 25.0, 25.0);
        doc.add(Element {
            id: frame,
            name: "画框".into(),
            kind: ElementKind::Frame {
                bounds: clip,
                members: vec![root],
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        let store = doc.elements_mut();
        let layer = store.create_layer("另一个图层".into())?;
        let layers = store.layers().to_vec();
        let mut links: Vec<_> = ids.windows(2).map(|pair| (pair[0], pair[1])).collect();
        store.restore_persisted_structure(layers.clone(), &[], &links)?;
        assert_eq!(store.clip_of(leaf), Some(clip));
        let live = store.clone();
        assert_eq!(
            store.restore_persisted_structure(layers.clone(), &[(frame, layer)], &links),
            Err("cross_layer_parent"),
        );
        links.push((root, leaf));
        assert_eq!(
            store.restore_persisted_structure(layers, &[], &links),
            Err("multiple_parents"),
        );
        assert!(store.shares_structure_with(&live));
        assert_eq!(store.parent_of(root), Some(ParentRelation::Frame(frame)));
        assert_eq!(store.clip_of(leaf), Some(clip));
        Ok(())
    }

    #[test]
    fn layer_and_parent_rules_reject_invalid_graphs_without_mutation() -> Result<(), &'static str> {
        let mut doc = Document::new();
        let a = shape(&mut doc);
        let b = shape(&mut doc);
        let c = shape(&mut doc);
        let other = shape(&mut doc);
        let missing = ElementId(999);
        let store = doc.elements_mut();
        assert_eq!(store.layers()[0].id, LayerId::DEFAULT);
        assert!(!store.has_extended_structure());
        assert_eq!(store.set_container(a, Some(a)), Err("cyclic_parent"));
        assert_eq!(store.set_container(a, Some(missing)), Err("missing_target"));
        store.set_container(b, Some(a))?;
        store.set_container(c, Some(b))?;
        assert_eq!(store.set_container(a, Some(c)), Err("cyclic_parent"));
        assert_eq!(store.set_container(b, Some(other)), Err("multiple_parents"));
        let layer = store.create_layer("图注".into())?;
        assert_eq!(store.move_to_layer(&[b], layer), Err("cross_layer_parent"));
        assert_eq!(store.move_to_layer(&[a, b], layer)?, vec![a, b, c]);
        assert_eq!(store.remove_layer(layer), Err("layer_not_empty"));
        assert_eq!(
            store.set_container(other, Some(c)),
            Err("cross_layer_parent")
        );
        assert!(store.valid_relationships());
        assert_eq!(store.parent_of(c), Some(ParentRelation::Container(b)));
        assert_eq!(store.with_descendants(&[a, c]), vec![a, c, b]);
        assert_eq!(store.element_layer(c), layer);
        store.move_to_layer(&[a], LayerId::DEFAULT)?;
        store.remove_layer(layer)?;
        let fresh = store.create_layer("图注".into())?;
        assert_ne!(layer, fresh);
        assert_eq!(store.element_layer(b), LayerId::DEFAULT);
        Ok(())
    }
}
