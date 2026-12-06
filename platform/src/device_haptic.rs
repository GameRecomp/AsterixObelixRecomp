// SPDX-License-Identifier: MIT
//! The device's own vibration, for a player who plays by touch (`rumble::by_touch`): Android's
//! motor through SDL's haptic device for it ("VIBRATOR_SERVICE", which SDL's Java side adds when
//! the phone has one; the manifest asks for the VIBRATE permission), iOS's Taptic Engine through
//! UIKit's `UIImpactFeedbackGenerator`. Elsewhere there is none.

/// The device's vibration, if it has one.
pub struct Device {
    #[cfg(target_os = "android")]
    haptic: *mut sdl3::sys::haptic::SDL_Haptic,
    #[cfg(target_os = "ios")]
    generator: *mut std::ffi::c_void,
}

#[cfg(target_os = "android")]
impl Device {
    pub fn open() -> Option<Device> {
        use sdl3::sys::haptic::*;
        use sdl3::sys::init::{SDL_InitSubSystem, SDL_INIT_HAPTIC};
        // SAFETY: plain calls into SDL, on the thread that runs its events; the list SDL returns
        // is read within its length and freed.
        unsafe {
            if !SDL_InitSubSystem(SDL_INIT_HAPTIC) {
                return None;
            }
            let mut n = 0;
            let ids = SDL_GetHaptics(&mut n);
            if ids.is_null() {
                return None;
            }
            let mut found = None;
            for &id in std::slice::from_raw_parts(ids, n.max(0) as usize) {
                let name = SDL_GetHapticNameForID(id);
                if !name.is_null()
                    && std::ffi::CStr::from_ptr(name).to_bytes() == b"VIBRATOR_SERVICE"
                {
                    found = Some(id);
                }
            }
            sdl3::sys::stdinc::SDL_free(ids.cast());
            let haptic = SDL_OpenHaptic(found?);
            if haptic.is_null() {
                return None;
            }
            if !SDL_InitHapticRumble(haptic) {
                SDL_CloseHaptic(haptic);
                return None;
            }
            Some(Device { haptic })
        }
    }

    /// Vibrate at `strength` (0 to 1000) for `ms` milliseconds.
    pub fn play(&mut self, strength: u32, ms: u32) {
        // SAFETY: the device opened in `open`, not closed before `drop`.
        unsafe {
            sdl3::sys::haptic::SDL_PlayHapticRumble(
                self.haptic,
                strength.min(1000) as f32 / 1000.0,
                ms,
            );
        }
    }
}

#[cfg(target_os = "android")]
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the device opened in `open`, closed once.
        unsafe { sdl3::sys::haptic::SDL_CloseHaptic(self.haptic) }
    }
}

#[cfg(target_os = "ios")]
mod objc {
    use std::ffi::{c_char, c_void, CStr};

    pub type Id = *mut c_void;

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
    }

    /// The class named `name`, or null.
    pub unsafe fn class(name: &CStr) -> Id {
        // SAFETY: a NUL-terminated name.
        unsafe { objc_getClass(name.as_ptr()) }
    }

    /// `[receiver selector]` returning an object.
    pub unsafe fn send(receiver: Id, selector: &CStr) -> Id {
        // SAFETY: objc_msgSend called as the method's own type (an object, no arguments); the
        // caller gives a receiver that answers `selector`.
        unsafe {
            let f: unsafe extern "C" fn(Id, Id) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            f(receiver, sel_registerName(selector.as_ptr()))
        }
    }

    /// `[receiver selector:value]` with an integer, returning an object.
    pub unsafe fn send_long(receiver: Id, selector: &CStr, value: isize) -> Id {
        // SAFETY: as `send`, with an NSInteger argument.
        unsafe {
            let f: unsafe extern "C" fn(Id, Id, isize) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            f(receiver, sel_registerName(selector.as_ptr()), value)
        }
    }

    /// `[receiver selector:value]` with a CGFloat (a double on 64-bit iOS).
    pub unsafe fn send_f64(receiver: Id, selector: &CStr, value: f64) {
        // SAFETY: as `send`, with a CGFloat argument and no result.
        unsafe {
            let f: unsafe extern "C" fn(Id, Id, f64) =
                std::mem::transmute(objc_msgSend as *const ());
            f(receiver, sel_registerName(selector.as_ptr()), value)
        }
    }
}

#[cfg(target_os = "ios")]
impl Device {
    pub fn open() -> Option<Device> {
        // SAFETY: UIKit's class (linked with SDL), messages it understands, on the main thread
        // (SDL runs the program's loop there); the generator is kept (retained) until `drop`.
        unsafe {
            let class = objc::class(c"UIImpactFeedbackGenerator");
            if class.is_null() {
                return None;
            }
            // UIImpactFeedbackStyleHeavy: the strength below scales it down.
            let generator = objc::send_long(objc::send(class, c"alloc"), c"initWithStyle:", 2);
            if generator.is_null() {
                return None;
            }
            objc::send(generator, c"prepare");
            Some(Device { generator })
        }
    }

    /// An impact at `strength` (0 to 1000): the Taptic Engine has one length.
    pub fn play(&mut self, strength: u32, _ms: u32) {
        // SAFETY: the generator made in `open`; `impactOccurredWithIntensity:` (iOS 13).
        unsafe {
            objc::send_f64(
                self.generator,
                c"impactOccurredWithIntensity:",
                f64::from(strength.min(1000)) / 1000.0,
            );
            objc::send(self.generator, c"prepare");
        }
    }
}

#[cfg(target_os = "ios")]
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the generator retained in `open`, released once.
        unsafe {
            objc::send(self.generator, c"release");
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl Device {
    pub fn open() -> Option<Device> {
        None
    }

    pub fn play(&mut self, _strength: u32, _ms: u32) {}
}
