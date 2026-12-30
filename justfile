# The demonstration of the altitude-hold loop over the link.

# Run the loop over a pseudo-terminal and report the run.
bench seconds="30":
    cargo build -q -p plant -p target-stub
    python3 bench/loopback.py --seconds {{seconds}}

# Run the loop and keep the directory of the run, for the plots.
bench-keep seconds="30":
    cargo build -q -p plant -p target-stub
    python3 bench/loopback.py --seconds {{seconds}} --keep

# Run the loop against a board, over the port that the board gives (REQ-HIL-BOARD).
bench-board port: (build)
    python3 bench/loopback.py --port {{port}} --rate 200 --seconds 60 --rt

# Build everything.
build:
    cargo build

# Run the tests of the frame, the plant and the law.
test:
    cargo test

# Check the formatting and the lints.
lint:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
