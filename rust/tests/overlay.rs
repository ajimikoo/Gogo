use std::process::Command;

#[test]
fn native_overlay_clicks_drive_widgets() {
    let result = Command::new(env!("CARGO_BIN_EXE_GogoIsland"))
        .arg("--click-test")
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    assert!(String::from_utf8_lossy(&result.stdout).contains("overlay clicks passed"));
}
