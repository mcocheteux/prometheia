#!/usr/bin/env python3
"""Compare the large paper map in three desktop release executables."""
import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import time

from compare import launch, screenshot
import linux_desktop as desktop


def cpu_seconds(pid):
    ticks = 0
    for member in desktop.process_tree(pid):
        try:
            fields = Path(f"/proc/{member}/stat").read_text().rsplit(")", 1)[1].split()
            ticks += int(fields[11]) + int(fields[12])
        except FileNotFoundError:
            pass
    return ticks / os.sysconf("SC_CLK_TCK")


def gpu_devices(pid):
    devices = set()
    for member in desktop.process_tree(pid):
        for fd in Path(f"/proc/{member}/fd").glob("*"):
            try:
                target = os.readlink(fd)
            except OSError:
                continue
            if target.startswith("/dev/dri/"):
                devices.add(target)
    return sorted(devices)


def trial(name, binary, fixture, folder):
    library = folder / "data/com.mattiko.prometheia"
    library.mkdir(parents=True)
    shutil.copyfile(fixture / "library.sqlite", library / "library.sqlite")
    shutil.copytree(fixture / "pdfs", library / "pdfs")
    proc, wid = launch(name, binary, folder, library)
    try:
        desktop.wait_for(lambda: desktop.library_rows("360x300+260+170", 1100),
                         "populated catalog")
        desktop.x("mousemove", 70, 146 if name == "Tauri" else 128, "click", 1)
        time.sleep(2.5)
        if name == "Tauri":
            screenshot(folder, "initial-map")
            desktop.x("mousemove", 308, 132, "click", 1)
            time.sleep(2.5)
        screenshot(folder, "map")
        desktop.x("mousemove", 790, 510)
        time.sleep(0.5)

        # The first five wheel gestures are shared. Eight GPUI steps and five
        # Tauri steps bring the cameras to roughly the same scale for panning.
        timings, zoom_cpu = [], []
        for _ in range(5 if name == "Tauri" else 8):
            previous = desktop.frame("520x350+540+350")
            start_cpu = cpu_seconds(proc.pid)
            start = time.perf_counter()
            desktop.x("click", 4)
            desktop.wait_for(
                lambda: sum(a != b for a, b in zip(previous, desktop.frame("520x350+540+350"))) >= 1000,
                f"{name} zoom",
                15,
            )
            timings.append(desktop.elapsed(start))
            time.sleep(0.2)
            zoom_cpu.append(cpu_seconds(proc.pid) - start_cpu)
        screenshot(folder, "zoom")
        pss = desktop.memory_pss(proc.pid)
        devices = gpu_devices(proc.pid)
        idle_start = cpu_seconds(proc.pid)
        time.sleep(1)
        idle_cpu = cpu_seconds(proc.pid) - idle_start

        desktop.x("mousemove", 890, 550, "mousedown", 1)
        start_cpu = cpu_seconds(proc.pid)
        start = time.perf_counter()
        for step in range(30):
            desktop.x("mousemove", 890 + step * 3, 550 + step * 2)
            time.sleep(0.015)
        desktop.x("mouseup", 1)
        time.sleep(0.25)
        pan_elapsed = desktop.elapsed(start)
        pan_cpu = cpu_seconds(proc.pid) - start_cpu
        screenshot(folder, "panned")
        desktop.x("mousemove", 70, 225 if name == "Tauri" else 202, "click", 1)
        time.sleep(2.5)
        screenshot(folder, "stats")
        return {
            "gpu_devices": devices,
            "zoom_ms": timings[:5],
            "overview_zoom_cpu_s": sum(zoom_cpu[:4]),
            "idle_cpu_s": idle_cpu,
            "map_pss_mib": pss,
            "pan_30_events_elapsed_ms": pan_elapsed,
            "pan_cpu_s": pan_cpu,
        }
    finally:
        desktop.close("Prometheia", proc, wid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "candidate", "tauri", "fixture", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--trials", type=int, default=3)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    args.output.mkdir()
    choices = {"Baseline": args.baseline.resolve(), "Candidate": args.candidate.resolve(),
               "Tauri": args.tauri.resolve()}
    orders = (("Baseline", "Candidate", "Tauri"), ("Tauri", "Baseline", "Candidate"),
              ("Candidate", "Tauri", "Baseline"))
    samples = {name: [] for name in choices}
    for run in range(args.trials):
        for name in orders[run % len(orders)]:
            result = trial(name, choices[name], args.fixture.resolve(),
                           args.output / f"{name.lower()}-{run}")
            samples[name].append(result)
            print(name, run, result, flush=True)
            (args.output / "samples.json").write_text(json.dumps(samples, indent=2) + "\n")
    summary = {}
    for name, items in samples.items():
        summary[name] = {"zoom_ms": statistics.median(v for item in items for v in item["zoom_ms"])}
        for key in ("overview_zoom_cpu_s", "idle_cpu_s", "map_pss_mib",
                    "pan_30_events_elapsed_ms", "pan_cpu_s"):
            summary[name][key] = statistics.median(item[key] for item in items)
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    main()
