//! LineToIO 桌面程序入口。
//!
//! 骨架阶段：装配各层，验证 crate 依赖方向正确。界面接入 egui 后在此启动窗口。

use lineto_engine::Session;
use lineto_ui::{CanvasView, Toolbar};

fn main() {
    let mut session = Session::new();
    let mut canvas = CanvasView::new();
    let toolbar = Toolbar::new();

    canvas.show(&mut session);

    println!(
        "LineToIO 骨架就绪：{:?} 工具，文档 {} 个元素",
        toolbar.active,
        session.doc().elements().len()
    );
}
