# Proposal: a hardware-in-the-loop lab for the avionics software course

## The two projects this builds on

**r-sim** is a real-time co-simulation framework in Rust: a TOML task graph, FMU models as dynamic
libraries, a web page with the live data, CSV logging, scenarios. It has the simulation brain.

**OSAVI** is a bare-metal ARINC 653 partition kernel for AArch64: an EL1 kernel, EL0 partitions with
per-partition MMU tables, ten millisecond windows in a twenty millisecond major frame, fourteen APEX
Part 4 services, XML to schedule, C and Rust partitions, and a graded lab built on an altitude
sensor and a flight display. It has real partitioning.

What neither has is the other's half. r-sim's serial, GPIO and analog tasks are placeholders and its
loop is an ordinary program; OSAVI's partitions cannot touch the outside world except through the
kernel's `DEBUG_PRINT`. A course that teaches *avionics software engineering* needs both halves in
one chain, and the chain has to end on a board that a student can hold.

## What has been built

| Piece | State | Where |
|---|---|---|
| A framed serial link: one frame per cycle, CRC-16, resynchronisation, counters | done | `proto/` |
| A named-signal ABI for models, so a plant has more than one output | done | `r-sim`, `framework/src/lib.rs` |
| Real serial transport in the framework, with a pseudo-terminal fallback for a bench | done | `r-sim` |
| Data flow between tasks, direct and with a one-step delay | done | `r-sim` |
| A timing record: lateness, deadline misses, busy time, histogram | done | `r-sim` |
| Real-time service: `mlockall`, `SCHED_FIFO`, `--rt` | done | `r-sim` |
| A quiet loop, because a log per step is the slowest part of a cycle | done | `r-sim` |
| The plant: a longitudinal short-period model | done | `plant/` |
| The law: altitude hold, two loops in series, with an integrator and limits | done | `target-stub/` |
| The bench: the loop over a pseudo-terminal, with a pass or fail | done | `bench/loopback.py` |
| The board: the same law on the NUCLEO-144 F429ZI with Sophron | next | `sophron-rtos/demos/nucleo-f429zi` |
| The measurements: latency, jitter, PREEMPT against PREEMPT_RT | next | `bench/` |
| The handouts | in progress | `labs/` |

The loop closes today without a board: 1 000 ft to 1 048 ft against a target of 1 050 ft in thirty
seconds, with no gap and no CRC fault on the link.

## Why the board is the NUCLEO-144 F429ZI

- Sophron already runs on it at support level one: memory protection with eight regions, restartable
  tasks, a safe state and a recorded hardware run. Nothing has to be invented to get partitioning
  onto a Cortex-M4.
- It costs about 25 €, it has a USB virtual COM port that needs no adapter, and the debug probe is
  on the board.
- The same application fits a larger board later without changing the frame or the law.

The honest limitation, and a lesson: Sophron enforces *budgets under priorities*, not ARINC 653
windows. Partitions share a major frame in OSAVI; tasks share the processor by priority in Sophron.
Comparing the two is exactly the comparison a master's course should make.

## The three tiers

| Tier | Plant | Target | Cost | Teaches |
|---|---|---|---|---|
| 0 | r-sim, pseudo-terminal | `target-stub` | 0 | the frame, the law, the closed loop |
| 1 | r-sim on a laptop, USB serial | the board with Sophron | ~25 € | real board, budgets, restart, safe state |
| 2 | r-sim on a Pi with `PREEMPT_RT` | the board, or a Pi Zero with OSAVI | + a Pi | jitter, latency, hardware-in-the-loop |

Every student can do tier 0 on any laptop. One board per pair covers tier 1. Tier 2 is the
instructor's demonstration, and the exercise that compares the timing records of tiers 0 and 2.

## Milestones

| Step | Work | Done when |
|---|---|---|
| M0 | Framework: real serial, named-signal models, data flow, timing record, `--rt`, quiet loop | a 100 Hz loop runs an hour with a jitter record and no missed cycle |
| M1 | Link, plant, stand-in target, bench | tier 0 closes the loop and passes on a laptop |
| M2 | The board application: four tasks, sampling ports, health monitor, safe state | tier 1 holds altitude against the sim, and `just bench` passes |
| M3 | Measurement: end-to-end latency, tick jitter, PREEMPT against PREEMPT_RT, one command per report | a lab report comes out of one command |
| M4 | Handouts and instructor notes | the course pack is ready |
| M5 | *Stretch:* OSAVI on a Cortex-M4 (`osavi-m`), MPU instead of MMU | the same partition set runs on the M4 |

M0 and M1 are done. M2 is the next piece of work: the demonstration already has the law and the
frame, and the board demo of Sophron already has the supervisor, the console and the faults task.

## The labs

1. **Run and measure.** Run tier 0, read the timing record, explain the lateness, find the elevator
   saturation, and change the step from 10 ms to 5 ms and back.
2. **Change the law.** Replace the vertical speed inner loop with a pitch command loop, and defend
   the gains with a step response.
3. **Add a signal.** Add a wind disturbance to the plant and a gust flag to the frame, and keep the
   frame version honest.
4. **Break it on purpose.** Corrupt a frame, freeze the altitude, make the target stop answering, and
   show that the health monitor and the safe state do what they claim.
5. **Timing.** Measure the loop on a workstation and on a Pi with `PREEMPT_RT`: the histogram of the
   lateness, the busy time, and the effect of a background load.
6. **Two kinds of isolation.** Port the same application to OSAVI in QEMU and compare windows with
   priorities, MMU with MPU, and the health monitor of each.

## What is deliberately not built

- A full flight model. The short period is a teaching model, and saying so is part of the lesson.
- Retransmission on the link. A link that retransmits cannot be bounded in time.
- A port of OSAVI to the M4. Sophron gives the mechanisms that the course needs; `osavi-m` is a
  semester project, not course preparation.
