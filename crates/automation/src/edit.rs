use crate::{Error, Result};
use lineto_doc::{ElementId, ShapeKind};
use lineto_engine::{Command, CommandOutcome, Session};
use lineto_geom::Rect;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub operations: Vec<Operation>,
}

/// Shared write contract for desktop and headless automation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyArguments {
    pub document: String,
    pub expected_version: String,
    pub operations: Vec<Operation>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    AddShape {
        kind: String,
        bounds: [f64; 4],
        #[serde(rename = "ref")]
        alias: Option<String>,
    },
    Move {
        ids: Vec<String>,
        dx: f64,
        dy: f64,
    },
    Resize {
        id: String,
        bounds: [f64; 4],
    },
    SetText {
        id: String,
        text: String,
    },
    Connect {
        from: String,
        to: String,
    },
    Delete {
        ids: Vec<String>,
    },
    SetStyle {
        id: String,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: Option<f32>,
    },
}

pub fn rect([x, y, w, h]: [f64; 4]) -> std::result::Result<Rect, &'static str> {
    if w <= 0.0
        || h <= 0.0
        || [x, y, x + w, y + h]
            .iter()
            .any(|n| !n.is_finite() || n.abs() > 1e8)
    {
        return Err("invalid_bounds");
    }
    Ok(Rect::new(x, y, x + w, y + h))
}

fn target(
    id: &str,
    aliases: &HashMap<String, ElementId>,
) -> std::result::Result<ElementId, &'static str> {
    if let Some(name) = id.strip_prefix('@') {
        return aliases.get(name).copied().ok_or("unknown_alias");
    }
    id.parse().map(ElementId).map_err(|_| "invalid_element_id")
}

impl Operation {
    fn command(
        &self,
        doc: &lineto_doc::Document,
        aliases: &HashMap<String, ElementId>,
    ) -> std::result::Result<Command, &'static str> {
        let id = |s: &str| target(s, aliases);
        let ids = |input: &[String]| {
            input
                .iter()
                .map(|s| id(s))
                .collect::<std::result::Result<Vec<_>, _>>()
        };
        Ok(match self {
            Self::AddShape {
                kind,
                bounds,
                alias,
            } => {
                if alias.as_ref().is_some_and(|name| {
                    name.is_empty() || name.len() > 64 || aliases.contains_key(name)
                }) {
                    return Err("invalid_alias");
                }
                let key = if kind == "rectangle" { "rect" } else { kind };
                let kind = ShapeKind::ALL
                    .iter()
                    .copied()
                    .find(|k| k.spec().file_key == key)
                    .ok_or("unknown_shape")?;
                Command::AddShape {
                    kind,
                    bounds: rect(*bounds)?,
                    style: Default::default(),
                }
            }
            Self::Move {
                ids: targets,
                dx,
                dy,
            } => Command::Translate {
                ids: ids(targets)?,
                dx: *dx,
                dy: *dy,
            },
            Self::Resize { id: target, bounds } => Command::Resize {
                id: id(target)?,
                bounds: rect(*bounds)?,
            },
            Self::SetText { id: target, text } => Command::SetText {
                id: id(target)?,
                text: text.clone(),
            },
            Self::Connect { from, to } => Command::Connect {
                from: id(from)?,
                to: id(to)?,
                style: Default::default(),
            },
            Self::Delete { ids: targets } => Command::Delete { ids: ids(targets)? },
            Self::SetStyle {
                id: name,
                fill,
                stroke,
                stroke_width,
            } => {
                let id = id(name)?;
                let mut style = doc
                    .elements()
                    .get(id)
                    .ok_or("missing_element")?
                    .style
                    .clone();
                if let Some(value) = fill {
                    style.fill = *value;
                }
                if let Some(value) = stroke {
                    style.stroke = *value;
                }
                if let Some(value) = stroke_width {
                    if !value.is_finite() || *value <= 0.0 || *value > 128.0 {
                        return Err("invalid_style");
                    }
                    style.stroke_width = *value;
                }
                Command::SetStyle { id, style }
            }
        })
    }
}

pub fn apply(session: &mut Session, batch: &Batch, dry_run: bool) -> Result<Value> {
    let count = batch.operations.len();
    if !(1..=256).contains(&count) {
        return Err(Error::input("invalid_batch_size"));
    }
    tracing::info!(target: "automation", event = "batch.started", count = count as u64);
    let mut aliases = HashMap::new();
    let (outcome, failure) = session.execute_resolved_batch(count, !dry_run, |index, doc, previous| {
        if index > 0
            && let Operation::AddShape { alias: Some(name), .. } = &batch.operations[index - 1]
            && let Some(id) = previous.first()
        {
            aliases.insert(name.clone(), *id);
        }
        let command = batch.operations[index].command(doc, &aliases)?;
        tracing::info!(target: "automation", event = "item.resolved", item = index as u64 + 1, command = command.name());
        Ok(command)
    });
    let (status, changed) = match outcome {
        CommandOutcome::Applied { changed } => {
            (if dry_run { "planned" } else { "applied" }, changed)
        }
        CommandOutcome::Unchanged => ("unchanged", Vec::new()),
        CommandOutcome::Rejected { reason } => {
            return Err(Error {
                item: failure.map(|n| n + 1),
                ..Error::input(reason)
            });
        }
    };
    Ok(
        json!({"result":status,"commit_count":u8::from(status == "applied"),
        "changed":changed.iter().map(|id| id.0.to_string()).collect::<Vec<_>>() }),
    )
}
