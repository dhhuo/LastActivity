fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // 编译期把图标与版本信息链进 exe。缺少资源编译器（rc.exe / windres）时只告警，
    // 不让构建失败——功能不依赖资源段，CI 上也能过。
    let result = std::panic::catch_unwind(|| {
        embed_resource::compile("app.rc", embed_resource::NONE);
    });
    if result.is_err() {
        println!("cargo:warning=未找到资源编译器，跳过图标与版本信息");
    }
}
