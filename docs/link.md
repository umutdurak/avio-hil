# The link

The plant and the target exchange one frame for each cycle, in both directions. A frame is fixed in
layout, little-endian, and carries the whole signal set of the step, so neither end shares memory
with the other and a fault costs at most one frame.

## Layout

```text
 0  u8  0xA6   magic
 1  u8  0x53   magic
 2  u8  1      version
 3  u8  kind   1 = state, other values are reserved
 4  u32 seq    sender's frame counter, modulo 2^32
 8  u32 t_us   sender's time in microseconds
12  u8  count  signals, at most 32
13  u8  0      reserved
14  4*count   f32 signals, little-endian
..  u16 flags  reserved, 0
..  u16 crc    CRC-16/CCITT-FALSE over every byte before it
```

A frame of four signals is 34 bytes and a frame of six is 42. At 100 Hz that is 3 400 to
4 200 bytes/s, which a 115 200 baud line carries with room to spare, and a 921 600 baud line
carries with a four-fold margin.

The CRC is CRC-16/CCITT-FALSE: polynomial 0x1021, initial value 0xFFFF, no reflection, no final
XOR. The check vector `123456789` gives `0x29B1`, and both ends hold the same test.

## What each end may assume

- A frame that passes the CRC is whole: the magic, the version, the length and the CRC all agreed.
- `seq` counts the frames that a sender wrote, wrapping at 2^32. A receiver counts a gap when the
  sequence skips a value, and a gap is a frame that the line lost.
- `t_us` is the sender's own clock. It is not synchronised with the receiver's: it exists so that a
  run can be reconstructed afterwards, not so that a cycle can be corrected by it.
- A corrupt frame is dropped and the receiver resynchronises on the next magic. There is no
  retransmission: a link that retransmits cannot be bounded in time, and the demonstration is about
  bounded time.

## The signals

The order is part of the configuration of each end, not of the frame. The demonstration uses:

| Direction | Signals | Unit |
|---|---|---|
| plant → target | `altitude_ft`, `vs_fpm`, `pitch_deg`, `ias_kt` | ft, ft/min, deg, kt |
| target → plant | `elevator_deg`, `throttle`, `mode` | deg, 0..1, enum |

`mode` is zero while the target holds the altitude that it was given, and one when it has stopped
hearing the plant and has returned the elevator to neutral. A target that cannot say that it is
stale is a target that a student cannot tell from a healthy one.

## Freshness

The plant ages the last frame that it received and publishes the age as part of the link. The target
does the same before it uses a frame: a state older than 500 ms is not a state to fly by. The
threshold is a property of the demonstration, not of the frame.

## The bench

Without a board the bench closes the loop over a pseudo-terminal. The bytes are the bytes of the
line: the same codec, the same resynchronisation, the same counters. What the bench does not model
is the physical layer — a broken cable, a baud mismatch or a ground loop. Those are the faults that
the board run adds.
