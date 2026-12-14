//! 构建脚本：把 app.rc 编译进 exe（图标 + 版本信息）。

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon_rgba.bin");

    #[cfg(windows)]
    {
        // 只嵌图标与版本信息，不附加 manifest（DPI 感知仍由 egui-winit 在运行时设置）
        match embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional() {
            Ok(()) => {}
            Err(e) => panic!("资源编译失败：{e:?}"),
        }
    }
}
