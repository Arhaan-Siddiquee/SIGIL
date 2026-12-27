# Measurements · 0.1.0-dev.1

Local Debian 13 x86-64 virtual environment reporting AMD EPYC 7763, Linux 6.18.64, glibc 2.41, Rust 1.101.0. Workspace release profile uses opt-level 2, 16 codegen units and stripped symbols. X11 tests use an authenticated Xvfb display at 1400 × 900 and Mesa 25.0.7 llvmpipe Vulkan. Software rendering and shared infrastructure introduce large timing variance.

## Engine

Run `cargo run --release -p editor-search --example measure --locked`. A single release run generated data locally and kept disk caches warm. Times are observations from that run, without UI drawing.

Operation | Input and check | Result
---|---|---
Rope insertion | 1,000 single lambda inserts on 1,176,000 bytes, moving the caret before each timed operation | p50 5.651 µs, p95 10.059 µs, p99 39.494 µs
Workspace search | Literal query over 100 generated Rust files totaling 7,352,100 bytes, assert 100 matches | 17.725236 ms
Large file | Sparse 3 GiB + 9 bytes. Open and read two 64 KiB windows at zero and 3 GiB, second window ends after nine bytes | 120.777 µs with streaming, no map

The sparse test demonstrates bounded random access. It does not measure sustained reads, full indexing or dense 3 GiB file performance.

## Visible empty window

Use `python3 scripts/desktop-bench.py --runs 5 --idle 5 > baseline.json` on X11 with xdotool. Repeat with `--baseline baseline.json` to see median deltas. This checks time from process spawn to the first visible SIGIL window. After a 1.5 second settling delay it records process CPU ticks across five seconds, resident memory and children from procfs. The executable for this run came from the extracted local DEB. The filesystem cache was not flushed.

Launch | Visible ms | RSS KiB | Idle CPU, one core | Children sampled
---|---|---|---|---
1 | 524.63 | 88768 | 0.000% | 0
2 | 559.60 | 88648 | 1.194% | 0
3 | 1192.32 | 88476 | 0.000% | 0
4 | 719.66 | 88364 | 0.000% | 0
5 | 637.47 | 88100 | 0.199% | 0

Median RSS was 86.4 MiB. Median window visibility was 637.47 ms. The four repeated launches had a 678.565 ms median, above the 500 ms target. There was one sample over one second. CPU values below one clock tick round to zero. Another run during concurrent browser work had 538–978 ms map times. Hardware profiling of graphics initialization and font discovery remains necessary before attributing startup cost. Window mapping precedes proof of an interactive frame.

Cold-cache startup, 120 Hz frame pacing, 8.33 ms budget, input-to-photon latency, physical GPU memory, battery, long-session retention, realistic project totals and separate LSP and extension overhead remain unverified.

## Published binary input sampling

The published Linux x64 DEB was extracted and exercised with the same X11 software Vulkan setup. Run `python3 scripts/x11-input.py --bin /path/to/sigil-editor` under a dedicated 1400 × 900 Xvfb display with python-xlib and xdotool. The probe opens a blank plain-text file, dispatches one XTEST key per sample, polls a first-row pixel rectangle for change and waits 60 ms before the next key. It saves and validates the exact 40 input characters. Timings include virtual CPU scheduling, the application, display transport and polling. They do not isolate GPU frame time or physical input latency.

Mesa software rasterizer | p50 ms | p95 ms | p99 ms
---|---|---|---
Default threads | 149.311 | 590.858 | 1471.332
LP_NUM_THREADS=2 | 114.208 | 272.566 | 468.651

Both runs miss the responsiveness goal on this setup. The second run explored CPU contention. Two runs on shared virtual hardware cannot establish a causal speedup. Do not force this setting on users. Repeat on hardware with independent input and presentation timestamps.
