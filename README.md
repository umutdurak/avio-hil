# avio-hil — an altitude-hold loop over a real-time link

A teaching demonstration of an integrated modular avionics chain, from a simulated aircraft to a
target board and back:

```text
        workstation or Raspberry Pi                 target board
   ┌──────────────────────────────────┐      ┌──────────────────────────────┐
   │ r-sim, fixed 10 ms step          │      │ flight control computer      │
   │   plant: short-period aircraft   │◄────►│   read state, 10 ms cycle    │
   │   link: framed serial protocol   │ 42 B │   altitude-hold law          │
   │   log, timing record, web page   │      │   telemetry, health monitor  │
   └──────────────────────────────────┘      └──────────────────────────────┘
```

The plant is simulated, the flight control computer is real, and the wire between them carries a
fixed frame that both ends can check. Everything a student touches — the law, the frame, the
timing, the health monitor — is visible in one place, and the same loop runs at three levels of
fidelity.

| Tier | Plant | Target | Cost | Teaches |
|---|---|---|---|---|
| 0 | r-sim, pseudo-terminal | `target-stub` on the same machine | 0 | the frame, the law, the closed loop |
| 1 | r-sim on a laptop, USB serial | **NUCLEO-144 F429ZI with Sophron** | ~25 € | real board, budgets, safe state |
| 2 | r-sim on a Raspberry Pi with PREEMPT_RT | the board, or a Pi Zero with OSAVI | + a Pi | jitter, latency, hardware-in-the-loop |

## Run it without a board

```bash
cargo build -p plant -p target-stub
python3 bench/loopback.py --seconds 30
```

The bench opens a pseudo-terminal, gives one end to the simulation framework as the port of the
link and the other end to the stand-in for the target, and prints the telemetry of the run, the
timing record of the simulation loop and the counters of the link:

```text
  t[s]  altitude[ft]     vs[fpm]  pitch[deg]  elevator[deg]  mode  frames  gaps
   1.0       1000.1          15.4        2.17           6.25     0     100     0
   ...
  29.1       1047.7          12.6        0.02          -0.04     0    2876     0
simulation loop: 3000 cycles of 10000 µs, 0 missed; lateness mean 2351 µs, ...
altitude: 1000 ft -> 1048 ft (target 1050), band 1000..1048 ft
link: age at 80 % of the run 0.0 ms, 2388 frames, 0 faults
bench PASS
```

The aircraft starts at 1 000 ft, the target is given 1 050 ft, and the loop closes: the target
commands a climb, the plant follows, and the error goes to a couple of feet. The elevator saturates
at ten degrees for the first seconds — which is worth a lesson in itself.

## Run it against the board

The same loop runs with a real flight control computer: the NUCLEO-144 F429ZI with Sophron, where
the law lives in a task with a budget and a period, and the supervisor restarts the task that
faults. Flash the board from the `sophron-rtos` workspace (the demo is `demos/nucleo-f429zi-hil`),
then give the plant the port of the board:

```bash
just bench-board /dev/tty.usbmodem201303
```

```text
simulation loop: 12000 cycles of 5000 µs, 3 missed; lateness mean 2175 µs, worst 10313 µs; ...
altitude: 1000 ft -> 1050 ft (target 1050), band 1000..1050 ft over 24000 steps
link: mode 0 at 80 % of the run (0 holds, 1 is stale), line age 0.0 ms, 2450 frames by then, 0 faults
bench PASS
```

The board is the one that asks: it writes the command, then polls for the state, because its USART
holds one byte and the kernel gives the link task no interrupt line (see `docs/link.md`). The plant
answers the request and keeps quiet otherwise.

## Run it inside an ARINC 653 module

The same plant, the same frame and the same law also fly against
[`osavi`](https://github.com/umutdurak/osavi), a bare-metal ARINC 653 kernel for the Cortex-A53,
under QEMU. There the flight control computer is a set of partitions with windows in a 20 ms major
frame, and the link is a kernel service rather than a peripheral:

```bash
git clone https://github.com/umutdurak/osavi
cd osavi
make hil
```

`make hil` builds the kernel, clones this repository and `r-sim` next to it when they are missing
(`tools/bootstrap.py`, which is also `make deps`), and closes the loop for sixty seconds. The
altitude-hold law of the board appears there again, in floating point, as `src/hil/law.rs`.

## The pieces

| Path | What it is |
|---|---|
| `proto/` | The frame of the link: magic, version, sequence, time, signals, CRC-16. `no_std`, no allocator, so the same code serves the plant and a microcontroller. |
| `plant/` | The plant model, a dynamic library with the named-signal ABI of the framework (`fmu_inputs`, `fmu_outputs`, `fmu_set_input`, `fmu_get_output`, `fmu_step`). |
| `target-stub/` | The stand-in for the flight control computer: reads the state, runs the law, writes the command, reports staleness. |
| `bench/loopback.py` | Closes the loop over a pseudo-terminal and reports the run. |
| `sim/plant.toml` | The configuration of the loop, written out for reading. The bench generates its own copy with the paths of the run. |
| `docs/link.md` | The frame, signal by signal, and what each end may assume. |
| `PROPOSAL.md` | The plan for the course: tiers, milestones, labs. |
| `labs/` | Handouts for the graded exercises. |

## The target

The board run replaces `target-stub` with the Sophron application in
[`demos/nucleo-f429zi`](https://github.com/umutdurak/sophron-rtos), which is the same law on the
same frame with the timing of a real-time supervisor. The link of the board run is the USB virtual
COM port of the NUCLEO board at 115200 baud.

## What the framework gives, and what it does not

The simulation framework (`r-sim`) is the plant side: a fixed-step task graph, a framed serial
link, a data-flow between tasks, a CSV log, a timing record and a web page. Its loop is an ordinary
program on a general-purpose operating system: on a workstation the timer wakes it a couple of
milliseconds late, and the timing record says so. The Raspberry Pi with `PREEMPT_RT` and
`--rt` (`mlockall` and `SCHED_FIFO`) is where the same loop meets a real-time operating system, and
comparing the two records is one of the exercises.

## Licence

MIT. The frame layout and the plant are original work; the demonstration is built to accompany a
master's course in avionics software engineering.
