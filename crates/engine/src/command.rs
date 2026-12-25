//! 命令定义。

use lineto_doc::{ArrowEndpoint, ElementId, ShapeKind, Style, TextRun};
use lineto_geom::{Point, Rect};

/// 一条可执行、可记录的命令。
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Update formal page, background and grid in one transaction.
    SetDocumentSettings(lineto_doc::DocumentSettings),
    CreateDocumentLayer {
        name: String,
    },
    UpdateDocumentLayer(lineto_doc::DocumentLayer),
    ReorderDocumentLayer {
        id: lineto_doc::LayerId,
        to: usize,
    },
    RemoveDocumentLayer {
        id: lineto_doc::LayerId,
    },
    MoveToDocumentLayer {
        ids: Vec<ElementId>,
        layer: lineto_doc::LayerId,
    },
    SetContainer {
        child: ElementId,
        parent: Option<ElementId>,
    },
    Group {
        ids: Vec<ElementId>,
    },
    SetVertices {
        id: ElementId,
        points: Vec<Point>,
    },
    FillRegion {
        point: Point,
        color: [u8; 4],
    },
    Ungroup {
        ids: Vec<ElementId>,
    },
    PasteFragment {
        fragment: crate::DocumentFragment,
        layer: lineto_doc::LayerId,
        dx: f64,
        dy: f64,
    },
    AddWebpage {
        bounds: Rect,
        source: lineto_doc::WebpageSource,
    },
    SetWebpageSource {
        id: ElementId,
        source: lineto_doc::WebpageSource,
    },
    AddFrame {
        bounds: Rect,
    },
    RenameObject {
        id: ElementId,
        name: String,
    },
    AddImage {
        bounds: Rect,
        data: std::sync::Arc<lineto_doc::RasterImage>,
    },
    AddStroke {
        points: Vec<Point>,
        style: Style,
    },
    SetLocked {
        ids: Vec<ElementId>,
        locked: bool,
    },
    /// 在指定包围盒内新建形状。
    AddShape {
        kind: ShapeKind,
        bounds: Rect,
        style: Style,
    },
    /// 新建独立文字，非空确认后才写入。
    AddText {
        bounds: Rect,
        text: String,
        text_runs: Vec<TextRun>,
        style: Style,
    },
    /// 提交形状尺寸（拖动预览不写入文档）。
    Resize {
        id: ElementId,
        bounds: Rect,
    },
    /// 按所在文档图层内从底到顶的绘制顺序移动对象，`to` 是层内索引。
    MoveLayer {
        id: ElementId,
        to: usize,
    },
    /// 修改指定元素的完整样式。
    SetStyle {
        id: ElementId,
        style: Style,
    },
    /// 修改形状文字。
    SetText {
        id: ElementId,
        text: String,
    },
    /// 原位编辑文字与整对象文字样式，确认时只记一次历史。
    EditText {
        id: ElementId,
        text: String,
        text_runs: Vec<TextRun>,
        style: Style,
    },
    /// 连接两个形状。
    Connect {
        from: ElementId,
        to: ElementId,
        style: Style,
    },
    /// 自由/单端/双端绑定箭头，共用同一端点模型。
    AddArrow {
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        style: Style,
    },
    /// 从既有箭头共享起点新增箭头，并把既有箭头起点统一为同一固定锚点。
    AddArrowWithSharedStart {
        existing_id: ElementId,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        style: Style,
    },
    /// 显式拖端点后一次提交；预览不写历史。
    SetArrowEndpoints {
        id: ElementId,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
    },
    /// 删除元素（连带引用它的箭头）。
    Delete {
        ids: Vec<ElementId>,
    },
    /// 把元素整体平移。
    Translate {
        ids: Vec<ElementId>,
        dx: f64,
        dy: f64,
    },
    /// 平移单个形状并在释放时一次性绑定附近自由箭头端点。
    ///
    /// 移动与全部绑定作为一次原子修改写入历史；任一步校验失败都不修改文档。
    TranslateShapeAndSnap {
        shape_id: ElementId,
        dx: f64,
        dy: f64,
        snap_threshold: f64,
    },
    /// 粘贴一批完整元素，整体偏移后分配新标识。
    ///
    /// 集合内的绑定换成新标识。集合外的端点需由 `Session::copy_elements`
    /// 预先转换为源图中的可见坐标。
    Paste {
        elements: Vec<lineto_doc::Element>,
        dx: f64,
        dy: f64,
    },
}

impl Command {
    /// 稳定的命令标识，用于日志的 `command` 字段；不包含任何参数值。
    pub fn name(&self) -> &'static str {
        match self {
            Command::SetDocumentSettings(_) => "set_document_settings",
            Command::CreateDocumentLayer { .. } => "create_document_layer",
            Command::UpdateDocumentLayer(_) => "update_document_layer",
            Command::ReorderDocumentLayer { .. } => "reorder_document_layer",
            Command::RemoveDocumentLayer { .. } => "remove_document_layer",
            Command::MoveToDocumentLayer { .. } => "move_to_document_layer",
            Command::SetContainer { .. } => "set_container",
            Command::Group { .. } => "group",
            Command::SetVertices { .. } => "set_vertices",
            Command::FillRegion { .. } => "fill_region",
            Command::Ungroup { .. } => "ungroup",
            Command::PasteFragment { .. } => "paste_fragment",
            Command::AddWebpage { .. } => "add_webpage",
            Command::SetWebpageSource { .. } => "set_webpage_source",
            Command::AddFrame { .. } => "add_frame",
            Command::RenameObject { .. } => "rename_object",
            Command::AddImage { .. } => "add_image",
            Command::AddStroke { .. } => "add_stroke",
            Command::SetLocked { .. } => "set_locked",
            Command::AddShape { .. } => "add_shape",
            Command::AddText { .. } => "add_text",
            Command::Resize { .. } => "resize",
            Command::MoveLayer { .. } => "move_layer",
            Command::SetStyle { .. } => "set_style",
            Command::SetText { .. } => "set_text",
            Command::EditText { .. } => "edit_text",
            Command::Connect { .. } => "connect",
            Command::AddArrow { .. } => "add_arrow",
            Command::AddArrowWithSharedStart { .. } => "add_arrow_with_shared_start",
            Command::SetArrowEndpoints { .. } => "set_arrow_endpoints",
            Command::Delete { .. } => "delete",
            Command::Translate { .. } => "translate",
            Command::TranslateShapeAndSnap { .. } => "translate_shape_and_snap",
            Command::Paste { .. } => "paste",
        }
    }
}
