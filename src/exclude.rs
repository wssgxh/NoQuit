//! Excluded apps: NoQuit leaves ⌘Q alone in these, so they quit right away.
//! Matched by bundle ID and saved as `bundle_id<TAB>name` lines. Main thread only.

use std::cell::RefCell;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSModalResponseOK, NSOpenPanel, NSWorkspace};
use objc2_foundation::{NSBundle, NSFileManager, NSString, NSURL};

use crate::settings;

const FILE: &str = "excluded_apps";
/// NoQuit can't exclude itself.
const SELF_BUNDLE_ID: &str = "com.local.noquit";

#[derive(Clone, PartialEq)]
pub struct App {
    pub bundle_id: String,
    pub name: String,
}

thread_local! {
    static LIST: RefCell<Vec<App>> = RefCell::new(load());
}

fn load() -> Vec<App> {
    settings::read(FILE)
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t').unwrap_or((line, line));
            let id = id.trim();
            (!id.is_empty()).then(|| App {
                bundle_id: id.into(),
                name: name.trim().into(),
            })
        })
        .collect()
}

fn save(list: &[App]) {
    let text: String = list
        .iter()
        .map(|a| format!("{}\t{}\n", a.bundle_id, a.name))
        .collect();
    settings::write(FILE, &text);
}

pub fn list() -> Vec<App> {
    LIST.with(|l| l.borrow().clone())
}

pub fn contains(bundle_id: &str) -> bool {
    LIST.with(|l| l.borrow().iter().any(|a| a.bundle_id == bundle_id))
}

pub fn add(apps: impl IntoIterator<Item = App>) {
    LIST.with(|l| {
        let mut list = l.borrow_mut();
        for app in apps {
            if app.bundle_id != SELF_BUNDLE_ID && !list.iter().any(|a| a.bundle_id == app.bundle_id) {
                list.push(app);
            }
        }
        list.sort_by_key(|a| a.name.to_lowercase());
        save(&list);
    });
}

pub fn remove(bundle_id: &str) {
    LIST.with(|l| {
        let mut list = l.borrow_mut();
        list.retain(|a| a.bundle_id != bundle_id);
        save(&list);
    });
}

/// The frontmost app, unless it is NoQuit itself.
pub fn frontmost() -> Option<App> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let bundle_id = app.bundleIdentifier()?.to_string();
    if bundle_id == SELF_BUNDLE_ID {
        return None;
    }
    let name = app
        .localizedName()
        .map_or_else(|| bundle_id.clone(), |s| s.to_string());
    Some(App { bundle_id, name })
}

pub fn frontmost_is_excluded() -> bool {
    frontmost().is_some_and(|app| contains(&app.bundle_id))
}

/// Lets the user pick apps in /Applications to exclude.
pub fn choose(mtm: MainThreadMarker) -> Vec<App> {
    // A menu bar app isn't active, so activate it or the panel opens behind other windows.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);

    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(true);
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(
        "/Applications",
    ))));
    panel.setMessage(Some(&NSString::from_str(
        "Choose apps to exclude. In these apps ⌘Q quits right away without holding.",
    )));
    panel.setPrompt(Some(&NSString::from_str("Exclude")));
    if panel.runModal() != NSModalResponseOK {
        return Vec::new();
    }

    let files = NSFileManager::defaultManager();
    panel
        .URLs()
        .iter()
        .filter_map(|url| {
            let path = url.path()?;
            let bundle_id = NSBundle::bundleWithPath(&path)?.bundleIdentifier()?.to_string();
            // Localized display name (e.g. "Notes"), without ".app"
            let display = files.displayNameAtPath(&path).to_string();
            let name = display.strip_suffix(".app").unwrap_or(&display).to_string();
            Some(App { bundle_id, name })
        })
        .collect()
}
