//! 元素标识与分配器。
//!
//! 标识在文档内唯一且稳定，形状和箭头都使用它。文件格式直接序列化为 u64。

/// 文档内唯一的元素标识。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementId(pub u64);

/// 标识候选分配器。抵达最大值后从 1 继续，由文档排除已经占用的编号。
#[derive(Clone, Debug)]
pub struct IdGen {
    next: u64,
}

impl Default for IdGen {
    fn default() -> Self {
        Self::new()
    }
}

impl IdGen {
    pub fn new() -> Self {
        IdGen { next: 1 }
    }

    pub fn alloc(&mut self) -> ElementId {
        let id = self.next;
        self.next = self.next.checked_add(1).unwrap_or(1);
        ElementId(id)
    }

    /// 读到已有标识之后，把分配器推到它之后，避免载入文件后复用同一编号。
    pub fn ensure_above(&mut self, id: ElementId) {
        if self.next <= id.0 {
            self.next = id.0.saturating_add(1);
        }
    }
}
