//! Registration of targets.

use ollvm::{Machine, MachineOpts, Target};

#[test]
fn registers_single_targets() {
    let built: Vec<_> = Target::built().collect();
    assert!(!built.is_empty());
    assert!(Target::init("Nonsense").is_err());

    // Nothing else in this process registers targets.
    if built.contains(&"SPIRV") {
        assert!(Machine::new("spirv64-unknown-unknown", &MachineOpts::default()).is_err());
        Target::init("SPIRV").unwrap();
        Target::init("SPIRV").unwrap();
        Machine::new("spirv64-unknown-unknown", &MachineOpts::default()).unwrap();
        assert!(Target::all().all(|t| t.name().starts_with("spirv")));
    }

    Target::init_native().unwrap();
    Machine::host().unwrap();
}
