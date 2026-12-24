#[path = "../packaging/stamp.rs"]
mod stamp;

fn main() {
    let program = stamp::Program {
        file: "huddlemux-setup",
        title: "Huddlemux Kurulumu",
        about: "Huddlemux Desktop’ı ve terminal uygulamasını kurar, günceller ve kaldırır.",
    };
    stamp::stamp("../..", &program);
    // Request the launching user's token explicitly for this per-user installer.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo::rustc-link-arg-bin=huddlemux-setup=/MANIFEST:EMBED");
        println!(
            "cargo::rustc-link-arg-bin=huddlemux-setup=/MANIFESTUAC:level='asInvoker' uiAccess='false'"
        );
    }
}
