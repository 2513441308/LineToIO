use lineto_doc::Document;

use super::{Command, PlannedCommand, SelectionChange, planned};

pub(super) fn plan(doc: &Document, command: &Command) -> Result<PlannedCommand, &'static str> {
    match command {
        Command::SetDocumentSettings(settings) => {
            let mut next = doc.clone();
            match next.set_settings(*settings) {
                Ok(true) => Ok(planned(next, SelectionChange::Keep, Vec::new())),
                Ok(false) => Err("unchanged"),
                Err(_) => Err("invalid_document_settings"),
            }
        }
        Command::CreateDocumentLayer { name } => {
            let mut next = doc.clone();
            next.elements_mut().create_layer(name.clone())?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::UpdateDocumentLayer(layer) => {
            let mut next = doc.clone();
            next.elements_mut().set_layer(layer.clone())?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::ReorderDocumentLayer { id, to } => {
            let mut next = doc.clone();
            next.elements_mut().reorder_layer(*id, *to)?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::RemoveDocumentLayer { id } => {
            let mut next = doc.clone();
            next.elements_mut().remove_layer(*id)?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::MoveToDocumentLayer { ids, layer } => {
            let mut next = doc.clone();
            let changed = next.elements_mut().move_to_layer(ids, *layer)?;
            Ok(planned(next, SelectionChange::Keep, changed))
        }
        Command::SetContainer { child, parent } => {
            let mut next = doc.clone();
            next.elements_mut().set_container(*child, *parent)?;
            Ok(planned(next, SelectionChange::Keep, vec![*child]))
        }
        _ => Err("unsupported"),
    }
}
