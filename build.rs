fn main() {
    println!("cargo:rerun-if-changed=src/data/tw3k-faction-creator.rc");
    println!("cargo:rerun-if-changed=src/data/tw3k-faction-creator.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("CARGO_FEATURE_DESKTOP").is_some()
    {
        embed_resource::compile_for(
            "src/data/tw3k-faction-creator.rc",
            ["tw3k-faction-creator"],
            embed_resource::NONE,
        )
        .manifest_required()
        .expect("embed the TW3K Faction Creator Windows icon");
    }
}
