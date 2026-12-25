//! Puts the icon in the Windows program. GPUI uses it for the windows too.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        embed_resource::compile(
            "assets/logo/hubbub.rc",
            embed_resource::ParamsIncludeDirs(["assets/logo"]),
        )
        .manifest_optional()
        .expect("the icon can be added");
    }
}
