# Measurements · 0.1.0-dev.1

Local Debian 13 x86-64 virtual environment reporting AMD EPYC 7763, Linux 6.18.64, glibc 2.41, Rust 1.101.0. Workspace release profile uses opt-level 2, 16 codegen units and stripped symbols. X11 tests use an authenticated Xvfb display at 1400 × 900 and Mesa 25.0.7 llvmpipe Vulkan. Software rendering and shared infrastructure introduce large timing variance.

**Process count correction, 2026-12-29.** Earlier desktop and stability probes treated unavailable per-thread `/proc` child lists as zero. Those child counts are withdrawn. The replacement samples parent IDs using `ps`, requires the measured process to be present and counts all visible descendants. A test creates and checks a real child and grandchild. Older baselines still support CPU, RSS and window discovery comparisons. The separate TypeScript measurements already used parent IDs.

## Engine

Run `cargo run --release -p editor-search --example measure --locked`. A single release run generated data locally and kept disk caches warm. Times are observations from that run, without UI drawing.

Operation | Input and check | Result
---|---|---
Rope insertion | 1,000 single lambda inserts on 1,176,000 bytes, moving the caret before each timed operation | p50 5.651 µs, p95 10.059 µs, p99 39.494 µs
Workspace search | Literal query over 100 generated Rust files totaling 7,352,100 bytes, assert 100 matches | 17.725236 ms
Large file | Sparse 3 GiB + 9 bytes. Open and read two 64 KiB windows at zero and 3 GiB, second window ends after nine bytes | 120.777 µs with streaming, no map

The sparse test demonstrates bounded random access. It does not measure sustained reads, full indexing or dense 3 GiB file performance.

## Visible empty window

Use `python3 scripts/desktop-bench.py --runs 5 --idle 5 > baseline.json` on X11 with xdotool. Repeat with `--baseline baseline.json` to see median deltas. This checks time from process spawn until xdotool detects the window. Use the separate menu pixel probe for startup. After a 1.5 second settling delay it records process CPU ticks across five seconds, resident memory and a snapshot of the process tree. The executable for this run came from the extracted local DEB. The filesystem cache was not flushed.

Launch | Xdotool ms | RSS KiB | Idle CPU, one core
---|---|---|---
1 | 524.63 | 88768 | 0.000%
2 | 559.60 | 88648 | 1.194%
3 | 1192.32 | 88476 | 0.000%
4 | 719.66 | 88364 | 0.000%
5 | 637.47 | 88100 | 0.199%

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

The same local X11 launch harness, build profile and virtual hardware gave 570.25, 1697.88, 675.23, 602.96 and 1284.68 ms. The median time to the first visible window was 675.23 ms. Median RSS was 88,332 KiB (86.3 MiB). The five 5-second idle samples measured 0%, 0%, 0%, 0% and 0.199% of one core. Median visibility was 37.76 ms slower than the first run. Two of five launches took over a second. The median after the first launch was 979.955 ms. Shared VM scheduling and overlapping browser testing prevent attributing these differences to a specific change. Startup targets remain open.

The downloaded x64 DEB opened a 3 GiB + 9 byte sparse text file and found a marker at byte 262,144. The desktop test checked page content using OCR and verified unchanged inode, length and modification time after an attempted edit and save. Peak RSS from /proc was 94,604 KiB locally and 167,504 KiB in the hosted Ubuntu 24.04 test. These measurements include rendering and process overhead. See `scripts/x11-large.py` and [run 52128144460](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52128144460). This workload reads a small fraction of the sparse file.

## 0.1.0-dev.3

The same X11 harness measured 1231.71, 711.65, 1457.52, 692.23 and 646.37 ms from process creation to a visible window. Median time was 711.65 ms, 36.42 ms above the previous median. The four repeats after the first launch had a median of 701.94 ms. This misses the 500 ms target. The harness does not flush the page cache or measure the first rendered text. Two out of five windows took over a second.

Median RSS was 88,156 KiB (86.1 MiB), 176 KiB below the previous median. CPU use over five seconds of idle time was 0.198%, 0%, 0%, 0.199% and 0% of one core. The release build opened the 3 GiB + 9 byte sparse file in read-only mode, located the marker and peaked at 94,092 KiB RSS. No measurements establish physical display performance or 120 Hz rendering.

## 0.1.0-dev.4

Five release launches with the same X11 software Vulkan harness took 517.14, 554.23, 546.40, 559.98 and 556.47 ms to map. The median was 554.23 ms. Repeats after the first launch had a median of 555.35 ms, still above 500 ms. These measurements are sensitive to host load. Median RSS was 88,140 KiB (86.1 MiB). Five-second idle CPU samples were 0%, 0%, 0.2%, 0.2% and 0.199% of one core.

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

The menu probe requires over 20 distinct byte values in the menu region of the mapped SIGIL window. This detects painted pixels. File loading, hardware scanout and cold-cache performance require separate checks. The five original harness launches used 88,828, 88,300, 88,536, 88,516 and 88,280 KiB RSS, median 88,516 KiB (86.4 MiB). No additional CPU ticks were measured in the five-second idle samples. Short samples do not rule out periodic wakeups. The separate X11 input probe confirmed 40 saved characters, with input-to-changed-pixels p50 45.342 ms, p95 49.357 ms and p99 52.138 ms. Some desktop checks overlapped. These observations do not establish 120 Hz performance.

**Large files.** `python3 scripts/x11-large.py target/release/sigil-editor --dense` wrote and flushed 3,221,225,481 bytes of real text under a disk-backed TMPDIR. Find reached byte 3,220,176,896. Peak process RSS was 95,488 KiB. The sparse counterpart peaked at 95,024 KiB. The GUI displayed the expected new viewport and rejected edit and save on both. Return to OCR confirmation took 2.20 and 1.99 seconds respectively, including test delays and OCR. OS file caches were warm.

**Workspace.** `scripts/x11-rust-workspace.py` took a scratch copy of every regular Rust and TOML source from rust-lang/rust at 4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25, 40,220 files with 148,062,595 bytes. It opened the folder and rustc_driver source, saved an edit, undid and resaved it byte for byte and opened rustc_middle by path. Peak editor RSS was 114,268 KiB. The project ran without trust or a language server. The test does not cover compiling the Rust compiler or navigating beyond the 50,000-entry explorer cap.

**Repeated edits.** `python3 scripts/x11-stability.py --cycles 180` exercised a temporary Rust file on X11 for 198.1 seconds. It verified bytes after each save and after each undo and resave. Sampled open descriptors remained at 10 and threads at 29. Median RSS for the first and last five cycles was 96,180 and 96,656 KiB respectively. Peak sampled RSS was 96,660 KiB. Undo history is retained. This short exercise cannot establish absence of leaks.

## 0.1.0-dev.6

Source ad4f3ea, Debian 13 x86-64 VM reporting AMD EPYC 9V45, Linux 6.18.64, glibc 2.41, Rust 1.101.0, default release profile. Xvfb 1400×900, Mesa 25.0.7 llvmpipe software Vulkan, warm filesystem cache. This is a different machine from the dev.5 runs.

- Five launches with `scripts/x11-launch.py` took 242.98, 118.20, 113.79, 109.13 and 118.69 ms to first menu pixels. Median 118.20 ms. Median X11 map time 113.35 ms. Median xdotool return 506.49 ms.
- Five independent five-second idle samples had 90,028, 90,188, 89,964, 89,320 and 90,476 KiB process RSS (median 87.9 MiB), with 0.2%, 0%, 0%, 0%, 0% CPU.
- 40 keystrokes confirmed by saving and checking the file. Input to changed pixels was 43.504 ms median, 47.555 ms p95, 70.744 ms p99. This includes event injection and pixel sampling. It cannot establish native hardware refresh rate or display latency.
- `scripts/x11-large.py --dense` found the marker at byte 3,220,176,896 in a populated 3,221,225,481-byte file and refused a read-only save. Process RSS peaked at 95,448 KiB (93.2 MiB). Return to OCR confirmation took 1.84 seconds including delays and OCR.
- Earlier dev.6 source 716e71e completed the rustc fixture above (40,220 files) with peak editor RSS of 116,340 KiB. Hardware GPU memory, cold-cache startup, battery use and 120 Hz frame timing remain unmeasured.

### Downloaded package check

The [public x64 DEB](https://github.com/Arhaan-Siddiquee/SIGIL/releases/download/v0.1.0-dev.6/SIGIL-0.1.0-dev.6-linux-x86_64.deb) matched the pinned digest. Its extracted binary was measured independently of the source build on Debian 13 with the above AMD EPYC 9V45, Xvfb and software Vulkan configuration. Five warm launches produced median map time 144.32 ms and first menu pixels at 151.54 ms. The five idle RSS samples were 88,812, 88,464, 88,364, 88,524 and 88,612 KiB (median 86.4 MiB). The five-second samples showed 0–0.399% CPU. The 40-character X11 save check yielded p50 43.468 ms, p95 47.626 ms and p99 82.370 ms. The dev.6 website's 118 ms value describes the local release build. Both are virtual machine measurements with warm caches.

The same public DEB ran 300 edit, save, undo and resave cycles in 307.7 seconds using `scripts/x11-stability.py --cycles 300`. Each save was checked byte for byte. Median RSS over the first five and final five cycles was 95,596 and 89,092 KiB respectively. Maximum sampled RSS was 96,676 KiB. The samples reached at most 10 descriptors and 29 threads. This bounded test cannot establish the absence of leaks. A populated 3,221,225,481-byte file opened read-only, refused Save, and showed the marker at byte 3,220,176,896 with peak RSS of 94,820 KiB. Return to OCR confirmation took 1.85 seconds.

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

## 0.1.0-dev.7

The local release binary used the native sources in d805937 on Debian 13 x86-64, Linux 6.18.64, glibc 2.41, AMD EPYC 9V45 VM, Rust 1.101.0, release opt-level 2, Xvfb 1400×900 and Mesa 25.0.7 llvmpipe software Vulkan. The filesystem cache was warm. Each command below ran on a separate X11 display.

- `scripts/x11-launch.py --runs 5` observed menu pixels at 209.34, 148.81, 139.55, 124.24 and 133.77 ms. The median was 139.55 ms and the median window map event was 130.42 ms.
- `scripts/desktop-bench.py --runs 5 --idle 5` measured 88,720, 88,784, 88,860, 88,124 and 88,808 KiB RSS. The median was 86.7 MiB. No CPU ticks were observed in these five short samples. This measurement used the local release binary with a Vulkan override.
- `scripts/x11-input.py --count 40` verified all 40 characters. The time from key injection to changed pixels was 43.378 ms p50, 48.902 ms p95 and 60.754 ms p99. These timings include sampling and do not establish a hardware frame rate.
- `scripts/x11-large.py target/release/sigil-editor --dense` opened 3,221,225,481 bytes, found the last page at byte 3,220,176,896 and rejected writing. Peak editor RSS was 94,848 KiB (92.6 MiB). The 1.84 s from Return to confirmation includes deliberate delays and OCR.

This host cannot measure the physical GPU, cold launch, battery use or 120 Hz target. The shared VM and small sample make changes in launch time inconclusive.

The dev.7 release binary completed 300 edit, save, undo and resave cycles in 311.4 seconds with `scripts/x11-stability.py --cycles 300`. The first and last five sample medians were 95,960 and 96,460 KiB RSS. The largest sample was 96,520 KiB. Samples showed 10 descriptors and 29 threads throughout. This checks repeated edits over five minutes. It cannot exclude leaks in longer sessions.

After correcting the child counter, five independent five-second samples per version showed zero descendants at each sampling point and no measured idle CPU ticks. The downloaded dev.6 x64 DEB had RSS of 88,800, 88,612, 88,892, 88,496 and 88,392 KiB. The dev.7 source binary had 88,848, 88,680, 88,332, 88,308 and 88,580 KiB. Point samples cannot detect every short-lived process.

A second 300-cycle dev.7 run using the corrected sampler passed in 312.9 seconds. First and last five-sample medians were 95,872 and 95,812 KiB, with a maximum of 96,500 KiB. All 300 process samples saw zero descendants, 10 descriptors and 29 threads. This run overlapped with other checks.

### Downloaded dev.7 x64 DEB

The [published DEB](https://github.com/Arhaan-Siddiquee/SIGIL/releases/download/v0.1.0-dev.7/SIGIL-0.1.0-dev.7-linux-x86_64.deb) matched the pinned SHA-256. Tests ran on the extracted executable, using the same virtual Debian 13 host, warm caches, X11 and software Vulkan as the dev.7 source measurements. Its Debian metadata requires glibc 2.39 or newer.

- Five starts gave menu pixels at 127.00, 117.20, 119.61, 159.93 and 171.85 ms, median 127.00 ms. Median X11 map time was 122.56 ms.
- Idle RSS values were 88,972, 88,628, 88,412, 88,628 and 88,808 KiB, median 86.6 MiB. CPU was 0–0.2% of one core in five five-second windows. The corrected process sampler saw no descendants at those points.
- All 40 saved characters matched. Key injection to visible pixel change measured p50 43.455 ms, p95 47.325 ms and p99 47.740 ms. This measures the full probe path in a VM.
- The dense 3 GiB search found the last page, rejected a read-only save and peaked at 94,516 KiB RSS. Return to OCR confirmation took 1.84 seconds with harness delays.

### Scaling and hosted software rendering

The public x64 DEB was also measured at three scales on Debian 13 with software Vulkan. The 1× runs above used the default 1240×795 window. At 1.5× on a 2000×1300 Xvfb screen, the idle RSS median of three launches was 101.3 MiB. At 2× on a 2560×1660 screen it was 123.8 MiB. Use `WINIT_X11_SCALE_FACTOR=1.5` or `2` with the same idle test. A separate `scripts/x11-drop.py` run confirmed the scaled geometry, resize and clipboard on each display.

[GitHub Actions 52496892021](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52496892021) ran the installed public DEBs on Ubuntu 24.04, Xvfb 1400×900 and Mesa 25.2.8 llvmpipe Vulkan. For 20 edit cycles, x64 maximum sampled RSS was 166,304 KiB and ARM64 169,172 KiB. Each reported at most 16 descriptors and 30 threads. Both sampled zero descendants. These samples include a Rust document and edits. The idle targets concern empty workspaces.

To check a second rendering path on the same Debian 13 VM, launch the public x64 DEB binary with `WGPU_BACKEND=gl LIBGL_ALWAYS_SOFTWARE=1`. The probe reported llvmpipe OpenGL 4.5, Mesa 25.0.7. Forced recovery, edit, save and undo passed under the network guard. At 1× with five samples each, warm first menu pixels took a median 179.87 ms and idle RSS was 96.1 MiB, with zero observed CPU ticks or descendants. Forty keys gave p50 43.415 ms and p95 47.694 ms. Software Vulkan on this host took 127 ms and used 86.6 MiB at idle. Switching to GL did not reduce memory here. Neither run exercises a physical GPU.

### Default backend selection and empty workspaces

The website uses default SIGIL backend selection for its table. The version, package and virtual display size stayed the same across the Debian x64 runs. For the default measurement, unset `WGPU_BACKEND` while keeping the llvmpipe Vulkan driver available. The [hosted Ubuntu run](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52498570352) uses the installed public DEBs. Both hosted systems reported four virtual CPUs, Linux 7.0.0-1020-azure, glibc 2.39 and Mesa software rendering. Each host ran `scripts/x11-launch.py --runs 5` and `scripts/desktop-bench.py --idle 5 --runs 5` on 1400×900 Xvfb with warm caches. Linux process RSS includes shared mappings. Five samples per host showed zero descendants.

System | Median first menu | RSS samples in KiB | Median RSS | Idle CPU range
---|---|---|---|---
Debian 13 x64 EPYC 9V45 | 198.13 ms | 104580, 104292, 104176, 104004, 104272 | 101.8 MiB | 0–0.2%
Ubuntu 24.04 x64 EPYC 7763 | 103.05 ms | 156532, 156268, 156260, 156068, 156152 | 152.6 MiB | 0–0.2%
Ubuntu 24.04 ARM64 Neoverse N2 | 90.93 ms | 159736, 159552, 159716, 159692, 159604 | 155.9 MiB | 0%

On Debian, 40 saved characters gave 43.344 ms p50, 47.383 ms p95 and 47.992 ms p99 from key injection to changed pixels. A populated 3 GiB read-only search reached the final page, refused saving and peaked at 110,600 KiB (108.0 MiB). The 1.97 s confirmation time includes OCR and harness delays. Offline editing and forced recovery passed on this default path.

Both hosted runs missed the empty-workspace target of under 150 MB. On Debian, default adapter selection and explicit Vulkan both rendered through llvmpipe Vulkan. Explicit selection used 15.3 MiB less median RSS. The default egui-wgpu instance enables primary and OpenGL backends. Avoiding the extra backend is worth testing on hardware, with fallback preserved for systems lacking Vulkan. The measurements cannot isolate driver versus host costs on Ubuntu. The desktop still uses automatic selection. No 120 Hz, battery or hardware GPU result is inferred.

### dev.8 branch · Linux graphics startup

On Debian 13 x86_64, Linux 6.18.64, AMD EPYC 9V45 VM, Xvfb 1400×900 and Mesa 25.0.7 llvmpipe Vulkan, compare optimized local binaries immediately before and after the Linux startup change. WGPU_BACKEND unset, VK_DRIVER_FILES pointed to the same software driver. Run scripts/desktop-bench.py --runs 5 --idle 5 and scripts/x11-launch.py --runs 5 for each. Each benchmark used an empty temporary profile. These were sequential runs on a shared machine with concurrent build and UI testing. Timing is indicative, particularly the before/after startup difference.

Linux startup | Idle RSS, KiB | Median RSS | Idle CPU | Median first menu pixels
---|---|---|---|---
Combined adapter selection | 105792, 106108, 105600, 106120, 105528 | 103.3 MiB | 0% | 344.86 ms
Vulkan first | 88840, 88540, 88620, 88516, 88748 | 86.5 MiB | 0–0.2% | 180.32 ms

No sampled child processes. The new default also passed 20 edit/save/undo/resave cycles in 24.5 s. First and last five-sample median RSS measured 95,976 and 96,204 KiB. All samples had 10 descriptors and 29 threads. This short test cannot establish long-run leak freedom. The first menu measurement includes neither a physical display nor a guaranteed cold disk cache. Dedicated GPU memory, hardware frame rate and the revised Ubuntu figures remain unmeasured here.

## dev.8 branch, installed Ubuntu builds

[Run 52906999986](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52906999986) used GitHub-hosted Ubuntu 24.04, kernel 7.0.0-1020-azure and glibc 2.39, optimized DEB installs of commit `3753dfc`, Xvfb 1400×900 and default graphics selection. Each architecture ran five launches with `scripts/x11-launch.py` and five separate empty-window measurements with `scripts/desktop-bench.py --runs 5 --idle 5`. The runner did not record CPU model or hardware graphics measurements. The preceding forced OpenGL test used Mesa 25.2.8 llvmpipe.

Architecture | Median mapped | Median first menu pixels | Median editor RSS | CPU sample | Children
---|---|---|---|---|---
x86_64 | 67.52 ms | 71.39 ms | 135,928 KiB (132.7 MiB) | 0% | 0
aarch64 | 72.35 ms | 75.80 ms | 137,188 KiB (134.0 MiB) | 0% | 0

Both medians were below 150 MB. Neither met the 100 MB stretch target. Page caches were uncontrolled. CPU resolution is limited by the kernel tick interval. These samples cannot establish cold launch, physical display latency or 120 Hz performance.

## dev.8 · Release candidate 499e1a5

Local DEB extracted from the optimized locked build. Debian 13 x86_64, Linux 6.18.64, AMD EPYC 9V74 VM, Xvfb 1400×900, automatic adapter selection with Mesa 25.0.7 llvmpipe Vulkan. Fresh profile on each launch, uncontrolled page cache and shared host load. Reproduce with the installed executable passed to the scripts in `scripts/`.

Probe | Result
---|---
`desktop-bench.py --runs 5 --idle 5` | Median 89,392 KiB RSS (87.3 MiB), idle CPU 0–0.2% of a core, no sampled child processes. Median xdotool discovery 558.38 ms.
`x11-launch.py --runs 5` | Median map 486.22 ms, first menu pixels 526.40 ms (range 268.68–707.34), xdotool 537.16 ms.
Repeat with 15 launches | Median map 321.31 ms, first menu pixels 338.61 ms (178.80–568.14), xdotool 527.68 ms.
`x11-input.py --count 40` | 40 saved keys, injection to changed pixels p50/p95/p99 of 45.95/87.631/409.955 ms. A 60-key repeat gave 47.22/161.487/257.011 ms.
`x11-stability.py --cycles 200` | 261.1 s of edit, save, undo and resave. First and last five-cycle median RSS 96,228 and 90,172 KiB. Max 97,020 KiB, 29 threads, 10 descriptors and zero sampled descendants.
`x11-large.py --dense` | 3,221,225,481 bytes in tmpfs. Found offset 3,220,176,896 in 2.18 s including waits and OCR, peak 95,260 KiB. Save left file identity, modification time and size intact.
`x11-rust-workspace.py` | Rust 1.101.0 source, 40,220 .rs and .toml files, 148,062,595 bytes. Edited rustc_driver, undid and opened rustc_middle. Peak 112,948 KiB.
`x11-rename.py` | TypeScript 5.9.3 with typescript-language-server 6.1.0. At references, editor PSS 91,530 KiB and four children 426,336 KiB, combined 517,866 KiB. Children exited on close. TypeScript 7.1.2 also passed in a separate run, with 43,592 KiB of child PSS at references. The two PSS samples came from separate sessions with different concurrent workloads.

The first series missed 500 ms to visible content. Measuring the map event and first painted menu separately avoids xdotool polling delays. The timings vary considerably and the slower input tail needs investigation. These runs cannot establish physical display latency, sustained FPS, cold launch, GPU memory or battery performance.

## Public dev.8 packages · 2027-01-02

Debian used the extracted public x64 DEB, Xvfb and llvmpipe Vulkan. [Ubuntu checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/53256488889) installed the public DEBs on GitHub-hosted machines. All used X11 at 1400×900. Use `x11-launch.py --runs 5` and `desktop-bench.py --runs 5 --idle 5`, each with `--bin` pointing at the package executable. Startup and idle medians come from separate sessions. Disk caches and shared host load were uncontrolled.

OS and CPU | Median map | First menu | RSS samples (KiB) | Median RSS | Idle CPU
---|---|---|---|---|---
Debian 13 · x64 · AMD EPYC 9V74 · Linux-6.18.64-x86_64-with-glibc2.41 | 286.32 ms | 324.21 ms | 89276, 89040, 89436, 89252, 89060 | 87.2 MiB | 0.0–0.2%
Ubuntu 24.04 · x64 · Intel(R) Xeon(R) 6975P-C · Linux-7.0.0-1018-aws-x86_64-with-glibc2.39 | 56.48 ms | 59.64 ms | 136972, 136692, 136624, 136792, 136528 | 133.5 MiB | 0% observed
Ubuntu 24.04 · ARM64 · Neoverse-N2 · Linux-7.0.0-1020-azure-aarch64-with-glibc2.39 | 69.48 ms | 72.66 ms | 137916, 137724, 137708, 137584, 137780 | 134.5 MiB | 0% observed

All three median RSS values were under 150 MB with zero children sampled. CPU readings use process ticks. No inference about battery drain or physical GPU memory is possible here.

On the public Debian build, 40 verified input events gave 50.334 ms p50, 90.866 ms p95 and 250.655 ms p99 between injected keys and visible pixel change. Dense 3 GiB search reached the last MiB and confirmed the result by OCR in 2.30 s including waits. Peak process RSS was 95,492 KiB. An attempted save left the large file unchanged.
