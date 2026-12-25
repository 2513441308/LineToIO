use super::{PlannedCommand, SelectionChange, Session, offset_rect, planned, valid_frame_bounds};
use lineto_doc::{ArrowEndpoint, Document, Element, ElementId, ElementKind, LayerId};
use std::collections::HashSet;

/// A clipboard snapshot. Layer IDs are deliberately not copied between documents.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DocumentFragment {
    elements: Vec<Element>,
    pub(super) containers: Vec<(ElementId, ElementId)>,
    pub(super) groups: Vec<Vec<ElementId>>,
    pub(super) outlines: Vec<(ElementId, Vec<lineto_geom::Point>)>,
}

impl std::ops::Deref for DocumentFragment {
    type Target = [Element];
    fn deref(&self) -> &[Element] {
        &self.elements
    }
}

impl DocumentFragment {
    /// Make a standalone snapshot with only relationships inside this fragment.
    fn into_document(self) -> Result<Document, &'static str> {
        let mut doc = Document::new();
        let ids: Vec<_> = self.elements.iter().map(|element| element.id).collect();
        let included: HashSet<_> = ids.iter().copied().collect();
        for mut element in self.elements {
            if let ElementKind::Frame { members, .. } = &mut element.kind {
                members.retain(|id| included.contains(id));
            }
            doc.reserve_ids_above(element.id);
            doc.add(element);
        }
        let store = doc.elements_mut();
        store.restore_fragment_structure(&ids, &self.containers, LayerId::DEFAULT)?;
        for group in self.groups {
            store.restore_group(group)?;
        }
        for (id, points) in self.outlines {
            store.restore_outline(id, points)?;
        }
        Ok(doc)
    }

    /// Read the complete contents of a standalone fragment in drawing order.
    pub fn from_document(doc: &Document) -> Self {
        let store = doc.elements();
        Self {
            elements: store.iter().cloned().collect(),
            containers: store.container_links().collect(),
            groups: store.groups().map(<[_]>::to_vec).collect(),
            outlines: store
                .outlines()
                .map(|(id, points)| (id, points.to_vec()))
                .collect(),
        }
    }
}

impl Session {
    pub fn copy_block(&self) -> Result<Document, &'static str> {
        let mut fragment = self
            .copy_fragment(self.selection().ids())
            .ok_or("invalid_selection")?;
        let store = self.doc.elements();
        fragment
            .elements
            .sort_by_key(|element| store.position(element.id));
        fragment.into_document()
    }

    /// 在源文档中把选区外的绑定转成复制当时的可见坐标。
    /// 无法确定可见坐标时保留原剪贴板，由界面提示。
    pub fn copy_elements(&self, ids: &[ElementId]) -> Option<Vec<Element>> {
        let fragment = self.copy_fragment(ids)?;
        // The compatibility projection cannot preserve generic containment.
        (fragment.containers.is_empty()
            && fragment.groups.is_empty()
            && fragment.outlines.is_empty())
        .then_some(fragment.elements)
    }

    pub fn copy_fragment(&self, ids: &[ElementId]) -> Option<DocumentFragment> {
        let store = self.doc.elements();
        let copied = store.groups_with_descendants(ids);
        let seen: HashSet<_> = copied.iter().copied().collect();
        let containers = copied
            .iter()
            .filter_map(|&id| {
                store
                    .container_of(id)
                    .filter(|p| seen.contains(p))
                    .map(|p| (id, p))
            })
            .collect();
        let elements: Option<Vec<_>> = copied
            .iter()
            .map(|id| {
                let mut element = store.get(*id)?.clone();
                if let ElementKind::Arrow { start, end, .. } = &mut element.kind {
                    let external = |endpoint: ArrowEndpoint| {
                        endpoint.binding().is_some_and(|id| !seen.contains(&id))
                    };
                    if external(*start) || external(*end) {
                        let route = store.arrow_route_for(*id, *start, *end)?;
                        if external(*start) {
                            *start = ArrowEndpoint::Free(*route.first()?);
                        }
                        if external(*end) {
                            *end = ArrowEndpoint::Free(*route.last()?);
                        }
                    }
                }
                Some(element)
            })
            .collect();
        Some(DocumentFragment {
            elements: elements?,
            containers,
            outlines: copied
                .iter()
                .filter_map(|&id| Some((id, store.outline_vertices(id)?.to_vec())))
                .collect(),
            groups: copied
                .iter()
                .filter_map(|&id| {
                    let group = store.group_of(id)?;
                    (group[0] == id).then(|| group.to_vec())
                })
                .collect(),
        })
    }
}

/// 在临时文档中重绑并验证一整批粘贴内容，失败不改变原文档。
pub(super) fn plan_paste_fragment(
    doc: &Document,
    elements: &[Element],
    containers: &[(ElementId, ElementId)],
    groups: &[Vec<ElementId>],
    outlines: &[(ElementId, Vec<lineto_geom::Point>)],
    layer: LayerId,
    dx: f64,
    dy: f64,
) -> Result<PlannedCommand, &'static str> {
    use std::collections::HashMap;

    if elements.is_empty() {
        return Err("empty_selection");
    }
    if !dx.is_finite() || !dy.is_finite() {
        return Err("invalid_parameters");
    }
    let mut next = doc.clone();
    let mut remap = HashMap::with_capacity(elements.len());
    for element in elements {
        if remap.insert(element.id, next.alloc_id()).is_some() {
            return Err("duplicate_id");
        }
    }
    let place = |endpoint| match endpoint {
        ArrowEndpoint::Bound(old) => remap.get(&old).copied().map(ArrowEndpoint::Bound),
        ArrowEndpoint::Fixed { target, direction } => remap
            .get(&target)
            .map(|&target| ArrowEndpoint::Fixed { target, direction }),
        free => Some(free.translated(dx, dy)),
    };
    let mut ids = Vec::with_capacity(elements.len());
    for source in elements {
        let mut element = source.clone();
        element.id = remap[&element.id];
        match &mut element.kind {
            ElementKind::Webpage { bounds, source } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if !valid_frame_bounds(*bounds) || source.normalized().is_none() {
                    return Err("invalid_webpage");
                }
            }
            ElementKind::Frame { bounds, members } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if !valid_frame_bounds(*bounds) {
                    return Err("invalid_geometry");
                }
                *members = members
                    .iter()
                    .filter_map(|id| remap.get(id).copied())
                    .collect();
            }
            ElementKind::Image { bounds, data } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if !lineto_doc::valid_image_bounds(*bounds, data) {
                    return Err("invalid_geometry");
                }
            }
            ElementKind::Shape { bounds, .. } | ElementKind::Text { bounds, .. } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if ![bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                    .into_iter()
                    .all(f64::is_finite)
                {
                    return Err("invalid_geometry");
                }
            }
            ElementKind::Arrow { start, end, .. } => {
                let (Some(a), Some(b)) = (place(*start), place(*end)) else {
                    return Err("invalid_geometry");
                };
                (*start, *end) = (a, b);
            }
            ElementKind::Stroke { points } => {
                if !element.style.brush.is_persistent() {
                    return Err("invalid_style");
                }
                for point in points.iter_mut() {
                    point.x += dx;
                    point.y += dy;
                }
                if !lineto_doc::valid_stroke_points(points) {
                    return Err("invalid_geometry");
                }
            }
        }
        if !matches!(element.kind, ElementKind::Frame { .. }) {
            element.name = next.next_name(element.type_name());
        }
        element.z = 0;
        ids.push(element.id);
        next.add(element);
    }
    let links: Option<Vec<_>> = containers
        .iter()
        .map(|(child, parent)| Some((*remap.get(child)?, *remap.get(parent)?)))
        .collect();
    next.elements_mut().restore_fragment_structure(
        &ids,
        &links.ok_or("invalid_container")?,
        layer,
    )?;
    for group in groups {
        let members = group
            .iter()
            .map(|id| remap.get(id).copied().ok_or("invalid_group"))
            .collect::<Result<Vec<_>, _>>()?;
        next.elements_mut().restore_group(members)?;
    }
    for (id, points) in outlines {
        next.elements_mut()
            .restore_outline(*remap.get(id).ok_or("invalid_outline")?, points.clone())?;
    }
    let store = next.elements();
    for id in &ids {
        if let Some(ElementKind::Arrow { start, end, .. }) = store.get(*id).map(|e| &e.kind)
            && !store.valid_arrow_structure(*start, *end)
        {
            return Err("invalid_arrow");
        }
    }
    let mut result = planned(next, SelectionChange::Set(ids.clone()), ids.clone());
    result.assign_frames_after = ids;
    Ok(result)
}
