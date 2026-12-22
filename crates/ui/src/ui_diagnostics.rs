//! UI 布局诊断：越界、重叠、滚动冲突和重复绘制不能静默通过。
//!
//! 这里只判断已经产生的布局几何，不替调用方修正布局。
//! `max_rect` 在 egui 中只是软约束，所以节点同时记录 allocated、content、
//! actual 和 clip，并把真实越界交给诊断器。

use egui::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Region {
    Toolbar,
    PropertyPanel,
    BottomControls,
}

impl Region {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Toolbar => "顶部工具栏",
            Self::PropertyPanel => "属性面板",
            Self::BottomControls => "底部控件",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeKind {
    LayoutControl,
    TextContent,
    Decoration,
    Floating,
    Interaction,
    ScrollViewport,
    Scrollbar,
}

impl NodeKind {
    fn label(self) -> &'static str {
        match self {
            Self::LayoutControl => "布局控件",
            Self::TextContent => "文字内容",
            Self::Decoration => "装饰",
            Self::Floating => "浮层",
            Self::Interaction => "交互区域",
            Self::ScrollViewport => "滚动视口",
            Self::Scrollbar => "滚动条",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutNode {
    pub id: String,
    pub parent: Option<String>,
    pub kind: NodeKind,
    pub allocated: Rect,
    pub content: Rect,
    pub actual: Rect,
    pub clip: Rect,
    pub text_id: Option<String>,
    pub paint_owner: Option<String>,
    pub paint_purpose: Option<String>,
}

impl LayoutNode {
    pub(crate) fn new(id: impl Into<String>, kind: NodeKind, rect: Rect) -> Self {
        let id = id.into();
        Self {
            id,
            parent: None,
            kind,
            allocated: rect,
            content: rect,
            actual: rect,
            clip: rect,
            text_id: None,
            paint_owner: None,
            paint_purpose: None,
        }
    }

    pub(crate) fn parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    pub(crate) fn allocated(mut self, rect: Rect) -> Self {
        self.allocated = rect;
        self
    }

    pub(crate) fn content(mut self, rect: Rect) -> Self {
        self.content = rect;
        self
    }

    pub(crate) fn actual(mut self, rect: Rect) -> Self {
        self.actual = rect;
        self
    }

    pub(crate) fn clip(mut self, rect: Rect) -> Self {
        self.clip = rect;
        self
    }

    pub(crate) fn text(
        mut self,
        id: impl Into<String>,
        owner: impl Into<String>,
        purpose: impl Into<String>,
    ) -> Self {
        self.text_id = Some(id.into());
        self.paint_owner = Some(owner.into());
        self.paint_purpose = Some(purpose.into());
        self
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutAudit {
    nodes: Vec<LayoutNode>,
}

impl LayoutAudit {
    pub(crate) fn clear(&mut self) {
        self.nodes.clear();
    }

    pub(crate) fn push(&mut self, node: LayoutNode) {
        self.nodes.push(node);
    }

    pub(crate) fn nodes(&self) -> &[LayoutNode] {
        &self.nodes
    }
}

fn audit_id() -> egui::Id {
    egui::Id::new("ui_layout_audit")
}

pub(crate) fn begin_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(audit_id(), LayoutAudit::default());
    });
}

pub(crate) fn record(ctx: &egui::Context, node: LayoutNode) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<LayoutAudit>(audit_id())
            .push(node);
    });
}

pub(crate) fn audit_frame(ctx: &egui::Context, expected_panel_width: f32) -> Option<String> {
    let audit = ctx
        .data(|d| d.get_temp::<LayoutAudit>(audit_id()))
        .unwrap_or_default();
    audit_layout(ctx, &audit, expected_panel_width)
}
const EPSILON: f32 = 0.5;

fn is_tightly_inside(outer: Rect, inner: Rect) -> bool {
    inner.min.x >= outer.min.x - EPSILON
        && inner.min.y >= outer.min.y - EPSILON
        && inner.max.x <= outer.max.x + EPSILON
        && inner.max.y <= outer.max.y + EPSILON
}

fn has_positive_overlap(a: Rect, b: Rect) -> bool {
    let intersection = a.intersect(b);
    intersection.width() > EPSILON && intersection.height() > EPSILON
}

fn should_check_parent_bounds(node: &LayoutNode) -> bool {
    !matches!(
        node.kind,
        NodeKind::Floating | NodeKind::Decoration | NodeKind::Interaction
    )
}

/// 一条结构化布局问题：只含固定问题码和控件标识，不含自由文本或几何数值。
#[derive(Clone, Debug, PartialEq, Eq)]
struct LayoutIssue {
    problem: &'static str,
    subject: String,
    other: Option<String>,
}

impl LayoutIssue {
    fn new(problem: &'static str, subject: &str) -> Self {
        Self {
            problem,
            subject: subject.to_owned(),
            other: None,
        }
    }

    fn pair(problem: &'static str, subject: &str, other: &str) -> Self {
        Self {
            problem,
            subject: subject.to_owned(),
            other: Some(other.to_owned()),
        }
    }

    /// 去重键：问题码与控件标识。
    fn key(&self) -> String {
        match &self.other {
            Some(other) => format!("{}:{}:{}", self.problem, self.subject, other),
            None => format!("{}:{}", self.problem, self.subject),
        }
    }
}

/// 把结构化问题记录到日志：首次出现 WARN，恢复 INFO；两条检查路径共用同一去重键。
fn record_issues(ctx: &egui::Context, issues: &[LayoutIssue]) {
    let signature = issues
        .iter()
        .map(LayoutIssue::key)
        .collect::<Vec<_>>()
        .join("\n");
    let log_id = egui::Id::new("ui_layout_last_log");
    let previous = ctx.data(|d| d.get_temp::<String>(log_id));
    if previous.as_deref() == Some(signature.as_str()) {
        return;
    }
    if issues.is_empty() {
        if previous.is_some_and(|text| !text.is_empty()) {
            tracing::event!(
                target: "ui",
                tracing::Level::INFO,
                event = "layout.recovered",
                tag = "ui-layout"
            );
        }
    } else {
        for (index, issue) in issues.iter().enumerate() {
            tracing::event!(
                target: "ui",
                tracing::Level::WARN,
                event = "layout.issue",
                tag = "ui-layout",
                count = index as u64 + 1,
                problem = issue.problem,
                subject = issue.subject.as_str(),
                other = issue.other.as_deref()
            );
        }
        tracing::event!(
            target: "ui",
            tracing::Level::WARN,
            event = "layout.issue_summary",
            tag = "ui-layout",
            count = issues.len() as u64
        );
    }
    ctx.data_mut(|d| d.insert_temp(log_id, signature));
}

pub(crate) fn audit_layout(
    ctx: &egui::Context,
    audit: &LayoutAudit,
    expected_panel_width: f32,
) -> Option<String> {
    let mut warning = None;
    let mut messages: Vec<String> = Vec::new();
    let mut issues: Vec<LayoutIssue> = Vec::new();
    let mut report = |issue: LayoutIssue, message: String| {
        if warning.is_none() {
            warning = Some(message.clone());
        }
        messages.push(message);
        issues.push(issue);
    };

    for node in audit.nodes() {
        if should_check_parent_bounds(node) && !is_tightly_inside(node.allocated, node.actual) {
            report(
                LayoutIssue::new("node_actual_exceeds_allocated", &node.id),
                format!(
                    "{}超出分配区域：{} actual {:?} / allocated {:?}",
                    node.kind.label(),
                    node.id,
                    node.actual,
                    node.allocated
                ),
            );
        }
        if should_check_parent_bounds(node) && !is_tightly_inside(node.allocated, node.content) {
            report(
                LayoutIssue::new("node_content_exceeds_allocated", &node.id),
                format!(
                    "{}内容区超出分配区域：{} content {:?} / allocated {:?}",
                    node.kind.label(),
                    node.id,
                    node.content,
                    node.allocated
                ),
            );
        }
        if should_check_parent_bounds(node) && !is_tightly_inside(node.allocated, node.clip) {
            report(
                LayoutIssue::new("node_clip_exceeds_allocated", &node.id),
                format!(
                    "{}裁剪区超出分配区域：{} clip {:?} / allocated {:?}",
                    node.kind.label(),
                    node.id,
                    node.clip,
                    node.allocated
                ),
            );
        }
        if node.kind == NodeKind::TextContent
            && node.text_id.is_some()
            && !is_tightly_inside(node.content, node.actual)
        {
            report(
                LayoutIssue::new("text_exceeds_content", &node.id),
                format!(
                    "{}超出内容区：{} actual {:?} / content {:?}",
                    node.kind.label(),
                    node.id,
                    node.actual,
                    node.content
                ),
            );
        }
        if node.id == "property_panel" && node.actual.width() > expected_panel_width + 4.0 {
            report(
                LayoutIssue::new("panel_width_exceeded", "property_panel"),
                format!(
                    "属性面板宽度异常：{:.1} > {:.1}（{:?}）",
                    node.actual.width(),
                    expected_panel_width,
                    node.actual
                ),
            );
        }
    }

    for (index, left) in audit.nodes().iter().enumerate() {
        for right in audit.nodes().iter().skip(index + 1) {
            if left.parent.is_none()
                || left.parent != right.parent
                || !has_positive_overlap(left.actual, right.actual)
            {
                continue;
            }
            use NodeKind::{LayoutControl, ScrollViewport, Scrollbar, TextContent};
            let (first, second, problem, message) = match (left.kind, right.kind) {
                (ScrollViewport, LayoutControl) => (
                    left,
                    right,
                    "scroll_viewport_overlaps_fixed",
                    "滚动视口与固定区域重叠",
                ),
                (LayoutControl, ScrollViewport) => (
                    right,
                    left,
                    "scroll_viewport_overlaps_fixed",
                    "滚动视口与固定区域重叠",
                ),
                (Scrollbar, LayoutControl | TextContent) => {
                    (left, right, "scrollbar_overlaps_content", "滚动条覆盖内容")
                }
                (LayoutControl | TextContent, Scrollbar) => {
                    (right, left, "scrollbar_overlaps_content", "滚动条覆盖内容")
                }
                (LayoutControl, LayoutControl) | (Scrollbar, Scrollbar) => {
                    (left, right, "sibling_overlap", "同级控件重叠")
                }
                _ => continue,
            };
            report(
                LayoutIssue::pair(problem, &first.id, &second.id),
                format!(
                    "{message}：{} / {} ({:?} / {:?})",
                    first.id, second.id, first.actual, second.actual
                ),
            );
        }
    }

    for (index, left) in audit.nodes().iter().enumerate() {
        let Some(text_id) = &left.text_id else {
            continue;
        };
        for right in audit.nodes().iter().skip(index + 1) {
            if right.text_id.as_ref() != Some(text_id) {
                continue;
            }
            let same_owner = left.paint_owner == right.paint_owner;
            let both_normal = left.paint_purpose.as_deref() == Some("normal")
                && right.paint_purpose.as_deref() == Some("normal");
            if both_normal && !same_owner {
                report(
                    LayoutIssue::pair("duplicate_text_paint", &left.id, &right.id),
                    format!(
                        "同一逻辑文字重复绘制：{} owner={:?}/{:?} purpose={:?}/{:?}",
                        text_id,
                        left.paint_owner,
                        right.paint_owner,
                        left.paint_purpose,
                        right.paint_purpose
                    ),
                );
            }
        }
    }

    record_issues(ctx, &issues);

    if warning.is_some() {
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("ui_layout_warning"), warning.clone());
        });
    } else {
        ctx.data_mut(|d| {
            d.remove::<Option<String>>(egui::Id::new("ui_layout_warning"));
        });
    }
    warning
}

/// 区域标识，用于结构化日志，不含中文自由文本。
fn region_code(region: Region) -> &'static str {
    match region {
        Region::Toolbar => "toolbar",
        Region::PropertyPanel => "property_panel",
        Region::BottomControls => "bottom_controls",
    }
}

pub(crate) fn check_layout(
    ctx: &egui::Context,
    regions: &[(Region, Rect)],
    expected_panel_width: f32,
) -> Option<String> {
    let mut warning = None;
    let mut messages: Vec<String> = Vec::new();
    let mut issues: Vec<LayoutIssue> = Vec::new();
    let mut report = |issue: LayoutIssue, message: String| {
        if warning.is_none() {
            warning = Some(message.clone());
        }
        messages.push(message);
        issues.push(issue);
    };
    for &(region, rect) in regions {
        if region == Region::PropertyPanel && rect.width() > expected_panel_width + 4.0 {
            report(
                LayoutIssue::new("region_width_exceeded", region_code(region)),
                format!(
                    "{}宽度异常：{:.1} > {:.1}（{:?}）",
                    region.label(),
                    rect.width(),
                    expected_panel_width,
                    rect
                ),
            );
        }
    }
    for (index, &(left, left_rect)) in regions.iter().enumerate() {
        for &(right, right_rect) in &regions[index + 1..] {
            if has_positive_overlap(left_rect, right_rect) {
                report(
                    LayoutIssue::pair("region_overlap", region_code(left), region_code(right)),
                    format!(
                        "{}与{}重叠：{:?} / {:?}",
                        left.label(),
                        right.label(),
                        left_rect,
                        right_rect
                    ),
                );
            }
        }
    }
    // 与 audit_layout 共用同一去重键，两条检查路径不会各自重复输出。
    record_issues(ctx, &issues);
    if warning.is_some() {
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("ui_layout_warning"), warning.clone());
        });
    } else {
        ctx.data_mut(|d| {
            d.remove::<Option<String>>(egui::Id::new("ui_layout_warning"));
        });
    }
    warning
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    fn audit(nodes: Vec<LayoutNode>) -> LayoutAudit {
        let mut audit = LayoutAudit::default();
        for node in nodes {
            audit.push(node);
        }
        audit
    }

    #[test]
    fn overlap_and_oversized_panel_are_reported() {
        let ctx = egui::Context::default();
        let toolbar = rect(0.0, 0.0, 400.0, 50.0);
        let panel = rect(0.0, 20.0, 260.0, 300.0);
        let warning = check_layout(
            &ctx,
            &[(Region::Toolbar, toolbar), (Region::PropertyPanel, panel)],
            216.0,
        );
        let warning = warning.unwrap_or_default();
        assert!(warning.contains("属性面板") || warning.contains("重叠"));
    }

    #[test]
    fn child_actual_outside_allocated_is_reported() {
        let ctx = egui::Context::default();
        let node = LayoutNode::new(
            "child",
            NodeKind::LayoutControl,
            rect(10.0, 10.0, 80.0, 20.0),
        )
        .parent("panel")
        .allocated(rect(10.0, 10.0, 80.0, 20.0))
        .actual(rect(10.0, 10.0, 120.0, 20.0));
        let warning = audit_layout(&ctx, &audit(vec![node]), 216.0).unwrap_or_default();
        assert!(warning.contains("超出分配区域"), "{warning}");
    }

    #[test]
    fn sibling_layout_controls_overlap_is_reported() {
        let ctx = egui::Context::default();
        let a = LayoutNode::new(
            "bold",
            NodeKind::LayoutControl,
            rect(10.0, 10.0, 66.0, 32.0),
        )
        .parent("panel");
        let b = LayoutNode::new(
            "normal",
            NodeKind::LayoutControl,
            rect(50.0, 10.0, 66.0, 32.0),
        )
        .parent("panel");
        let warning = audit_layout(&ctx, &audit(vec![a, b]), 216.0).unwrap_or_default();
        assert!(
            warning.contains("同级") && warning.contains("重叠"),
            "{warning}"
        );
    }

    #[test]
    fn text_actual_outside_content_is_reported() {
        let ctx = egui::Context::default();
        let node = LayoutNode::new(
            "font_label",
            NodeKind::TextContent,
            rect(8.0, 4.0, 130.0, 20.0),
        )
        .parent("font_row")
        .content(rect(8.0, 4.0, 90.0, 20.0))
        .actual(rect(8.0, 4.0, 130.0, 20.0))
        .text("font-1", "ui", "normal");
        let warning = audit_layout(&ctx, &audit(vec![node]), 216.0).unwrap_or_default();
        assert!(warning.contains("超出内容区"), "{warning}");
    }

    #[test]
    fn scroll_viewport_overlapping_footer_is_reported() {
        let ctx = egui::Context::default();
        let viewport = LayoutNode::new(
            "scroll",
            NodeKind::ScrollViewport,
            rect(10.0, 80.0, 200.0, 120.0),
        )
        .parent("panel");
        let footer = LayoutNode::new(
            "footer",
            NodeKind::LayoutControl,
            rect(10.0, 180.0, 200.0, 60.0),
        )
        .parent("panel");
        for nodes in [
            vec![viewport.clone(), footer.clone()],
            vec![footer, viewport],
        ] {
            let warning = audit_layout(&ctx, &audit(nodes), 216.0).unwrap_or_default();
            assert!(warning.contains("滚动视口与固定区域重叠"), "{warning}");
        }
    }

    #[test]
    fn scrollbar_overlapping_content_is_reported() {
        let ctx = egui::Context::default();
        let scrollbar = LayoutNode::new("bar", NodeKind::Scrollbar, rect(190.0, 80.0, 12.0, 120.0))
            .parent("panel");
        let content = LayoutNode::new(
            "font_row",
            NodeKind::LayoutControl,
            rect(10.0, 80.0, 200.0, 32.0),
        )
        .parent("panel");
        for nodes in [
            vec![scrollbar.clone(), content.clone()],
            vec![content, scrollbar],
        ] {
            let warning = audit_layout(&ctx, &audit(nodes), 216.0).unwrap_or_default();
            assert!(warning.contains("滚动条覆盖内容"), "{warning}");
        }
    }

    #[test]
    fn duplicate_logical_text_paint_is_reported() {
        let ctx = egui::Context::default();
        let canvas = LayoutNode::new(
            "canvas_text",
            NodeKind::TextContent,
            rect(100.0, 100.0, 80.0, 24.0),
        )
        .text("text-7", "canvas", "normal");
        let editor = LayoutNode::new(
            "editor_text",
            NodeKind::TextContent,
            rect(100.0, 100.0, 80.0, 24.0),
        )
        .text("text-7", "editor", "normal");
        let warning = audit_layout(&ctx, &audit(vec![canvas, editor]), 216.0).unwrap_or_default();
        assert!(warning.contains("同一逻辑文字重复绘制"), "{warning}");
    }

    #[test]
    fn layout_issues_log_fixed_problem_codes_without_free_text() {
        let ctx = egui::Context::default();
        let node = LayoutNode::new(
            "font_label",
            NodeKind::TextContent,
            rect(8.0, 4.0, 130.0, 20.0),
        )
        .parent("font_row")
        .content(rect(8.0, 4.0, 90.0, 20.0))
        .actual(rect(8.0, 4.0, 130.0, 20.0))
        .text("font-1", "ui", "normal");
        let (_, events) = lineto_log::capture(|| {
            let warning = audit_layout(&ctx, &audit(vec![node]), 216.0);
            assert!(warning.unwrap_or_default().contains("超出内容区"));
        });
        let issue: Vec<_> = events
            .iter()
            .filter(|event| event.name() == Some("layout.issue"))
            .collect();
        assert_eq!(issue.len(), 1, "{events:?}");
        assert_eq!(issue[0].str_field("problem"), Some("text_exceeds_content"));
        assert_eq!(issue[0].str_field("subject"), Some("font_label"));
        assert!(issue[0].field("detail").is_none(), "不应记录自由文本");
        let text = lineto_log::format_text(issue[0], "t");
        assert!(
            !text.contains("超出内容区"),
            "文本日志不应含自由描述：{text}"
        );
        assert!(!text.contains("font-1"), "不应记录文字标识：{text}");
    }

    #[test]
    fn floating_and_decoration_nodes_do_not_trigger_normal_overlap() {
        let ctx = egui::Context::default();
        let panel = LayoutNode::new(
            "panel",
            NodeKind::LayoutControl,
            rect(0.0, 0.0, 200.0, 300.0),
        );
        let popup = LayoutNode::new(
            "font_popup",
            NodeKind::Floating,
            rect(50.0, 40.0, 180.0, 140.0),
        )
        .parent("panel");
        let decoration = LayoutNode::new(
            "divider",
            NodeKind::Decoration,
            rect(8.0, 120.0, 184.0, 1.0),
        )
        .parent("panel");
        let warning = audit_layout(&ctx, &audit(vec![panel, popup, decoration]), 216.0);
        assert!(
            warning.is_none(),
            "浮层和装饰不应被普通规则误报: {warning:?}"
        );
    }
}
