# Native library memory probe

This standalone benchmark opens a synthetic Prometheia catalog and renders its collection names and first 150 references in GPUI. The paired harness measures process-tree proportional set size (PSS) after the library is visible. [Results and scope](../../BENCHMARK.md#native-library-memory-probe)

Build on Linux with Rust 1.100.1, the [GPUI Linux prerequisites](https://gpui.rs/get-started), and X11 development libraries including `libxkbcommon-x11-dev`.

```sh
cargo +1.100.1 build --release --locked --manifest-path benchmark/native-shell/Cargo.toml
```

For the software-rendered comparison, start a dedicated 1360 × 900 Xvfb session with Openbox and Picom's XRender backend. Use a closed copy of the 10,000-reference fixture and a fresh absolute `PROMETHEIA_BENCH_ROOT` scratch directory. The harness copies the fixture for each run and saves memory samples and screenshots in that scratch directory.

```sh
DISPLAY=:90 LIBGL_ALWAYS_SOFTWARE=1 VK_ICD_FILENAMES=/dev/null \
  python3 benchmark/native-shell/measure.py \
  benchmark/native-shell/target/release/prometheia-native-probe \
  /path/to/candidate/usr/bin/prometheia /path/to/fixture-library
```
