//! The blurred, see-through material macOS puts behind sidebars.

/// Put the system sidebar material behind the window's content, so that the
/// parts drawn translucent show it. Returns false where there is no such thing.
pub fn install(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
        NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
    };
    use raw_window_handle::RawWindowHandle;

    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Ok(handle) = window.window_handle() else { return false };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return false };
    // SAFETY: the handle holds the window's live NSView, and we are on the main thread
    let content: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    // Behind the content view, not inside it: a subview would cover what egui draws
    let Some(frame) = (unsafe { content.superview() }) else { return false };

    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame.bounds());
    effect.setMaterial(NSVisualEffectMaterial::Sidebar);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    effect.setState(NSVisualEffectState::FollowsWindowActiveState);
    effect.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    frame.addSubview_positioned_relativeTo(&effect, NSWindowOrderingMode::Below, Some(content));
    true
}

/// Move the close, minimise and zoom buttons so they sit in the middle of a
/// header `height` points tall. The system puts them back when the window is
/// resized, so this is called every frame and only acts when they have moved.
pub fn center_window_buttons(window: &impl raw_window_handle::HasWindowHandle, height: f64) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSView, NSWindowButton, NSWindowStyleMask};
    use raw_window_handle::RawWindowHandle;

    const LEFT: f64 = 16.0;

    if MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    // SAFETY: the handle holds the window's live NSView, and we are on the main thread
    let content: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(window) = content.window() else { return };
    // In full screen the buttons belong to the system's sliding bar
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let (Some(close), Some(minimise), Some(zoom)) = (
        window.standardWindowButton(NSWindowButton::CloseButton),
        window.standardWindowButton(NSWindowButton::MiniaturizeButton),
        window.standardWindowButton(NSWindowButton::ZoomButton),
    ) else {
        return;
    };
    // The buttons sit in the title bar view, which sits in a container that
    // has to grow too, or they would be clipped and could not be clicked
    let Some(container) = (unsafe { close.superview().and_then(|bar| bar.superview()) }) else { return };

    let y = (height - close.frame().size.height) / 2.0;
    let mut frame = container.frame();
    if frame.size.height == height && close.frame().origin.x == LEFT && close.frame().origin.y == y {
        return;
    }
    frame.size.height = height;
    frame.origin.y = window.frame().size.height - height;
    container.setFrame(frame);

    let step = minimise.frame().origin.x - close.frame().origin.x;
    for (i, button) in [close, minimise, zoom].into_iter().enumerate() {
        let mut origin = button.frame().origin;
        origin.x = LEFT + step * i as f64;
        origin.y = y;
        button.setFrameOrigin(origin);
    }
}

