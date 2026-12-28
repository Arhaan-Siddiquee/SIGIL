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

## 0.1.0-dev.2 follow-up

The same local X11 launch harness, build profile and virtual hardware gave 570.25, 1697.88, 675.23, 602.96 and 1284.68 ms. The median time to the first visible window was 675.23 ms. Median RSS was 88,332 KiB (86.3 MiB). The five 5-second idle samples measured 0%, 0%, 0%, 0% and 0.199% of one core. There were zero sampled child processes. Median visibility was 37.76 ms slower than the first run. Two of five launches took over a second. The median after the first launch was 979.955 ms. Shared VM scheduling and overlapping browser testing prevent attributing these differences to a specific change. Startup targets remain open.

The downloaded x64 DEB opened a 3 GiB + 9 byte sparse text file and found a marker at byte 262,144. The desktop test checked page content using OCR and verified unchanged inode, length and modification time after an attempted edit and save. Peak RSS from /proc was 94,604 KiB locally and 167,504 KiB in the hosted Ubuntu 24.04 test. These measurements include rendering and process overhead. See `scripts/x11-large.py` and [run 52128144460](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52128144460). This workload reads a small fraction of the sparse file.

## 0.1.0-dev.3

The same X11 harness measured 1231.71, 711.65, 1457.52, 692.23 and 646.37 ms from process creation to a visible window. Median time was 711.65 ms, 36.42 ms above the previous median. The four repeats after the first launch had a median of 701.94 ms. This misses the 500 ms target. The harness does not flush the page cache or measure the first rendered text. Two out of five windows took over a second.

Median RSS was 88,156 KiB (86.1 MiB), 176 KiB below the previous median. CPU use over five seconds of idle time was 0.198%, 0%, 0%, 0.199% and 0% of one core. The five samples showed no child processes. The release build opened the 3 GiB + 9 byte sparse file in read-only mode, located the marker and peaked at 94,092 KiB RSS. No measurements establish physical display performance or 120 Hz rendering.

## 0.1.0-dev.4

Five release launches with the same X11 software Vulkan harness took 517.14, 554.23, 546.40, 559.98 and 556.47 ms to map. The median was 554.23 ms. Repeats after the first launch had a median of 555.35 ms, still above 500 ms. These measurements are sensitive to host load. Median RSS was 88,140 KiB (86.1 MiB). Five-second idle CPU samples were 0%, 0%, 0.2%, 0.2% and 0.199% of one core. The samples showed no child processes.

During a separate [local model review](crates/agent/README.md#local-inference-through-the-desktop) the editor process showed 99,904 KiB RSS after undo. The separately launched llama.cpp server with Qwen2.5-Coder-0.5B-Instruct Q4_K_M showed 618,152 KiB RSS. These are individual snapshots. Neither measures private or GPU memory.

The downloaded dev.4 Linux x64 DEB opened a 3,221,225,481-byte sparse fixture on X11, located the marker at byte 262,144 and rejected modification and save. Peak RSS was 94,204 KiB. This exercises paging and read-only enforcement, not a full scan of populated 3 GiB content.
