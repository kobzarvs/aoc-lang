use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[Program::new(
    "revision_match_and_text_boundaries",
    r#"part1:
    __match_arg = 42
    f = match { _ => __match_arg }
    print(f(5))
    print([1, 2].map(match { x => __match_arg + x }))
    match {"a": 7}:
        case values => print(values["a"])
    match {1, 2}:
        case values => print(len(values))
    print(match {"a": 7} { d => d["a"] }, match {1, 3} { s => len(s) })
    print("PortalId".parse("{ident}Id"), "AB".parse("{ident}{char}"))
    print("42".matches("{uint}{uint}"), "addr-end-end".parse("{rest}-end"))
    print(match "PortalId" { parse("{ident}Id", v) => v, _ => "no" })
    print("ab=1 cd=2".scan("{word}={int}"), "каменькрай".parse("{word}край"))
"#,
    "42\n[43, 44]\n7\n2\n7 2\nPortal (\"A\", 'B')\ntrue addr-end\nPortal\n[(\"ab\", 1), (\"cd\", 2)] камень\n",
)];

pub const BROKEN: &[Broken] = &[];
