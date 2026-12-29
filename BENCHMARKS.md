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

## 0.1.0-dev.5

Release 46b80cb on Debian 13 x86-64, Linux 6.18.64, glibc 2.41, Intel Xeon Platinum 8573C VM, Rust 1.101.0, default release profile, 1400×900 Xvfb with Mesa llvmpipe 25.0.7 Vulkan. These figures are specific to software rendering. Different hardware and host load prevent a direct speed comparison with earlier versions.

**Startup measurement correction.** Previous tables labeled the return of xdotool search as window map time. This includes the delay until xdotool next checks for a matching window. The original harness returned 509.70, 532.02, 579.52, 531.28 and 528.82 ms on dev.5. Its median of 531.28 ms is an upper bound. To isolate the delay, run `python3 scripts/x11-launch.py --runs 5` on an isolated X11 display with python-xlib and xdotool. It measures all three events for the same process from just before launch.

Launch | X11 MapNotify ms | Painted menu pixels ms | xdotool result ms
---|---|---|---
1 | 174.01 | 189.46 | 508.24
2 | 178.49 | 189.70 | 507.72
3 | 174.54 | 181.87 | 509.99
4 | 176.97 | 181.14 | 513.09
5 | 165.51 | 168.61 | 508.04
Median | 174.54 | 181.87 | 508.24

The menu probe requires over 20 distinct byte values in the menu region of the mapped SIGIL window. This detects painted pixels. File loading, hardware scanout and cold-cache performance require separate checks. The five original harness launches used 88,828, 88,300, 88,536, 88,516 and 88,280 KiB RSS, median 88,516 KiB (86.4 MiB). No child processes or additional CPU ticks were measured in the five-second idle samples. Short samples do not rule out periodic wakeups. The separate X11 input probe confirmed 40 saved characters, with input-to-changed-pixels p50 45.342 ms, p95 49.357 ms and p99 52.138 ms. Some desktop checks overlapped. These observations do not establish 120 Hz performance.

**Large files.** `python3 scripts/x11-large.py target/release/sigil-editor --dense` wrote and flushed 3,221,225,481 bytes of real text under a disk-backed TMPDIR. Find reached byte 3,220,176,896. Peak process RSS was 95,488 KiB. The sparse counterpart peaked at 95,024 KiB. The GUI displayed the expected new viewport and rejected edit and save on both. Return to OCR confirmation took 2.20 and 1.99 seconds respectively, including test delays and OCR. OS file caches were warm.

**Workspace.** `scripts/x11-rust-workspace.py` took a scratch copy of every regular Rust and TOML source from rust-lang/rust at 4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25, 40,220 files with 148,062,595 bytes. It opened the folder and rustc_driver source, saved an edit, undid and resaved it byte for byte and opened rustc_middle by path. Peak editor RSS was 114,268 KiB. The project ran without trust or a language server. The test does not cover compiling the Rust compiler or navigating beyond the 50,000-entry explorer cap.

**Repeated edits.** `python3 scripts/x11-stability.py --cycles 180` exercised a temporary Rust file on X11 for 198.1 seconds. It verified bytes after each save and after each undo and resave. Sampled open descriptors remained at 10, threads at 29 and children at zero. Median RSS for the first and last five cycles was 96,180 and 96,656 KiB respectively. Peak sampled RSS was 96,660 KiB. Undo history is retained. This short exercise cannot establish absence of leaks.

## 0.1.0-dev.6

Source ad4f3ea, Debian 13 x86-64 VM reporting AMD EPYC 9V45, Linux 6.18.64, glibc 2.41, Rust 1.101.0, default release profile. Xvfb 1400×900, Mesa 25.0.7 llvmpipe software Vulkan, warm filesystem cache. This is a different machine from the dev.5 runs.

- Five launches with `scripts/x11-launch.py` took 242.98, 118.20, 113.79, 109.13 and 118.69 ms to first menu pixels. Median 118.20 ms. Median X11 map time 113.35 ms. Median xdotool return 506.49 ms.
- Five independent five-second idle samples had 90,028, 90,188, 89,964, 89,320 and 90,476 KiB process RSS (median 87.9 MiB), zero children and 0.2%, 0%, 0%, 0%, 0% CPU.
- 40 keystrokes confirmed by saving and checking the file. Input to changed pixels was 43.504 ms median, 47.555 ms p95, 70.744 ms p99. This includes event injection and pixel sampling. It cannot establish native hardware refresh rate or display latency.
- `scripts/x11-large.py --dense` found the marker at byte 3,220,176,896 in a populated 3,221,225,481-byte file and refused a read-only save. Process RSS peaked at 95,448 KiB (93.2 MiB). Return to OCR confirmation took 1.84 seconds including delays and OCR.
- Earlier dev.6 source 716e71e completed the rustc fixture above (40,220 files) with peak editor RSS of 116,340 KiB. Hardware GPU memory, cold-cache startup, battery use and 120 Hz frame timing remain unmeasured.

### Downloaded package check

The [public x64 DEB](https://github.com/Arhaan-Siddiquee/SIGIL/releases/download/v0.1.0-dev.6/SIGIL-0.1.0-dev.6-linux-x86_64.deb) matched the pinned digest. Its extracted binary was measured independently of the source build on Debian 13 with the above AMD EPYC 9V45, Xvfb and software Vulkan configuration. Five warm launches produced median map time 144.32 ms and first menu pixels at 151.54 ms. The five idle RSS samples were 88,812, 88,464, 88,364, 88,524 and 88,612 KiB (median 86.4 MiB). The five-second samples showed 0–0.399% CPU and no children. The 40-character X11 save check yielded p50 43.468 ms, p95 47.626 ms and p99 82.370 ms. The website's 118 ms value describes the local release build. Both are virtual machine measurements with warm caches.

The same public DEB ran 300 edit, save, undo and resave cycles in 307.7 seconds using `scripts/x11-stability.py --cycles 300`. Each save was checked byte for byte. Median RSS over the first five and final five cycles was 95,596 and 89,092 KiB respectively. Maximum sampled RSS was 96,676 KiB. The samples reached at most 10 descriptors, 29 threads and zero child processes. This bounded test cannot establish the absence of leaks. A populated 3,221,225,481-byte file opened read-only, refused Save, and showed the marker at byte 3,220,176,896 with peak RSS of 94,820 KiB. Return to OCR confirmation took 1.85 seconds.

## Language server process costs

Run `SIGIL_BENCH_PROCESSES=1 python3 scripts/x11-rename.py target/release/sigil-editor` on a fresh 1400×900 Linux X11 desktop, with xdotool, ImageMagick, English Tesseract, ps, Node 24.24.0, TypeScript 5.9.3 and typescript-language-server 6.1.0. To exercise the native preset in dev.7 source put TypeScript 7.1.2 on PATH and set `SIGIL_TS_NATIVE=1`. Only the generated two-file fixture receives workspace trust. The probe reads Linux smaps_rollup for the editor and its process tree at three points. PSS apportions shared pages. Sizes are in KiB.

Build and server | Phase | Editor RSS | Editor PSS | Children | Child RSS sum | Child PSS sum | Total PSS
---|---|---|---|---|---|---|---
dev.6 · Node | before start | 98928 | 88769 | 0 | 0 | 0 | 88769
dev.6 · Node | references | 100860 | 90409 | 4 | 513496 | 437374 | 527783
dev.6 · Node | rename | 101024 | 90570 | 4 | 427972 | 350800 | 441370
dev.7 source · tsc | before start | 99624 | 89465 | 0 | 0 | 0 | 89465
dev.7 source · tsc | references | 101016 | 90853 | 1 | 43520 | 43516 | 134369
dev.7 source · tsc | rename | 101184 | 91019 | 1 | 44296 | 44292 | 135311

Both release-mode runs used the Debian 13 EPYC 9V45 software-rendered configuration above. Each found three references, proposed a rename in two files, excluded a file and a hunk, wrote a single change and restored the exact original bytes. All sampled language processes exited after the editor closed. These are instantaneous samples on different builds with other host activity. They do not measure peaks or predict overhead for a large project.
