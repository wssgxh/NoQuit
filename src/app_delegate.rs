//! App delegate: gives visible feedback when the running app is opened again,
//! since a menu bar app has no window to show.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

use crate::sys;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NoQuitAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        /// Called when the running app is opened again from Finder or Launchpad.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _has_visible_windows: bool) -> bool {
            if sys::tap_installed() {
                crate::announce();
            } else {
                show_permission_alert(self.mtm());
            }
            true
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// Installs the delegate (NSApplication holds it weakly, so it is leaked on purpose).
pub fn install(mtm: MainThreadMarker) {
    let delegate = AppDelegate::new(mtm);
    NSApplication::sharedApplication(mtm).setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    std::mem::forget(delegate);
}

/// Asks the user to grant Accessibility access.
fn show_permission_alert(mtm: MainThreadMarker) {
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str("NoQuit Needs Accessibility Access"));
    alert.setInformativeText(&NSString::from_str(
        "Turn on NoQuit in System Settings → Privacy & Security → Accessibility.\n\n\
         If NoQuit is already listed but doesn't work (for example after a rebuild), \
         select it, click \"−\" to remove it, then open NoQuit again and turn it on.\n\n\
         NoQuit starts working as soon as access is granted. No restart needed.",
    ));
    alert.addButtonWithTitle(&NSString::from_str("Open System Settings"));
    alert.addButtonWithTitle(&NSString::from_str("Later"));
    if alert.runModal() == NSAlertFirstButtonReturn {
        sys::open_accessibility_settings();
    }
}
