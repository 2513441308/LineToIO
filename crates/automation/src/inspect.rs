use crate::{Error, Result, edit::rect};
use lineto_doc::{ArrowEndpoint, Document, Element, ElementKind};
use lineto_geom::Rect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    pub ids: Vec<String>,
    pub layer: Option<String>,
    pub kind: Option<String>,
    pub region: Option<[f64; 4]>,
    #[serde(skip_serializing)]
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}

pub fn inspect(doc: &Document, version: &str, query: Query) -> Result<Value> {
    if query.limit.is_some_and(|n| !(1..=256).contains(&n)) {
        return Err(Error::input("invalid_page_limit"));
    }
    let filter =
        crate::fingerprint(&serde_json::to_vec(&query).map_err(|_| Error::input("invalid_query"))?);
    let cursor_version = format!("{version}:{filter}");
    let offset = match query.cursor.as_deref() {
        Some(cursor) => {
            let (expected, index) = cursor
                .rsplit_once(':')
                .ok_or(Error::input("invalid_cursor"))?;
            if expected != cursor_version {
                return Err(Error::conflict("stale_cursor"));
            }
            index
                .parse::<usize>()
                .map_err(|_| Error::input("invalid_cursor"))?
        }
        None => 0,
    };
    let limit = query.limit.unwrap_or(100);
    let area = query.region.map(rect).transpose().map_err(Error::input)?;
    let store = doc.elements();
    let iter = store.iter().enumerate().filter(|(_, e)| {
        (query.ids.is_empty() || query.ids.contains(&e.id.0.to_string()))
            && query
                .kind
                .as_deref()
                .is_none_or(|kind| kind == element_type(e))
            && query
                .layer
                .as_ref()
                .is_none_or(|layer| *layer == store.element_layer(e.id).0.to_string())
            && area.is_none_or(|r| {
                store
                    .content_bounds(e)
                    .is_some_and(|bounds| intersects(r, bounds))
            })
    });
    let mut elements: Vec<_> = iter
        .skip(offset)
        .take(limit + 1)
        .map(|(order, e)| element(doc, order, e))
        .collect();
    let next_cursor =
        (elements.len() > limit).then(|| format!("{cursor_version}:{}", offset + limit));
    elements.truncate(limit);
    Ok(
        json!({"version":version,"element_count":store.len(),"elements":elements,
        "next_cursor":next_cursor,"layers":store.layers().iter().map(|l| json!({
            "id":l.id.0.to_string(),"name":l.name,"visible":l.visible,"locked":l.locked
        })).collect::<Vec<_>>() }),
    )
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.min_x <= b.max_x && b.min_x <= a.max_x && a.min_y <= b.max_y && b.min_y <= a.max_y
}

fn endpoint(end: ArrowEndpoint) -> Value {
    match end {
        ArrowEndpoint::Free(p) => json!({"point":[p.x,p.y]}),
        ArrowEndpoint::Bound(id) => json!({"target":id.0.to_string()}),
        ArrowEndpoint::Fixed { target, direction } => {
            json!({"target":target.0.to_string(),"direction":[direction.x,direction.y]})
        }
    }
}

fn element(doc: &Document, order: usize, e: &Element) -> Value {
    let store = doc.elements();
    let b = store.content_bounds(e).unwrap_or_else(|| e.bounds());
    let mut value = json!({
        "id":e.id.0.to_string(),"type":element_type(e),"order":order,
        "bounds":[b.min_x,b.min_y,b.width(),b.height()],
        "layer":store.element_layer(e.id).0.to_string(),
        "parent":store.parent_of(e.id).map(|p| p.id().0.to_string()),
        "visible":store.is_visible(e),"locked":store.is_locked(e.id),
        "style":{"fill":e.style.fill,"stroke":e.style.stroke,"stroke_width":e.style.stroke_width,
            "font_size":e.style.font_size,"text_color":e.style.text_color}
    });
    match &e.kind {
        ElementKind::Shape { kind, text, .. } => {
            value["shape"] = json!(kind.spec().file_key);
            value["text"] = json!(text);
        }
        ElementKind::Text { text, .. } => value["text"] = json!(text),
        ElementKind::Arrow { start, end, label } => {
            value["start"] = endpoint(*start);
            value["end"] = endpoint(*end);
            value["text"] = json!(label);
        }
        ElementKind::Image { data, .. } => value["image_size"] = json!(data.size()),
        ElementKind::Webpage { source, .. } => {
            value["source_type"] = json!(match source {
                lineto_doc::WebpageSource::Url { .. } => "url",
                lineto_doc::WebpageSource::Html(_) => "html",
            });
        }
        _ => {}
    }
    value
}

fn element_type(e: &Element) -> &'static str {
    match e.kind {
        ElementKind::Shape { .. } => "shape",
        ElementKind::Text { .. } => "text",
        ElementKind::Arrow { .. } => "arrow",
        ElementKind::Stroke { .. } => "stroke",
        ElementKind::Image { .. } => "image",
        ElementKind::Frame { .. } => "frame",
        ElementKind::Webpage { .. } => "webpage",
    }
}
