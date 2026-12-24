//! Hashes.

use llvr_core::blake3;

#[test]
fn hashes() {
    let hex = |h: [u8; 32]| h.map(|b| format!("{b:02x}")).concat();
    // From the test vectors of BLAKE3.
    let empty = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";
    assert_eq!(hex(blake3::hash("")), empty);

    let mut h = blake3::Blake3::new();
    h.update("ab");
    let copy = h.clone();
    h.update("c");
    assert_eq!(h.finish(), blake3::hash("abc"));
    assert_eq!(copy.finish(), blake3::hash("ab"));
    let mut tail = [0; 8];
    h.fill(24, &mut tail);
    assert_eq!(tail, h.finish()[24..]);
    h.reset();
    assert_eq!(hex(h.finish()), empty);

    assert_ne!(blake3::Blake3::keyed(&[1; 32]).finish(), blake3::hash(""));
    assert_ne!(blake3::Blake3::derive("ctx").finish(), blake3::hash(""));
    assert!(!blake3::version().is_empty());
}
