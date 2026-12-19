//! 把 assets/icon.ico 编进 exe 资源，资源管理器和任务栏显示应用图标。

fn main() {
    if std::env::var_os("CARGO_CFG_TARGET_OS").as_deref() != Some(std::ffi::OsStr::new("windows")) {
        return;
    }
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon.ico");
    res.set("ProductName", "LineToIO");
    res.set("FileDescription", "LineToIO 轻量流程图编辑器");
    if let Err(error) = res.compile() {
        // 交叉编译或缺少资源工具时只告警：不该因为图标让整个构建失败。
        println!("cargo:warning=嵌入 Windows 图标失败：{error}");
    }
}
