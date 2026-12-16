//! 撤销重做。
//!
//! 文档克隆便宜，所以历史直接保存整份文档快照。上限固定，超过后丢弃最旧记录。

use lineto_doc::Document;

/// 撤销栈的默认容量。
pub const DEFAULT_LIMIT: usize = 200;

/// 快照式历史。
#[derive(Clone, Debug)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
    limit: usize,
}

impl History {
    pub fn new(limit: usize) -> Self {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            limit,
        }
    }

    /// 在修改文档之前调用，保存当前状态。
    pub fn record(&mut self, snapshot: Document) {
        self.undo.push(snapshot);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// 回退一步。`current` 会被压入重做栈。
    pub fn undo(&mut self, current: &Document) -> Option<Document> {
        let previous = self.undo.pop()?;
        self.redo.push(current.clone());
        Some(previous)
    }

    /// 前进一步。`current` 会被压回撤销栈。
    pub fn redo(&mut self, current: &Document) -> Option<Document> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
