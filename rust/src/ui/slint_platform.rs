//! Minimal Slint platform that hands out pre-created software windows.
//!
//! Slint owns the `Platform` instance globally (per thread) while our hosts need
//! an `Rc<MinimalSoftwareWindow>` to render and dispatch events manually. We
//! therefore push a fresh window into a thread-local FIFO immediately before
//! constructing a generated component; `create_window_adapter` pops that window.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PlatformError, WindowAdapter};

thread_local! {
    static PENDING_WINDOWS: RefCell<VecDeque<Rc<MinimalSoftwareWindow>>> =
        const { RefCell::new(VecDeque::new()) };
    static PLATFORM_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

struct GogoSlintPlatform;

impl Platform for GogoSlintPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        PENDING_WINDOWS
            .with(|queue| queue.borrow_mut().pop_front())
            .map(|window| window as Rc<dyn WindowAdapter>)
            .ok_or_else(|| {
                PlatformError::Other(
                    "GogoIsland Slint platform: no pending software window".to_string(),
                )
            })
    }
}

/// Install the process-wide (thread-local) Slint platform exactly once.
pub(crate) fn ensure_platform() -> Result<(), String> {
    PLATFORM_INSTALLED.with(|installed| {
        if installed.get() {
            return Ok(());
        }
        match slint::platform::set_platform(Box::new(GogoSlintPlatform)) {
            Ok(()) => {
                installed.set(true);
                Ok(())
            }
            Err(err) => Err(format!("failed to install Slint platform: {err}")),
        }
    })
}

/// Create a fresh software window and queue it for the next component `new()`.
pub(crate) fn new_software_window() -> Result<Rc<MinimalSoftwareWindow>, String> {
    new_software_window_with_mode(RepaintBufferType::NewBuffer)
}

/// Create a `ReusedBuffer` software window so Slint only clears and redraws dirty regions.
pub(crate) fn new_reused_software_window() -> Result<Rc<MinimalSoftwareWindow>, String> {
    new_software_window_with_mode(RepaintBufferType::ReusedBuffer)
}

fn new_software_window_with_mode(
    mode: RepaintBufferType,
) -> Result<Rc<MinimalSoftwareWindow>, String> {
    ensure_platform()?;
    let window = MinimalSoftwareWindow::new(mode);
    PENDING_WINDOWS.with(|queue| queue.borrow_mut().push_back(window.clone()));
    Ok(window)
}

/// Remove a still-queued window if component construction failed.
pub(crate) fn discard_pending_window(window: &Rc<MinimalSoftwareWindow>) {
    PENDING_WINDOWS.with(|queue| {
        let mut queue = queue.borrow_mut();
        if queued_ptr_eq(queue.back(), window) {
            queue.pop_back();
        }
        queue.retain(|queued| !Rc::ptr_eq(queued, window));
    });
}

fn queued_ptr_eq(a: Option<&Rc<MinimalSoftwareWindow>>, b: &Rc<MinimalSoftwareWindow>) -> bool {
    a.is_some_and(|a| Rc::ptr_eq(a, b))
}
