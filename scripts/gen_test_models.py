#!/usr/bin/env python3
# /// script
# requires-python = ">=3.10"
# dependencies = ["onnx==1.23.*"]
# ///
"""Writes the tiny ONNX graphs the `tracking` crate tests with.

Upstream tracking models never enter this repo, its tests or CI, because their
licences don't allow it. These graphs have the same inputs and outputs as the
model types, and each output is a known function of the input pixels, so a test
can work out the expected values by hand.

Run from the repo root:  uv run scripts/gen_test_models.py
"""

import json
from pathlib import Path

import onnx
from onnx import TensorProto, helper

OUT_DIR = Path(__file__).resolve().parent.parent / "crates" / "tracking" / "tests" / "fixtures"

# The names and order the NEXT type declares in its `outputs` metadata.
NEXT_OUTPUTS = (
    "eyebrow_l,eyelid_l,squeeze_l,eyebrow_r,eyelid_r,squeeze_r,"
    "gaze_x,gaze_y,gaze_x_l,gaze_y_l,gaze_x_r,gaze_y_r"
)

# A short curve per expression, so a test can see it being applied.
NEXT_RANGE = {
    "mode": "calibrated",
    "label_range": [0.05, 0.95],
    "curves": {
        "eyebrow": [[0.1, 0.0], [0.9, 1.0]],
        "eyelid": [[0.2, 0.0], [0.8, 1.0]],
        "squeeze": [[0.05, 0.0], [0.95, 1.0]],
    },
}


def save(
    name: str,
    graph: onnx.GraphProto,
    metadata: dict[str, str] | None = None,
    extra_opsets: list[onnx.OperatorSetIdProto] | None = None,
) -> None:
    """Writes a graph with the same opset and IR version as the real model types."""
    model = helper.make_model(
        graph,
        opset_imports=[helper.make_opsetid("", 17), *(extra_opsets or [])],
        ir_version=8,
        producer_name="lunatrack-fixtures",
    )

    if metadata:
        helper.set_model_props(model, metadata)

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / f"{name}.onnx").write_bytes(model.SerializeToString())


def first_pixels(
    name: str,
    shape: list[int],
    outputs: int,
    metadata: dict[str, str] | None = None,
    start: int = 0,
) -> None:
    """Writes a graph whose output `i` is pixel `start + i` of the input, in row-major order."""
    nodes = [
        helper.make_node("Flatten", ["input"], ["flat"], axis=1),
        helper.make_node("Gather", ["flat", "indices"], ["output"], axis=1),
    ]
    indices = helper.make_tensor("indices", TensorProto.INT64, [outputs], list(range(start, start + outputs)))

    save(
        name,
        helper.make_graph(
            nodes,
            name,
            [helper.make_tensor_value_info("input", TensorProto.FLOAT, shape)],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, outputs])],
            [indices],
        ),
        metadata,
    )


def next_stereo() -> None:
    """Writes a NEXT-shaped graph whose outputs read chosen planes, to show their order.

    Each output is the first pixel of one plane. `squeeze_l` reads the right eye's first
    plane on purpose, so a test can see a missing right eye arrive as black. The curves
    work on raw pixel values, so a test can pick a value on them.
    """
    side = 64
    planes = [0, 1, 3, 3, 4, 5, 0, 1, 0, 1, 3, 4]
    outputs = len(planes)
    nodes = [
        helper.make_node("Flatten", ["input"], ["flat"], axis=1),
        helper.make_node("Gather", ["flat", "indices"], ["output"], axis=1),
    ]
    indices = helper.make_tensor(
        "indices", TensorProto.INT64, [outputs], [plane * side * side for plane in planes]
    )

    save(
        "next_stereo",
        helper.make_graph(
            nodes,
            "next_stereo",
            [helper.make_tensor_value_info("input", TensorProto.FLOAT, [1, 6, side, side])],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, outputs])],
            [indices],
        ),
        {
            "preprocess": "rgb-raw-0-255",
            "input_size": str(side),
            "outputs": NEXT_OUTPUTS,
            "expression_range": json.dumps(
                {"curves": {"eyebrow": [[100.0, 0.0], [200.0, 1.0]], "squeeze": [[0.0, 0.0], [255.0, 1.0]]}}
            ),
        },
    )


def face_nan() -> None:
    """Writes a face-shaped graph whose output `i` is pixel `i` over itself: 1, or NaN for 0."""
    outputs = 45
    nodes = [
        helper.make_node("Flatten", ["input"], ["flat"], axis=1),
        helper.make_node("Gather", ["flat", "indices"], ["picked"], axis=1),
        helper.make_node("Div", ["picked", "picked"], ["output"]),
    ]
    indices = helper.make_tensor("indices", TensorProto.INT64, [outputs], list(range(outputs)))

    save(
        "face_nan",
        helper.make_graph(
            nodes,
            "face_nan",
            [helper.make_tensor_value_info("input", TensorProto.FLOAT, [1, 1, 224, 224])],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, outputs])],
            [indices],
        ),
    )


def short_output(name: str, shape: list[int]) -> None:
    """Writes a graph that returns too few values on every run.

    It keeps the first N values, with N read from the first pixel, so no tool can work out
    the output size from the file. It passes the shape check and fails when it runs, as a
    model breaking at run time would. A pixel under 1.0 gives N = 0.
    """
    nodes = [
        helper.make_node("Flatten", ["input"], ["flat"], axis=1),
        helper.make_node("Gather", ["flat", "first_index"], ["first"], axis=1),
        helper.make_node("Cast", ["first"], ["first_int"], to=TensorProto.INT64),
        helper.make_node("Reshape", ["first_int", "one_value"], ["ends"]),
        helper.make_node("Slice", ["flat", "starts", "ends", "axes"], ["output"]),
    ]
    initializers = [
        helper.make_tensor("first_index", TensorProto.INT64, [1], [0]),
        helper.make_tensor("one_value", TensorProto.INT64, [1], [1]),
        helper.make_tensor("starts", TensorProto.INT64, [1], [0]),
        helper.make_tensor("axes", TensorProto.INT64, [1], [1]),
    ]

    save(
        name,
        helper.make_graph(
            nodes,
            name,
            [helper.make_tensor_value_info("input", TensorProto.FLOAT, shape)],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, "free"])],
            initializers,
        ),
    )


def external_tensor() -> onnx.TensorProto:
    """Makes a tensor stored in another file."""
    weight = helper.make_tensor("weight", TensorProto.FLOAT, [1], [0.0])
    weight.ClearField("float_data")
    weight.data_location = TensorProto.EXTERNAL
    weight.external_data.add(key="location", value="fixture_weights.bin")

    return weight


def external_weights() -> None:
    """Writes a graph with an external weight at the top level, which must be refused."""
    weight = external_tensor()

    save(
        "external_weights",
        helper.make_graph(
            [helper.make_node("Add", ["input", "weight"], ["output"])],
            "external_weights",
            [helper.make_tensor_value_info("input", TensorProto.FLOAT, [1, 1])],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, 1])],
            [weight],
        ),
    )


def external_in_subgraph() -> None:
    """Writes a graph hiding an external weight in a branch of an `If`, which must be refused."""
    branch = helper.make_graph(
        [helper.make_node("Identity", ["weight"], ["branch_output"])],
        "branch",
        [],
        [helper.make_tensor_value_info("branch_output", TensorProto.FLOAT, [1])],
        [external_tensor()],
    )

    save(
        "external_in_subgraph",
        helper.make_graph(
            [helper.make_node("If", ["input"], ["output"], then_branch=branch, else_branch=branch)],
            "external_in_subgraph",
            [helper.make_tensor_value_info("input", TensorProto.BOOL, [1])],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1])],
        ),
    )


def custom_operator() -> None:
    """Writes a graph using an operator nobody registered, which must be refused."""
    save(
        "custom_operator",
        helper.make_graph(
            [helper.make_node("NotARealOperator", ["input"], ["output"], domain="lunatrack.fixture")],
            "custom_operator",
            [helper.make_tensor_value_info("input", TensorProto.FLOAT, [1, 1])],
            [helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, 1])],
        ),
        extra_opsets=[helper.make_opsetid("lunatrack.fixture", 1)],
    )


def main() -> None:
    first_pixels("face", [1, 1, 224, 224], 45)
    first_pixels("face_240", [1, 1, 240, 240], 45)
    # Reads the second row, so a test can tell its cheeks from those of "face".
    first_pixels("face_second_row", [1, 1, 224, 224], 45, start=224)
    first_pixels("face_wrong_side", [1, 1, 256, 256], 45)
    first_pixels("leap", [1, 1, 112, 112], 14)
    first_pixels("leap_release", [1, 1, 112, 112], 14, {"name": "LunaTrack-LEAP", "version": "1.2.0"})
    first_pixels("leap_other_release", [1, 1, 112, 112], 14, {"name": "Another LEAP", "version": "1.2.0"})
    first_pixels(
        "next",
        [1, 6, 64, 64],
        12,
        {
            "preprocess": "rgb-raw-0-255",
            "input_size": "64",
            "outputs": NEXT_OUTPUTS,
            "expression_range": json.dumps(NEXT_RANGE),
        },
    )
    next_stereo()
    face_nan()
    short_output("leap_short_output", [1, 1, 112, 112])
    short_output("face_short_output", [1, 1, 224, 224])
    external_weights()
    external_in_subgraph()
    custom_operator()


if __name__ == "__main__":
    main()
