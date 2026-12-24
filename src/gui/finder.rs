//! Files that macOS asks the app to open: a double click in Finder, "Open
//! With", or a file dropped on the Dock icon.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WAKE: OnceLock<egui::Context> = OnceLock::new();

/// Files handed over since the last call
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut OPENED.lock().unwrap())
}

/// Redraw through `ctx` when files arrive, so they open straight away
pub fn wake_with(ctx: &egui::Context) {
    let _ = WAKE.set(ctx.clone());
}

/// Start listening. Must run on the main thread before the app launches, as
/// the file it was started with arrives during launch.
pub fn install() {
    mac::install();
}

mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{AnyThread, MainThreadMarker, define_class, msg_send, sel};
    use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification};
    use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSObject, NSURL};

    use super::{OPENED, WAKE};

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "KolomLaunchObserver"]
        struct LaunchObserver;

        impl LaunchObserver {
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish_launching(&self, _notification: &NSNotification) {
                add_open_handler();
            }
        }
    );

    /// `application:openURLs:` of the application delegate
    extern "C-unwind" fn open_urls(_: &AnyObject, _: Sel, _: &NSApplication, urls: &NSArray<NSURL>) {
        let paths = urls.iter().filter_map(|url| url.path()).map(|p| p.to_string().into());
        OPENED.lock().unwrap().extend(paths);
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint();
        }
    }

    /// The window library owns the delegate and has no way to report opened
    /// files, so the one method it lacks is added to its class.
    fn add_open_handler() {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        let Some(delegate) = app.delegate() else { return };
        let object: &AnyObject = delegate.as_ref();
        let class: *const AnyClass = object.class();
        type Handler = extern "C-unwind" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>);
        // SAFETY: the types string matches the function: no return value, then
        // self, the selector and two objects. An existing method is not replaced.
        unsafe {
            let imp: Imp = std::mem::transmute::<Handler, Imp>(open_urls);
            objc2::ffi::class_addMethod(class.cast_mut(), sel!(application:openURLs:), imp, c"v@:@@".as_ptr());
        }
        // Set again so AppKit notices the new method
        app.setDelegate(None);
        app.setDelegate(Some(&delegate));
    }

    pub fn install() {
        let observer: Retained<LaunchObserver> = unsafe { msg_send![LaunchObserver::alloc(), init] };
        // SAFETY: the selector exists on the observer and takes the notification
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &observer,
                sel!(willFinishLaunching:),
                Some(NSApplicationWillFinishLaunchingNotification),
                None,
            );
        }
        // Needed for as long as the app runs
        std::mem::forget(observer);
    }
}
