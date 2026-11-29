//! Objective-C classes of the AppKit backend: the flipped container /
//! canvas view, the window (key handling) and one target object that
//! receives actions and delegate calls.

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSControlTextEditingDelegate, NSEvent, NSImageView,
    NSMenuItem, NSSplitView, NSSplitViewDelegate, NSTextField, NSTextFieldDelegate, NSToolbar,
    NSToolbarDelegate, NSToolbarItem, NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{
    NSArray, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};

use super::super::W;
use super::{draw, input, layout, reg, shell};

define_class!(
    /// Flipped view for boxes, lists, canvases: layout, drawing and input
    /// are looked up in the registry.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TileBossView"]
    pub struct TkView;

    impl TkView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            unsafe {
                let _: () = msg_send![super(self), setFrameSize: size];
            }
            layout::frame_changed(self);
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            draw::draw_view(self);
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, p: NSPoint) -> *mut NSView {
            if reg::get(w(self), |e| e.passthrough).unwrap_or(false) {
                return std::ptr::null_mut();
            }
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: p] };
            // Static labels and images never take clicks: the tk view around
            // them handles (or passes on) the click, as in GTK.
            if !hit.is_null() {
                let v = unsafe { &*hit };
                let static_label = v
                    .downcast_ref::<NSTextField>()
                    .is_some_and(|t| !t.isEditable() && !t.isSelectable());
                if static_label || v.downcast_ref::<NSImageView>().is_some() {
                    return self as *const TkView as *mut NSView;
                }
            }
            hit
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            input::reset_cursor_rects(self);
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            reg::get(w(self), |e| e.focusable).unwrap_or(false)
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            if !input::mouse_down(self, e, 1) {
                unsafe { msg_send![super(self), mouseDown: e] }
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, e: &NSEvent) {
            if !input::mouse_down(self, e, 3) {
                unsafe { msg_send![super(self), rightMouseDown: e] }
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, e: &NSEvent) {
            if !input::mouse_dragged(self, e) {
                unsafe { msg_send![super(self), mouseDragged: e] }
            }
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, e: &NSEvent) {
            if !input::mouse_dragged(self, e) {
                unsafe { msg_send![super(self), rightMouseDragged: e] }
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            if !input::mouse_up(self, e, 1) {
                unsafe { msg_send![super(self), mouseUp: e] }
            }
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, e: &NSEvent) {
            if !input::mouse_up(self, e, 3) {
                unsafe { msg_send![super(self), rightMouseUp: e] }
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, e: &NSEvent) {
            if !input::mouse_moved(self, e) {
                unsafe { msg_send![super(self), mouseMoved: e] }
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, e: &NSEvent) {
            if !input::mouse_exited(self) {
                unsafe { msg_send![super(self), mouseExited: e] }
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, e: &NSEvent) {
            if !input::scroll_wheel(self, e) {
                unsafe { msg_send![super(self), scrollWheel: e] }
            }
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self, e: &NSEvent) {
            if !input::magnify(self, e) {
                unsafe { msg_send![super(self), magnifyWithEvent: e] }
            }
        }

        #[unsafe(method(rotateWithEvent:))]
        fn rotate(&self, e: &NSEvent) {
            if !input::rotate(self, e) {
                unsafe { msg_send![super(self), rotateWithEvent: e] }
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            if !input::key_down(w(self), e) {
                unsafe { msg_send![super(self), keyDown: e] }
            }
        }
    }
);

impl TkView {
    pub fn new(mtm: MainThreadMarker) -> Retained<TkView> {
        let this = TkView::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

define_class!(
    /// Window that passes unhandled keys to tk key handlers.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "TileBossWindow"]
    pub struct TkWindow;

    impl TkWindow {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            if !input::key_down(W(self as *const _ as *mut _), e) {
                unsafe { msg_send![super(self), keyDown: e] }
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, e: &NSEvent) -> bool {
            shell::extra_key(e) || unsafe { msg_send![super(self), performKeyEquivalent: e] }
        }

        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
    }
);

define_class!(
    /// Receives control actions, menu actions and delegate calls.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TileBossTarget"]
    #[ivars = OnceCell<Box<dyn Fn()>>]
    pub struct Target;

    impl Target {
        #[unsafe(method(fire:))]
        fn fire(&self, sender: *mut AnyObject) {
            reg::fire(W(sender as *mut _));
        }

        #[unsafe(method(menuAction:))]
        fn menu_action(&self, sender: &NSMenuItem) {
            shell::menu_action(sender.tag());
        }
    }

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSApplicationDelegate for Target {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            if let Some(f) = self.ivars().get() {
                f();
            }
        }

        /// Documents opened from Finder (double-click, Open With, drop on
        /// the Dock icon); may come before `applicationDidFinishLaunching:`.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            let paths = urls.iter().filter_map(|u| u.path()).map(|p| p.to_string());
            shell::files_opened(paths.collect());
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn terminate_after_last_window(&self, _app: &NSApplication) -> bool {
            true
        }
    }

    unsafe impl NSWindowDelegate for Target {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, n: &NSNotification) {
            if let Some(o) = n.object() {
                super::window_closed(W(Retained::as_ptr(&o) as *mut _));
            }
        }
    }

    unsafe impl NSControlTextEditingDelegate for Target {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, n: &NSNotification) {
            if let Some(o) = n.object() {
                reg::fire_changed(W(Retained::as_ptr(&o) as *mut _));
            }
        }
    }

    unsafe impl NSTextFieldDelegate for Target {}

    unsafe impl NSSplitViewDelegate for Target {
        #[unsafe(method(splitView:resizeSubviewsWithOldSize:))]
        fn split_resize(&self, split: &NSSplitView, old: NSSize) {
            layout::paned_resize(split, old);
        }
    }

    unsafe impl NSToolbarDelegate for Target {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_item(
            &self,
            toolbar: &NSToolbar,
            id: &NSString,
            _flag: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            shell::toolbar_item(&toolbar.identifier().to_string(), &id.to_string())
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn toolbar_default(&self, toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            shell::toolbar_ids(&toolbar.identifier().to_string())
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn toolbar_allowed(&self, toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            shell::toolbar_ids(&toolbar.identifier().to_string())
        }
    }
);

thread_local! {
    static TARGET: OnceCell<Retained<Target>> = const { OnceCell::new() };
}

/// The shared target / delegate object.
pub fn target() -> Retained<Target> {
    TARGET.with(|t| {
        t.get_or_init(|| {
            let mtm = MainThreadMarker::new().expect("tk on the main thread");
            let this = Target::alloc(mtm).set_ivars(OnceCell::new());
            unsafe { msg_send![super(this), init] }
        })
        .clone()
    })
}

/// Set what `applicationDidFinishLaunching:` runs.
pub fn on_launch(f: impl Fn() + 'static) {
    let _ = target().ivars().set(Box::new(f));
}

fn w(v: &TkView) -> W {
    W(v as *const TkView as *mut _)
}
