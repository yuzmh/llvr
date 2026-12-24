//! Registration of targets.

use llvr_target::{MachineOpts, Target, TargetMachine};

#[test]
fn registers_single_targets() {
    let built: Vec<_> = Target::built().collect();
    assert!(!built.is_empty());
    assert!(Target::init("Nonsense").is_err());

    // Nothing else in this process registers targets.
    if built.contains(&"SPIRV") {
        assert!(TargetMachine::new("spirv64-unknown-unknown", &MachineOpts::default()).is_err());
        Target::init("SPIRV").unwrap();
        Target::init("SPIRV").unwrap();
        TargetMachine::new("spirv64-unknown-unknown", &MachineOpts::default()).unwrap();
        assert!(Target::all().all(|t| t.name().starts_with("spirv")));
    }

    Target::init_native().unwrap();
    TargetMachine::host().unwrap();
}
