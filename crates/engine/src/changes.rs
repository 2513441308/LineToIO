use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

use lineto_doc::{ArrowEndpoint, Document, ElementId, ElementKind};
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
            invalidated.extend(old_members.iter().chain(new_members).copied());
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

    pub(crate) fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.modified.is_empty()
            && self.relations_changed.is_empty()
            && !self.order_changed
            && !self.settings_changed
            && !self.replaced
    }
}
