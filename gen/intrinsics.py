#!/usr/bin/env python3
"""Regenerates src/intrinsic/table.txt from the TableGen records of LLVM.

Usage: gen/intrinsics.py [LLVM prefix]

Each line of the table is `target name overloads`, sorted by name. The target is
`-` for generic intrinsics. The overloads are `-` if there is none, or one
comma-separated entry for each overloaded type, in the order LLVM expects:

    a i f p   any type, integer, float or pointer (also vectors of them)
    v s       only vectors, only scalars
    V         another type takes its element
    E T       another type doubles or halves its element width
    D Q       another type splits its elements in two or four
    B         another type replaces its elements by integers
    /N        another type has 1/N of its elements
"""

import json
import pathlib
import subprocess
import sys

KIND = "aifp"
SHAPE = ["", "v", "s"]
DEPENDENT = {
    "LLVMVectorElementType": "V",
    "LLVMExtendedType": "E",
    "LLVMTruncatedType": "T",
    "LLVMSubdivide2VectorType": "D",
    "LLVMSubdivide4VectorType": "Q",
    "LLVMVectorOfBitcastsToInt": "B",
    "LLVMOneNthElementsVectorType": "/",
    "LLVMMatchType": "",
    "LLVMScalarOrSameVectorWidth": "",
}


def overloads(records, intrinsic):
    slots, needs = [], []

    for ref in intrinsic["RetTypes"] + intrinsic["ParamTypes"]:
        ty = records[ref["def"]]
        classes = set(ty["!superclasses"])

        if "LLVMAnyType" in classes:
            packed = ty["Sig"][2]
            slots.append(KIND[packed & 15] + SHAPE[packed >> 4])
        elif "LLVMPartiallyDependentType" in classes:
            slots.append("a")
        elif "LLVMFullyDependentType" in classes:
            (rule,) = [DEPENDENT[c] for c in classes if c in DEPENDENT]
            count = str(ty["Sig"][2]) if rule == "/" else ""
            needs.append((ty["OverloadIndex"], rule + count))

    for slot, need in sorted(set(needs)):
        slots[slot] += need

    return ",".join(slots) or "-"


def main():
    prefix = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "/usr")
    include = prefix / "include"
    out = subprocess.run(
        [
            prefix / "bin/llvm-tblgen",
            "--dump-json",
            "-I",
            include,
            include / "llvm/IR/Intrinsics.td",
        ],
        check=True,
        capture_output=True,
    ).stdout

    records = json.loads(out)
    lines = []

    for key in records["!instanceof"]["Intrinsic"]:
        record = records[key]
        name = record["LLVMName"] or "llvm." + key.removeprefix("int_").replace("_", ".")
        target = record["TargetPrefix"] or "-"
        lines.append((name.encode(), f"{target} {name} {overloads(records, record)}\n"))

    path = pathlib.Path(__file__).parent.parent / "src/intrinsic/table.txt"
    path.write_text("".join(line for _, line in sorted(lines)))


if __name__ == "__main__":
    main()
