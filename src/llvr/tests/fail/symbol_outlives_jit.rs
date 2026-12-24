//! The code of a function is freed with its JIT.

use llvr::LLJIT;

fn main() {
    let f = {
        let jit = LLJIT::new().unwrap();
        // SAFETY: never runs.
        unsafe { jit.get::<extern "C" fn()>("f") }.unwrap()
    };
    f();
}
