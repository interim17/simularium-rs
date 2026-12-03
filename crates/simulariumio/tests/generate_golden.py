#!/usr/bin/env python
"""
Regenerates tests/data/golden/ and tests/data/inputs/ with the real Python
simulariumio package, so the Rust tests can compare against its output.

Usage (from anywhere):
    python generate_golden.py <path to the upstream simulariumio repo> <path to tests/data>

Needs numpy, pandas and pint (the package's base dependencies). Upstream
commit used for the committed files: 2ba5cbc.
"""
import copy
import io
import json
import os
import struct
import sys
import contextlib

sys.dont_write_bytecode = True
UPSTREAM, OUT = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
sys.path.insert(0, UPSTREAM)
os.chdir(UPSTREAM)

import numpy as np  # noqa: E402
from simulariumio import (  # noqa: E402
    BinaryWriter, DisplayData, FileConverter, HistogramPlotData, InputFileData,
    JsonWriter, MetaData, TrajectoryConverter, UnitData,
)
from simulariumio.constants import BINARY_BLOCK_TYPE, CURRENT_VERSION, DISPLAY_TYPE  # noqa: E402
from simulariumio.filters import (  # noqa: E402
    AddAgentsFilter, EveryNthAgentFilter, EveryNthSubpointFilter, EveryNthTimestepFilter,
    MultiplySpaceFilter, MultiplyTimeFilter, TransformSpatialAxesFilter, TranslateFilter,
)
from simulariumio.smoldyn import SmoldynConverter, SmoldynData  # noqa: E402
from simulariumio.tests import conftest  # noqa: E402

GOLDEN = os.path.join(OUT, "golden")
INPUTS = os.path.join(OUT, "inputs")
os.makedirs(GOLDEN, exist_ok=True)
os.makedirs(INPUTS, exist_ok=True)


def quiet(fn, *args, **kwargs):
    """Call fn while swallowing the package's print() output."""
    with contextlib.redirect_stdout(io.StringIO()):
        return fn(*args, **kwargs)


def raw_input(traj):
    """Dump a TrajectoryData's constructor-level contents as plain JSON."""
    ad, md = traj.agent_data, traj.meta_data
    steps = len(ad.times)
    has_sp = len(np.shape(ad.subpoints)) > 2
    return {
        "box_size": None if md.box_size is None else [float(v) for v in md.box_size],
        "camera": {
            "position": [float(v) for v in md.camera_defaults.position],
            "look_at_position": [float(v) for v in md.camera_defaults.look_at_position],
            "up_vector": [float(v) for v in md.camera_defaults.up_vector],
            "fov_degrees": float(md.camera_defaults.fov_degrees),
        },
        "scale_factor": md.scale_factor,
        "trajectory_title": md.trajectory_title,
        "model": {
            "title": md.model_meta_data.title, "version": md.model_meta_data.version,
            "authors": md.model_meta_data.authors, "description": md.model_meta_data.description,
            "doi": md.model_meta_data.doi, "source_code_url": md.model_meta_data.source_code_url,
            "source_code_license_url": md.model_meta_data.source_code_license_url,
            "input_data_url": md.model_meta_data.input_data_url,
            "raw_output_data_url": md.model_meta_data.raw_output_data_url,
        },
        "times": [float(v) for v in ad.times],
        "n_agents": [int(v) for v in ad.n_agents],
        "viz_types": [[float(v) for v in row] for row in ad.viz_types],
        "unique_ids": [[int(v) for v in row] for row in ad.unique_ids],
        "types": [list(row) for row in ad.types],
        "positions": [[[float(v) for v in p] for p in row] for row in ad.positions],
        "radii": [[float(v) for v in row] for row in ad.radii],
        "rotations": [[[float(v) for v in p] for p in row] for row in ad.rotations],
        "n_subpoints": [[int(v) for v in row] for row in ad.n_subpoints],
        "subpoints": [[[float(v) for v in sp] for sp in row] for row in ad.subpoints]
        if has_sp else [[[] for _ in row] for row in ad.viz_types],
        "display_data": {
            key: {"name": dd.name, "display_type": dd.display_type.value, "radius": dd.radius,
                  "url": dd.url, "color": dd.color}
            for key, dd in ad.display_data.items()
        },
        "draw_fiber_points": ad.draw_fiber_points,
        "time_units": {"name": traj.time_units.name, "magnitude": traj.time_units.magnitude},
        "spatial_units": {"name": traj.spatial_units.name, "magnitude": traj.spatial_units.magnitude},
        "plots": traj.plots,
        "steps": steps,
    }


def write_json(name, traj):
    data = quiet(JsonWriter.format_trajectory_data, copy.deepcopy(traj))
    with open(os.path.join(GOLDEN, name + ".json"), "w") as f:
        f.write(json.dumps(data))


def binary_files(traj, max_bytes):
    """BinaryWriter.save, but returning bytes and with a max_bytes argument."""
    traj = copy.deepcopy(traj)
    headers, infos, spatial = quiet(BinaryWriter.format_trajectory_data, traj, max_bytes)
    files = []
    for i in range(len(spatial)):
        buf, fmt = BinaryWriter._data_buffer_with_format(i, headers)
        out = struct.pack(fmt, *buf)

        def block(data, block_type, binary_format=""):
            if isinstance(data, str):
                b = data.encode("utf-8")
                pad = BinaryWriter._padding(len(b))
                b = struct.pack(f"{len(b)}s" + (f"{pad}x" if pad else ""), b)
            else:
                b = struct.pack(binary_format, *data)
            return struct.pack("<i", block_type) + struct.pack("<i", len(b) + 8) + b

        out += block(json.dumps(infos[i]), BINARY_BLOCK_TYPE.TRAJ_INFO_JSON.value)
        sbuf, sfmt = BinaryWriter._data_buffer_with_format(i, spatial)
        out += block(sbuf, BINARY_BLOCK_TYPE.SPATIAL_DATA_BINARY.value, sfmt)
        out += block(json.dumps({"version": CURRENT_VERSION.PLOT_DATA, "data": traj.plots}),
                     BINARY_BLOCK_TYPE.PLOT_DATA_JSON.value)
        files.append(out)
    return files


def write_binary(name, traj, max_bytes=4000000000):
    files = binary_files(traj, max_bytes)
    if len(files) == 1:
        with open(os.path.join(GOLDEN, name + ".bin"), "wb") as f:
            f.write(files[0])
    else:
        for i, data in enumerate(files):
            with open(os.path.join(GOLDEN, f"{name}_{i}.bin"), "wb") as f:
                f.write(data)


# ---- hand-built fixtures from the upstream test suite (conftest.py) ----------
fixtures = {
    "three_default_agents": conftest.three_default_agents,
    "fiber_agents": conftest.fiber_agents,
    "mixed_agents": conftest.mixed_agents,
    "sphere_group_agents": conftest.sphere_group_agents,
    "binary_test_data": lambda: copy.deepcopy(conftest.binary_test_data),
}
for name, make in fixtures.items():
    traj = quiet(make)
    with open(os.path.join(INPUTS, name + ".json"), "w") as f:
        json.dump(raw_input(traj), f)
    write_json(name, traj)
    write_binary(name, traj)
# the two max_bytes cases of test_binary_writer.py
write_binary("binary_test_data_max2196", quiet(fixtures["binary_test_data"]), 2196)
write_binary("binary_test_data_max2195", quiet(fixtures["binary_test_data"]), 2195)

# ---- plots -------------------------------------------------------------------
conv = TrajectoryConverter(quiet(conftest.three_default_agents))
quiet(conv.add_plot, conftest.test_scatter_plot(), "scatter")
quiet(conv.add_plot, HistogramPlotData(
    title="Test Histogram", xaxis_title="angle (degrees)",
    traces={"crosslinked": np.array([1.0, 2.5, 2.5, 90.0]), "bent": np.array([10.0, 20.0])},
), "histogram")
quiet(conv.add_number_of_agents_plot)
write_json("plots", conv._data)
write_binary("plots", conv._data)

# ---- filters on the fixtures -------------------------------------------------
def fixture_filters():
    return {
        "every_nth_agent": EveryNthAgentFilter(n_per_type={"A": 1, "C": 3}, default_n=2),
        "every_nth_subpoint": EveryNthSubpointFilter(n_per_type={"A": 3}, default_n=2),
        "every_nth_timestep": EveryNthTimestepFilter(n=2),
        "multiply_space": MultiplySpaceFilter(multiplier=0.5),
        "multiply_time": MultiplyTimeFilter(multiplier=3.0),
        "transform_axes": TransformSpatialAxesFilter(axes_mapping=["-Z", "-Y", "+X"]),
        "translate": TranslateFilter(
            translation_per_type={"A": np.array([10.0, 0.0, 50.0])},
            default_translation=np.array([1.0, 2.0, 3.0]),
        ),
    }


for fixture in ["three_default_agents", "fiber_agents", "mixed_agents", "sphere_group_agents"]:
    for filter_name, f in fixture_filters().items():
        conv = TrajectoryConverter(quiet(fixtures[fixture]))
        try:
            write_json(f"filter_{filter_name}__{fixture}", quiet(conv.filter_data, [f]))
        except Exception as e:  # some filters crash on data without subpoints
            print(f"no golden for {filter_name} on {fixture}: Python raised {type(e).__name__}: {e}")
conv = TrajectoryConverter(quiet(conftest.three_default_agents))
write_json(
    "filter_add_agents__three_default_agents",
    quiet(conv.filter_data, [AddAgentsFilter(new_agent_data=quiet(conftest.three_default_agents).agent_data)]),
)
# several filters in a row
conv = TrajectoryConverter(quiet(conftest.mixed_agents))
write_json("filter_chain__mixed_agents", quiet(conv.filter_data, [
    EveryNthTimestepFilter(n=2), MultiplySpaceFilter(multiplier=2.0),
    TranslateFilter(default_translation=np.array([1.0, 2.0, 3.0])),
]))

# ---- the upstream filter tests: a version 1 file + display data by type ID ---
CYTOSIM = ("simulariumio/tests/data/cytosim/aster_pull3D_couples_actin_solid_3_frames/"
           "aster_pull3D_couples_actin_solid_3_frames.json")


def cytosim_display_data():
    names = ["microtubule", "actin", "aster", "vesicle", "kinesin", "dynein", "motor complex"]
    return {
        i + 1: DisplayData(name=n, display_type=DISPLAY_TYPE.FIBER if i < 2 else DISPLAY_TYPE.SPHERE)
        for i, n in enumerate(names)
    }


def cytosim_converter():
    return quiet(FileConverter, InputFileData(file_path=CYTOSIM), cytosim_display_data())


write_json("cytosim_read", cytosim_converter()._data)
cytosim_filters = {
    "every_nth_agent": EveryNthAgentFilter(
        n_per_type={"microtubule": 3, "actin": 1, "vesicle": 2, "dynein": 2, "motor complex": 1},
        default_n=2),
    "every_nth_subpoint": EveryNthSubpointFilter(n_per_type={"microtubule": 3}, default_n=2),
    "every_nth_timestep": EveryNthTimestepFilter(n=2),
    "multiply_space": MultiplySpaceFilter(multiplier=10.0),
    "multiply_time": MultiplyTimeFilter(multiplier=100),
    "transform_axes": TransformSpatialAxesFilter(axes_mapping=["+X", "-Z", "+Y"]),
    "translate": TranslateFilter(translation_per_type={"microtubule": np.array([10, 0, 50])}),
}
for filter_name, f in cytosim_filters.items():
    conv = cytosim_converter()
    if filter_name == "multiply_time":
        quiet(conv.add_plot, conftest.test_scatter_plot(), "scatter")
    write_json(f"filter_{filter_name}__cytosim", quiet(conv.filter_data, [f]))

# ---- Smoldyn: the configurations of test_smoldyn_converter.py ----------------
SMOLDYN = "simulariumio/tests/data/smoldyn/"


def smoldyn_cases():
    # a function, not a shared array: the converter scales the box IN PLACE
    box = lambda: np.array([2.0, 2.0, 0.1])  # noqa: E731

    def display():
        return {
            "S(solution)": DisplayData(name="S", radius=0.01, display_type=DISPLAY_TYPE.OBJ,
                                       url="s.obj", color="#dfdacd"),
            "E(front)": DisplayData(name="E", display_type=DISPLAY_TYPE.SPHERE, radius=0.1,
                                    color="#0080ff"),
            "ES(front)": DisplayData(name="ES", display_type=DISPLAY_TYPE.SPHERE),
        }

    def green():
        return {"green(solution)": DisplayData(name="Green", display_type=DISPLAY_TYPE.SPHERE,
                                               radius=2.0, color="#dfdacd")}

    f2 = lambda: InputFileData(file_path=SMOLDYN + "example_data.txt")  # noqa: E731
    f3 = lambda: InputFileData(file_path=SMOLDYN + "example_3D.txt")  # noqa: E731
    return {
        "default": SmoldynData(smoldyn_file=f2(), center=False),
        "default_centered": SmoldynData(smoldyn_file=f2()),
        "meta_data": SmoldynData(meta_data=MetaData(box_size=box()), smoldyn_file=f2()),
        "unit_data": SmoldynData(time_units=UnitData("ns", 1.0), spatial_units=UnitData("nm"),
                                 smoldyn_file=f2()),
        "display_data": SmoldynData(meta_data=MetaData(box_size=box()), smoldyn_file=f2(),
                                    display_data=display(), center=False),
        "3d": SmoldynData(
            meta_data=MetaData(box_size=np.array([100.0, 100.0, 100.0]), scale_factor=1.5),
            smoldyn_file=f3(), display_data=green(), spatial_units=UnitData("m"), center=False),
        "3d_centered": SmoldynData(
            meta_data=MetaData(box_size=np.array([100.0, 100.0, 100.0]), scale_factor=1.5),
            smoldyn_file=f3(), display_data=green(), spatial_units=UnitData("m"), center=True),
        "2d_file": SmoldynData(smoldyn_file=InputFileData(file_path=SMOLDYN + "example_2D.txt")),
    }


for name, data in smoldyn_cases().items():
    conv = quiet(SmoldynConverter, data)
    write_json("smoldyn_" + name, conv._data)
    write_binary("smoldyn_" + name, conv._data)

# ---- MD: the configurations of test_md_converter.py --------------------------
# Needs MDAnalysis on top of the base dependencies (2.9.0 was used). Besides
# upstream's example.xyz, two hand-made files in <tests/data>/md exercise the
# PDB reader: waters.pdb (3 models, CONECT records) and waters.xyz.
import warnings  # noqa: E402

warnings.simplefilter("ignore")  # MDAnalysis warns about missing masses, deprecations, ...
from MDAnalysis import Universe  # noqa: E402
from simulariumio.md import MdConverter, MdData  # noqa: E402

MD_XYZ = "simulariumio/tests/data/md/example.xyz"
WATERS_PDB = os.path.join(OUT, "md", "waters.pdb")
WATERS_XYZ = os.path.join(OUT, "md", "waters.xyz")


def md_cases():
    def display():
        return {
            "type_27": DisplayData(name="A", display_type=DISPLAY_TYPE.SPHERE, radius=2.0,
                                   color="#dfdacd"),
            "H": DisplayData(name="Hydrogen", display_type=DISPLAY_TYPE.SPHERE),
        }

    def water_display():
        return {
            "O": DisplayData(name="Oxygen", display_type=DISPLAY_TYPE.SPHERE, color="#ff0000"),
            "HW1": DisplayData(name="First hydrogen", display_type=DISPLAY_TYPE.SPHERE, radius=0.5),
            "bond": DisplayData(name="Bond", display_type=DISPLAY_TYPE.FIBER, radius=0.1),
        }

    return {
        "default": MdData(md_universe=Universe(MD_XYZ)),
        "unit_data": MdData(md_universe=Universe(MD_XYZ), time_units=UnitData("ms", 2.0),
                            spatial_units=UnitData("nm", 1.0)),
        "meta_data": MdData(md_universe=Universe(MD_XYZ), meta_data=MetaData(
            box_size=np.array([200.0, 200.0, 100.0]), scale_factor=0.1)),
        "display_data": MdData(md_universe=Universe(MD_XYZ), display_data=display()),
        "nth_timestep": MdData(md_universe=Universe(MD_XYZ), nth_timestep_to_read=2,
                               display_data=display()),
        "bonds": MdData(md_universe=Universe(MD_XYZ, guess_bonds=True, vdwradii={"T": 90.0}),
                        draw_bonds=True),
        # not in the upstream tests: PDB input
        "pdb": MdData(md_universe=Universe(WATERS_PDB)),
        "pdb_bonds": MdData(md_universe=Universe(WATERS_PDB), draw_bonds=True,
                            display_data=water_display()),
        "pdb_guess_bonds": MdData(md_universe=Universe(WATERS_PDB, guess_bonds=True),
                                  draw_bonds=True, nth_timestep_to_read=2),
        "pdb_with_xyz": MdData(md_universe=Universe(WATERS_PDB, WATERS_XYZ), draw_bonds=True,
                               display_data=water_display()),
    }


for name, data in md_cases().items():
    conv = quiet(MdConverter, data)
    write_json("md_" + name, conv._data)
    write_binary("md_" + name, conv._data)

# ---- NERDSS: the configurations of test_nerdss_converter.py ------------------
# Needs MDAnalysis too (see MD above).
from simulariumio.nerdss import NerdssConverter, NerdssData  # noqa: E402

NERDSS = "simulariumio/tests/data/nerdss/virus_pdb"


def nerdss_cases():
    box = lambda: np.array([2.0, 2.0, 2.0])  # noqa: E731
    return {
        "default": NerdssData(path_to_pdb_files=NERDSS),
        "meta_data": NerdssData(path_to_pdb_files=NERDSS, meta_data=MetaData(box_size=box())),
        "unit_data": NerdssData(path_to_pdb_files=NERDSS, time_units=UnitData("ns", 1.0),
                                spatial_units=UnitData("nm")),
        # "bonds" has no radius here: Python writes the bonds' radius as NaN
        "display_data": NerdssData(
            path_to_pdb_files=NERDSS, meta_data=MetaData(box_size=box()),
            display_data={
                "gag#COM": DisplayData(name="GAG - Center of Mass", display_type=DISPLAY_TYPE.SPHERE,
                                       color="#dfdacd", radius=0.01),
                "gag#mem": DisplayData(name="GAG - mem", display_type=DISPLAY_TYPE.SPHERE,
                                       color="#0080ff"),
                "bonds": DisplayData(name="Bond", display_type=DISPLAY_TYPE.FIBER),
            }),
        # not in the upstream tests: hand-made files in <tests/data>/nerdss/sites_first where
        # binding sites come before COM, 900.pdb sorts after 1000.pdb as text, and the
        # time units have a magnitude
        "sites_first": NerdssData(
            path_to_pdb_files=os.path.join(OUT, "nerdss", "sites_first"),
            time_units=UnitData("us", 0.5),
            display_data={"bonds": DisplayData(name="Bond", display_type=DISPLAY_TYPE.FIBER,
                                               radius=0.2, color="#aabbcc")}),
    }


for name, data in nerdss_cases().items():
    conv = quiet(NerdssConverter, data)
    write_json("nerdss_" + name, conv._data)
    write_binary("nerdss_" + name, conv._data)

print("wrote", len(os.listdir(GOLDEN)), "golden files and", len(os.listdir(INPUTS)), "inputs")
