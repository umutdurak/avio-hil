// SPDX-FileCopyrightText: 2026 Umut Durak
// SPDX-License-Identifier: MIT
//! The frame of the hardware-in-the-loop link, for a target that has no allocator (REQ-HIL-LINK).
//!
//! One frame carries the whole signal set of a simulation step in both directions, so a plant and
//! a target exchange state without sharing memory. The layout is fixed and little-endian:
//!
//! ```text
//!  0  u8  0xA6   magic
//!  1  u8  0x53   magic
//!  2  u8  1      version
//!  3  u8  kind   1 = state, other values are reserved
//!  4  u32 seq    sender's frame counter, modulo 2^32
//!  8  u32 t_us   sender's time in microseconds
//! 12  u8  count  signals, at most 32
//! 13  u8  0      reserved
//! 14  4*count   f32 signals, little-endian
//! ..  u16 flags  reserved, 0
//! ..  u16 crc    CRC-16/CCITT-FALSE over every byte before it
//! ```
//!
//! A frame of four signals is 34 bytes: 3400 bytes/s at 100 Hz, which a 115200 baud line carries
//! with room to spare. Nothing here allocates, so the same code serves the plant on a workstation
//! and the target on a microcontroller.
#![no_std]

#[cfg(test)]
extern crate std;

/// The first magic byte of a frame.
pub const MAGIC_0: u8 = 0xA6;
/// The second magic byte of a frame.
pub const MAGIC_1: u8 = 0x53;
/// The version of the layout that this crate encodes.
pub const VERSION: u8 = 1;
/// The kind of a frame that carries a state.
pub const KIND_STATE: u8 = 1;
/// The most signals that one frame carries.
pub const MAX_SIGNALS: usize = 32;
/// The length of the fixed part of a frame, before the signals.
pub const HEADER_LEN: usize = 14;
/// The length of the longest frame.
pub const FRAME_LEN_MAX: usize = HEADER_LEN + 4 * MAX_SIGNALS + 4;

/// Gives the length of a frame that carries `count` signals.
pub const fn frame_len(count: usize) -> usize {
    HEADER_LEN + 4 * count + 4
}

/// Gives the CRC-16/CCITT-FALSE of `bytes`: polynomial 0x1021, initial value 0xFFFF, no reflection.
pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for byte in bytes {
        crc ^= u16::from(*byte) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
            bit += 1;
        }
    }
    crc
}

/// A state that a frame carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The sender's frame counter.
    pub seq: u32,
    /// The sender's time in microseconds.
    pub t_us: u32,
    /// The kind of the frame.
    pub kind: u8,
    /// The reserved flags of the frame.
    pub flags: u16,
    /// The number of signals in `values`.
    pub count: u8,
    /// The signals of the frame, in the order of the configuration.
    pub values: [f32; MAX_SIGNALS],
}

impl Frame {
    /// Gives the kind of `kind` with no signal.
    pub const fn new(kind: u8) -> Frame {
        Frame {
            seq: 0,
            t_us: 0,
            kind,
            flags: 0,
            count: 0,
            values: [0.0; MAX_SIGNALS],
        }
    }

    /// Gives the signals of the frame.
    pub fn signals(&self) -> &[f32] {
        &self.values[..usize::from(self.count)]
    }

    /// Gives the signals of the frame for change.
    pub fn signals_mut(&mut self) -> &mut [f32] {
        let count = usize::from(self.count);
        &mut self.values[..count]
    }

    /// Appends a signal, and tells whether the frame had room for it.
    pub fn push(&mut self, value: f32) -> bool {
        if usize::from(self.count) == MAX_SIGNALS {
            return false;
        }
        self.values[usize::from(self.count)] = value;
        self.count += 1;
        true
    }

    /// Writes the bytes of the frame into `out`, and gives their length.
    ///
    /// Gives `None` when `out` is too short for the frame.
    pub fn encode(&self, out: &mut [u8]) -> Option<usize> {
        let count = usize::from(self.count);
        let length = frame_len(count);
        if count > MAX_SIGNALS || out.len() < length {
            return None;
        }
        out[0] = MAGIC_0;
        out[1] = MAGIC_1;
        out[2] = VERSION;
        out[3] = self.kind;
        out[4..8].copy_from_slice(&self.seq.to_le_bytes());
        out[8..12].copy_from_slice(&self.t_us.to_le_bytes());
        out[12] = self.count;
        out[13] = 0;
        for index in 0..count {
            let at = HEADER_LEN + 4 * index;
            out[at..at + 4].copy_from_slice(&self.values[index].to_le_bytes());
        }
        let flags_at = HEADER_LEN + 4 * count;
        out[flags_at..flags_at + 2].copy_from_slice(&self.flags.to_le_bytes());
        let crc_at = flags_at + 2;
        let crc = crc16(&out[..crc_at]);
        out[crc_at..crc_at + 2].copy_from_slice(&crc.to_le_bytes());
        Some(length)
    }

    /// Reads the frame of `bytes`, when they hold exactly one whole frame and the CRC holds.
    pub fn decode(bytes: &[u8]) -> Option<Frame> {
        if bytes.len() < HEADER_LEN + 4 {
            return None;
        }
        if bytes[0] != MAGIC_0 || bytes[1] != MAGIC_1 || bytes[2] != VERSION {
            return None;
        }
        let count = usize::from(bytes[12]);
        if count > MAX_SIGNALS || bytes.len() != frame_len(count) {
            return None;
        }
        let crc_at = bytes.len() - 2;
        let expected = u16::from_le_bytes([bytes[crc_at], bytes[crc_at + 1]]);
        if crc16(&bytes[..crc_at]) != expected {
            return None;
        }
        let flags_at = crc_at - 2;
        let mut frame = Frame::new(bytes[3]);
        frame.seq = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        frame.t_us = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        frame.flags = u16::from_le_bytes([bytes[flags_at], bytes[flags_at + 1]]);
        frame.count = bytes[12];
        for index in 0..count {
            let at = HEADER_LEN + 4 * index;
            frame.values[index] =
                f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        }
        Some(frame)
    }
}

/// Counts the frames and the faults of one link.
#[derive(Debug, Default, Clone, Copy)]
pub struct LinkCounters {
    /// The number of whole frames that passed the CRC.
    pub frames: u64,
    /// The number of bytes that a resynchronisation dropped.
    pub resyncs: u64,
    /// The number of frames whose CRC failed.
    pub crc_errors: u64,
    /// The number of frames whose sequence number skipped at least one value.
    pub gaps: u64,
}

/// Collects the bytes of a stream and yields the frames in it, resynchronising after a fault.
///
/// A serial line gives bytes, not frames: a read can end in the middle of a frame, and a fault can
/// leave the decoder on a byte that is not the magic. The decoder holds the tail until the next
/// read, and it drops bytes one at a time until it finds the magic again, so one fault costs at
/// most one frame.
pub struct Decoder {
    buffer: [u8; 2 * FRAME_LEN_MAX],
    length: usize,
    counters: LinkCounters,
    last_seq: Option<u32>,
}

impl Default for Decoder {
    fn default() -> Decoder {
        Decoder::new()
    }
}

impl Decoder {
    /// Gives an empty decoder.
    pub const fn new() -> Decoder {
        Decoder {
            buffer: [0; 2 * FRAME_LEN_MAX],
            length: 0,
            counters: LinkCounters {
                frames: 0,
                resyncs: 0,
                crc_errors: 0,
                gaps: 0,
            },
            last_seq: None,
        }
    }

    /// Gives the counters of the decoder.
    pub fn counters(&self) -> LinkCounters {
        self.counters
    }

    /// Adds bytes to the decoder, and calls `on_frame` with each frame that they complete.
    pub fn push(&mut self, bytes: &[u8], mut on_frame: impl FnMut(&Frame)) {
        for byte in bytes {
            if self.length == self.buffer.len() {
                // A full buffer that holds no whole frame is a fault, not a frame: forget the oldest
                // byte and try again.
                self.buffer.copy_within(1.., 0);
                self.length -= 1;
                self.counters.resyncs += 1;
            }
            self.buffer[self.length] = *byte;
            self.length += 1;
            self.drain(&mut on_frame);
        }
    }

    /// Drops the bytes of `count` from the front of the buffer.
    fn drop_front(&mut self, count: usize) {
        let count = count.min(self.length);
        self.buffer.copy_within(count..self.length, 0);
        self.length -= count;
    }

    /// Yields every frame that the buffer holds, and leaves the tail for the next read.
    fn drain(&mut self, on_frame: &mut impl FnMut(&Frame)) {
        loop {
            // Drop the bytes before the magic: a line that starts in the middle of a frame or after
            // a fault has no other way back in step.
            while self.length > 0 && self.buffer[0] != MAGIC_0 {
                self.drop_front(1);
                self.counters.resyncs += 1;
            }
            if self.length < HEADER_LEN {
                return;
            }
            if self.buffer[1] != MAGIC_1 || self.buffer[2] != VERSION {
                self.drop_front(1);
                self.counters.resyncs += 1;
                continue;
            }
            let count = usize::from(self.buffer[12]);
            if count > MAX_SIGNALS {
                self.drop_front(1);
                self.counters.resyncs += 1;
                continue;
            }
            let length = frame_len(count);
            if self.length < length {
                return;
            }
            match Frame::decode(&self.buffer[..length]) {
                Some(frame) => {
                    self.drop_front(length);
                    self.counters.frames += 1;
                    if let Some(last) = self.last_seq {
                        if frame.seq != last.wrapping_add(1) {
                            self.counters.gaps += 1;
                        }
                    }
                    self.last_seq = Some(frame.seq);
                    on_frame(&frame);
                }
                None => {
                    // The CRC failed: drop the first byte and look for the next magic.
                    self.drop_front(1);
                    self.counters.crc_errors += 1;
                    self.counters.resyncs += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn frame() -> Frame {
        let mut frame = Frame::new(KIND_STATE);
        frame.seq = 7;
        frame.t_us = 1_234_567;
        frame.flags = 0;
        for value in [35_000.0, -120.5, 250.25, 2.5, -1.5, 0.75] {
            assert!(frame.push(value));
        }
        frame
    }

    #[test]
    fn a_frame_round_trips() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        assert_eq!(length, 42);
        assert_eq!(Frame::decode(&bytes[..length]), Some(frame()));
    }

    #[test]
    fn the_crc_of_a_frame_holds_the_known_vector() {
        // CRC-16/CCITT-FALSE of "123456789" is 0x29B1.
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn the_layout_matches_the_reference_bytes() {
        // The bytes that the simulation framework of the plant writes for the same frame: the two
        // repositories must agree, or a target and a plant speak different protocols.
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        let reference = [
            0xA6, 0x53, 0x01, 0x01, 0x07, 0x00, 0x00, 0x00, 0x87, 0xD6, 0x12, 0x00, 0x06, 0x00,
            0x00, 0xB8, 0x08, 0x47, 0x00, 0x00, 0xF1, 0xC2, 0x00, 0x40, 0x7A, 0x43, 0x00, 0x00,
            0x20, 0x40, 0x00, 0x00, 0xC0, 0xBF, 0x00, 0x00, 0x40, 0x3F, 0x00, 0x00, 0x87, 0xD2,
        ];
        assert_eq!(&bytes[..length], &reference[..]);
    }

    #[test]
    fn a_frame_with_a_flipped_byte_is_refused() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        bytes[20] ^= 0x01;
        assert_eq!(Frame::decode(&bytes[..length]), None);
    }

    #[test]
    fn the_decoder_waits_for_the_tail_of_a_frame() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        let mut decoder = Decoder::new();
        let mut frames = Vec::new();
        decoder.push(&bytes[..17], |frame| frames.push(*frame));
        assert!(frames.is_empty());
        decoder.push(&bytes[17..length], |frame| frames.push(*frame));
        assert_eq!(frames, std::vec![frame()]);
        assert_eq!(decoder.counters().frames, 1);
        assert_eq!(decoder.counters().resyncs, 0);
    }

    #[test]
    fn the_decoder_finds_the_next_frame_after_garbage() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        let mut decoder = Decoder::new();
        let mut frames = Vec::new();
        decoder.push(&[0x00, 0xFF, 0x53, 0xA6, 0x12], |frame| frames.push(*frame));
        decoder.push(&bytes[..length], |frame| frames.push(*frame));
        decoder.push(&bytes[..length], |frame| frames.push(*frame));
        assert_eq!(frames.len(), 2);
        assert!(decoder.counters().resyncs > 0);
    }

    #[test]
    fn the_decoder_counts_a_gap_in_the_sequence() {
        let mut first = frame();
        let mut second = frame();
        first.seq = 1;
        second.seq = 4;
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let mut decoder = Decoder::new();
        let mut frames = Vec::new();
        let length = first.encode(&mut bytes).expect("the frame encodes");
        decoder.push(&bytes[..length], |frame| frames.push(*frame));
        let length = second.encode(&mut bytes).expect("the frame encodes");
        decoder.push(&bytes[..length], |frame| frames.push(*frame));
        assert_eq!(decoder.counters().frames, 2);
        assert_eq!(decoder.counters().gaps, 1);
    }

    #[test]
    fn a_stream_of_garbage_never_grows_the_buffer() {
        let mut decoder = Decoder::new();
        let garbage: Vec<u8> = (0..1000u32).map(|index| (index % 251) as u8).collect();
        decoder.push(&garbage, |_| {});
        assert!(decoder.length < decoder.buffer.len());
    }
}
