//! Reading of remarks.

use llvr_remark::{Kind, Parser, version};

#[test]
fn has_a_version() {
    assert_eq!(version(), 1);
}

#[test]
fn remarks() {
    let yaml = "--- !Missed
Pass: inline
Name: NoDefinition
DebugLoc: { File: a.c, Line: 3, Column: 5 }
Function: f
Hotness: 7
Args:
  - Callee: g
  - String: ' will not be inlined'
...
--- !Passed
Pass: licm
Name: Hoisted
Function: h
...
";
    let parser = Parser::yaml(yaml.as_bytes());
    let all: Vec<_> = parser.remarks().map(Result::unwrap).collect();

    assert_eq!(all.len(), 2);
    let first = &all[0];
    assert_eq!((first.kind(), first.pass()), (Kind::Missed, "inline"));
    assert_eq!((first.func(), first.hotness()), ("f", 7));
    let loc = first.loc().unwrap();
    assert_eq!((loc.file, loc.line, loc.col), ("a.c", 3, 5));
    let args: Vec<_> = first.args().map(|a| (a.key, a.value)).collect();
    assert_eq!(args, [("Callee", "g"), ("String", " will not be inlined")]);
    assert_eq!(first.arg_count(), 2);
    assert!(all[1].loc().is_none() && all[1].args().next().is_none());

    let bad = Parser::yaml(b"--- !Missed\nPass: x\n...\n");
    assert!(bad.remarks().next().unwrap().is_err());
    assert!(bad.remarks().next().is_none());
    let bad = Parser::bitstream(b"nonsense");
    assert!(bad.remarks().next().unwrap().is_err());
}
