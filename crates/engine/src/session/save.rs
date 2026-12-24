//! Save snapshot identity is independent of disk and UI policy.

use lineto_doc::Document;
use lineto_log::DocVersion;

use super::Session;
use crate::SessionId;

/// Identifies the precise document and request sent to a writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveStamp {
    session: SessionId,
    version: DocVersion,
    request: u64,
}

impl SaveStamp {
    pub fn session(self) -> SessionId {
        self.session
    }

    pub fn version(self) -> DocVersion {
        self.version
    }

    pub fn request(self) -> u64 {
        self.request
    }
}

/// Owned, immutable snapshot suitable for sending to a background writer.
#[derive(Debug)]
pub struct SaveSnapshot {
    stamp: SaveStamp,
    document: Document,
}

impl SaveSnapshot {
    pub fn stamp(&self) -> SaveStamp {
        self.stamp
    }

    pub fn document(&self) -> &Document {
        &self.document
    }
}

#[derive(Debug, Default)]
pub(super) struct SaveRequests {
    issued: u64,
    accepted: u64,
}

impl Session {
    /// Open an untitled recovery copy without claiming it has a formal save point.
    pub fn load_recovered(&mut self, document: Document) {
        self.load(document);
        self.saved_revision = u64::MAX;
    }

    /// Finish the current drag before capturing the revision and content together.
    /// The controller is responsible for binding the stamp to a destination path.
    pub fn begin_save(&mut self) -> SaveSnapshot {
        self.end_translation();
        self.save_requests.issued += 1;
        SaveSnapshot {
            stamp: SaveStamp {
                session: self.id,
                version: self.doc_version(),
                request: self.save_requests.issued,
            },
            document: self.doc.clone(),
        }
    }

    /// Call only after a successful write to the destination bound to this stamp.
    /// A later edit stays dirty; a late or duplicate receipt leaves the save point intact.
    pub fn accept_save(&mut self, stamp: SaveStamp) -> bool {
        if stamp.session != self.id
            || stamp.version.generation != self.document_generation
            || stamp.request <= self.save_requests.accepted
        {
            return false;
        }
        self.save_requests.accepted = stamp.request;
        self.saved_revision = stamp.version.revision;
        tracing::event!(
            target: "engine",
            tracing::Level::INFO,
            event = "session.mark_saved",
            doc = stamp.version.packed()
        );
        true
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.history.revision() != self.saved_revision
    }

    /// 必须在写盘成功后调用。撤销或重做到这一版会恢复已保存状态。
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.history.revision();
        self.save_requests.accepted = self.save_requests.issued;
        self.end_translation();
        let version = self.doc_version();
        tracing::event!(
            target: "engine",
            tracing::Level::INFO,
            event = "session.mark_saved",
            doc = version.packed()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::Session;
    use crate::Command;
    use lineto_doc::{Document, DocumentSettings};

    fn set_background(session: &mut Session, value: u8) {
        session.execute(Command::SetDocumentSettings(DocumentSettings {
            background: Some([value, 10, 20, 255]),
            ..Default::default()
        }));
    }

    #[test]
    fn save_receipt_marks_written_snapshot_not_later_edits() {
        let mut session = Session::new();
        set_background(&mut session, 1);
        let snapshot = session.begin_save();
        set_background(&mut session, 2);
        assert_eq!(
            snapshot.document().settings().background,
            Some([1, 10, 20, 255])
        );
        assert!(session.accept_save(snapshot.stamp()));
        assert!(session.has_unsaved_changes());
        session.undo();
        assert!(!session.has_unsaved_changes());
        session.redo();
        assert!(session.has_unsaved_changes());
    }

    #[test]
    fn save_receipt_cannot_cross_sessions_or_document_generations() {
        let mut session = Session::new();
        let mut other = Session::new();
        set_background(&mut session, 1);
        set_background(&mut other, 2);
        let original = session.begin_save().stamp();
        let _ = other.begin_save();
        assert!(!other.accept_save(original));
        assert!(other.has_unsaved_changes());
        session.load(Document::new());
        set_background(&mut session, 3);
        assert!(!session.accept_save(original));
        assert!(session.has_unsaved_changes());
    }

    #[test]
    fn save_receipt_order_is_request_order_not_undo_revision_order() {
        let mut session = Session::new();
        set_background(&mut session, 1);
        set_background(&mut session, 2);
        let older = session.begin_save().stamp();
        session.undo();
        let newer = session.begin_save().stamp();
        assert!(newer.version().revision < older.version().revision);
        assert!(session.accept_save(newer));
        assert!(!session.accept_save(older));
        assert!(!session.accept_save(newer));
        assert!(!session.has_unsaved_changes());
        session.redo();
        assert!(session.has_unsaved_changes());
    }

    #[test]
    fn synchronous_save_supersedes_outstanding_receipts() {
        let mut session = Session::new();
        set_background(&mut session, 1);
        let pending = session.begin_save().stamp();
        set_background(&mut session, 2);
        session.mark_saved();
        assert!(!session.accept_save(pending));
        assert!(!session.has_unsaved_changes());
    }
}
