use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

use lineto_doc::{ArrowEndpoint, Document, ElementId, ElementKind, ElementStore, LayerId};
use lineto_log::DocVersion;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(u64);

impl SessionId {
    pub(crate) fn allocate() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Numeric object IDs are local to this session and document generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeSet {
    pub session: SessionId,
    pub before: DocVersion,
    pub after: DocVersion,
    pub added: Vec<ElementId>,
    pub removed: Vec<ElementId>,
    pub modified: Vec<ElementId>,
    /// A surviving object changed its position in the drawing sequence.
    pub order_changed: bool,
    /// Layer definitions whose existence, properties or relative order changed.
    pub layers_changed: Vec<LayerId>,
    pub layer_order_changed: bool,
    /// Objects moved between layers without changing their element records.
    pub layer_membership_changed: Vec<ElementId>,
    pub settings_changed: bool,
    pub relations_changed: Vec<ElementId>,
    /// Includes objects with unchanged records whose derived route or clip may change.
    pub invalidated: Vec<ElementId>,
    pub replaced: bool,
}

impl ChangeSet {
    pub(crate) fn new(session: SessionId, before: DocVersion, after: DocVersion) -> Self {
        Self {
            session,
            before,
            after,
            added: Vec::new(),
            removed: Vec::new(),
            modified: Vec::new(),
            order_changed: false,
            layers_changed: Vec::new(),
            layer_order_changed: false,
            layer_membership_changed: Vec::new(),
            settings_changed: false,
            relations_changed: Vec::new(),
            invalidated: Vec::new(),
            replaced: before.generation != after.generation,
        }
    }

    pub(crate) fn compare(&mut self, before: &Document, after: &Document) {
        self.settings_changed = before.settings() != after.settings();
        let (old, new) = (before.elements(), after.elements());
        let mut invalidated = BTreeSet::new();
        let mut relations = BTreeSet::new();
        let mut anchor_changes = BTreeSet::new();
        let mut shared_sources = BTreeSet::new();
        let shared_ids: BTreeSet<_> = old.changed_shared_starts(new).collect();
        let candidates: BTreeSet<_> = old
            .changed_block_ids(new)
            .chain(shared_ids.iter().copied())
            .collect();
        if !old.shares_structure_with(new) {
            self.compare_structure(old, new, &mut relations, &mut invalidated);
        }
        let endpoints = |kind: &ElementKind| match kind {
            ElementKind::Arrow { start, end, .. } => Some((*start, *end)),
            _ => None,
        };
        for id in candidates {
            let (a, b) = (old.get(id), new.get(id));
            if a.is_some() && b.is_some() && old.position(id) != new.position(id) {
                self.order_changed = true;
                for store in [old, new] {
                    if store.arrow_start_is_shared(id)
                        && let Some((start, _)) = store.get(id).and_then(|e| endpoints(&e.kind))
                        && let Some(source) = start.binding()
                    {
                        shared_sources.insert(source);
                    }
                }
            }
            match (a, b) {
                (None, Some(_)) => self.added.push(id),
                (Some(_), None) => self.removed.push(id),
                (Some(a), Some(b)) if a != b => self.modified.push(id),
                _ if !shared_ids.contains(&id) => continue,
                _ => {}
            }
            invalidated.insert(id);
            let from = a.and_then(|e| endpoints(&e.kind));
            let to = b.and_then(|e| endpoints(&e.kind));
            if from != to || shared_ids.contains(&id) {
                relations.insert(id);
                for pair in [from, to].into_iter().flatten() {
                    for target in [pair.0, pair.1]
                        .into_iter()
                        .filter_map(ArrowEndpoint::binding)
                    {
                        anchor_changes.insert(target);
                    }
                }
            }
            let shape = |e: &lineto_doc::Element| match e.kind {
                ElementKind::Shape { kind, bounds, .. } => {
                    Some((kind, bounds, e.style.corner_radius))
                }
                _ => None,
            };
            if a.and_then(shape) != b.and_then(shape) {
                anchor_changes.insert(id);
            }
            fn members(element: Option<&lineto_doc::Element>) -> &[ElementId] {
                match element.map(|e| &e.kind) {
                    Some(ElementKind::Frame { members, .. }) => members,
                    _ => &[],
                }
            }
            let (old_members, new_members) = (members(a), members(b));
            if old_members != new_members {
                relations.insert(id);
                let old_members: BTreeSet<_> = old_members.iter().copied().collect();
                let new_members: BTreeSet<_> = new_members.iter().copied().collect();
                relations.extend(old_members.symmetric_difference(&new_members).copied());
            }
            if !old_members.is_empty() || !new_members.is_empty() {
                invalidated.extend(old.with_descendants(old_members));
                invalidated.extend(new.with_descendants(new_members));
            }
            if a.map(|e| e.locked) != b.map(|e| e.locked) {
                invalidated.extend(new.with_descendants(&[id]));
            }
        }
        for target in anchor_changes {
            for store in [old, new] {
                for id in store.arrows_bound_to(target) {
                    invalidated.insert(id);
                    if store.arrow_start_is_shared(id)
                        && let Some((start, _)) = store.get(id).and_then(|e| endpoints(&e.kind))
                        && let Some(source) = start.binding()
                    {
                        shared_sources.insert(source);
                    }
                }
            }
        }
        for source in shared_sources {
            invalidated.extend(
                new.arrows_bound_to(source)
                    .filter(|&id| new.arrow_start_is_shared(id)),
            );
        }
        self.relations_changed = relations.into_iter().collect();
        self.invalidated = invalidated.into_iter().collect();
    }

    fn compare_structure(
        &mut self,
        old: &ElementStore,
        new: &ElementStore,
        relations: &mut BTreeSet<ElementId>,
        invalidated: &mut BTreeSet<ElementId>,
    ) {
        let layers: BTreeSet<_> = old
            .layers()
            .iter()
            .chain(new.layers())
            .map(|layer| layer.id)
            .collect();
        let old_order: Vec<_> = old
            .layers()
            .iter()
            .map(|layer| layer.id)
            .filter(|&id| new.layer(id).is_some())
            .collect();
        let new_order: Vec<_> = new
            .layers()
            .iter()
            .map(|layer| layer.id)
            .filter(|&id| old.layer(id).is_some())
            .collect();
        self.layer_order_changed = old_order != new_order;
        self.order_changed |= self.layer_order_changed;
        let mut presentation = BTreeSet::new();
        let reordered: BTreeSet<_> = old_order
            .iter()
            .zip(&new_order)
            .filter(|(a, b)| a != b)
            .flat_map(|(&a, &b)| [a, b])
            .collect();
        for id in layers {
            let (before, after) = (old.layer(id), new.layer(id));
            let reordered = reordered.contains(&id);
            if before != after || reordered {
                self.layers_changed.push(id);
            }
            let state = |layer: Option<&lineto_doc::DocumentLayer>| {
                layer.map(|layer| (layer.visible, layer.locked))
            };
            if state(before) != state(after) || reordered {
                presentation.insert(id);
            }
        }
        let objects: BTreeSet<_> = old
            .layer_assignments()
            .chain(new.layer_assignments())
            .map(|(id, _)| id)
            .collect();
        for id in objects {
            if old.get(id).is_some()
                && new.get(id).is_some()
                && old.element_layer(id) != new.element_layer(id)
            {
                self.layer_membership_changed.push(id);
                self.order_changed = true;
                invalidated.insert(id);
                invalidated.extend(old.arrows_bound_to(id));
                invalidated.extend(new.arrows_bound_to(id));
            }
        }
        if !presentation.is_empty() {
            for store in [old, new] {
                for element in store.iter() {
                    let affected = presentation.contains(&store.element_layer(element.id))
                        || matches!(element.kind, ElementKind::Arrow { start, end, .. }
                            if [start, end].into_iter().filter_map(ArrowEndpoint::binding)
                                .any(|id| presentation.contains(&store.element_layer(id))));
                    if affected {
                        invalidated.insert(element.id);
                    }
                }
            }
        }
        let outlined: BTreeSet<_> = old
            .outlines()
            .chain(new.outlines())
            .map(|(id, _)| id)
            .collect();
        for id in outlined {
            if old.outline_vertices(id) != new.outline_vertices(id) {
                relations.insert(id);
                invalidated.insert(id);
                invalidated.extend(old.arrows_bound_to(id));
                invalidated.extend(new.arrows_bound_to(id));
            }
        }
        let children: BTreeSet<_> = old
            .container_links()
            .chain(new.container_links())
            .map(|(child, _)| child)
            .collect();
        for child in children {
            let (before, after) = (old.container_of(child), new.container_of(child));
            if before != after {
                relations.insert(child);
                relations.extend(before.into_iter().chain(after));
                invalidated.extend(old.with_descendants(&[child]));
                invalidated.extend(new.with_descendants(&[child]));
            }
        }
        let grouped: BTreeSet<_> = old
            .groups()
            .chain(new.groups())
            .flat_map(|members| members.iter().copied())
            .collect();
        for id in grouped {
            if old.group_of(id) != new.group_of(id) {
                relations.insert(id);
                invalidated.insert(id);
            }
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.modified.is_empty()
            && self.relations_changed.is_empty()
            && self.layers_changed.is_empty()
            && self.layer_membership_changed.is_empty()
            && !self.layer_order_changed
            && !self.order_changed
            && !self.settings_changed
            && !self.replaced
    }
}
