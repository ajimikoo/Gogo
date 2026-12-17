use std::process::Command;

#[test]
fn native_overlay_clicks_drive_widgets() {
    let result = Command::new(env!("CARGO_BIN_EXE_GogoIsland"))
        .args(["--renderer", "slint", "--click-test"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    assert!(String::from_utf8_lossy(&result.stdout).contains("overlay clicks passed"));
}

#[test]
fn native_overlay_disarms_idle_win32_timer() {
    let result = Command::new(env!("CARGO_BIN_EXE_GogoIsland"))
        .args(["--idle-timer-test", "2"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success(),
        "status={:?}\nstdout={stdout}\nstderr={stderr}",
        result.status
    );
    assert!(stdout.contains("idle_timer_test=PASS"), "stdout={stdout}");
    assert!(stdout.contains("idle_deliveries=0"), "stdout={stdout}");
    assert!(stdout.contains("idle_empty=0"), "stdout={stdout}");
}

#[test]
fn unknown_renderer_is_an_error() {
    let out = Command::new(env!("CARGO_BIN_EXE_GogoIsland"))
        .args(["--renderer", "missing", "--click-test"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Expected --renderer"));
}
