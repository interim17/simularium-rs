"""Benchmark: the Rust port of simulariumio against the original Python package.

Run with a Python that can import the upstream package (see README.md here):

    <venv>/bin/python benchmarks/bench.py --upstream .upstream/simulariumio

For every case it first checks that Rust and Python produce the same output,
then times three implementations on the same input file:

  python        the original package, converter + writer, in one process
  rust native   the `simularium` CLI (a release build), one process per run
  rust wasm     the same Rust compiled to WebAssembly, run in Node

"Warm" numbers exclude start-up (interpreter + imports for Python, process
launch for the CLI, module compile for WASM). "Cold" numbers are a whole
process from launch to exit, which is what a one-off conversion costs.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import random
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
CLI = REPO / "target" / "release" / "simularium"
WASM_SCRIPT = REPO / "benchmarks" / "bench_wasm.mjs"


# --------------------------------------------------------------------------
# Inputs. Each engine has a generator that writes a synthetic output file of
# a chosen size, in that engine's format, and returns {input key: path}.
# --------------------------------------------------------------------------


def make_smoldyn(directory: Path, agents: int, frames: int) -> dict[str, Path]:
    rng = random.Random(1)
    names = ["green(solution)", "red(solution)", "blue(front)"]
    positions = [[rng.uniform(0, 100) for _ in range(3)] for _ in range(agents)]
    path = directory / f"smoldyn_{agents}x{frames}.txt"
    with open(path, "w") as out:
        for frame in range(frames):
            out.write(f"{frame * 0.01:.2f} 0\n")
            for agent, position in enumerate(positions):
                for axis in range(3):
                    position[axis] += rng.uniform(-0.5, 0.5)
                out.write(
                    f"{names[agent % 3]} {position[0]:.4f} {position[1]:.4f} "
                    f"{position[2]:.4f} {agent}\n"
                )
    return {"smoldyn_file": path}


def python_smoldyn(inputs: dict[str, Path]):
    from simulariumio import InputFileData
    from simulariumio.smoldyn import SmoldynConverter, SmoldynData

    return SmoldynConverter(
        SmoldynData(smoldyn_file=InputFileData(file_path=str(inputs["smoldyn_file"])))
    )


def make_cytosim(directory: Path, agents: int, frames: int) -> dict[str, Path]:
    """Fibers of 10 points each; `agents` is the number of fibers."""
    rng = random.Random(1)
    points = 10
    starts = [[rng.uniform(-5, 5) for _ in range(3)] for _ in range(agents)]
    path = directory / f"cytosim_{agents}x{frames}.txt"
    with open(path, "w") as out:
        for frame in range(frames):
            out.write(f"% frame {frame}\n% time {frame * 0.1:.1f}\n% start   0.1\n")
            out.write("% id pos_x pos_y pos_z\n")
            for fiber, start in enumerate(starts, start=1):
                out.write(f"% fiber f0:{fiber}:{fiber}\n\n")
                for axis in range(3):
                    start[axis] += rng.uniform(-0.01, 0.01)
                for point in range(points):
                    out.write(
                        f" {fiber} {start[0] + 0.01 * point:.6f} {start[1]:.6f} "
                        f"{start[2] + 0.005 * point:.6f}\n"
                    )
            out.write("% end\n\n")
    return {"fibers": path}


def python_cytosim(inputs: dict[str, Path]):
    from simulariumio import InputFileData
    from simulariumio.cytosim import CytosimConverter, CytosimData, CytosimObjectInfo

    return CytosimConverter(CytosimData(object_info={
        "fibers": CytosimObjectInfo(cytosim_file=InputFileData(file_path=str(inputs["fibers"])))
    }))


def make_springsalad(directory: Path, agents: int, frames: int) -> dict[str, Path]:
    rng = random.Random(1)
    colors = ["GREEN", "RED", "GRAY", "CYAN", "BLUE"]
    positions = [[rng.uniform(-40, 40) for _ in range(3)] for _ in range(agents)]
    path = directory / f"springsalad_{agents}x{frames}.txt"
    with open(path, "w") as out:
        out.write(f"TotalTime\t{frames * 0.1:.1f}\ndtimage\t0.1\nxsize\t100.0\nysize\t100.0\n")
        out.write("z_outside\t50.0\nz_inside\t50.0\n\n")
        for frame in range(frames):
            out.write(f"SCENE\nSceneNumber\t{frame}\tCurrentTime\t{frame * 0.1:.1f}\n")
            for agent, position in enumerate(positions):
                for axis in range(3):
                    position[axis] += rng.uniform(-0.2, 0.2)
                out.write(
                    f"ID\t{100000000 + agent}\t2.0\t{colors[agent % 5]}\t"
                    f"{position[0]:.6f}\t{position[1]:.6f}\t{position[2]:.6f}\n"
                )
            # one bond per ten particles
            for agent in range(0, agents - 1, 10):
                out.write(f"Link\t{100000000 + agent}\t:\t{100000001 + agent}\n")
            out.write("\n")
    return {"sim_view_txt_file": path}


def python_springsalad(inputs: dict[str, Path]):
    from simulariumio import InputFileData
    from simulariumio.springsalad import SpringsaladConverter, SpringsaladData

    return SpringsaladConverter(SpringsaladData(
        sim_view_txt_file=InputFileData(file_path=str(inputs["sim_view_txt_file"]))
    ))


def make_md(directory: Path, agents: int, frames: int) -> dict[str, Path]:
    """An XYZ trajectory. The Python side reads it through MDAnalysis."""
    rng = random.Random(1)
    elements = ["C", "H", "O", "N"]
    positions = [[rng.uniform(-50, 50) for _ in range(3)] for _ in range(agents)]
    path = directory / f"md_{agents}x{frames}.xyz"
    with open(path, "w") as out:
        for frame in range(frames):
            out.write(f"{agents}\n frame {frame}\n")
            for agent, position in enumerate(positions):
                for axis in range(3):
                    position[axis] += rng.uniform(-0.3, 0.3)
                out.write(
                    f"{elements[agent % 4]}\t{position[0]:.6f}\t{position[1]:.6f}\t{position[2]:.6f}\n"
                )
    return {"md_file": path}


def python_md(inputs: dict[str, Path]):
    from MDAnalysis import Universe
    from simulariumio.md import MdConverter, MdData

    return MdConverter(MdData(md_universe=Universe(str(inputs["md_file"]))))


# engine id -> (input generator, function building the Python converter)
ENGINES = {
    "smoldyn": (make_smoldyn, python_smoldyn),
    "springsalad": (make_springsalad, python_springsalad),
    "cytosim": (make_cytosim, python_cytosim),
    "md": (make_md, python_md),
}

# (agents, frames) per size label.
SIZES = {
    "small": (100, 100),
    "medium": (1_000, 500),
    "large": (5_000, 1_000),
}


# --------------------------------------------------------------------------
# Runners
# --------------------------------------------------------------------------


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def python_warm(engine: str, inputs: dict[str, Path], binary: bool, out: Path, reps: int):
    """Convert + write in this process. Returns (times in ms, output path)."""
    build = ENGINES[engine][1]
    stem = str(out.with_suffix(""))  # the package appends ".simularium"
    times = []
    devnull = open(os.devnull, "w")
    for _ in range(reps):
        started = time.perf_counter()
        stdout, sys.stdout = sys.stdout, devnull  # the package prints progress
        try:
            build(inputs).save(stem, binary=binary)
        finally:
            sys.stdout = stdout
        times.append((time.perf_counter() - started) * 1000)
    return times, Path(stem + ".simularium")


PYTHON_COLD = """
import sys, json
sys.path.insert(0, {upstream!r}); sys.path.insert(0, {bench_dir!r})
import bench
bench.ENGINES[{engine!r}][1]({inputs}).save({stem!r}, binary={binary})
"""


def timed_process(command: list[str]) -> tuple[float, float, str]:
    """Runs a command under /usr/bin/time. Returns (wall ms, peak memory MB, stdout)."""
    started = time.perf_counter()
    done = subprocess.run(
        ["/usr/bin/time", "-l", *command], capture_output=True, text=True
    )
    wall = (time.perf_counter() - started) * 1000
    if done.returncode != 0:
        raise RuntimeError(f"{' '.join(command)}\n{done.stderr}")
    # macOS prints "<bytes>  maximum resident set size"; Linux `-l` is not
    # supported, so memory is simply reported as unknown there.
    match = re.search(r"(\d+)\s+maximum resident set size", done.stderr)
    memory = int(match.group(1)) / 1e6 if match else float("nan")
    return wall, memory, done.stdout


def python_cold(engine, inputs, binary, out: Path, upstream: Path, reps: int):
    code = PYTHON_COLD.format(
        upstream=str(upstream),
        bench_dir=str(Path(__file__).parent),
        engine=engine,
        inputs="{" + ", ".join(f"{k!r}: __import__('pathlib').Path({str(v)!r})" for k, v in inputs.items()) + "}",
        stem=str(out.with_suffix("")),
        binary=binary,
    )
    runs = [timed_process([sys.executable, "-c", code]) for _ in range(reps)]
    return min(r[0] for r in runs), max(r[1] for r in runs)


def rust_native(engine, inputs, binary, out: Path, reps: int):
    command = [str(CLI), "convert", engine, *[f"{k}={v}" for k, v in inputs.items()],
               "--timing", "-o", str(out)]
    if not binary:
        command.append("--json")
    runs = [timed_process(command) for _ in range(reps)]
    # `--timing` prints the conversion-only time measured inside the process.
    warm = [float(re.search(r"convert_ms=([\d.]+)", r[2]).group(1)) for r in runs]
    return min(warm), min(r[0] for r in runs), max(r[1] for r in runs)


def rust_wasm(engine, inputs, binary, reps: int) -> dict:
    done = subprocess.run(
        ["node", str(WASM_SCRIPT), engine, "binary" if binary else "json", str(reps),
         *[f"{k}={v}" for k, v in inputs.items()]],
        capture_output=True, text=True,
    )
    if done.returncode != 0:
        raise RuntimeError(done.stderr)
    return json.loads(done.stdout.strip().splitlines()[-1])


# --------------------------------------------------------------------------


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--upstream", required=True, type=Path, help="checkout of simularium/simulariumio")
    parser.add_argument("--engines", nargs="*", default=list(ENGINES))
    parser.add_argument("--sizes", nargs="*", default=list(SIZES))
    parser.add_argument("--reps", type=int, default=5, help="repetitions per measurement (best is reported)")
    parser.add_argument("--output", type=Path, default=REPO / "benchmarks" / "results.json")
    args = parser.parse_args()

    sys.path.insert(0, str(args.upstream.resolve()))
    if not CLI.exists():
        sys.exit(f"{CLI} not found: run `cargo build --release -p simularium-cli` first")

    results = []
    with tempfile.TemporaryDirectory() as temp:
        temp = Path(temp)
        for engine in args.engines:
            for size in args.sizes:
                agents, frames = SIZES[size]
                inputs = ENGINES[engine][0](temp, agents, frames)
                input_bytes = sum(path.stat().st_size for path in inputs.values())
                for binary in (True, False):
                    label = "binary" if binary else "json"
                    print(f"{engine} {size} ({agents} agents x {frames} frames) -> {label}", file=sys.stderr)
                    py_out, rs_out = temp / "py.simularium", temp / "rs.simularium"

                    py_times, py_file = python_warm(engine, inputs, binary, py_out, args.reps)
                    native_warm_ms, native_ms, native_mb = rust_native(engine, inputs, binary, rs_out, args.reps)
                    wasm = rust_wasm(engine, inputs, binary, args.reps)
                    cold_ms, cold_mb = python_cold(engine, inputs, binary, py_out, args.upstream.resolve(), max(1, args.reps // 2))

                    py_hash, rs_hash = sha256(py_file), sha256(rs_out)
                    results.append({
                        "engine": engine, "size": size, "agents": agents, "frames": frames,
                        "format": label, "input_mb": input_bytes / 1e6,
                        "output_mb": rs_out.stat().st_size / 1e6,
                        "identical_native": py_hash == rs_hash,
                        "identical_wasm": py_hash == wasm["sha256"],
                        "python_warm_ms": min(py_times),
                        "python_warm_median_ms": statistics.median(py_times),
                        "python_cold_ms": cold_ms, "python_peak_mb": cold_mb,
                        "rust_native_warm_ms": native_warm_ms,
                        "rust_native_cold_ms": native_ms, "rust_native_peak_mb": native_mb,
                        "rust_wasm_warm_ms": wasm["best_ms"],
                    })

    report = {
        "machine": f"{platform.machine()} {platform.system()} {platform.release()}",
        "python": platform.python_version(),
        "reps": args.reps,
        "results": results,
    }
    args.output.write_text(json.dumps(report, indent=2) + "\n")

    print(f"\nMachine: {report['machine']}, Python {report['python']}, best of {args.reps}\n")
    print("Warm = conversion only. Cold = a whole process, start to exit.\n")
    print("| Engine | Size | Output | Same bytes | Python warm | Rust native warm | Rust WASM warm | Native speed-up | WASM speed-up | Python cold | Rust cold |")
    print("|---|---|---|---|---:|---:|---:|---:|---:|---:|---:|")
    for r in results:
        same = "yes" if r["identical_native"] and r["identical_wasm"] else "NO"
        print(
            f"| {r['engine']} | {r['agents']}x{r['frames']} | {r['format']} {r['output_mb']:.1f} MB | {same} "
            f"| {r['python_warm_ms']:.0f} ms | {r['rust_native_warm_ms']:.1f} ms | {r['rust_wasm_warm_ms']:.1f} ms "
            f"| {r['python_warm_ms'] / r['rust_native_warm_ms']:.0f}x | {r['python_warm_ms'] / r['rust_wasm_warm_ms']:.0f}x "
            f"| {r['python_cold_ms']:.0f} ms | {r['rust_native_cold_ms']:.0f} ms |"
        )
    print("\n| Engine | Size | Output | Python peak memory | Rust native peak memory |")
    print("|---|---|---|---:|---:|")
    for r in results:
        print(f"| {r['engine']} | {r['agents']}x{r['frames']} | {r['format']} | {r['python_peak_mb']:.0f} MB | {r['rust_native_peak_mb']:.0f} MB |")


if __name__ == "__main__":
    main()
