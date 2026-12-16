#!/usr/bin/env bash
# 克隆参考项目到 refs/，浅克隆，只读参考。
set -u
cd "$(dirname "$0")/.." || exit 1
mkdir -p refs

repos=(
  "interaction/excalidraw|https://github.com/excalidraw/excalidraw.git"
  "interaction/drawio|https://github.com/jgraph/drawio.git"
  "interaction/drawnix|https://github.com/plait-board/drawnix.git"
  "interaction/tldraw|https://github.com/tldraw/tldraw.git"
  "interaction/xyflow|https://github.com/xyflow/xyflow.git"
  "interaction/logicflow|https://github.com/didi/LogicFlow.git"
  "interaction/flowchart-fun|https://github.com/tone-row/flowchart-fun.git"
  "rust/egui|https://github.com/emilk/egui.git"
  "rust/egui_node_graph|https://github.com/setzer22/egui_node_graph.git"
  "rust/egui_graphs|https://github.com/blitzarx1/egui_graphs.git"
  "rust/rnote|https://github.com/flxzt/rnote.git"
  "rust/graphite|https://github.com/GraphiteEditor/Graphite.git"
  "rust/tiny-skia|https://github.com/RazrFalcon/tiny-skia.git"
  "rust/resvg|https://github.com/linebender/resvg.git"
  "rust/vello|https://github.com/linebender/vello.git"
  "rust/kurbo|https://github.com/linebender/kurbo.git"
  "rust/parley|https://github.com/linebender/parley.git"
  "text/mermaid|https://github.com/mermaid-js/mermaid.git"
  "text/d2|https://github.com/terrastruct/d2.git"
)

fail=0
for entry in "${repos[@]}"; do
  dir="${entry%%|*}"
  url="${entry##*|}"
  target="refs/$dir"
  if [ -d "$target/.git" ]; then
    echo "SKIP  $dir (exists)"
    continue
  fi
  echo "CLONE $dir"
  if ! git clone --depth 1 --single-branch --quiet "$url" "$target"; then
    echo "FAIL  $dir"
    fail=$((fail+1))
  fi
done

echo "---"
echo "done with $fail failure(s)"
du -sh refs/* 2>/dev/null
