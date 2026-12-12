//! The frosted-glass HUD in the middle of the screen: a progress ring that fills up
//! while ⌘Q is held, plus the app name. Main thread only.

use std::cell::RefCell;
use std::f64::consts::PI;
use std::ptr;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua,
    NSBackingStoreType, NSColor, NSEvent, NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSLineBreakMode,
    NSPanel, NSScreen, NSScreenSaverWindowLevel, NSTextAlignment, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGMutablePath};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CABasicAnimation, CAMediaTiming, CAShapeLayer, CATransaction, kCALineCapRound};

const W: f64 = 260.0;
const H: f64 = 200.0;
const RADIUS: f64 = 34.0;
const LINE: f64 = 7.0;

pub struct Hud {
    panel: Retained<NSPanel>,
    ring: Retained<CAShapeLayer>,
    title: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    mtm: MainThreadMarker,
}

thread_local! {
    static HUD: RefCell<Option<Hud>> = const { RefCell::new(None) };
}

/// Creates the shared HUD.
pub fn init(mtm: MainThreadMarker) {
    HUD.with(|h| *h.borrow_mut() = Some(Hud::new(mtm)));
}

/// Runs f with the HUD, once it has been created.
pub fn with(f: impl FnOnce(&Hud)) {
    HUD.with(|h| {
        if let Some(hud) = h.borrow().as_ref() {
            f(hud);
        }
    });
}

fn label(text: &str, size: f64, bold: bool, y: f64, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    let weight = unsafe {
        if bold {
            NSFontWeightSemibold
        } else {
            NSFontWeightRegular
        }
    };
    l.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    let color = if bold {
        NSColor::labelColor()
    } else {
        NSColor::secondaryLabelColor()
    };
    l.setTextColor(Some(&color));
    l.setAlignment(NSTextAlignment::Center);
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    l.setFrame(NSRect::new(
        NSPoint::new(12.0, y),
        NSSize::new(W - 24.0, size + 8.0),
    ));
    l
}

impl Hud {
    fn new(mtm: MainThreadMarker) -> Self {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(W, H));

        // Borderless, never takes focus, ignores the mouse, visible on every Space and over full-screen apps.
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setLevel(NSScreenSaverWindowLevel);
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        if let Some(dark) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }) {
            panel.setAppearance(Some(&dark));
        }
        panel.setAlphaValue(0.0);

        // Rounded frosted-glass background
        let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect);
        effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        effect.setWantsLayer(true);
        if let Some(layer) = effect.layer() {
            layer.setCornerRadius(20.0);
            layer.setMasksToBounds(true);
        }
        panel.setContentView(Some(&effect));

        // Progress ring
        let d = RADIUS * 2.0 + LINE + 2.0;
        let ring_view = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new((W - d) / 2.0, H - 28.0 - d), NSSize::new(d, d)),
        );
        ring_view.setWantsLayer(true);

        // One full circle, clockwise from 12 o'clock
        let path = CGMutablePath::new();
        unsafe {
            CGMutablePath::add_arc(
                Some(&path),
                ptr::null(),
                d / 2.0,
                d / 2.0,
                RADIUS,
                PI / 2.0,
                PI / 2.0 - 2.0 * PI,
                true,
            )
        };
        let frame = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(d, d));
        let make_ring = |r: f64, g: f64, b: f64, a: f64| {
            let layer = CAShapeLayer::new();
            layer.setFrame(frame);
            layer.setPath(Some(&path));
            layer.setFillColor(None);
            layer.setStrokeColor(Some(&CGColor::new_generic_rgb(r, g, b, a)));
            layer.setLineWidth(LINE);
            layer.setLineCap(unsafe { kCALineCapRound });
            layer
        };
        let track = make_ring(1.0, 1.0, 1.0, 0.18);
        let ring = make_ring(1.0, 1.0, 1.0, 0.95);
        if let Some(host) = ring_view.layer() {
            host.addSublayer(&track);
            host.addSublayer(&ring);
        }
        effect.addSubview(&ring_view);

        let title = label("", 16.0, true, 52.0, mtm);
        let hint = label("", 12.0, false, 26.0, mtm);
        effect.addSubview(&title);
        effect.addSubview(&hint);

        Hud {
            panel,
            ring,
            title,
            hint,
            mtm,
        }
    }

    /// Starts a ring that fills linearly from empty to full in `secs` seconds.
    pub fn start_ring(&self, app: &str, secs: f64, count: u32) {
        self.title
            .setStringValue(&NSString::from_str(&format!("Quit {app}")));
        let hint = if count == 0 {
            "Keep holding ⌘Q".to_string()
        } else {
            format!("{count} quit · keep holding for the next")
        };
        self.hint.setStringValue(&NSString::from_str(&hint));

        // The model value is 1 (the ring stays full when done); animate 0 -> 1 on top.
        self.fill_ring();

        let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("strokeEnd")));
        let from = NSNumber::new_f64(0.0);
        let to = NSNumber::new_f64(1.0);
        let from: &AnyObject = &from;
        let to: &AnyObject = &to;
        unsafe {
            anim.setFromValue(Some(from));
            anim.setToValue(Some(to));
        }
        anim.setDuration(secs);
        self.ring
            .addAnimation_forKey(&anim, Some(&NSString::from_str("progress")));

        self.show();
    }

    /// The ring is full and the quit has been sent.
    pub fn quit_done(&self, app: &str) {
        self.title
            .setStringValue(&NSString::from_str(&format!("Quitting {app}")));
        self.hint
            .setStringValue(&NSString::from_str("Keep holding to quit the next app"));
    }

    /// Shows a message with a full ring; the caller hides it later.
    pub fn message(&self, title: &str, hint: &str) {
        self.title.setStringValue(&NSString::from_str(title));
        self.hint.setStringValue(&NSString::from_str(hint));
        self.fill_ring();
        self.show();
    }

    /// Shows a full ring right away, without animation.
    fn fill_ring(&self) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.ring.removeAllAnimations();
        self.ring.setStrokeEnd(1.0);
        CATransaction::commit();
    }

    /// Fades out.
    pub fn hide(&self) {
        self.panel.animator().setAlphaValue(0.0);
    }

    fn show(&self) {
        // Center it on the screen that has the mouse pointer.
        let mouse = NSEvent::mouseLocation();
        let screens = NSScreen::screens(self.mtm);
        let screen = screens
            .iter()
            .find(|s| {
                let f = s.frame();
                mouse.x >= f.origin.x
                    && mouse.x < f.origin.x + f.size.width
                    && mouse.y >= f.origin.y
                    && mouse.y < f.origin.y + f.size.height
            })
            .or_else(|| NSScreen::mainScreen(self.mtm));
        if let Some(screen) = screen {
            let f = screen.frame();
            self.panel.setFrameOrigin(NSPoint::new(
                f.origin.x + (f.size.width - W) / 2.0,
                f.origin.y + (f.size.height - H) / 2.0,
            ));
        }
        self.panel.setAlphaValue(1.0);
        self.panel.orderFrontRegardless();
    }
}
