//! Copies of a handle remain after an instruction is erased.

use llvr::Instruction;

fn erase(inst: Instruction<'_>) {
    inst.erase();
}

fn main() {}
