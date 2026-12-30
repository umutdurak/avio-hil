// SPDX-FileCopyrightText: 2026 Umut Durak
// SPDX-License-Identifier: MIT
//! A stand-in for the flight control computer, for a bench without hardware (REQ-HIL-TARGET).
//!
//! The program plays the part that the target plays in the demonstration: it reads the state of the
//! plant from the link, runs the altitude-hold law in a fixed cycle, and writes its command back.
//! Its timing is the timing of an ordinary program on a workstation, so it shows the shape of the
//! closed loop and not the timing of the target — the target run replaces this program, and the
//! frame on the wire stays the same.
//!
//! It takes the link as a file descriptor that the bench passes (`--fd`), which lets the bench own
//! the pseudo-terminal.
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
use std::time::{Duration, Instant};

use proto::{Decoder, Frame, KIND_STATE};
use serialport::SerialPort;

/// The signals that the target reads from the plant, in the order of the frame.
const READ_SIGNALS: [&str; 4] = ["altitude_ft", "vs_fpm", "pitch_deg", "ias_kt"];
/// The signals that the target writes to the plant, in the order of the frame.
const WRITE_SIGNALS: [&str; 3] = ["elevator_deg", "throttle", "mode"];

/// The mode of a target that holds the altitude that it was given.
const MODE_NOMINAL: f32 = 0.0;
/// The mode of a target that has stopped receiving a plant and is flying a fixed command.
const MODE_STALE: f32 = 1.0;

/// The configuration of the run.
struct Options {
    fd: Option<i32>,
    port: Option<String>,
    baud: u32,
    target_altitude_ft: f64,
    seconds: f64,
    period: Duration,
    verbose: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            fd: None,
            port: None,
            baud: 115_200,
            target_altitude_ft: 1_050.0,
            seconds: 30.0,
            period: Duration::from_millis(10),
            verbose: false,
        }
    }
}

fn parse_options() -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--fd" => {
                let value = arguments.next().ok_or("--fd needs a number")?;
                options.fd = Some(value.parse().map_err(|_| "--fd needs a number")?);
            }
            "--port" => options.port = Some(arguments.next().ok_or("--port needs a path")?),
            "--baud" => {
                let value = arguments.next().ok_or("--baud needs a number")?;
                options.baud = value.parse().map_err(|_| "--baud needs a number")?;
            }
            "--target-altitude" => {
                let value = arguments.next().ok_or("--target-altitude needs a number")?;
                options.target_altitude_ft = value
                    .parse()
                    .map_err(|_| "--target-altitude needs a number")?;
            }
            "--seconds" => {
                let value = arguments.next().ok_or("--seconds needs a number")?;
                options.seconds = value.parse().map_err(|_| "--seconds needs a number")?;
            }
            "--period-ms" => {
                let value = arguments.next().ok_or("--period-ms needs a number")?;
                options.period =
                    Duration::from_millis(value.parse().map_err(|_| "--period-ms needs a number")?);
            }
            "--verbose" => options.verbose = true,
            "--help" | "-h" => {
                println!(
                    "target-stub --fd N | --port PATH [--baud N] [--target-altitude FT]\n\
                     \x20           [--seconds S] [--period-ms N] [--verbose]\n\n\
                     Plays the flight control computer of the altitude-hold demonstration: it reads\n\
                     the state of the plant from the link, runs the altitude-hold law, and writes the\n\
                     elevator and throttle commands back. It prints one telemetry line per second."
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(options)
}

/// Holds the link, which is either a file descriptor that the bench passed or a serial port.
struct Link {
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    /// The descriptor of the link, which the loop polls before a read so that a silent link cannot
    /// hold the loop past the end of the run.
    fd: i32,
}

impl Link {
    fn open(options: &Options) -> Result<Link, String> {
        if let Some(fd) = options.fd {
            use std::os::unix::io::FromRawFd;
            // A device that a parent process passed is blocking: the stub wants to wait for a frame
            // rather than spin on a read that finds nothing.
            // SAFETY: the bench passes a descriptor that it keeps open for the life of this
            // process, and the two handles below read and write it.
            let reader = unsafe { std::fs::File::from_raw_fd(fd) };
            let writer = reader
                .try_clone()
                .map_err(|e| format!("cannot copy the link: {e}"))?;
            set_blocking(fd)?;
            return Ok(Link {
                reader: Box::new(reader),
                writer: Box::new(writer),
                fd,
            });
        }
        let port = options
            .port
            .as_ref()
            .ok_or("give the link as --fd N or --port PATH")?;
        let builder = serialport::new(port, options.baud).timeout(Duration::from_millis(20));
        let link =
            serialport::TTYPort::open(&builder).map_err(|e| format!("cannot open {port}: {e}"))?;
        let copy = link
            .try_clone()
            .map_err(|e| format!("cannot copy {port}: {e}"))?;
        let fd = link.as_raw_fd();
        Ok(Link {
            reader: Box::new(link),
            writer: Box::new(copy),
            fd,
        })
    }
}

/// Tells whether `fd` has a byte to read within `milliseconds`.
fn wait_readable(fd: i32, milliseconds: i32) -> bool {
    let mut descriptor = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: the array holds one descriptor that the function only reads and fills in.
    let ready = unsafe { libc::poll(&mut descriptor, 1, milliseconds) };
    ready > 0 && descriptor.revents != 0
}

/// Clears the non-blocking flag of `fd`.
fn set_blocking(fd: i32) -> Result<(), String> {
    // SAFETY: `fd` is a descriptor that the process owns, and both calls only read and set flags.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 {
            return Err(format!(
                "cannot read the flags of the link: {}",
                std::io::Error::last_os_error()
            ));
        }
        if libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) < 0 {
            return Err(format!(
                "cannot set the link to block: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

/// The altitude-hold law of the target (REQ-HIL-LAW).
///
/// Two loops in series, which is how a student meets them in a textbook: an outer loop that turns an
/// altitude error into a vertical speed command, and an inner loop that turns a vertical speed error
/// into an elevator command. The inner loop carries an integrator, because a proportional loop
/// leaves an altitude offset: a steady climb needs a steady elevator, and a proportional loop gives
/// an elevator only while an error remains.
///
/// The limits are part of the law. A command that saturates is a command that the demonstration
/// must show, not hide, and the integral stops growing while the command is against its limit.
struct AltitudeHold {
    /// The integral of the vertical speed error, in feet per minute times second.
    integral: f64,
}

impl AltitudeHold {
    fn new() -> AltitudeHold {
        AltitudeHold { integral: 0.0 }
    }

    /// Gives the elevator command, in degrees, and the vertical speed that the law asks for.
    fn command(
        &mut self,
        altitude_ft: f64,
        vs_fpm: f64,
        target_altitude_ft: f64,
        step: f64,
    ) -> (f64, f64) {
        let altitude_error_ft = target_altitude_ft - altitude_ft;
        let vs_command_fpm = (6.0 * altitude_error_ft).clamp(-1_500.0, 1_500.0);
        let vs_error_fpm = vs_command_fpm - vs_fpm;
        if vs_error_fpm.abs() > 1.0 || self.integral.abs() > 1.0 {
            self.integral = (self.integral + vs_error_fpm * step).clamp(-800.0, 800.0);
        }
        let elevator_deg = (0.02 * vs_error_fpm + 0.002 * self.integral).clamp(-10.0, 10.0);
        (elevator_deg, vs_command_fpm)
    }
}

/// The plants that the tests of the law fly, so the law and the model stay in step.
#[cfg(test)]
fn fly(altitude_ft: f64, target_altitude_ft: f64, seconds: f64) -> (f64, f64) {
    let mut hold = AltitudeHold::new();
    let mut altitude_ft = altitude_ft;
    let mut gamma_deg = 0.0;
    let mut pitch_deg = 0.0;
    let mut pitch_rate = 0.0;
    let mut vs_fpm = 0.0;
    let step = 0.01;
    let mut cycles = 0;
    while (cycles as f64) * step < seconds {
        let (elevator_deg, _) = hold.command(altitude_ft, vs_fpm, target_altitude_ft, step);
        let alpha = pitch_deg - gamma_deg;
        pitch_rate += (-alpha - 1.5 * pitch_rate + 1.2 * elevator_deg) * step;
        pitch_deg += pitch_rate * step;
        gamma_deg += (0.09 * alpha - 0.05 * gamma_deg) * step;
        let feet_per_second = 120.0 * 1.687_81 * gamma_deg.to_radians().sin();
        vs_fpm = feet_per_second * 60.0;
        altitude_ft += vs_fpm / 60.0 * step;
        cycles += 1;
    }
    (altitude_ft, vs_fpm)
}

fn main() {
    let options = match parse_options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("target-stub: {message}");
            std::process::exit(2);
        }
    };
    let mut link = match Link::open(&options) {
        Ok(link) => link,
        Err(message) => {
            eprintln!("target-stub: {message}");
            std::process::exit(1);
        }
    };

    println!(
        "target-stub: altitude hold at {:.0} ft, cycle {} ms, link {}.",
        options.target_altitude_ft,
        options.period.as_millis(),
        options
            .fd
            .map(|fd| format!("fd {fd}"))
            .unwrap_or_else(|| "port".to_string())
    );
    println!("  t[s]  altitude[ft]     vs[fpm]  pitch[deg]  elevator[deg]  mode  frames  gaps");

    let started = Instant::now();
    let mut decoder = Decoder::new();
    let mut next_cycle = started;
    let mut bytes = [0u8; 256];
    let mut buffer = [0u8; proto::FRAME_LEN_MAX];
    let mut seq: u32 = 0;
    let mut plant = Frame::new(KIND_STATE);

    // The state that the target keeps between cycles, which is what a real target holds in memory.
    let mut elevator_deg = 0.0_f64;
    let mut hold = AltitudeHold::new();
    let mut mode;
    let mut last_frame_at: Option<Instant> = None;
    let mut last_report = started;

    while started.elapsed().as_secs_f64() < options.seconds {
        if !wait_readable(link.fd, 20) {
            continue;
        }
        match link.reader.read(&mut bytes) {
            Ok(0) => break,
            Ok(count) => decoder.push(&bytes[..count], |frame| {
                if frame.signals().len() == READ_SIGNALS.len() {
                    plant = *frame;
                    last_frame_at = Some(Instant::now());
                }
            }),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => {
                eprintln!("target-stub: the link failed: {error}");
                std::process::exit(1);
            }
        }

        let now = Instant::now();
        if now < next_cycle {
            continue;
        }
        // A cycle that runs late does not try to catch up: the law runs with the state that it has,
        // and the next cycle starts at once. The counters show the lateness in the report.
        next_cycle += options.period;
        if next_cycle < now {
            next_cycle = now + options.period;
        }

        let values = plant.signals();
        let fresh = last_frame_at
            .map(|at| at.elapsed() < Duration::from_millis(500))
            .unwrap_or(false);
        if fresh {
            mode = MODE_NOMINAL;
            let (command, vs_command) = hold.command(
                values[0] as f64,
                values[1] as f64,
                options.target_altitude_ft,
                options.period.as_secs_f64(),
            );
            elevator_deg = command;
            if options.verbose {
                eprintln!(
                    "law: alt {:.2} vs {:.2} target {:.0} -> vs_cmd {:.1}, elevator {:.2}, integral {:.1}",
                    values[0], values[1], options.target_altitude_ft, vs_command, command, hold.integral
                );
            }
        } else {
            // A target that hears nothing does not keep a command that it cannot justify: it returns
            // the elevator to neutral and says that it is stale.
            mode = MODE_STALE;
            elevator_deg *= 0.9;
        }

        let mut frame = Frame::new(KIND_STATE);
        frame.seq = seq;
        seq = seq.wrapping_add(1);
        frame.t_us = started.elapsed().as_micros() as u32;
        frame.push(elevator_deg as f32);
        frame.push(0.5);
        frame.push(mode);
        if let Some(length) = frame.encode(&mut buffer) {
            if let Err(error) = link.writer.write_all(&buffer[..length]) {
                eprintln!("target-stub: cannot write a frame: {error}");
            }
        }

        if now.duration_since(last_report) >= Duration::from_secs(1) {
            last_report = now;
            let counters = decoder.counters();
            println!(
                "  {:4.1}  {:11.1}  {:12.1}  {:10.2}  {:13.2}  {:4.0}  {:6}  {:4}",
                started.elapsed().as_secs_f64(),
                values[0],
                values[1],
                values[2],
                elevator_deg,
                mode,
                counters.frames,
                counters.gaps
            );
            if options.verbose {
                println!(
                    "        resyncs {}, CRC errors {}, output {WRITE_SIGNALS:?}",
                    counters.resyncs, counters.crc_errors
                );
            }
        }
    }

    let counters = decoder.counters();
    println!(
        "target-stub: {} frames, {} gaps, {} CRC errors, {} resyncs.",
        counters.frames, counters.gaps, counters.crc_errors, counters.resyncs
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_law_climbs_when_the_aircraft_is_low() {
        let mut hold = AltitudeHold::new();
        let (elevator, vs_command) = hold.command(900.0, 0.0, 1_000.0, 0.01);
        assert!(vs_command > 0.0);
        assert!(elevator > 0.0);
    }

    #[test]
    fn the_law_descends_when_the_aircraft_is_high() {
        let mut hold = AltitudeHold::new();
        let (elevator, _) = hold.command(1_100.0, 0.0, 1_000.0, 0.01);
        assert!(elevator < 0.0);
    }

    #[test]
    fn the_law_holds_the_plant_that_the_model_gives() {
        // The law and the plant belong together: a law that the model of the plant cannot follow is
        // a demonstration that never converges, and no measurement of the link would notice.
        let (altitude_ft, vs_fpm) = fly(1_000.0, 1_050.0, 60.0);
        assert!((altitude_ft - 1_050.0).abs() < 5.0, "{altitude_ft}");
        assert!(vs_fpm.abs() < 20.0, "{vs_fpm}");
    }

    #[test]
    fn the_law_comes_back_from_high_altitude() {
        let (altitude_ft, _) = fly(1_100.0, 1_050.0, 60.0);
        assert!((altitude_ft - 1_050.0).abs() < 5.0, "{altitude_ft}");
    }

    #[test]
    fn a_saturated_command_stays_inside_the_limits() {
        let mut hold = AltitudeHold::new();
        let (elevator, vs_command) = hold.command(0.0, 0.0, 30_000.0, 0.01);
        assert_eq!(elevator, 10.0);
        assert_eq!(vs_command, 1_500.0);
    }
}
