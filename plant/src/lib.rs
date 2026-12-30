// SPDX-FileCopyrightText: 2026 Umut Durak
// SPDX-License-Identifier: MIT
//! The plant of the altitude-hold demonstration (REQ-HIL-PLANT).
//!
//! The model is a longitudinal short-period approximation of a light transport aircraft, cut down
//! to the states that a first course needs: pitch, flight path, altitude and speed. It is honest
//! about being an approximation — the numbers are chosen so that the short period has a damping
//! ratio near 0.7 and a natural frequency near 1 rad/s, which is what a student can see on a plot
//! and reason about, not what a flight-test program would fit.
//!
//! The model is a dynamic library with the named-signal ABI of the simulation framework: the
//! framework loads it, sets the inputs, calls `fmu_step` once per simulation step and reads the
//! outputs back. Nothing in the model knows about the target or the link.
#![allow(clippy::missing_safety_doc)]

use std::sync::Mutex;

/// The state and the parameters of the plant.
#[derive(Debug, Clone, Copy)]
pub struct Plant {
    /// The altitude, in feet.
    pub altitude_ft: f64,
    /// The flight path angle, in degrees.
    pub gamma_deg: f64,
    /// The pitch angle, in degrees.
    pub pitch_deg: f64,
    /// The pitch rate, in degrees per second.
    pub pitch_rate_dps: f64,
    /// The indicated airspeed, in knots.
    pub ias_kt: f64,
    /// The elevator command of the target, in degrees. Positive pitches the nose up.
    pub elevator_deg: f64,
    /// The throttle command of the target, between zero and one.
    pub throttle: f64,
}

impl Default for Plant {
    fn default() -> Plant {
        Plant {
            altitude_ft: 1_000.0,
            gamma_deg: 0.0,
            pitch_deg: 0.0,
            pitch_rate_dps: 0.0,
            ias_kt: 120.0,
            elevator_deg: 0.0,
            throttle: 0.5,
        }
    }
}

impl Plant {
    /// Gives the vertical speed, in feet per minute.
    pub fn vs_fpm(&self) -> f64 {
        // 1 knot is 1.68781 feet per second, so the vertical speed follows from the flight path.
        let feet_per_second = self.ias_kt * 1.687_81 * self.gamma_deg.to_radians().sin();
        feet_per_second * 60.0
    }

    /// Advances the plant by `step` seconds.
    pub fn step(&mut self, step: f64) {
        if !step.is_finite() || step <= 0.0 {
            return;
        }
        // The angle of attack is the difference between where the nose points and where the aircraft
        // goes; it is what makes lift, and therefore what bends the flight path.
        let alpha_deg = self.pitch_deg - self.gamma_deg;

        // The short period: pitch acceleration from the angle of attack, the pitch rate and the
        // elevator. The coefficients give a natural frequency near 1 rad/s and a damping near 0.7.
        let pitch_acceleration = -alpha_deg - 1.5 * self.pitch_rate_dps + 1.2 * self.elevator_deg;
        self.pitch_rate_dps += pitch_acceleration * step;
        self.pitch_deg += self.pitch_rate_dps * step;

        // Lift bends the flight path with a lag, and drag brings a disturbance back to level.
        let gamma_rate = 0.09 * alpha_deg - 0.05 * self.gamma_deg;
        self.gamma_deg += gamma_rate * step;

        // The aircraft moves along the flight path that it now has.
        self.altitude_ft += self.vs_fpm() / 60.0 * step;

        // The throttle sets a speed that the aircraft approaches with a four second lag.
        let speed_target = 120.0 + 50.0 * self.throttle.clamp(0.0, 1.0);
        self.ias_kt += (speed_target - self.ias_kt) / 4.0 * step;

        // A plant that runs away is a model fault, not a flight: keep the state in a band where the
        // numbers stay meaningful, and let the telemetry show the stop.
        self.altitude_ft = self.altitude_ft.clamp(-1_000.0, 60_000.0);
        self.gamma_deg = self.gamma_deg.clamp(-45.0, 45.0);
        self.pitch_deg = self.pitch_deg.clamp(-45.0, 45.0);
        self.ias_kt = self.ias_kt.clamp(60.0, 300.0);
    }
}

/// The inputs of the model, in the order that the ABI lists them.
const INPUTS: [&str; 2] = ["elevator_deg", "throttle"];

/// The outputs of the model, in the order that the ABI lists them.
const OUTPUTS: [&str; 4] = ["altitude_ft", "vs_fpm", "pitch_deg", "ias_kt"];

/// The plant that the framework drives.
static PLANT: Mutex<Option<Plant>> = Mutex::new(None);

/// Gives the plant, and starts it on its first call.
fn with_plant<T>(body: impl FnOnce(&mut Plant) -> T) -> T {
    let mut guard = match PLANT.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let plant = guard.get_or_insert_with(Plant::default);
    body(plant)
}

/// Writes `names` into `buffer` and gives their length.
///
/// A call with a null buffer gives the length that the list needs, so the caller can size its
/// buffer without guessing.
unsafe fn write_names(names: &[&str], buffer: *mut u8, length: usize) -> usize {
    let needed: usize = names.iter().map(|name| name.len()).sum::<usize>() + names.len() - 1;
    if buffer.is_null() {
        return needed;
    }
    let mut at = 0;
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            if at < length {
                *buffer.add(at) = b'\n';
            }
            at += 1;
        }
        for byte in name.bytes() {
            if at < length {
                *buffer.add(at) = byte;
            }
            at += 1;
        }
    }
    needed.min(length)
}

/// Reads a name that the framework passes.
unsafe fn read_name<'a>(name: *const std::os::raw::c_char) -> Option<&'a str> {
    if name.is_null() {
        return None;
    }
    std::ffi::CStr::from_ptr(name).to_str().ok()
}

/// Gives the names of the inputs, one per line.
#[no_mangle]
pub unsafe extern "C" fn fmu_inputs(buffer: *mut u8, length: usize) -> usize {
    write_names(&INPUTS, buffer, length)
}

/// Gives the names of the outputs, one per line.
#[no_mangle]
pub unsafe extern "C" fn fmu_outputs(buffer: *mut u8, length: usize) -> usize {
    write_names(&OUTPUTS, buffer, length)
}

/// Sets an input of the model. A name that the model does not know is ignored.
#[no_mangle]
pub unsafe extern "C" fn fmu_set_input(name: *const std::os::raw::c_char, value: f64) {
    let Some(name) = read_name(name) else {
        return;
    };
    with_plant(|plant| match name {
        "elevator_deg" => plant.elevator_deg = value.clamp(-25.0, 25.0),
        "throttle" => plant.throttle = value.clamp(0.0, 1.0),
        _ => {}
    });
}

/// Reads an output of the model. A name that the model does not know gives `NaN`.
#[no_mangle]
pub unsafe extern "C" fn fmu_get_output(name: *const std::os::raw::c_char) -> f64 {
    let Some(name) = read_name(name) else {
        return f64::NAN;
    };
    with_plant(|plant| match name {
        "altitude_ft" => plant.altitude_ft,
        "vs_fpm" => plant.vs_fpm(),
        "pitch_deg" => plant.pitch_deg,
        "ias_kt" => plant.ias_kt,
        _ => f64::NAN,
    })
}

/// Advances the model by `step` seconds.
#[no_mangle]
pub extern "C" fn fmu_step(step: f64) {
    with_plant(|plant| plant.step(step));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plant_left_alone_holds_its_altitude() {
        let mut plant = Plant::default();
        for _ in 0..1_000 {
            plant.step(0.01);
        }
        // Ten seconds of level flight drift by less than a few feet: the trim is the point.
        assert!(
            (plant.altitude_ft - 1_000.0).abs() < 10.0,
            "{}",
            plant.altitude_ft
        );
        assert!(plant.pitch_deg.abs() < 1.0, "{}", plant.pitch_deg);
    }

    #[test]
    fn up_elevator_climbs() {
        let mut plant = Plant {
            elevator_deg: 2.0,
            ..Plant::default()
        };
        let start = plant.altitude_ft;
        for _ in 0..1_000 {
            plant.step(0.01);
        }
        assert!(plant.altitude_ft > start + 20.0, "{}", plant.altitude_ft);
        assert!(plant.pitch_deg > 0.0);
    }

    #[test]
    fn the_short_period_settles() {
        let mut plant = Plant {
            pitch_deg: 5.0,
            ..Plant::default()
        };
        for _ in 0..4_000 {
            plant.step(0.01);
        }
        // A damping near 0.7 brings a five degree disturbance back within forty seconds.
        assert!(plant.pitch_deg.abs() < 1.0, "{}", plant.pitch_deg);
    }

    #[test]
    fn a_step_of_no_time_changes_nothing() {
        let mut plant = Plant {
            elevator_deg: 5.0,
            ..Plant::default()
        };
        let before = plant;
        plant.step(0.0);
        assert_eq!(plant.altitude_ft, before.altitude_ft);
    }

    #[test]
    fn the_abi_lists_the_signals_of_the_frame() {
        let mut buffer = [0u8; 128];
        let length = unsafe { fmu_outputs(buffer.as_mut_ptr(), buffer.len()) };
        let names = std::str::from_utf8(&buffer[..length]).expect("the names are text");
        assert_eq!(names, "altitude_ft\nvs_fpm\npitch_deg\nias_kt");
    }
}
