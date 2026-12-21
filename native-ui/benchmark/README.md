# GPUI versus Tauri benchmark

This test measures user-visible latency and settled application memory on the same closed synthetic library. Run with both release executables on a dedicated Linux X11 desktop (1360 × 900) with a window manager, X11 clipboard, ImageMagick, Python and Poppler.

```sh
python3 native-ui/benchmark/compare.py \
  /path/to/prometheia-gpui /path/to/tauri/prometheia \
  /path/to/fixture-library /path/to/output --trials 5 --searches 4
```

The fixture is a closed Prometheia library directory containing `library.sqlite` and its managed `pdfs` subdirectory. To reproduce the fixture, generate 10,000 synthetic references with `benchmark/make_desktop_fixture.py --references 10000`, import the generated BibTeX into Zotero, then migrate that library into Prometheia. The fixture contains 20 attached PDFs, including a one-page, magenta-swatch document for `Quartz0000 calibration trial`. Use a fresh fixture with no saved UI state.

Each trial uses an independent library copy. Application order is alternated.

- Startup is measured from process launch to visible populated library rows.
- Search measures paste-to-settled-result time, including the application's search debounce, with four samples per process launch.
- PDF opening measures one click on the selected paper's preview to visible page content, detected using the fixture's colored region.
- Memory is the median proportional set size (PSS) across the complete settled process tree, sampled three times in each library and reader view.

The test saves screenshots, raw samples and medians. These are end-to-end software-rendered desktop results. They may vary on real GPU-backed desktops, with other libraries and PDFs, or on other platforms. They do not measure backend SQLite query time in isolation.


## Results · December 18, 2026

Intel Core i7-14650HX, Linux x86-64, 15 GiB RAM. Both release builds ran in the same software-rendered Xvfb environment with networking disabled. The baseline was the installed Tauri build `0.6.0+local.pr24`. Five alternating trials per application and 20 search samples each.

| Metric (median) | Tauri | GPUI | GPUI comparison |
|---|---:|---:|---:|
| Library startup | 660.4 ms | 660.7 ms | Effectively tied |
| Library search | 214.7 ms | 52.2 ms | 4.1× faster |
| PDF first page | 193.0 ms | 261.2 ms | 35% longer |
| Library PSS | 262.5 MiB | 159.5 MiB | 39% lower |
| Reader PSS | 300.5 MiB | 190.5 MiB | 37% lower |


GPUI has an advantage in memory and observed search latency for this fixture. Startup is comparable. The first-page result shows that the current native PDF pipeline needs further optimization. These measurements cover the specific implemented workflows and include frontend scheduling and debounce.

[Raw samples and build fingerprints](linux-2026-12-18.json).


## Native PDFium update · December 18, 2026

Same fixture, five alternating trials per application and 20 search samples each. The native executable loads the pinned PDFium shared library and transfers BGRA pixel buffers to GPUI. The previous native build used Poppler subprocesses and PNG encoding. Other CPU activity increased the first paired trials, and every completed trial is included.

| Metric (median) | Tauri | GPUI / PDFium | GPUI comparison |
|---|---:|---:|---:|
| Library startup | 690.3 ms | 720.2 ms | 4% longer |
| Library search | 230.9 ms | 55.0 ms | 4.2× faster |
| PDF first page | 281.7 ms | 145.6 ms | 1.9× faster |
| Library PSS | 265.4 MiB | 163.4 MiB | 38% lower |
| Reader PSS | 302.9 MiB | 188.8 MiB | 38% lower |


The earlier native Poppler run measured 261.2 ms for the same first-page workflow. The new PDFium run measured 145.6 ms. These are separate benchmark sessions; use the raw samples to assess the variability.

[Raw samples and build fingerprints](linux-pdfium-2026-12-18.json)

## Renderer-only comparison

The probe opens PDFs from the same shared in-memory buffer and renders the first page at 780 pixels wide without PNG encoding. The short fixture has one page, and the atlas is the synthetic 72-page image-heavy reader fixture. Each engine runs ten times with alternating order.

| Fixture | PDFium Chromium 7881 | Hayro 0.10.0 |
|---|---:|---:|
| short.pdf | 1.85 ms | 0.56 ms |
| atlas.pdf | 16.35 ms | 9.07 ms |


Hayro is faster on these rasterization fixtures. The initial PDFium invocation also includes cold font initialization. PDFium was selected for this preview because it supplies the text geometry, page labels, outline and link APIs required by the reader in addition to page rendering. The complete reader benchmark includes those features.

Reproduce the renderer comparison:

```sh
cargo run --release --locked --manifest-path native-ui/benchmark/raster-engine/Cargo.toml --   /path/to/libpdfium.so /path/to/short.pdf /path/to/atlas.pdf
```

[Renderer raw samples](raster-engine/results-2026-12-18.json)

## Integrated Hayro comparison · December 18, 2026

Five paired trials per fixture use the same release executable, one renderer setting per trial, and isolated copies of the 10,000-reference library. The atlas PDF is 72 pages (54 MiB). Each first-page measurement confirms the requested engine actually produced the full-size image. The benchmark includes document opening, GPUI image upload, text geometry and page scheduling.

| Metric (median) | PDFium | Hayro |
|---|---:|---:|
| Short PDF, first page | 152.2 ms | 153.3 ms |
| Short PDF, reader PSS | 195.2 MiB | 194.0 MiB |
| Atlas, first page | 192.6 ms | 197.1 ms |
| Atlas, reader PSS | 244.3 MiB | 297.6 MiB |

Standalone rasterization favored Hayro, but the end-to-end reader had comparable first-page latency. The large document used about 53 MiB more memory with Hayro, consistent with its bounded cache of PDF bytes. PDFium remains the default. Hayro is selectable experimentally and falls back to PDFium when rasterization fails or page geometry differs. The timings are from this integrated renderer build before the final parity-only UI changes.

[Raw paired samples, methodology and binary fingerprints](linux-hayro-2026-12-18.json)

Reproduce the comparison on the benchmark desktop with the same executable for both engines:

```sh
python3 native-ui/benchmark/compare.py /path/to/prometheia-gpui /path/to/prometheia /path/to/fixture /path/to/results --renderers --trials 5 --searches 4
```

A final pair of smoke trials exercised the completed build on the atlas, including keyboard navigation to page two. The visible page-two transition took 96.2 ms with PDFium and 108.5 ms with Hayro, after prefetch and the reader memory sampling period. Both requested renderers produced the first and subsequent full pages. These two observations are smoke checks, rather than a statistical comparison.

## Hardware-accelerated graph and reader · December 21, 2026

The 1360 × 900 desktop ran on Intel RPL-S graphics using Weston’s GL headless backend and rootful Xwayland with DRI3. GPUI selected the physical Intel Vulkan adapter, and GLX confirmed direct accelerated rendering. All three applications held the GPU render node during the map trials. Each phase ran three rotated trials per build. The graph contained 10,004 papers and 21 PDF identifier links. The reader used the 72-page image-heavy atlas.

| Metric (median) | Tauri | GPUI PR #26 | Optimized GPUI |
|---|---:|---:|---:|
| Map PSS | 309.3 MiB | 126.3 MiB | 130.4 MiB |
| Overview zoom CPU (first four wheel events) | 0.16 s | 0.03 s | 0.01 s |
| 30-event map pan CPU | 0.33 s | 0.09 s | 0.10 s |
| Wheel event to visible map change | 161.0 ms | 173.9 ms | 170.1 ms |
| Library startup | 1103.5 ms | 655.4 ms | 640.9 ms |
| Library PSS | 302.5 MiB | 99.7 MiB | 99.4 MiB |
| Atlas first page | 599.3 ms | 161.1 ms | 164.9 ms |
| Atlas reader PSS | 409.1 MiB | 169.7 MiB | 169.8 MiB |
| First prefetched page turn | 131.7 ms | 107.9 ms | 81.5 ms |
| Five successive page turns (15 observations) | 118.1 ms | 105.7 ms | 101.2 ms |

The isolated-node texture avoids thousands of static point primitives at overview scale. Connected nodes and zoomed-in geometry remain live. GPU texture prewarming reduced the observed first prefetched page turn by about 24% compared with PR #26. The five-turn median improved by about 4%. The first-page medians remained close between GPUI builds. Hardware map panning CPU was low in both native builds, in contrast to the earlier software-rendered test. Map screen-change latencies are close, with capture overhead and different camera zoom multipliers. CPU readings at this scale have 10 ms resolution.

[Raw samples and fingerprints](linux-hardware-2026-12-21.json).

Reproduce on a GPU-backed X11 desktop using the synthetic graph and atlas fixtures:

```sh
python3 native-ui/benchmark/compare_graph.py /path/to/old-gpui /path/to/new-gpui /path/to/tauri /path/to/graph-fixture /path/to/graph-results
python3 native-ui/benchmark/compare.py /path/to/new-gpui /path/to/tauri /path/to/atlas-fixture /path/to/reader-results --baseline /path/to/old-gpui --trials 3 --searches 0 --next-page --page-turns 5
```
