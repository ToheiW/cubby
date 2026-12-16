#!/usr/bin/env python3
"""Reproducible OpenCV Zoo ONNX -> CoreML FP16 converter for Cubby (ADR-0019).

Converts:
  - face_detection_yunet_2023mar.onnx  -> YuNet.mlpackage  (FP16, MLComputeUnits.all)
  - face_recognition_sface_2021dec.onnx -> SFace.mlpackage (FP16, MLComputeUnits.all)

Verifies >= 0.999 cosine similarity parity between CoreML FP16 and ONNX FP32
reference embeddings, and embeds the versioned `model_id` metadata used by
Cubby's device-local `FaceCache`.

Example usage:
  python3.11 scripts/convert-face-coreml-models.py \
      --onnx-dir /tmp/cubby-coreml-work \
      --output-dir ios/Sources/CubbyFaceCoreML/Resources/Models
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
import urllib.request
from pathlib import Path
from typing import Iterable

import coremltools as ct
import numpy as np
import onnx
import onnxruntime as ort
import torch
from onnx2torch import convert as onnx_to_torch
from PIL import Image

MODEL_ID = "yunet2023mar-sface2021dec-coreml-v2"
PARITY_MIN_COSINE = 0.999
YUNET_INPUT_SIZE = 640
SFACE_INPUT_SIZE = 112

YUNET_SPEC = {
    "filename": "face_detection_yunet_2023mar.onnx",
    "url": "https://github.com/opencv/opencv_zoo/raw/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx",
    "sha256": "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
    "output_names": [
        "cls_8", "cls_16", "cls_32",
        "obj_8", "obj_16", "obj_32",
        "bbox_8", "bbox_16", "bbox_32",
        "kps_8", "kps_16", "kps_32",
    ],
}

SFACE_SPEC = {
    "filename": "face_recognition_sface_2021dec.onnx",
    "url": "https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx",
    "sha256": "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79",
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_onnx_weight(onnx_dir: Path, spec: dict) -> Path:
    onnx_dir.mkdir(parents=True, exist_ok=True)
    path = onnx_dir / spec["filename"]
    if not path.is_file():
        print(f"Downloading {spec['filename']} from OpenCV Zoo...")
        urllib.request.urlretrieve(spec["url"], path)
    actual = sha256_file(path)
    expected = spec["sha256"]
    if actual != expected:
        raise RuntimeError(
            f"SHA-256 mismatch for {path}:\n  expected: {expected}\n  actual:   {actual}"
        )
    print(f"Verified {spec['filename']} (sha256={actual[:16]}...)")
    return path


def sanitize_onnx_for_torch(onnx_path: Path) -> onnx.ModelProto:
    """Removes initializer duplicates from graph.input and strips no-op Dropout nodes."""
    model = onnx.load(str(onnx_path))
    init_names = {init.name for init in model.graph.initializer}
    clean_inputs = [inp for inp in model.graph.input if inp.name not in init_names]
    del model.graph.input[:]
    model.graph.input.extend(clean_inputs)

    # Strip inference no-op Dropout nodes cleanly by rewiring consumers to the Dropout input.
    dropout_remap: dict[str, str] = {}
    kept_nodes = []
    for node in model.graph.node:
        if node.op_type == "Dropout" and len(node.input) >= 1 and len(node.output) >= 1:
            src = dropout_remap.get(node.input[0], node.input[0])
            dropout_remap[node.output[0]] = src
            continue
        for i, inp in enumerate(node.input):
            if inp in dropout_remap:
                node.input[i] = dropout_remap[inp]
        kept_nodes.append(node)

    if dropout_remap:
        del model.graph.node[:]
        model.graph.node.extend(kept_nodes)
        for out in model.graph.output:
            if out.name in dropout_remap:
                out.name = dropout_remap[out.name]

    onnx.checker.check_model(model)
    return model


def cosine_similarity(a: np.ndarray, b: np.ndarray) -> float:
    a = a.astype(np.float64).reshape(-1)
    b = b.astype(np.float64).reshape(-1)
    denom = float(np.linalg.norm(a) * np.linalg.norm(b))
    if denom <= 0.0:
        return 0.0
    return float(np.clip(np.dot(a, b) / denom, -1.0, 1.0))


def convert_yunet(onnx_path: Path, output_dir: Path) -> Path:
    print("Converting YuNet ONNX -> CoreML FP16 mlprogram...")
    clean_model = sanitize_onnx_for_torch(onnx_path)
    torch_model = onnx_to_torch(clean_model).eval()

    example_input = torch.zeros((1, 3, YUNET_INPUT_SIZE, YUNET_INPUT_SIZE), dtype=torch.float32)
    with torch.no_grad():
        traced = torch.jit.trace(torch_model, example_input)

    mlmodel = ct.convert(
        traced,
        convert_to="mlprogram",
        inputs=[
            ct.TensorType(
                name="input",
                shape=(1, 3, YUNET_INPUT_SIZE, YUNET_INPUT_SIZE),
                dtype=np.float32,
            )
        ],
        outputs=[ct.TensorType(name=name, dtype=np.float32) for name in YUNET_SPEC["output_names"]],
        compute_precision=ct.precision.FLOAT16,
        compute_units=ct.ComputeUnit.ALL,
        minimum_deployment_target=ct.target.iOS17,
    )
    mlmodel.author = "OpenCV Zoo (YuNet 2023mar) converted for Cubby"
    mlmodel.short_description = "YuNet face detector (BGR float32 [0,255], 640x640, FP16)."
    mlmodel.version = MODEL_ID
    mlmodel.user_defined_metadata["cubby.model_id"] = MODEL_ID
    mlmodel.user_defined_metadata["cubby.source_sha256"] = YUNET_SPEC["sha256"]
    mlmodel.user_defined_metadata["cubby.input_color_order"] = "BGR"
    mlmodel.user_defined_metadata["cubby.input_range"] = "0..255"

    out_path = output_dir / "YuNet.mlpackage"
    if out_path.exists():
        shutil.rmtree(out_path)
    mlmodel.save(str(out_path))
    print(f"Saved {out_path}")
    return out_path


def convert_sface(onnx_path: Path, output_dir: Path) -> Path:
    print("Converting SFace ONNX -> CoreML FP16 mlprogram...")
    clean_model = sanitize_onnx_for_torch(onnx_path)
    torch_model = onnx_to_torch(clean_model).eval()

    example_input = torch.zeros((1, 3, SFACE_INPUT_SIZE, SFACE_INPUT_SIZE), dtype=torch.float32)
    with torch.no_grad():
        traced = torch.jit.trace(torch_model, example_input)

    mlmodel = ct.convert(
        traced,
        convert_to="mlprogram",
        inputs=[
            ct.TensorType(
                name="data",
                shape=(1, 3, SFACE_INPUT_SIZE, SFACE_INPUT_SIZE),
                dtype=np.float32,
            )
        ],
        outputs=[ct.TensorType(name="embedding", dtype=np.float32)],
        compute_precision=ct.precision.FLOAT16,
        compute_units=ct.ComputeUnit.ALL,
        minimum_deployment_target=ct.target.iOS17,
    )
    mlmodel.author = "OpenCV Zoo (SFace 2021dec) converted for Cubby"
    mlmodel.short_description = "SFace 128-d face recognizer (RGB float32 [0,255], 112x112, FP16)."
    mlmodel.version = MODEL_ID
    mlmodel.user_defined_metadata["cubby.model_id"] = MODEL_ID
    mlmodel.user_defined_metadata["cubby.source_sha256"] = SFACE_SPEC["sha256"]
    mlmodel.user_defined_metadata["cubby.input_color_order"] = "RGB"
    mlmodel.user_defined_metadata["cubby.input_range"] = "0..255"

    out_path = output_dir / "SFace.mlpackage"
    if out_path.exists():
        shutil.rmtree(out_path)
    mlmodel.save(str(out_path))
    print(f"Saved {out_path}")
    return out_path


def load_image_tensor(path: Path, size: int, bgr: bool) -> np.ndarray:
    img = Image.open(path).convert("RGB").resize((size, size), Image.Resampling.BILINEAR)
    arr = np.asarray(img, dtype=np.float32)
    if bgr:
        arr = arr[:, :, ::-1]
    return np.transpose(arr, (2, 0, 1))[None, :, :, :].copy()


def verify_yunet_parity(onnx_path: Path, mlpackage_path: Path, image_paths: Iterable[Path]) -> dict:
    ort_sess = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
    cm_model = ct.models.MLModel(str(mlpackage_path), compute_units=ct.ComputeUnit.ALL)

    rng = np.random.default_rng(20260301)
    samples: list[tuple[str, np.ndarray]] = [
        ("synthetic_uniform_0", rng.uniform(0.0, 255.0, (1, 3, YUNET_INPUT_SIZE, YUNET_INPUT_SIZE)).astype(np.float32)),
        ("synthetic_gradient_1", np.linspace(0.0, 255.0, 3 * YUNET_INPUT_SIZE * YUNET_INPUT_SIZE, dtype=np.float32).reshape(1, 3, YUNET_INPUT_SIZE, YUNET_INPUT_SIZE)),
    ]
    for p in image_paths:
        samples.append((p.name, load_image_tensor(p, YUNET_INPUT_SIZE, bgr=True)))

    max_score_diff = 0.0
    min_bbox_cosine = 1.0
    min_kps_cosine = 1.0
    for label, x in samples:
        ort_outs = ort_sess.run(YUNET_SPEC["output_names"], {"input": x})
        cm_outs = cm_model.predict({"input": x})
        for name, ref in zip(YUNET_SPEC["output_names"], ort_outs):
            got = np.asarray(cm_outs[name], dtype=np.float32)
            assert got.shape == ref.shape, f"YuNet output {name} shape mismatch: {got.shape} vs {ref.shape}"
            if name.startswith("cls_") or name.startswith("obj_"):
                diff = float(np.max(np.abs(got - ref)))
                max_score_diff = max(max_score_diff, diff)
            elif name.startswith("bbox_"):
                cos = cosine_similarity(got, ref)
                min_bbox_cosine = min(min_bbox_cosine, cos)
            elif name.startswith("kps_"):
                cos = cosine_similarity(got, ref)
                min_kps_cosine = min(min_kps_cosine, cos)
        print(
            f"  YuNet parity [{label}]: max_score_diff={max_score_diff:.6f}, "
            f"min_bbox_cosine={min_bbox_cosine:.6f}, min_kps_cosine={min_kps_cosine:.6f}"
        )

    if max_score_diff > 0.02 or min_bbox_cosine < 0.999 or min_kps_cosine < 0.999:
        raise RuntimeError(
            f"YuNet parity check failed: max_score_diff={max_score_diff}, "
            f"min_bbox_cosine={min_bbox_cosine}, min_kps_cosine={min_kps_cosine}"
        )
    return {
        "max_score_diff": max_score_diff,
        "min_bbox_cosine": min_bbox_cosine,
        "min_kps_cosine": min_kps_cosine,
    }


def verify_sface_parity(onnx_path: Path, mlpackage_path: Path, image_paths: Iterable[Path]) -> dict:
    ort_sess = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
    cm_model = ct.models.MLModel(str(mlpackage_path), compute_units=ct.ComputeUnit.ALL)

    rng = np.random.default_rng(20260302)
    samples: list[tuple[str, np.ndarray]] = [
        (f"synthetic_face_{i}", rng.uniform(0.0, 255.0, (1, 3, SFACE_INPUT_SIZE, SFACE_INPUT_SIZE)).astype(np.float32))
        for i in range(6)
    ]
    for p in image_paths:
        samples.append((p.name, load_image_tensor(p, SFACE_INPUT_SIZE, bgr=False)))

    min_cosine = 1.0
    per_sample: dict[str, float] = {}
    for label, x in samples:
        ort_emb = ort_sess.run(["fc1"], {"data": x})[0]
        cm_emb = np.asarray(cm_model.predict({"data": x})["embedding"], dtype=np.float32)
        assert cm_emb.shape == (1, 128), f"Unexpected SFace output shape: {cm_emb.shape}"
        cos = cosine_similarity(ort_emb, cm_emb)
        per_sample[label] = cos
        min_cosine = min(min_cosine, cos)
        print(f"  SFace parity [{label}]: cosine={cos:.6f}")

    if min_cosine < PARITY_MIN_COSINE:
        raise RuntimeError(
            f"SFace CoreML FP16 vs ONNX FP32 cosine parity failed: min_cosine={min_cosine:.6f} < {PARITY_MIN_COSINE}"
        )
    return {"min_cosine": min_cosine, "samples": per_sample}


def dir_size_bytes(path: Path) -> int:
    return sum(p.stat().st_size for p in path.rglob("*") if p.is_file())


def main() -> int:
    parser = argparse.ArgumentParser(description="Convert YuNet + SFace ONNX models to FP16 CoreML packages.")
    parser.add_argument("--onnx-dir", type=Path, default=Path("/tmp/cubby-coreml-work"))
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path("ios/Sources/CubbyFaceCoreML/Resources/Models"),
    )
    parser.add_argument(
        "--verify-images",
        type=Path,
        nargs="*",
        default=[],
        help="Optional real face images to include in ONNX FP32 vs CoreML FP16 parity verification.",
    )
    args = parser.parse_args()

    args.output_dir.mkdir(parents=True, exist_ok=True)
    yunet_onnx = ensure_onnx_weight(args.onnx_dir, YUNET_SPEC)
    sface_onnx = ensure_onnx_weight(args.onnx_dir, SFACE_SPEC)

    yunet_ml = convert_yunet(yunet_onnx, args.output_dir)
    sface_ml = convert_sface(sface_onnx, args.output_dir)

    print("Running CoreML FP16 vs ONNX FP32 parity verification...")
    yunet_report = verify_yunet_parity(yunet_onnx, yunet_ml, args.verify_images)
    sface_report = verify_sface_parity(sface_onnx, sface_ml, args.verify_images)

    yunet_bytes = dir_size_bytes(yunet_ml)
    sface_bytes = dir_size_bytes(sface_ml)
    total_mb = (yunet_bytes + sface_bytes) / (1024 * 1024)
    print(
        f"Parity PASSED! YuNet={yunet_bytes/1024:.1f} KB, "
        f"SFace={sface_bytes/(1024*1024):.2f} MB, total={total_mb:.2f} MB, "
        f"SFace min cosine={sface_report['min_cosine']:.6f} (>= {PARITY_MIN_COSINE})"
    )

    manifest = {
        "modelId": MODEL_ID,
        "yunet": {
            "package": "YuNet.mlpackage",
            "sourceFilename": YUNET_SPEC["filename"],
            "sourceSha256": YUNET_SPEC["sha256"],
            "inputSize": YUNET_INPUT_SIZE,
            "sizeBytes": yunet_bytes,
            "parity": yunet_report,
        },
        "sface": {
            "package": "SFace.mlpackage",
            "sourceFilename": SFACE_SPEC["filename"],
            "sourceSha256": SFACE_SPEC["sha256"],
            "inputSize": SFACE_INPUT_SIZE,
            "sizeBytes": sface_bytes,
            "parityMinCosine": sface_report["min_cosine"],
        },
    }
    manifest_path = args.output_dir / "model_manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {manifest_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
