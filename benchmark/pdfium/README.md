# PDFium first-page probe

The runner rasterizes page one at 780 pixels wide and checks for the magenta marker in the synthetic PDF fixtures. Its internal timer covers library initialization, opening the PDF and drawing into the bitmap. The Python harness records that timer alongside the time for the complete subprocess, including marker verification and cleanup.

Extract a verified Linux x64 archive from the [PDFium binaries release](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8206). The archive contains the headers and shared library. Build the runner and pass the one-page fixture and image-heavy atlas to the measurement script.

```sh
cc -std=c17 -O2 -Wall -Wextra -Werror \
  -I"$PDFIUM_DIR/include" -L"$PDFIUM_DIR/lib" \
  benchmark/pdfium/first-page.c -lpdfium -o "$PROBE_DIR/first-page"

LD_LIBRARY_PATH="$PDFIUM_DIR/lib" \
  python3 benchmark/pdfium/measure.py "$PROBE_DIR/first-page" \
  "$FIXTURE_DIR/short.pdf" "$FIXTURE_DIR/atlas.pdf" \
  --output "$PROBE_DIR/timings.json"
```

[Measured results](../../BENCHMARK.md#native-pdf-rasterization-probe)
