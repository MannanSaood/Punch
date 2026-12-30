//! "Send with Punch" in the menu of files on macOS. The system calls it a
//! service. `Info.plist` announces it, and the system starts Punch if needed.

use objc2::rc::Retained;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSPasteboard, NSPasteboardTypeFileURL};
use objc2_foundation::{NSObject, NSString, NSURL};
use std::path::PathBuf;
use tauri::AppHandle;

define_class!(
    // SAFETY: `NSObject` asks nothing of its subclasses, and there is no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = AppHandle]
    struct Service;

    impl Service {
        /// The name is that of `NSMessage` in `Info.plist`.
        #[unsafe(method(sendWithPunch:userData:error:))]
        fn send(&self, chosen: &NSPasteboard, _: Option<&NSString>, error: *mut *mut NSString) {
            let files = paths(chosen);
            if !files.is_empty() {
                super::show(self.ivars());
                return super::offer(self.ivars(), files);
            }
            tracing::warn!("the menu of the Finder gave nothing that is a file");
            let message = NSString::from_str("There is no file to send.");
            if !error.is_null() {
                // SAFETY: the system passes a place for the message, or null.
                unsafe { *error = Retained::autorelease_ptr(message) };
            }
        }
    }
);

fn paths(chosen: &NSPasteboard) -> Vec<PathBuf> {
    let items = chosen.pasteboardItems();
    let paths = items.iter().flatten().filter_map(|item| {
        // SAFETY: a constant of the system.
        let address = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
        // It can also be the number of a file instead of its path.
        let path = NSURL::URLWithString(&address)?.filePathURL()?.path()?;
        Some(PathBuf::from(path.to_string()))
    });
    paths.collect()
}

/// Has to run while the app starts, on the thread of the windows.
pub fn offer(handle: &AppHandle) {
    let Some(thread) = MainThreadMarker::new() else {
        return;
    };
    let service = Service::alloc().set_ivars(handle.clone());
    // SAFETY: `init` of `NSObject` has this signature.
    let service: Retained<Service> = unsafe { msg_send![super(service), init] };
    // SAFETY: it has the method that `Info.plist` names.
    unsafe { NSApplication::sharedApplication(thread).setServicesProvider(Some(&service)) };
    // As long as the app runs.
    std::mem::forget(service);
}
