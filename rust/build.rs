fn main() {
    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let config = slint_build::CompilerConfiguration::new();

    let island_out = out_dir.join("island_ui.rs");
    slint_build::compile_with_output_path("ui/island.slint", &island_out, config.clone())
        .expect("compile ui/island.slint");
    println!(
        "cargo:rustc-env=GOGO_ISLAND_SLINT_RS={}",
        island_out.display()
    );

    let settings_out = out_dir.join("settings_ui.rs");
    slint_build::compile_with_output_path("ui/settings.slint", &settings_out, config)
        .expect("compile ui/settings.slint");
    println!(
        "cargo:rustc-env=GOGO_SETTINGS_SLINT_RS={}",
        settings_out.display()
    );

    println!("cargo:rerun-if-changed=ui/island.slint");
    println!("cargo:rerun-if-changed=ui/settings.slint");
    println!("cargo:rerun-if-changed=ui");
}
