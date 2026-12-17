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

#[test]
fn compositor_overlay_clicks_drive_widgets() {
    let result = Command::new(env!("CARGO_BIN_EXE_GogoIsland"))
        .args(["--renderer", "compositor", "--click-test"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    assert!(String::from_utf8_lossy(&result.stdout).contains("overlay clicks passed"));
}

#[test]
fn compositor_proof_proves_zero_per_frame_shell_rasterization() {
    let result = Command::new(env!("CARGO_BIN_EXE_GogoIsland"))
        .args(["--renderer", "compositor", "--compositor-proof"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success(),
        "status={:?}\nstdout={stdout}\nstderr={stderr}",
        result.status
    );
    assert!(stdout.contains("compositor_proof=PASS"), "stdout={stdout}");
    assert!(
        stdout.contains("phase=expand_in_flight app_render_calls=0 d2d_begin_draw=0"),
        "stdout={stdout}"
    );
}
