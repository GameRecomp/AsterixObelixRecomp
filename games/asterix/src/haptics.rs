// SPDX-License-Identifier: MIT
//! Rumble for the blows the player lands, besides those taken (`frame`: a hit, a life lost):
//! the game plays a sound for them, recognised by its mark (`rc_hle::dsound::mark`, the length
//! and a checksum of its samples, whatever buffer the game made for it). The rumble goes to the
//! gamepads, or to the device itself when the game is played by touch (`rc_platform::rumble`).
//! docs/RESEARCH.md ("Sounds").

/// A punch that lands (the star on the enemy hit): short and light.
const LANDS: (u32, u32) = (1643, 0x37a8_c9ba);
/// An enemy beaten (its coins fly, the score goes up): longer.
const BEATEN: (u32, u32) = (4096, 0xf7f0_ede0);

/// The rumble for a sound played, if it has one: strength (0 to 1000) and length (ms).
fn rumble_for(mark: (u32, u32)) -> Option<(u32, u32)> {
    match mark {
        LANDS => Some((350, 60)),
        BEATEN => Some((550, 120)),
        _ => None,
    }
}

fn played(mark: (u32, u32)) {
    // The frame's strongest request: two sounds of one blow (the enemy beaten as the punch
    // lands) keep the stronger rumble.
    static LAST: std::sync::Mutex<(u64, u32)> = std::sync::Mutex::new((u64::MAX, 0));
    if let Some((strength, ms)) = rumble_for(mark) {
        let n = rc_platform::frame_number();
        {
            let mut last = LAST.lock().expect("rumble");
            if last.0 == n && last.1 >= strength {
                return;
            }
            *last = (n, strength);
        }
        rc_platform::rumble::start(strength, ms);
        // `RC_TRACE=rumble`: the rumble asked for, and for what.
        if rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("rumble")) {
            rc_runtime::log!("[rumble] frame {n}: {strength} for {ms} ms (a blow landed)");
        }
    }
}

pub fn register() {
    rc_hle::dsound::set_listener(played);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blows_landed_rumble_others_not() {
        assert_eq!(rumble_for(LANDS), Some((350, 60)));
        assert_eq!(rumble_for(BEATEN), Some((550, 120)));
        // The swing of every punch (it lands or not) does not.
        assert_eq!(rumble_for((1297, 0xc5dc_03d2)), None);
    }
}
