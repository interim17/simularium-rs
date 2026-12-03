#!/usr/bin/env python
"""
Regenerates tests/data/golden/ and tests/data/inputs/ with the real Python
simulariumio package, so the Rust tests can compare against its output.

Usage (from anywhere):
    python generate_golden.py <path to the upstream simulariumio repo> <path to tests/data>

Needs numpy, pandas and pint (the package's base dependencies), plus scipy
for the PhysiCell section. Upstream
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

# ---- PhysiCell: the configurations of test_physicell_converter.py ------------
# Needs scipy (the upstream package's `physicell` extra) on top of the base
# dependencies. The inputs in tests/data/physicell/ are the XML and
# `*_cells_physicell.mat` files of the first three outputs of each upstream
# example; Python also opens the (large) mesh file next to them, which the
# Rust port does not need.
import scipy.io  # noqa: E402
from simulariumio.physicell import PhysicellConverter, PhysicellData  # noqa: E402

PHYSICELL = "simulariumio/tests/data/physicell/"


def physicell_cases():
    default_dir, subcell_dir = PHYSICELL + "default_output/", PHYSICELL + "subcell_output/"
    box = lambda: np.array([1000.0, 1000.0, 100.0])  # noqa: E731

    def subcells(**kwargs):
        return PhysicellData(
            timestep=36.0, path_to_output_dir=subcell_dir,
            display_data={0: DisplayData(name="Substrate", display_type=DISPLAY_TYPE.SPHERE,
                                         color="#d0c5c8")},
            phase_names={0: {18: "fixed"}}, max_owner_cells=10000,
            owner_cell_display_name="Stem cell", time_units=UnitData("min"), **kwargs)

    return {
        "default": PhysicellData(timestep=360.0, path_to_output_dir=default_dir),
        "meta_data": PhysicellData(meta_data=MetaData(box_size=box()), timestep=360.0,
                                   path_to_output_dir=default_dir, time_units=UnitData(name="ms")),
        "display_data": PhysicellData(
            meta_data=MetaData(box_size=box()), timestep=360.0, path_to_output_dir=default_dir,
            display_data={0: DisplayData(name="Sample name", display_type=DISPLAY_TYPE.SPHERE,
                                         radius=30.0, color="#0080ff")},
            phase_names={1: {4: "interphase"}}),
        "subcells": subcells(meta_data=MetaData(box_size=np.array([960.0, 640.0, 300.0]),
                                                scale_factor=0.01)),
        # Not in the upstream tests: skipping timesteps. (Subcells WITHOUT a
        # scale factor cannot be generated: Python reads the x, y, z, radius
        # subpoints as xyz triples to find the extent and raises ValueError
        # when their count is not a multiple of 3, as it is here.)
        "every_2nd": PhysicellData(timestep=360.0, path_to_output_dir=default_dir,
                                   nth_timestep_to_read=2),
    }


for name, data in physicell_cases().items():
    conv = quiet(PhysicellConverter, data)
    write_json("physicell_" + name, conv._data)
    write_binary("physicell_" + name, conv._data)

# The upstream examples are MAT-file Level 4 (what PhysiCell writes). The same
# matrix re-saved as Level 5, plain and zlib-compressed, tests the Level 5 reader.
MAT5 = os.path.join(OUT, "physicell", "mat5")
os.makedirs(MAT5, exist_ok=True)
cells = scipy.io.loadmat(PHYSICELL + "default_output/output00000000_cells_physicell.mat")["cells"]
for file_name, compress in [("cells_v5.mat", False), ("cells_v5_compressed.mat", True)]:
    scipy.io.savemat(os.path.join(MAT5, file_name), {"other": np.arange(6.0), "cells": cells},
                     do_compression=compress)
# ---- SpringSaLaD: the configurations of test_springsalad_converter.py --------
from simulariumio.springsalad import SpringsaladConverter, SpringsaladData  # noqa: E402

SPRINGSALAD = "simulariumio/tests/data/springsalad/"


def springsalad_cases():
    f = lambda: InputFileData(file_path=SPRINGSALAD + "test.txt")  # noqa: E731
    box = lambda: np.array([100.0, 100.0, 10.0])  # noqa: E731

    def display():
        return {
            "GREEN": DisplayData(name="A", radius=10.0, display_type=DISPLAY_TYPE.OBJ,
                                 url="a.obj", color="#dfdacd"),
            "RED": DisplayData(name="B", display_type=DISPLAY_TYPE.SPHERE, color="#0080ff"),
        }

    return {
        "default": SpringsaladData(sim_view_txt_file=f(), draw_bonds=False),
        "meta_data": SpringsaladData(
            sim_view_txt_file=f(), meta_data=MetaData(box_size=box(), scale_factor=0.1)),
        "display_data": SpringsaladData(
            sim_view_txt_file=f(), meta_data=MetaData(box_size=box(), scale_factor=0.1),
            display_data=display(), draw_bonds=False),
        "draw_bonds": SpringsaladData(
            sim_view_txt_file=f(), meta_data=MetaData(box_size=box()), display_data=display()),
        # not in the Python tests: the second example file, all defaults
        "sim_view": SpringsaladData(sim_view_txt_file=InputFileData(
            file_path=SPRINGSALAD + "Simulation0_SIM_VIEW_Run0.txt")),
    }


for name, data in springsalad_cases().items():
    conv = quiet(SpringsaladConverter, data)
    write_json("springsalad_" + name, conv._data)
    write_binary("springsalad_" + name, conv._data)

# ---- MEDYAN: the configurations of test_medyan_converter.py ------------------
from simulariumio.medyan import MedyanConverter, MedyanData  # noqa: E402

MEDYAN = "simulariumio/tests/data/medyan/"


def medyan_cases():
    f = lambda: InputFileData(file_path=MEDYAN + "test.traj")  # noqa: E731
    box = lambda: np.array([1000.0, 1000.0, 500.0])  # noqa: E731
    actin = lambda: {0: DisplayData(  # noqa: E731
        name="Actin", display_type=DISPLAY_TYPE.FIBER, radius=2.0, color="#d71f5f")}
    xlink = lambda: {1: DisplayData(  # noqa: E731
        name="Xlink", display_type=DISPLAY_TYPE.FIBER, radius=0.5, color="#0080ff")}
    return {
        "default": MedyanData(snapshot_file=f(), center=False),
        "meta_data": MedyanData(meta_data=MetaData(box_size=box()), snapshot_file=f(),
                                center=False),
        "display_data": MedyanData(
            meta_data=MetaData(box_size=box()), snapshot_file=f(),
            filament_display_data=actin(), linker_display_data=xlink(), center=False),
        "centered": MedyanData(
            meta_data=MetaData(box_size=box()), snapshot_file=f(),
            filament_display_data=actin(), linker_display_data=xlink(), center=True),
        "endpoints": MedyanData(
            meta_data=MetaData(box_size=box(), scale_factor=0.1), snapshot_file=f(),
            filament_display_data=actin(), linker_display_data=xlink(),
            agents_with_endpoints=["Xlink"], center=False),
        # not in the Python tests: the larger example file, end points on a
        # default-named motor and a user-named linker, a display type that
        # gets changed to FIBER, and draw_fiber_points (which has no effect)
        "snapshot": MedyanData(
            snapshot_file=InputFileData(file_path=MEDYAN + "snapshot.traj"),
            linker_display_data={
                0: DisplayData(name="Xlink", display_type=DISPLAY_TYPE.SPHERE, radius=3.0),
                2: DisplayData(name="Hidden", display_type=DISPLAY_TYPE.NONE),
            },
            agents_with_endpoints=["motor1", "Xlink"], draw_fiber_points=True),
    }


for name, data in medyan_cases().items():
    conv = quiet(MedyanConverter, data)
    write_json("medyan_" + name, conv._data)
    write_binary("medyan_" + name, conv._data)

# ---- Cytosim: the configurations of test_cytosim_converter.py ----------------
from simulariumio.cytosim import CytosimConverter, CytosimData, CytosimObjectInfo  # noqa: E402

CYTOSIM_DIR = "simulariumio/tests/data/cytosim/"
ASTER = CYTOSIM_DIR + "aster_pull3D_couples_actin_solid_3_frames/"


def cytosim_cases():
    fibers = lambda: InputFileData(  # noqa: E731
        file_path=CYTOSIM_DIR + "3_fibers_3_frames/test.txt")
    box = lambda: np.array([0.5, 0.3, 0.4])  # noqa: E731
    aster = lambda name, **kwargs: CytosimObjectInfo(  # noqa: E731
        cytosim_file=InputFileData(file_path=ASTER + name), **kwargs)
    return {
        "default": CytosimData(object_info={"fibers": CytosimObjectInfo(cytosim_file=fibers())}),
        "meta_data": CytosimData(
            meta_data=MetaData(box_size=box(), scale_factor=1000),
            object_info={"fibers": CytosimObjectInfo(cytosim_file=fibers())}),
        "display_data": CytosimData(
            meta_data=MetaData(box_size=box()),
            object_info={"fibers": CytosimObjectInfo(
                cytosim_file=fibers(),
                display_data={0: DisplayData(name="fiber", radius=0.001,
                                             display_type=DISPLAY_TYPE.FIBER, color="#d71f5f")})}),
        "aster": CytosimData(
            meta_data=MetaData(scale_factor=10),
            object_info={
                "fibers": aster("fiber_points.txt"), "solids": aster("solids.txt"),
                "singles": aster("singles.txt"), "couples": aster("couples.txt"),
            }),
        # not in the Python tests: every option at a non-default value
        # (the solids are placed at their second point, columns 5-7)
        "aster_options": CytosimData(
            draw_fiber_points=True,
            object_info={
                "fibers": aster("fiber_points.txt", display_data={
                    1: DisplayData(name="microtubule", display_type=DISPLAY_TYPE.SPHERE),
                    2: DisplayData(name="actin", display_type=DISPLAY_TYPE.FIBER, radius=0.01,
                                   color="#d71f5f"),
                }),
                "solids": aster("solids.txt", position_indices=[5, 6, 7]),
                "singles": aster("singles.txt", display_data={
                    1: DisplayData(name="dynein", display_type=DISPLAY_TYPE.SPHERE, radius=0.02,
                                   color="#0080ff"),
                }),
                "couples": aster("couples.txt"),
            }),
        # not in the Python tests: fibers of up to 183 points, cut out of
        # upstream's aster_pull3D_couples_actin_solid/fiber_points.txt
        # (numpy sums long arrays in a different order than a plain loop)
        "long_fibers": CytosimData(object_info={"fibers": CytosimObjectInfo(
            cytosim_file=InputFileData(file_path=os.path.join(OUT, "cytosim/long_fibers.txt")))}),
    }


for name, data in cytosim_cases().items():
    conv = quiet(CytosimConverter, data)
    write_json("cytosim_" + name, conv._data)
    write_binary("cytosim_" + name, conv._data)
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
# ---- MCell: the configurations of test_mcell_converter.py --------------------
# Needs scipy. The inputs are the crate's own copies in <OUT>/mcell: the three
# cellbin files of the upstream test, and the upstream data model without its
# 135 kB of mesh geometry (which the converter never reads).
import scipy.linalg  # noqa: E402
from scipy.spatial.transform import Rotation  # noqa: E402
from simulariumio.mcell import McellConverter, McellData  # noqa: E402
from simulariumio.mcell import mcell_converter as mcell_module  # noqa: E402

MCELL_UPSTREAM = "simulariumio/tests/data/mcell/organelle_model_viz_output/"
MCELL = os.path.join(OUT, "mcell")
os.makedirs(MCELL, exist_ok=True)
with open(MCELL_UPSTREAM + "Scene.data_model.00.json") as f:
    data_model = json.load(f)
del data_model["mcell"]["geometrical_objects"]
with open(os.path.join(MCELL, "Scene.data_model.00.json"), "w") as f:
    json.dump(data_model, f, indent=1)


class SortedListdirOs:
    """`os` for the MCell converter, with a directory listing in sorted order.

    The converter reads the files in os.listdir order, which depends on the
    file system; the order decides which molecule gets which random angle.
    """

    def __getattr__(self, name):
        return getattr(os, name)

    @staticmethod
    def listdir(path):
        return sorted(os.listdir(path))


mcell_module.os = SortedListdirOs()


def mcell_cases():
    box = lambda: np.array([50.0, 50.0, 50.0])  # noqa: E731

    def data(**kwargs):
        return McellData(
            path_to_data_model_json=os.path.join(MCELL, "Scene.data_model.00.json"),
            path_to_binary_files=MCELL, **kwargs)

    def display():
        return {
            "a": DisplayData(name="Kinesin", radius=0.03, display_type=DISPLAY_TYPE.PDB,
                             url="https://files.rcsb.org/download/3KIN.pdb", color="#0080ff"),
            "t2": DisplayData(name="Transporter", display_type=DISPLAY_TYPE.SPHERE,
                              color="#ff1493"),
        }

    # (numpy seed, McellData): surface molecules get random rotations unless
    # surface_mol_rotation_angle is given, so the generator is seeded
    return {
        "default": (0, data()),
        "seed_7": (7, data()),
        "meta_data": (0, data(meta_data=MetaData(box_size=box(), scale_factor=10))),
        "display_data": (0, data(meta_data=MetaData(box_size=box()), display_data=display(),
                                 surface_mol_rotation_angle=0.0)),
        "angle_1": (0, data(surface_mol_rotation_angle=1.0)),
    }


for name, (seed, data) in mcell_cases().items():
    np.random.seed(seed)
    conv = quiet(McellConverter, data)
    write_json("mcell_" + name, conv._data)
    write_binary("mcell_" + name, conv._data)

# What scipy returns for the rotation maths that the Rust port writes out by
# hand (src/mcell/rotation.rs), for random inputs and for special cases.
rng = np.random.RandomState(1)
quats = [q for q in rng.normal(size=(40, 4))] + [
    np.array(q, dtype=float) for q in [
        [0, 0, 0, 1], [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 1, 1], [1, 0, 0, 1],
        [0, 1, 0, 1], [0, -1, 0, 1], [1, 1, 1, 1], [0.5, -0.5, 0.5, 0.5], [0.25, 0.5, 0.25, 0.5],
        [0, 0, 0, -2], [1e-9, 1, 0, 1], [0.1464466, 0.3535534, 0.3535534, 0.8535534],
    ]
]
normals = [n for n in rng.normal(size=(30, 3))] + [
    np.array(n, dtype=float) for n in [
        [0, 0, 1], [0, 0, -2], [1, 0, 0], [0, 1, 0], [-1, 0, 0], [0, -1, 0], [1, 1, 0],
        [-0.33890196681022644, -0.9326984882354736, -0.12447674572467804],
    ]
]
import warnings  # noqa: E402
warnings.simplefilter("ignore")  # scipy's gimbal lock warnings
rotation_cases = {"quats": [], "matrices": [], "normals": [], "rotate": []}
for q in quats:
    r = Rotation.from_quat(q)
    rotation_cases["quats"].append({
        "quat": q.tolist(), "normalized": r.as_quat().tolist(),
        "xyz": r.as_euler("xyz").tolist(), "XYZ": r.as_euler("XYZ").tolist(),
        "ZYX": r.as_euler("ZYX").tolist(),
    })
    m = r.as_matrix()
    rotation_cases["matrices"].append(
        {"matrix": m.tolist(), "quat": Rotation.from_matrix(m).as_quat().tolist()})
for q in rng.normal(size=(10, 4)):
    # Matrices written with 7 decimals, as in cellPACK result files, are not
    # exactly rotations any more: scipy first replaces them with the nearest
    # rotation matrix.
    m = np.round(Rotation.from_quat(q).as_matrix(), 7)
    rotation_cases["matrices"].append(
        {"matrix": m.tolist(), "quat": Rotation.from_matrix(m).as_quat().tolist()})
for n in normals:
    # as in the converter: float32 normals (numpy then does part of the maths
    # in single precision) and float64 angles
    n = n.astype(np.float32)
    rotation_cases["normals"].append({
        "normal": n.tolist(),
        "angle_0": McellConverter._get_euler_angles(n, np.float64(0.0)).tolist(),
        "angle_2_5": McellConverter._get_euler_angles(n, np.float64(2.5)).tolist(),
        "angle_300": McellConverter._get_euler_angles(n, np.float64(300.0)).tolist(),
    })
rotation_cases["float32"] = {
    "dot": float(np.dot(normals[0].astype(np.float32), normals[0].astype(np.float32))),
    "normalized": McellConverter._normalize(normals[0].astype(np.float32)).tolist(),
}
for v, axis, angle in zip(rng.normal(size=(10, 3)), rng.normal(size=(10, 3)),
                          [0.0, 0.7, -1.3, 3.0, 6.5, 40.0, 123.456, 359.0, 1e-9, -200.0]):
    rotation_cases["rotate"].append({
        "v": v.tolist(), "axis": axis.tolist(), "angle": angle,
        "result": McellConverter._rotate(v, axis, angle).tolist(),
    })
with open(os.path.join(GOLDEN, "mcell_rotation_scipy.json"), "w") as f:
    json.dump(rotation_cases, f)

# ---- cellPACK: the configurations of test_cellpack_converter.py ---------------
# Needs scipy and the `cellpack` package, version 1.0.3 (upstream's pin). Only
# its recipe loader is used, which needs none of cellpack's own dependencies:
#     pip install --no-deps --target <dir> cellpack==1.0.3
# and pass <dir> in the environment variable CELLPACK_PKG (or install it
# normally). Without it this section is skipped.
#
# The inputs are the crate's copies in <OUT>/cellpack: the upstream test files,
# the three ingredient files their recipes "include" (cellpack would download
# them from cellPACK_data/cellPACK_database_1.1.0/recipes on GitHub; here they
# are put in its download cache instead), and a made-up `synthetic_*` set that
# covers what the upstream files do not: compartments, rotation matrices,
# right-handed ingredients, every kind of geometry.
import shutil  # noqa: E402
import tempfile  # noqa: E402
import warnings  # noqa: E402

CELLPACK = os.path.join(OUT, "cellpack")


def import_cellpack():
    """Import cellpack with a throw-away home directory: on import it creates
    its settings and cache folders under the user's home."""
    if os.environ.get("CELLPACK_PKG"):
        sys.path.insert(0, os.environ["CELLPACK_PKG"])
    real_home = os.environ.get("HOME")
    os.environ["HOME"] = tempfile.mkdtemp(prefix="cellpack_home_")
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            import cellpack.autopack as autopack
    except ImportError:
        return None
    finally:
        if real_home is not None:
            os.environ["HOME"] = real_home
    return autopack


autopack = import_cellpack()
if autopack is None:
    print("cellpack is not installed: no cellPACK golden files written")
else:
    from simulariumio.cellpack import CellpackConverter, CellpackData, HAND_TYPE

    warnings.simplefilter("ignore")  # scipy's gimbal lock warnings
    cache = autopack.cache_dir["recipes"]
    os.makedirs(cache, exist_ok=True)
    for include in ["Bacteria_Rad25_1_4.json", "IngredientC_1_2.json", "snake.json",
                    "synthetic_filament.json"]:
        shutil.copy(os.path.join(CELLPACK, include), cache)
    AICS_URL = "https://aics-simularium-data.s3.us-east-2.amazonaws.com/meshes/obj/"

    def cellpack_data(name, **kwargs):
        return CellpackData(
            results_file=InputFileData(file_path=os.path.join(CELLPACK, name + "_results.json")),
            recipe_file_path=os.path.join(CELLPACK, name + "_recipe.json"), **kwargs)

    def cellpack_cases():
        def ns_nm():
            # new objects for every case: the converter changes the units IN PLACE
            return dict(time_units=UnitData("ns"), spatial_units=UnitData("nm"))

        return {
            # the three configurations of the upstream test
            "default": cellpack_data("mock", geometry_type=DISPLAY_TYPE.SPHERE,
                                     geometry_url=AICS_URL, **ns_nm()),
            "display_data": cellpack_data(
                "mock", geometry_type=DISPLAY_TYPE.SPHERE, geometry_url=AICS_URL, **ns_nm(),
                display_data={"Sphere_radius_100": DisplayData(
                    name="New_name", display_type=DISPLAY_TYPE.PDB, url="pdbid",
                    color="#ff4741")},
                meta_data=MetaData(scale_factor=100)),
            "two_ingredients": cellpack_data(
                "two_ingredients", geometry_type=DISPLAY_TYPE.OBJ, handedness=HAND_TYPE.LEFT,
                geometry_url=AICS_URL, **ns_nm()),
            # the upstream example with a fiber, which no upstream test converts
            "example_2d_sphere": cellpack_data("example_2D", geometry_type=DISPLAY_TYPE.SPHERE),
            "example_2d_obj": cellpack_data("example_2D", geometry_type=DISPLAY_TYPE.OBJ),
            # the made-up recipe with compartments, in every geometry type
            "synthetic_pdb": cellpack_data("synthetic"),
            "synthetic_obj": cellpack_data("synthetic", geometry_type=DISPLAY_TYPE.OBJ,
                                           geometry_url="https://example.com/obj/"),
            "synthetic_obj_no_url": cellpack_data(
                "synthetic", geometry_type=DISPLAY_TYPE.OBJ, handedness=HAND_TYPE.LEFT),
            "synthetic_sphere": cellpack_data(
                "synthetic", geometry_type=DISPLAY_TYPE.SPHERE,
                meta_data=MetaData(box_size=np.array([300.0, 200.0, 100.0]), scale_factor=2.5),
                display_data={"CHANNEL": DisplayData(
                    name="Channel protein", display_type=DISPLAY_TYPE.OBJ, url="channel.obj",
                    radius=4.0)},
                plots=[{"layout": {"title": "a plot"}, "data": []}]),
        }

    for name, data in cellpack_cases().items():
        conv = quiet(CellpackConverter, data)
        write_json("cellpack_" + name, conv._data)
        write_binary("cellpack_" + name, conv._data)

    # the rotations of upstream's test_get_rotation, plus a rounded matrix
    rotation_inputs = {
        "quat": [0.1464466, 0.3535534, 0.3535534, 0.8535534],
        "matrix": [[0.5, -0.5, 0.7071068, 0], [0.7071068, 0.7071068, 0.0, 0],
                   [-0.5, 0.5, 0.7071068, 0], [0, 0, 0, 1]],
        "exact_matrix": [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
    }
    with open(os.path.join(GOLDEN, "cellpack_rotation_scipy.json"), "w") as f:
        json.dump({
            key: {
                "input": value,
                "left": [float(v) for v in CellpackConverter._get_euler(value, HAND_TYPE.LEFT)],
                "right": [float(v) for v in CellpackConverter._get_euler(value, HAND_TYPE.RIGHT)],
            } for key, value in rotation_inputs.items()
        }, f)

print("wrote", len(os.listdir(GOLDEN)), "golden files and", len(os.listdir(INPUTS)), "inputs")
