//! Limits how much memory a script can use, beyond what V8 counts by itself.

use std::{
    alloc::{self, Layout},
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};

use deno_core::v8;

/// The data of typed arrays, which is not on V8's heap.
pub const BUFFER_LIMIT: usize = 256 << 20;
/// How much the whole app may grow while a script runs. There are ways to use memory that cannot be
/// limited otherwise, such as growing a WebAssembly memory.
pub const GROWTH_LIMIT: u64 = 1 << 30;

/// Refuses to make typed arrays once there is too much in them. Scripts get a RangeError.
pub fn limited_allocator(limit: usize) -> v8::UniqueRef<v8::Allocator> {
    let handle = Arc::into_raw(Arc::new(Limited {
        used: AtomicUsize::new(0),
        limit,
    }));
    // SAFETY: the handle stays valid until V8 gives it to `drop`.
    unsafe { v8::new_rust_allocator(handle, &VTABLE) }
}

struct Limited {
    used: AtomicUsize,
    limit: usize,
}

static VTABLE: v8::RustAllocatorVtable<Limited> = v8::RustAllocatorVtable {
    allocate,
    // Zeroing new pages costs nothing.
    allocate_uninitialized: allocate,
    free,
    drop: release,
};

fn layout(len: usize) -> Option<Layout> {
    Layout::from_size_align(len.max(1), 16).ok()
}

unsafe extern "C" fn allocate(handle: &Limited, len: usize) -> *mut c_void {
    let before = handle.used.fetch_add(len, SeqCst);
    let fits = before.checked_add(len).is_some_and(|n| n <= handle.limit);
    let data = match layout(len) {
        // SAFETY: the size is not zero.
        Some(layout) if fits => unsafe { alloc::alloc_zeroed(layout) },
        _ => std::ptr::null_mut(),
    };
    if data.is_null() {
        handle.used.fetch_sub(len, SeqCst);
    }
    data.cast()
}

unsafe extern "C" fn free(handle: &Limited, data: *mut c_void, len: usize) {
    if data.is_null() {
        return;
    }
    handle.used.fetch_sub(len, SeqCst);
    if let Some(layout) = layout(len) {
        // SAFETY: it comes from `allocate`, with the same length.
        unsafe { alloc::dealloc(data.cast(), layout) };
    }
}

unsafe extern "C" fn release(handle: *const Limited) {
    // SAFETY: it comes from `limited_allocator`.
    drop(unsafe { Arc::from_raw(handle) });
}

/// How much memory the app uses, in bytes.
#[cfg(target_os = "macos")]
pub fn app_memory() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: this is how it is meant to be called, and the buffer is of the right type.
    let result = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr().cast(),
        )
    };
    // SAFETY: all zeros is valid, too.
    (result == 0).then(|| unsafe { info.assume_init() }.ri_phys_footprint)
}

#[cfg(not(target_os = "macos"))]
pub fn app_memory() -> Option<u64> {
    None
}
