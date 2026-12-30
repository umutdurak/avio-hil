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

## The solicited link

A broadcast link writes a frame in every step, and a receiver reads whichever frames the line
delivers. That works when the receiver can leave the line alone and collect the bytes later, which
needs a buffer of at least one frame and, in practice, an interrupt or a DMA stream behind it.

The target of the demonstration has neither: the USART of the STM32F4 has a receive register of one
byte and no FIFO, and the board of the demonstration gives the link task no interrupt line, so a byte
that arrives while the task is elsewhere is a byte that is gone. The link is therefore a request and
an answer:

- the target writes a frame, then polls the line for the answer, and stops polling at the end of its
  window;
- the plant reads in every step but writes only in the step that heard the target, and that step
  answers at once.

The flag of the configuration is `solicited = true`. It changes nothing in the frame, and a
broadcast target still works against a solicited plant: the plant answers each frame that it hears,
one answer for one request.

## The geometry of the loop

The two ends are asynchronous, and the period of the loop is the time that the exchange needs, not a
number that sounds fast:

| Part | Time at 115 200 baud |
|---|---|
| command frame, target → plant (3 signals, 30 B) | 2.6 ms |
| wait for the plant to see it (one step of the plant, 200 Hz) | up to 5 ms |
| state frame, plant → target (4 signals, 34 B) | 3.0 ms |
| **one exchange** | **about 11 ms** |

The board runs the exchange in a period of 20 ms and polls for the first 15 ms of it, so a period
carries one exchange and leaves the line and the processor alone for the rest. The plant runs at
200 Hz, five times the rate of the loop, so that its answer is never more than one of its own steps
away.

A loop that expects a frame in a shorter period is a loop that loses the tail of the answer. That is
not a guess: the first build of the board ran at 100 Hz and lost frames, and the counters below say
so.

## What the counters say

The plant writes the health of the line into its own signals, and the log of a run carries them:

| Signal | What it is |
|---|---|
| `rx_frames` | the frames that arrived from the target and passed their CRC |
| `rx_errors` | the bytes and frames that the decoder refused, plus the resynchronisations |
| `age_ms` | the time on the clock of the plant since the last whole frame from the target |
| `mode` | the mode signal of the last command: 0 when the target flies by a fresh state, 1 when it does not |

`age_ms` is the age of the line at the plant, not the age of the state at the target: the target
ages its own state against its own clock, and it says so through `mode`. A run that shows `mode 0`
and an `age_ms` near the period of the loop is a run in which both ends heard each other in every
period, which is what the loop needs.

## Freshness

The plant ages the last frame that it received and publishes the age as part of the link. The target
does the same before it uses a frame: a state older than 500 ms is not a state to fly by. The
threshold is a property of the demonstration, not of the frame.

## The bench

Without a board the bench closes the loop over a pseudo-terminal. The bytes are the bytes of the
line: the same codec, the same resynchronisation, the same counters. What the bench does not model
is the physical layer — a broken cable, a baud mismatch or a ground loop. Those are the faults that
the board run adds.

The stand-in for the target is a solicited target too: it asks, and it waits for the answer. So the
bench keeps the plant broadcasting and lets the stand-in hear it, while a board run makes the plant
solicited. Both ends of the bench are processes with a buffer that does not overflow in one step,
so the broadcast costs nothing there; the board has one byte, so it cannot do without the request.
