# Lab 1 — run the loop and measure it

**Goal:** close the altitude-hold loop over the link, and explain every number that the run prints.

**Time:** one session of three hours, in pairs.

## Run it

```bash
cargo build -p plant -p target-stub
python3 bench/loopback.py --seconds 30 --keep
```

The bench prints the telemetry of the target, the timing record of the simulation loop, the reach of
the altitude and the counters of the link. `--keep` leaves the directory of the run, with the
configuration, the framework log and the CSV.

## Questions

1. The target is given 1 050 ft and the aircraft ends near 1 048 ft. Which part of the law decides
   where the run ends, and what would you change to end within one foot?
2. The elevator saturates at ten degrees for the first seconds. What limits it: the law, the plant or
   both? Give the number that proves it.
3. The timing record says that the loop runs a couple of milliseconds late on a laptop, and that no
   cycle missed its deadline. Explain how both can be true. Which of the two figures matters for the
   demonstration, and why?
4. The link reports zero gaps and zero CRC errors. Make it report a fault without editing any Rust:
   run the bench, and while it runs, keep a second program from writing to the wire. Hint: the bench
   gives the target one end of the terminal; what happens if two writers share it?
5. Change the cycle from 10 ms to 5 ms (`--rate 200`). What happens to the lateness, and to the
   frames per second on the link? Is the frame layout still comfortable at 115 200 baud?

## Deliverable

A two-page note: the run, the plots of altitude and vertical speed against time (from the CSV), and
the answers. Keep the numbers; "about right" is not an answer.

## For the instructor

The point of question 3 is that *lateness* and *deadline misses* answer different questions: the
first is the phase error of a loop that still holds its average rate, the second is a cycle that
could not do its work in time. A loop can be late every cycle and never miss, and it can miss once
and then be on time.

Question 4 is the one that usually catches a pair: two writers on one terminal interleave their
bytes, the decoder resynchronises, and the counters rise. It is the cheapest possible demonstration
of why a link needs a magic, a length and a CRC.
