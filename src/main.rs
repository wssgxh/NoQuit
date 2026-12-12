//! NoQuit: hold ⌘Q until the ring fills up to quit an app.
//!
//! A plain ⌘Q is swallowed and a ring starts filling in the HUD. Releasing Q or ⌘
//! early cancels it with a beep. When the ring is full, NoQuit sends ⌘Q on to the
//! frontmost app; if the keys are still held, the next ring starts and quits the
//! next frontmost app, and so on.

mod app_delegate;
mod exclude;
mod hud;
mod settings;
mod sys;
mod tray;

use std::cell::{Cell, RefCell};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

use sys::KeyEvent;

/// Pause after quitting an app before the next ring starts, so the next app can come to the front.
const GAP_MS: u64 = 400;

/// State of the ring; only touched on the main thread.
#[derive(Default)]
struct Ring {
    /// ⌘Q is held, or a preview is running.
    holding: Cell<bool>,
    /// Previewing: animate only, never quit anything.
    preview: Cell<bool>,
    /// Apps quit during the current hold.
    quit_count: Cell<u32>,
    /// Bumped on every new ring and on stop, so stale timers do nothing.
    generation: Cell<u64>,
    /// The app the current ring will quit.
    app: RefCell<String>,
    /// Bumped on every message, so an old hide timer leaves a newer message alone.
    message: Cell<u64>,
}

thread_local! {
    static RING: Ring = Ring::default();
}

fn bump(counter: &Cell<u64>) -> u64 {
    counter.set(counter.get() + 1);
    counter.get()
}

/// Starts a ring for the frontmost app; it quits when the ring is full.
fn start_ring() {
    RING.with(|r| {
        let generation = bump(&r.generation);
        let app = exclude::frontmost().map_or_else(|| "this app".to_string(), |a| a.name);
        if settings::hud() || r.preview.get() {
            let secs = settings::hold_ms() as f64 / 1000.0;
            hud::with(|h| h.start_ring(&app, secs, r.quit_count.get()));
        }
        *r.app.borrow_mut() = app;
        sys::after(settings::hold_ms(), ring_full, generation);
    });
}

fn ring_full(generation: u64) {
    RING.with(|r| {
        if !r.holding.get() || r.generation.get() != generation {
            return;
        }
        // No need to re-check the keys: releasing Q or ⌘ stops the ring through keyUp /
        // flagsChanged. (CGEventSourceKeyState wouldn't work anyway, since the key-down
        // was swallowed and the system never saw Q go down.)
        r.quit_count.set(r.quit_count.get() + 1);
        if !r.preview.get() {
            sys::post_cmd_q();
        }
        hud::with(|h| h.quit_done(&r.app.borrow()));
        if r.preview.get() && r.quit_count.get() >= 2 {
            stop();
        } else {
            sys::after(GAP_MS, next_ring, generation);
        }
    });
}

fn next_ring(generation: u64) {
    let current = RING.with(|r| r.holding.get() && r.generation.get() == generation);
    if current {
        start_ring();
    }
}

/// Stops the ring; beeps if it was released before anything quit.
fn stop() {
    RING.with(|r| {
        if !r.holding.replace(false) {
            return;
        }
        bump(&r.generation);
        r.preview.set(false);
        if r.quit_count.replace(0) == 0 && settings::beep() {
            sys::beep();
        }
        hud::with(|h| h.hide());
    });
}

/// Plays two rings without quitting anything.
pub fn start_preview() {
    let idle = RING.with(|r| {
        let idle = !r.holding.get();
        if idle {
            r.preview.set(true);
            r.holding.set(true);
            r.quit_count.set(0);
        }
        idle
    });
    if idle {
        start_ring();
    }
}

/// Keyboard handler for the event tap; returns true to let the event through.
fn on_key(event: KeyEvent) -> bool {
    let (holding, preview) = RING.with(|r| (r.holding.get(), r.preview.get()));
    match event {
        KeyEvent::FlagsChanged { flags } => {
            if holding && !preview && !sys::is_plain_cmd(flags) {
                stop();
            }
            true
        }
        KeyEvent::Up { keycode } => {
            if keycode == sys::KEY_Q && !preview {
                stop();
            }
            true
        }
        KeyEvent::Down {
            keycode,
            flags,
            repeat,
        } => {
            // Only a plain ⌘Q; ⌘⇧Q (log out), ⌃⌘Q (lock screen) and others pass through.
            if keycode != sys::KEY_Q || !sys::is_plain_cmd(flags) {
                return true;
            }
            if holding {
                return false; // key repeats while holding
            }
            if exclude::frontmost_is_excluded() {
                return true;
            }
            if !repeat {
                RING.with(|r| {
                    r.holding.set(true);
                    r.quit_count.set(0);
                });
                start_ring();
            }
            false
        }
    }
}

/// Shows a message in the HUD for `ms` milliseconds, unless a ring is running.
fn show_message(title: &str, hint: &str, ms: u64) {
    RING.with(|r| {
        if r.holding.get() {
            return;
        }
        let id = bump(&r.message);
        hud::with(|h| h.message(title, hint));
        sys::after(ms, hide_message, id);
    });
}

fn hide_message(id: u64) {
    RING.with(|r| {
        if !r.holding.get() && r.message.get() == id {
            hud::with(|h| h.hide());
        }
    });
}

/// Lets the user know NoQuit is running (at launch, and when it is opened again).
pub fn announce() {
    if sys::tap_installed() {
        let secs = settings::hold_ms() as f64 / 1000.0;
        show_message(
            "NoQuit is running",
            &format!("Hold ⌘Q for {secs}s to quit an app"),
            1800,
        );
    } else {
        show_message(
            "Accessibility access needed",
            "System Settings → Privacy & Security",
            4000,
        );
    }
}

/// Polled until Accessibility access is granted; returns false to stop polling.
fn wait_for_access() -> bool {
    if !sys::install_tap(on_key) {
        return true;
    }
    settings::log("accessibility access granted");
    tray::refresh();
    show_message("NoQuit is ready", "Apps now quit only when you hold ⌘Q", 2500);
    false
}

fn main() {
    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory); // no Dock icon
    hud::init(mtm);
    app_delegate::install(mtm);

    if !sys::install_tap(on_key) {
        sys::accessibility_trusted(true); // shows the system prompt once
        settings::log("waiting for accessibility access");
        sys::every(2000, wait_for_access);
    }

    // The menu bar icon has to be created once the event loop is running.
    sys::after(0, |_| tray::init(), 0);
    sys::every(1000, || {
        tray::update_candidate();
        true
    });
    // The login item starts NoQuit quietly.
    if !std::env::args().any(|a| a == settings::LOGIN_ARG) {
        sys::after(300, |_| announce(), 0);
    }
    settings::log("started");
    app.run();
}
