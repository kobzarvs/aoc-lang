use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    Program::new(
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
    ),
    Program::new(
        "indented_match_expressions",
        r#"common:
    fn press(display, button):
        return match button:
            parse("[{int}]", val) => val if display == 0 else int(str(display) + str(val))
            parse("[*{int}]", val) => display * val
            parse("[/{int}]", val) => display / val
            parse("[{int}->{int}]", (a, b)) => int(str(display).replace(str(a), str(b)))
            parse("[oct]") => from_digits(digits(display, 8))
            parse("[bksp]") => display / 10

    fn classify(a, b):
        return match a, b:
            (0, 0) => "origin"
            case (x, y) if x == y: "diag"
            case (x, y) =>
                match x < y:
                    true => "above"
                    false => "below"

    fn maybe_val(s):
        return match s:
            parse("v={int}", n) => n
            _ => null

part1:
    d = 0
    for btn in ["[1]", "[2]", "[*3]", "[3->7]", "[/2]", "[oct]", "[bksp]"]:
        d = press(d, btn)
    print(d)

    label = match d:
        4 => "four"
        _ => "other"
    if label == "four":
        print("ok")
    (u, v) = (2, 5)
    print(classify(0, 0), classify(3, 3), classify(u, v), classify(v, u))

    to_dir = match:
        "N" => NORTH
        "E" => EAST
        _ => (0, 0)
    e_dir = "E" |> match:
        "E" => EAST
        _ => (0, 0)
    print(to_dir("N"), e_dir)
    mapped = ["N", "E", "X"]
        |>> match:
            "N" => 1
            "E" => 2
            _ => 0
    print(mapped)

    acc = 10
    acc += match u:
        2 => 5
        _ => 1
    opt = maybe_val("none") ?? match u:
        2 => 99
        _ => 0
    print(acc, opt, maybe_val("v=7"))
"#,
        "4\nok\norigin diag above below\n(0, -1) (1, 0)\n[1, 2, 0]\n15 99 7\n",
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "indented_match_inside_parens",
        source: "part1:\n    ys = [1, 2].map(match:\n        1 => 10\n        _ => 20\n    )\n",
        messages: &["{ ... }"],
    },
    Broken {
        name: "indented_match_colon_without_case",
        source: "part1:\n    x = match 1:\n        1: 10\n",
        messages: &["=>"],
    },
    Broken {
        name: "indented_match_missing_block",
        source: "part1:\n    x = match 1:\n    print(x)\n",
        messages: &["блок с отступом"],
    },
];
