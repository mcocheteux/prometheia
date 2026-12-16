# Prometheia desktop benchmarks

These measurements describe earlier development packages on reproducible synthetic libraries. The recorded build IDs identify the benchmark samples. Comparisons with Zotero used the same fixture content on the same host.

## Prometheia 0.6.0 Linux beta vs. Zotero

Prometheia source `9db2ec3e4b184e7a064d3a22afc916dbfa82928d` and Zotero 10.0.10 (build 20261204171223) opened copies of the same previously imported synthetic fixture with 10,000 references and 20 one-page PDFs. Each run used a fresh browser profile without saved tabs. Both apps ran on Debian 12.14 on the same x64 Intel Core i7-14650HX host, pinned to logical CPUs 0–11, with the same software-rendered 1360 × 900 Xvfb display.

| Metric | Prometheia | Zotero | Reduction |
| --- | ---: | ---: | ---: |
| Settled title-search result | 45.6 ms | 649.0 ms | 93.0% |
| First rendered PDF page | 166.2 ms | 765.2 ms | 78.3% |
| Library PSS | 270.9 MiB | 427.4 MiB | 36.6% |
| Reader PSS | 305.2 MiB | 541.3 MiB | 43.6% |

Two paired trials completed, with three searches per app in each trial and alternating launch order. A third pair was excluded after the Zotero library-row detection timed out. Import duration was outside this run. [Raw samples and medians](benchmark/results/linux-0.6.0-vs-zotero-10.0.10.json)

## Development build vs. Zotero

Prometheia `a4dd663` and Zotero 10.0.10 (build 20261204171223) ran on the same x86-64 Intel Core i7-14650HX host in Debian 12.14, with a persistent 1360 × 900 Xvfb display without a graphics device. Both apps were pinned to logical CPUs 0–11 and used the same fixture of 500 synthetic references and 20 one-page PDFs.

| Desktop measurement | Trials per app | Prometheia median (range) | Zotero median (range) | Reduction |
| --- | ---: | ---: | ---: | ---: |
| Confirm import → library rows visible | 3 | 184.0 ms (174.4–184.8) | 7,026.9 ms (6,857.1–7,259.7) | 97.4% less time |
| Paste title query → matching result visible | 9 | 44.8 ms (44.5–46.4) | 565.1 ms (559.2–567.0) | 92.1% less time |
| Open first PDF → first page visible | 3 | 182.8 ms (179.5–182.8) | 757.9 ms (740.9–792.7) | 75.9% less time |
| Process-tree memory with library open | 3 | 236.80 MiB (236.58–236.81) | 369.65 MiB (369.55–373.14) | 35.9% less memory |
| Process-tree memory with PDF open | 3 | 280.65 MiB (279.90–281.25) | 632.08 MiB (620.03–632.83) | 55.6% less memory |

Each pair used a fresh Zotero profile and Prometheia library. Zotero imported BibTeX and linked PDFs. Prometheia then migrated the resulting SQLite database and PDF storage. The harness verified 500 references and all 20 exact PDF checksums in both apps. The harness reopened all three pairs of profiles for the search, PDF, and memory trials, running Zotero first in each pair. The timed search uses a unique title. PDF timing starts from the visible search result with the desktop app already open. Each reader opens at the app's default zoom and panel layout.

Memory uses proportional set size (PSS) from Linux `/proc/<pid>/smaps_rollup` across each app's process tree. PSS apportions memory shared between processes. The harness waits five seconds after each view renders and takes the median of up to three snapshots with a stable process tree. The library measurement comes before searching and the reader measurement has one PDF open. Percentage reductions use the unrounded medians.

The Debian candidate had SHA-256 `b71c71556c198295dd3f64694c6cf5cd020c5094911358e7624fcf1819186556`.

[Raw samples](benchmark/results/linux-a4dd663-vs-zotero-10.0.10.json) · [Reproduce the desktop benchmark](#reproduce-the-desktop-benchmark)

## Development build vs. Zotero with 10,000 references

Prometheia `03d5b19` and Zotero 10.0.10 ran three paired trials with 10,000 synthetic references and the same 20 PDFs, using the Debian 12 setup and display above. The harness verified 10,000 references and identical PDF checksums in both apps. The timed search uses a unique title, and PDF timing starts from the visible search result.

| Desktop measurement | Trials per app | Prometheia median (range) | Zotero median (range) | Difference |
| --- | ---: | ---: | ---: | ---: |
| Confirm import → library rows visible | 3 | 329.0 ms (328.6–329.5) | 41,688.8 ms (41,595.8–41,940.8) | 99.2% less time |
| Paste title query → matching result visible | 9 | 44.8 ms (43.6–46.7) | 629.6 ms (617.7–700.4) | 92.9% less time |
| Open first PDF → first page visible | 3 | 179.4 ms (179.2–179.7) | 758.4 ms (753.3–767.0) | 76.3% less time |
| Process-tree memory with library open | 3 | 249.59 MiB (249.00–249.84) | 367.66 MiB (363.96–393.07) | 32.1% less memory |
| Process-tree memory with PDF open | 3 | 300.17 MiB (299.23–300.44) | 668.74 MiB (667.06–718.60) | 55.1% less memory |

Prometheia had lower settled library memory in each of these paired trials. Import follows each app’s workflow on the same content. [Raw samples](benchmark/results/linux-03d5b19-vs-zotero-10.0.10-10000-refs.json)

## Development build vs. Zotero with an image-heavy PDF

Prometheia `03d5b19` and Zotero 10.0.10 ran three paired trials on the 500-reference library. The timed reference now held a **72-page, 53.7 MiB synthetic atlas**, with a JPEG image on every page and a text layer. The harness verified hashes for all 20 PDF files in both apps. It started the reader timer at the selected reference, checked for the first page's color marker, and measured settled memory with the document open. Both apps used their default reader settings, which display the page at different widths.

| Desktop measurement | Prometheia median (range) | Zotero median (range) | Reduction |
| --- | ---: | ---: | ---: |
| Open atlas → first page visible | 3 | 313.3 ms (312.3–319.1) | 1,156.6 ms (1,119.2–1,161.1) | 72.9% less time |
| Process-tree memory with atlas open | 3 | 337.34 MiB (336.92–340.53) | 803.84 MiB (802.76–858.03) | 58.0% less memory |

Atlas SHA-256 `6ad8c6875b98ce94e5dcc600e91d7be4c9d441847d66ddf4e4871ad9509d91c7`. [Raw samples](benchmark/results/linux-03d5b19-vs-zotero-10.0.10-atlas.json) · [Reproduce the desktop benchmark](#reproduce-the-desktop-benchmark)

## Reproduce the desktop benchmark

Install the native Linux build of [Zotero 10.0.10](https://www.zotero.org/support/changelog) in `/opt/zotero`. Use Python 3, Xvfb with xauth, xdotool, xclip, ImageMagick, dbus-run-session, taskset, and both applications' runtime libraries. Run each fixture on a dedicated display and use the same CPU affinity for both apps.

```sh
export PROMETHEIA_BENCH_ROOT="$(mktemp -d)"
python3 benchmark/make_desktop_fixture.py "$PROMETHEIA_BENCH_ROOT/fixture"
dpkg-deb -x src-tauri/target/release/bundle/deb/Prometheia_0.5.0_amd64.deb "$PROMETHEIA_BENCH_ROOT/package"
GDK_BACKEND=x11 MOZ_ENABLE_WAYLAND=0 GTK_USE_PORTAL=0 \
  dbus-run-session -- xvfb-run -a -s '-noreset -screen 0 1360x900x24' \
  taskset -c 0-11 python3 benchmark/linux_desktop.py
```

Choose a CPU range available on the test machine. Use a new scratch directory and add `--references 10000` to the fixture command for the larger run. The generated BibTeX must resolve all 20 PDF paths from the benchmark environment. The harness verifies their hashes before launching either app, then checks the imported files in both apps. The harness defaults to three paired trials. Set `PROMETHEIA_BENCH_TRIALS` to change the trial count. The account running the harness needs permission to read `smaps_rollup` for both process trees. The output lives in `timed/timings.json` alongside screenshots of the synthetic results.

For the image-heavy run, start with a new scratch directory and extract the same Debian package there. Generate the atlas with Pillow and use it for the first reference. The wider marker area includes the color strip near the top of the atlas page in both readers.

```sh
python3 benchmark/make_reader_fixture.py "$PROMETHEIA_BENCH_ROOT/field-atlas.pdf"
python3 benchmark/make_desktop_fixture.py "$PROMETHEIA_BENCH_ROOT/fixture" \
  --reader-pdf "$PROMETHEIA_BENCH_ROOT/field-atlas.pdf"
GDK_BACKEND=x11 MOZ_ENABLE_WAYLAND=0 GTK_USE_PORTAL=0 \
  PROMETHEIA_BENCH_READER_RECT='720x630+290+95' \
  dbus-run-session -- xvfb-run -a -s '-noreset -screen 0 1360x900x24' \
  taskset -c 0-11 python3 benchmark/linux_desktop.py
```

## On-demand PDF loading

Prometheia `17c7ebc` read the same 72-page, 53.7 MiB atlas as `e4a3a74`. The app opened the atlas from a copy of the 10,000-reference fixture. Both builds ran in Debian 12 and a 1360 × 900 Xvfb display on the same host, pinned to logical CPUs 0–11. The table shows medians across three paired trials with alternating app order.

| Desktop measurement | Earlier build | On-demand reader | Reduction |
| --- | ---: | ---: | ---: |
| Open atlas → first page marker visible | 902.2 ms | 551.4 ms | 38.9% |
| Process-tree memory with the atlas open | 573.01 MiB | 532.09 MiB | 7.1% |
| Process-tree memory before opening it | 405.96 MiB | 405.00 MiB | 0.2% |

Each reader PSS sample was taken after the first page rendered and before searching. In-document search found all four occurrences of the fixture phrase. The Linux harness confirmed that the PDF file handle was released when its tab closed. [Raw samples](benchmark/results/linux-17c7ebc-large-reader.json)

On the 500-reference library with a one-page PDF, median first-page times were 244 ms and 264 ms respectively, with overlapping observed ranges. [Small-file samples](benchmark/results/linux-17c7ebc-small-reader.json)

To rerun the comparison, unpack both Debian packages, generate the atlas with the fixture generator below, and start a dedicated Xvfb display. Point the script at the two packaged executables and a closed copy of the benchmark library.

```sh
DISPLAY=:92 python3 benchmark/reader_io_desktop.py \
  /path/to/baseline/usr/bin/prometheia /path/to/candidate/usr/bin/prometheia \
  /path/to/fixture-library /path/to/field-atlas.pdf
```

## Memory with five reader tabs

The Linux packages at `dbd9649` and `8f9cb57` each opened five tabs from a synthetic library. Every tab used the same 72-page, 53.7 MiB atlas under a separate attachment. Three paired trials alternated build order on Debian 12 with a 1360 × 900 Xvfb display and logical CPUs 0–11. The first-page marker was visible in every tab before continuing.

| Desktop measurement | Earlier build | Bounded reader |
| --- | ---: | ---: |
| Process-tree PSS with five tabs, median (range) | 821.70 MiB (821.13–903.82) | **718.99 MiB (718.51–720.71)** |
| PDF file handles after opening five tabs | 5 | **2** |
| First-page display across 15 opens, median (range) | 293.7 ms (253.2–425.1) | 291.1 ms (265.8–420.5) |

Settled memory fell **12.5%**. The active PDF and the most recently viewed PDF stay loaded. Selecting an older tab reloads its document with the saved page, zoom, and find state. First-page times in the table cover initial opens. [Raw samples](benchmark/results/linux-8f9cb57-reader-tabs.json)

## Building the PDF text index

The Linux packages at `8f9cb57` and `b3c9636` each indexed 800 synthetic one-page PDFs with selectable text, including a unique marker on each page. The desktop comparison used three paired trials with alternating build order, on Debian 12 with Xvfb and logical CPUs 0–11. Each trial started from the same unindexed catalog. Timing started at the **Index PDFs** click and ended when SQLite reported all 800 PDFs indexed. Each trial verified 800 page-one rows and the exact text of the final paper.

| Desktop measurement | Earlier build | Batched indexing |
| --- | ---: | ---: |
| Index 800 PDFs, median (range) | 3,077 ms (3,035–3,445) | **558 ms (507–811)** |

Median indexing time fell **82%**. Each batch commits searchable pages together and yields between batches so the app can process a pause. A separate 1,200-file test paused indexing, restarted the app, resumed, and indexed all 1,199 valid files. A malformed file remained available for retry. The packaged MCP server retrieved the final paper’s indexed passage on page one. [Raw timing samples](benchmark/results/linux-b3c9636-pdf-indexing.json)

## Collecting evidence for several questions

The packaged Linux build ran six queries over a 26-PDF topic neighborhood from a 10,000-reference library with 8,000 indexed pages. Both workflows returned the same twelve passages, exact page links, continuation offsets, and four bibliography records. The batch resolved the graph and index coverage once, linked five distinct source pages to their matching queries, and found one shared topic connecting all four papers.

| Local MCP workflow | Median (range) |
| --- | ---: |
| Six passage searches and a bibliography lookup | 91.17 ms (76.66–112.75) |
| One evidence batch | 23.58 ms (22.92–34.72) |

The batch took **74% less time**. These are 15 paired warm trials with alternating order on Debian 12, pinned to logical CPUs 12–23. Timings cover MCP retrieval and bibliography generation from an existing index. To reproduce, run `python3 benchmark/mcp_collect_evidence.py /path/to/prometheia` with the extracted executable. [Harness](benchmark/mcp_collect_evidence.py) · [Raw samples](benchmark/results/linux-mcp-collect-evidence.json)

## Batch verification of PDF sources

The packaged Linux build at `8da9fbd` verified eight indexed source pages in one MCP request. The benchmark first searches a synthetic 10,000-reference library, then compares a batch with eight consecutive single-page requests for the same results. Both paths use the same text limit. Every trial checks that the excerpts, metadata, continuation offsets, and source links are identical.

The batch took **1.52 ms** median, compared with **7.33 ms** for eight separate requests (**79% less time**). The benchmark ran 31 warm pairs in alternating order on the same x86-64 Debian 12 host, pinned to logical CPUs 12–23. [Raw timing samples](benchmark/results/linux-8da9fbd-mcp-page-batches.json)

Run the [benchmark harness](benchmark/mcp_page_batches.py) with the extracted executable from a Debian package that exposes `read_pdf_pages`.

```sh
python3 benchmark/mcp_page_batches.py /path/to/package/usr/bin/prometheia
```

The timing starts with the local MCP server running and the PDFs indexed. It includes local request and response processing over stdio. PDF extraction, model time, and external services are outside the measurement.
