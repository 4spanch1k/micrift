//! C interface used by the macOS app. See `app/macos/Sources/CMicrift/include/micrift.h`,
//! which must stay in step with this file.

use crate::{Engine, Mode, Params, Route};
use std::ffi::{c_char, CStr};

#[repr(C)]
pub struct MicriftParams {
    pub window: u32,
    pub interval: u32,
    pub pitch: f32,
    pub formant: f32,
    pub voice: bool,
    pub denoise: bool,
    pub muted: bool,
}

#[repr(C)]
pub struct MicriftStatus {
    pub state: u8,
    pub dropped: u64,
    pub missing: u64,
    pub latency_frames: u32,
}

#[no_mangle]
pub extern "C" fn micrift_engine_new() -> *mut Engine {
    Box::into_raw(Box::new(Engine::new(Params::default())))
}

/// # Safety
/// `engine` must come from `micrift_engine_new` and not be used again.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_free(engine: *mut Engine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// # Safety
/// `engine` must be live; `device` and `ai_folder` are null or NUL-terminated strings.
/// Calls on one engine must not overlap.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_start(
    engine: *mut Engine,
    device: *const c_char,
    ai_folder: *const c_char,
    headphones: bool,
) {
    let Some(engine) = (unsafe { engine.as_mut() }) else {
        return;
    };
    let string = |text: *const c_char| {
        (!text.is_null()).then(|| {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        })
    };
    let device = string(device);
    engine.set_route(Route {
        ai: string(ai_folder).map(Into::into),
        headphones,
    });
    engine.start(Mode::Voice, device);
}

/// # Safety
/// `engine` must be live. Calls on one engine must not overlap.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_stop(engine: *mut Engine) {
    if let Some(engine) = unsafe { engine.as_mut() } {
        engine.stop();
    }
}

/// # Safety
/// `engine` must be live and `params` readable.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_set(engine: *const Engine, params: *const MicriftParams) {
    let (Some(engine), Some(params)) = (unsafe { engine.as_ref() }, unsafe { params.as_ref() })
    else {
        return;
    };
    let (window, interval) = (params.window as usize, params.interval as usize);
    // The same limits as the command line; anything else falls back to the default.
    let valid = (256..=8192).contains(&window) && interval >= 64 && interval <= window / 2;
    engine.set_params(Params {
        window: if valid {
            (window, interval)
        } else {
            Params::default().window
        },
        pitch: params.pitch,
        formant: params.formant,
        voice: params.voice,
        denoise: params.denoise,
        muted: params.muted,
    });
}

/// # Safety
/// `engine` must be live and `status` writable.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_status(engine: *const Engine, status: *mut MicriftStatus) {
    let (Some(engine), false) = (unsafe { engine.as_ref() }, status.is_null()) else {
        return;
    };
    let snapshot = engine.snapshot();
    unsafe {
        status.write(MicriftStatus {
            state: snapshot.state as u8,
            dropped: snapshot.dropped,
            missing: snapshot.missing,
            latency_frames: snapshot.latency_frames as u32,
        });
    }
}

/// # Safety
/// `engine` must be live; `input` and `output` must each hold `count` floats.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_waveform(
    engine: *const Engine,
    input: *mut f32,
    output: *mut f32,
    count: usize,
) -> usize {
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    if input.is_null() || output.is_null() {
        return 0;
    }
    let input = unsafe { std::slice::from_raw_parts_mut(input, count) };
    let output = unsafe { std::slice::from_raw_parts_mut(output, count) };
    engine.waveform(input, output)
}

/// Writes `text` as a NUL-terminated string, cut at a character boundary.
unsafe fn write_string(text: &str, buffer: *mut c_char, length: usize) {
    if buffer.is_null() || length == 0 {
        return;
    }
    let mut end = text.len().min(length - 1);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), buffer.cast::<u8>(), end);
        *buffer.add(end) = 0;
    }
}

/// # Safety
/// `engine` must be live; `buffer` must hold `length` bytes.
#[no_mangle]
pub unsafe extern "C" fn micrift_engine_error(
    engine: *const Engine,
    buffer: *mut c_char,
    length: usize,
) {
    if let Some(engine) = unsafe { engine.as_ref() } {
        unsafe { write_string(&engine.error(), buffer, length) };
    }
}

/// Microphone names, one per line.
///
/// # Safety
/// `buffer` must hold `length` bytes.
#[no_mangle]
pub unsafe extern "C" fn micrift_input_devices(buffer: *mut c_char, length: usize) {
    unsafe { write_string(&crate::input_device_names().join("\n"), buffer, length) };
}

#[no_mangle]
pub extern "C" fn micrift_has_blackhole() -> bool {
    crate::has_blackhole()
}
