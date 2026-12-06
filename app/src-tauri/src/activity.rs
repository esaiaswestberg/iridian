//! Keeps the system from slowing the app down or going to sleep in the middle of a show.

#[cfg(target_os = "macos")]
mod macos {
    use objc2::{rc::Retained, runtime::ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

    /// Something the user relies on is going on, until this is dropped.
    pub struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    // SAFETY: it is only a token to give back to NSProcessInfo, which can be used from any thread.
    unsafe impl Send for Activity {}

    impl Activity {
        pub fn begin() -> Self {
            let options = NSActivityOptions::UserInitiated
                | NSActivityOptions::LatencyCritical
                | NSActivityOptions::IdleDisplaySleepDisabled;
            let reason = NSString::from_str("A show is open");
            let info = NSProcessInfo::processInfo();
            Self(info.beginActivityWithOptions_reason(options, &reason))
        }
    }

    impl Drop for Activity {
        fn drop(&mut self) {
            // SAFETY: the token comes from `beginActivityWithOptions_reason`.
            unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::Activity;

#[cfg(not(target_os = "macos"))]
pub struct Activity;

#[cfg(not(target_os = "macos"))]
impl Activity {
    pub fn begin() -> Self {
        Self
    }
}
