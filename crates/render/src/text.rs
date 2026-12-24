//! 从文档标量区间解析字体样式，不查找或加载字库。

use lineto_doc::{FontFamily, FontWeight, Style, TextRun};
use std::ops::Range;

/// 同一段源文的两种索引；区间均为左闭右开。
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTextSpan {
    /// Unicode 标量索引，与文档 `TextRun` 和现有编辑选区一致，不是字形簇索引。
    pub scalars: Range<usize>,
    /// 原始字符串的 UTF-8 字节范围，可直接用于切片。
    pub bytes: Range<usize>,
    pub font_family: FontFamily,
    pub font_size: f32,
    pub font_weight: FontWeight,
}

/// 切分为不重叠的区间。重叠时沿用当前文档画布语义：第一个覆盖该区间的
/// run 优先，未指定的字段回退到基准样式，而不是回退到后续 run。
/// 空字符串没有区间；没有改动文件中的字体标识或文字。
pub fn resolve_text_spans(text: &str, runs: &[TextRun], base: &Style) -> Vec<ResolvedTextSpan> {
    let char_count = text.chars().count();
    let mut boundaries = vec![0, char_count];
    boundaries.extend(
        runs.iter()
            .flat_map(|run| [run.start.min(char_count), run.end.min(char_count)]),
    );
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut byte_start = 0;
    boundaries
        .windows(2)
        .map(|pair| {
            let (start, end) = (pair[0], pair[1]);
            let byte_end = byte_start
                + text[byte_start..]
                    .chars()
                    .take(end - start)
                    .map(char::len_utf8)
                    .sum::<usize>();
            let over = runs
                .iter()
                .find(|run| run.start <= start && run.end >= end)
                .map(|run| &run.style);
            let span = ResolvedTextSpan {
                scalars: start..end,
                bytes: byte_start..byte_end,
                font_family: over
                    .and_then(|style| style.font_family.as_ref())
                    .unwrap_or(&base.font_family)
                    .clone(),
                font_size: over
                    .and_then(|style| style.font_size)
                    .unwrap_or(base.font_size),
                font_weight: over
                    .and_then(|style| style.font_weight)
                    .unwrap_or(base.font_weight),
            };
            byte_start = byte_end;
            span
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::TextStyle;

    #[test]
    fn rich_text_spans_preserve_scalar_offsets_and_first_run_precedence() {
        let text = "中e\u{301}😀Z";
        let base = Style {
            font_family: FontFamily::Kai,
            font_size: 14.0,
            ..Style::default()
        };
        let runs = [
            TextRun {
                start: 1,
                end: 3,
                style: TextStyle {
                    font_weight: Some(FontWeight::Bold),
                    ..TextStyle::default()
                },
            },
            TextRun {
                start: 2,
                end: usize::MAX,
                style: TextStyle {
                    font_family: Some(FontFamily::Installed("Not loaded".into())),
                    font_size: Some(23.0),
                    ..TextStyle::default()
                },
            },
        ];
        let spans = resolve_text_spans(text, &runs, &base);
        let parts: Vec<_> = spans
            .iter()
            .map(|span| {
                (
                    span.scalars.clone(),
                    span.bytes.clone(),
                    &text[span.bytes.clone()],
                    &span.font_family,
                    span.font_size,
                    span.font_weight,
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                (0..1, 0..3, "中", &FontFamily::Kai, 14.0, FontWeight::Normal),
                (1..2, 3..4, "e", &FontFamily::Kai, 14.0, FontWeight::Bold),
                (
                    2..3,
                    4..6,
                    "\u{301}",
                    &FontFamily::Kai,
                    14.0,
                    FontWeight::Bold
                ),
                (
                    3..5,
                    6..11,
                    "😀Z",
                    &FontFamily::Installed("Not loaded".into()),
                    23.0,
                    FontWeight::Normal,
                ),
            ]
        );
        assert!(resolve_text_spans("", &runs, &base).is_empty());
    }
}
