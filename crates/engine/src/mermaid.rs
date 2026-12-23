//! 首版 Mermaid 流程图只解析本地文本并生成原生图元。
use lineto_doc::{ArrowEndpoint, Document, Element, ElementId, ElementKind, ShapeKind, Style};
use lineto_geom::Rect;
use std::collections::{HashMap, HashSet};

pub const MAX_SOURCE_BYTES: usize = 32 * 1024;
const MAX_NODES: usize = 128;
const MAX_EDGES: usize = 256;

#[derive(Clone, Copy)]
enum Direction {
    Right,
    Left,
    Down,
    Up,
}

struct Node {
    id: ElementId,
    key: String,
    shape: Option<(ShapeKind, String)>,
}

#[derive(Default)]
struct Graph {
    nodes: Vec<Node>,
    indices: HashMap<String, usize>,
    edges: Vec<(usize, usize)>,
    connected: HashSet<(usize, usize)>,
}

/// 返回行号及错误原因。输入不会交给浏览器或脚本运行时。
pub fn parse(source: &str) -> Result<Document, String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err("Mermaid 文本超过 32 KiB".into());
    }
    let mut lines = source.lines().enumerate().filter_map(|(index, line)| {
        let line = line.trim().trim_end_matches(';').trim();
        (!line.is_empty() && !line.starts_with("%%")).then_some((index + 1, line))
    });
    let (line, header) = lines.next().ok_or("请输入 Mermaid 流程图")?;
    let direction = match header.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["flowchart" | "graph", "LR"] => Direction::Right,
        ["flowchart" | "graph", "RL"] => Direction::Left,
        ["flowchart" | "graph", "TB" | "TD"] => Direction::Down,
        ["flowchart" | "graph", "BT"] => Direction::Up,
        _ => return Err(format!("第 {line} 行：需要 flowchart 或 graph 和布局方向")),
    };
    let mut graph = Graph::default();
    let mut doc = Document::new();
    for (line, input) in lines {
        graph
            .parse_line(input, &mut doc)
            .map_err(|message| format!("第 {line} 行：{message}"))?;
    }
    if graph.nodes.is_empty() {
        return Err("流程图至少需要一个节点".into());
    }
    graph.layout(direction, doc)
}

impl Graph {
    fn parse_line(&mut self, input: &str, doc: &mut Document) -> Result<(), &'static str> {
        let (mut start, mut rest) = self.node(input, doc)?;
        while !rest.is_empty() {
            let next = rest.strip_prefix("-->").ok_or("首版仅支持 --> 有向连线")?;
            let (end, tail) = self.node(next.trim_start(), doc)?;
            if start == end {
                return Err("连线的起点和终点不能是同一个节点");
            }
            if self.connected.insert((start, end)) {
                if self.edges.len() == MAX_EDGES {
                    return Err("连线不能超过 256 条");
                }
                self.edges.push((start, end));
            }
            start = end;
            rest = tail;
        }
        Ok(())
    }

    fn node<'a>(
        &mut self,
        input: &'a str,
        doc: &mut Document,
    ) -> Result<(usize, &'a str), &'static str> {
        let key_end = input
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
            .unwrap_or(input.len());
        let key = &input[..key_end];
        if key.is_empty() || key.len() > 64 {
            return Err("节点编号须为 1 至 64 个英文字母、数字或下划线");
        }
        let mut rest = input[key_end..].trim_start();
        let shape = match rest.as_bytes().first() {
            Some(b'[') => Some((ShapeKind::Rect, ']')),
            Some(b'(') => Some((ShapeKind::RoundedRect, ')')),
            Some(b'{') => Some((ShapeKind::Diamond, '}')),
            _ => None,
        };
        let shape = if let Some((kind, end)) = shape {
            let label_input = rest[1..].trim_start();
            let (label, tail) = if let Some(quoted) = label_input.strip_prefix('"') {
                let (label, tail) = quoted.split_once('"').ok_or("节点文字缺少结束引号")?;
                let tail = tail
                    .trim_start()
                    .strip_prefix(end)
                    .ok_or("节点缺少闭合括号")?;
                (label, tail)
            } else {
                let (label, tail) = label_input.split_once(end).ok_or("节点缺少闭合括号")?;
                if label.contains(['[', ']', '(', ')', '{', '}', '"']) {
                    return Err("节点文字含括号时请加双引号");
                }
                (label.trim(), tail)
            };
            if label.is_empty() || label.chars().count() > 120 {
                return Err("节点文字须为 1 至 120 个字符");
            }
            rest = tail.trim_start();
            Some((kind, label.to_owned()))
        } else {
            None
        };
        if let Some(&index) = self.indices.get(key) {
            if let Some(shape) = shape {
                let existing = &mut self.nodes[index].shape;
                if existing.as_ref().is_some_and(|existing| *existing != shape) {
                    return Err("同一个节点有不同的形状或文字");
                }
                *existing = Some(shape);
            }
            return Ok((index, rest));
        }
        if self.nodes.len() == MAX_NODES {
            return Err("节点不能超过 128 个");
        }
        if matches!(
            key,
            "subgraph"
                | "end"
                | "classDef"
                | "class"
                | "style"
                | "click"
                | "linkStyle"
                | "direction"
        ) {
            return Err("首版只支持基本节点和连线");
        }
        let index = self.nodes.len();
        self.indices.insert(key.to_owned(), index);
        self.nodes.push(Node {
            id: doc.alloc_id(),
            key: key.to_owned(),
            shape,
        });
        Ok((index, rest))
    }

    fn layout(self, direction: Direction, mut doc: Document) -> Result<Document, String> {
        let mut incoming = vec![0; self.nodes.len()];
        let mut outgoing = vec![Vec::new(); self.nodes.len()];
        for &(start, end) in &self.edges {
            incoming[end] += 1;
            outgoing[start].push(end);
        }
        let mut rank = vec![0; self.nodes.len()];
        let mut remaining: Vec<_> = (0..self.nodes.len()).collect();
        while !remaining.is_empty() {
            // 有回路时从入边最少的节点断开排序，连线仍按原图保留。
            let next = remaining
                .iter()
                .enumerate()
                .min_by_key(|&(_, &id)| incoming[id])
                .map_or(0, |(index, _)| index);
            let start = remaining.remove(next);
            for &end in &outgoing[start] {
                if remaining.contains(&end) {
                    incoming[end] -= 1;
                    rank[end] = rank[end].max(rank[start] + 1);
                }
            }
        }
        let mut counts = vec![0; self.nodes.len()];
        for &level in &rank {
            counts[level] += 1;
        }
        let mut lanes = vec![0; self.nodes.len()];
        let ids: Vec<_> = self.nodes.iter().map(|node| node.id).collect();
        for (node, level) in self.nodes.into_iter().zip(rank) {
            let lane = f64::from(lanes[level]) - f64::from(counts[level] - 1) / 2.0;
            lanes[level] += 1;
            let (x, y) = match direction {
                Direction::Right => (level as f64 * 288.0, lane * 170.0),
                Direction::Left => (level as f64 * -288.0, lane * 170.0),
                Direction::Down => (lane * 288.0, level as f64 * 170.0),
                Direction::Up => (lane * 288.0, level as f64 * -170.0),
            };
            let (kind, text) = node.shape.unwrap_or((ShapeKind::Rect, node.key));
            let width = if kind == ShapeKind::Diamond {
                220.0
            } else {
                200.0
            };
            let bounds = Rect::new(x - width / 2.0, y - 48.0, x + width / 2.0, y + 48.0);
            doc.add(Element {
                id: node.id,
                name: doc.next_name(kind.spec().label),
                kind: ElementKind::Shape {
                    kind,
                    bounds,
                    text,
                    text_runs: Vec::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        for (start, end) in self.edges {
            let start = ArrowEndpoint::Bound(ids[start]);
            let end = ArrowEndpoint::Bound(ids[end]);
            if !doc.elements().valid_arrow_structure(start, end) {
                return Err("流程图包含无法连接的节点".into());
            }
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: doc.next_name("箭头"),
                kind: ElementKind::Arrow {
                    start,
                    end,
                    label: String::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        Ok(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_sources_over_byte_limit() {
        let mut source = "flowchart LR\nA --> B\n%% ".to_owned();
        source.push_str(&"中".repeat(MAX_SOURCE_BYTES / 3 + 2));
        assert_eq!(
            parse(&source).err().as_deref(),
            Some("Mermaid 文本超过 32 KiB")
        );
    }
}
