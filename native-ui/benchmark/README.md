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
