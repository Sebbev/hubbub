//! Puts the app's icon in the Windows program.

fn main() {
    println!("cargo:rerun-if-changed=../app/assets/logo");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        embed_resource::compile(
            "../app/assets/logo/hubbub.rc",
            embed_resource::ParamsIncludeDirs(["../app/assets/logo"]),
        )
        .manifest_optional()
        .expect("the icon can be added");
    }
}
