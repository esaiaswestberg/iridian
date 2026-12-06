//! Just enough of libltc's C API to decode.

use std::ffi::{c_int, c_longlong, c_void};

use crate::signal::Timecode;

#[repr(C)]
#[derive(Clone)]
struct FrameExt {
    word: [u8; 10],
    start: c_longlong,
    end: c_longlong,
    reverse: c_int,
    tics: [f32; 80],
    min: u8,
    max: u8,
    volume: f64,
}

unsafe extern "C" {
    fn ltc_decoder_create(apv: c_int, queue: c_int) -> *mut c_void;
    fn ltc_decoder_free(d: *mut c_void) -> c_int;
    fn ltc_decoder_write_float(d: *mut c_void, buf: *const f32, size: usize, pos: c_longlong);
    fn ltc_decoder_read(d: *mut c_void, frame: *mut FrameExt) -> c_int;
}

pub struct Decoder(*mut c_void, c_longlong);

impl Decoder {
    pub fn new(rate: f64, fps: f64) -> Self {
        // SAFETY: plain constructor.
        Self(unsafe { ltc_decoder_create((rate / fps) as c_int, 64) }, 0)
    }

    pub fn push(&mut self, samples: &[f32], mut found: impl FnMut(Timecode)) {
        // SAFETY: the decoder is live, and `FrameExt` matches ltc.h.
        unsafe {
            ltc_decoder_write_float(self.0, samples.as_ptr(), samples.len(), self.1);
            self.1 += samples.len() as c_longlong;
            let mut frame: FrameExt = std::mem::zeroed();
            while ltc_decoder_read(self.0, &mut frame) > 0 {
                let mut w = [0; 16];
                w[..10].copy_from_slice(&frame.word);
                if let Some(t) = Timecode::decode(u128::from_le_bytes(w)) {
                    found(t);
                }
            }
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: created by `new` and not used again.
        unsafe { ltc_decoder_free(self.0) };
    }
}
