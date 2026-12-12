//! Menu bar icon and menu. Main thread only.

use std::cell::{OnceCell, RefCell};

use objc2::MainThreadMarker;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::exclude::{self, App};
use crate::{settings, sys};

const HOLD_CHOICES: [(u64, &str); 5] = [
    (1000, "1 second"),
    (1500, "1.5 seconds"),
    (2000, "2 seconds"),
    (3000, "3 seconds"),
    (5000, "5 seconds"),
];

struct Tray {
    _icon: TrayIcon,
    status: MenuItem,
    hold_menu: Submenu,
    hold_items: Vec<(u64, CheckMenuItem)>,
    exclude_menu: Submenu,
    exclude_current: MenuItem,
    exclude_choose: MenuItem,
    /// The excluded apps listed in the submenu, as (bundle_id, item).
    excluded_items: RefCell<Vec<(String, CheckMenuItem)>>,
    /// The frontmost app, offered by "Exclude <app>".
    candidate: RefCell<Option<App>>,
    hud: CheckMenuItem,
    beep: CheckMenuItem,
    preview: MenuItem,
    login: CheckMenuItem,
    quit: MenuItem,
}

thread_local! {
    static TRAY: OnceCell<Tray> = const { OnceCell::new() };
}

fn with(f: impl FnOnce(&Tray)) {
    TRAY.with(|t| {
        if let Some(tray) = t.get() {
            f(tray);
        }
    });
}

/// Creates the menu bar icon; call once the event loop is running.
pub fn init() {
    let hold_items: Vec<(u64, CheckMenuItem)> = HOLD_CHOICES
        .iter()
        .map(|&(ms, label)| (ms, CheckMenuItem::new(label, true, false, None)))
        .collect();
    let hold_refs: Vec<&dyn IsMenuItem> = hold_items.iter().map(|(_, item)| item as _).collect();
    let hold_menu = Submenu::with_items("", true, &hold_refs).unwrap();

    let exclude_current = MenuItem::new("Exclude Current App", false, None);
    let exclude_choose = MenuItem::new("Choose from Applications…", true, None);
    let exclude_menu = Submenu::with_items(
        "",
        true,
        &[
            &exclude_current,
            &exclude_choose,
            &PredefinedMenuItem::separator(),
            &MenuItem::new("⌘Q quits these apps right away (click to remove):", false, None),
        ],
    )
    .unwrap();

    let status = MenuItem::new("", false, None);
    let hud = CheckMenuItem::new("Show Animation", true, settings::hud(), None);
    let beep = CheckMenuItem::new("Beep When Released Early", true, settings::beep(), None);
    let preview = MenuItem::new("Preview Animation", true, None);
    let login = CheckMenuItem::new("Launch at Login", true, settings::launch_at_login(), None);
    let quit = MenuItem::new("Quit NoQuit", true, None);

    let menu = Menu::new();
    menu.append_items(&[
        &status,
        &PredefinedMenuItem::separator(),
        &hold_menu,
        &exclude_menu,
        &hud,
        &beep,
        &preview,
        &PredefinedMenuItem::separator(),
        &login,
        &quit,
    ])
    .unwrap();

    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon_templated(ring_icon())
        .with_tooltip("NoQuit: hold ⌘Q to quit")
        .build()
        .unwrap();

    let tray = Tray {
        _icon: icon,
        status,
        hold_menu,
        hold_items,
        exclude_menu,
        exclude_current,
        exclude_choose,
        excluded_items: RefCell::default(),
        candidate: RefCell::default(),
        hud,
        beep,
        preview,
        login,
        quit,
    };
    TRAY.with(|t| {
        let _ = t.set(tray);
    });
    MenuEvent::set_event_handler(Some(|e: MenuEvent| on_menu(&e)));
    refresh();
    rebuild_excluded();
}

/// Updates the status line and the hold duration from the current state.
pub fn refresh() {
    with(|t| {
        let hold = settings::hold_ms();
        let secs = hold as f64 / 1000.0;
        if sys::tap_installed() {
            t.status.set_text(format!("Running: hold ⌘Q for {secs}s to quit"));
            t.status.set_enabled(false);
        } else {
            t.status
                .set_text("Accessibility access needed (click to open Settings)");
            t.status.set_enabled(true);
        }
        t.hold_menu.set_text(format!("Hold Duration: {secs}s"));
        for (ms, item) in &t.hold_items {
            item.set_checked(*ms == hold);
        }
    });
}

/// Rebuilds the list of excluded apps in the submenu.
fn rebuild_excluded() {
    with(|t| {
        let mut items = t.excluded_items.borrow_mut();
        for (_, item) in items.drain(..) {
            let _ = t.exclude_menu.remove(&item);
        }
        let apps = exclude::list();
        t.exclude_menu.set_text(match apps.len() {
            0 => "Excluded Apps".to_string(),
            n => format!("Excluded Apps ({n})"),
        });
        if apps.is_empty() {
            items.push((String::new(), CheckMenuItem::new("None", false, false, None)));
        }
        for app in apps {
            items.push((app.bundle_id, CheckMenuItem::new(&app.name, true, true, None)));
        }
        for (_, item) in items.iter() {
            let _ = t.exclude_menu.append(item);
        }
    });
    update_candidate();
}

/// Offers the frontmost app in "Exclude <app>"; called every second.
pub fn update_candidate() {
    with(|t| {
        // While NoQuit itself is frontmost (e.g. the file panel), keep the last app.
        let Some(app) = exclude::frontmost() else { return };
        if exclude::contains(&app.bundle_id) {
            t.exclude_current.set_text(format!("{} Is Excluded", app.name));
            t.exclude_current.set_enabled(false);
        } else {
            t.exclude_current.set_text(format!("Exclude {}", app.name));
            t.exclude_current.set_enabled(true);
        }
        *t.candidate.borrow_mut() = Some(app);
    });
}

fn on_menu(e: &MenuEvent) {
    let id = &e.id;
    with(|t| {
        if id == t.status.id() {
            sys::open_accessibility_settings();
        } else if let Some((ms, _)) = t.hold_items.iter().find(|(_, item)| id == item.id()) {
            settings::set_hold_ms(*ms);
            refresh();
        } else if id == t.exclude_current.id() {
            let app = t.candidate.borrow().clone();
            exclude::add(app);
            rebuild_excluded();
        } else if id == t.exclude_choose.id() {
            // Open the file panel after the menu has closed.
            sys::after(0, |_| choose_apps(), 0);
        } else if id == t.hud.id() {
            settings::set_hud(t.hud.is_checked());
        } else if id == t.beep.id() {
            settings::set_beep(t.beep.is_checked());
        } else if id == t.preview.id() {
            crate::start_preview();
        } else if id == t.login.id() {
            if let Err(err) = settings::set_launch_at_login(t.login.is_checked()) {
                settings::log(&format!("failed to change launch at login: {err}"));
            }
            t.login.set_checked(settings::launch_at_login());
        } else if id == t.quit.id() {
            std::process::exit(0);
        } else {
            // Clicking an excluded app removes it.
            let clicked = t
                .excluded_items
                .borrow()
                .iter()
                .find(|(_, item)| id == item.id())
                .map(|(b, _)| b.clone());
            if let Some(bundle_id) = clicked {
                exclude::remove(&bundle_id);
                rebuild_excluded();
            }
        }
    });
}

fn choose_apps() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let apps = exclude::choose(mtm);
    if !apps.is_empty() {
        exclude::add(apps);
        rebuild_excluded();
    }
}

/// An 18pt ring with a gap and a dot in the middle, drawn as a menu bar template icon.
fn ring_icon() -> Icon {
    const S: usize = 36; // 2x resolution
    let c = S as f64 / 2.0;
    let mut rgba = vec![0u8; S * S * 4];
    for y in 0..S {
        for x in 0..S {
            let (dx, dy) = (x as f64 + 0.5 - c, y as f64 + 0.5 - c);
            let d = (dx * dx + dy * dy).sqrt();
            // Angle clockwise from 12 o'clock; leave a gap from 300° to 360°.
            let angle = (dx.atan2(-dy).to_degrees() + 360.0) % 360.0;
            let ring = if angle < 300.0 {
                (16.0 - d).clamp(0.0, 1.0) * (d - 11.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dot = (5.0 - d).clamp(0.0, 1.0);
            let alpha = ring.max(dot);
            rgba[(y * S + x) * 4 + 3] = (alpha * 255.0) as u8;
        }
    }
    Icon::from_rgba(rgba, S as u32, S as u32).unwrap()
}
