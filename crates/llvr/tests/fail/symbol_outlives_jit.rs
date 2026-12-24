//! The code of a function is freed with its JIT.

use llvr::LLJIT;

fn main() {
    let f = {
        let jit = LLJIT::new().unwrap();
        jit.get::<extern "C" fn()>("f").unwrap()
    };
    f();
}
