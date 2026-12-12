use aoclang_core::infer::{
    AOC_PRELUDE, CORE_PRELUDE_ALLOC, CORE_PRELUDE_ALWAYS, CORE_PRELUDE_FPU, STD_PRELUDE,
};
use aoclang_core::types::Type;
use aoclang_core::{CompileOptions, CompileProfile};

#[derive(Clone, Copy, Debug)]
pub struct BuiltinEntry {
    pub name: &'static str,
    pub signature: &'static str,
    pub doc: &'static str,
    pub is_const: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct MemberEntry {
    pub name: &'static str,
    pub signature: &'static str,
    pub doc: &'static str,
    pub is_field: bool,
}

pub fn active_builtins(opts: &CompileOptions) -> Vec<BuiltinEntry> {
    let mut names: Vec<&'static str> = Vec::new();
    names.extend_from_slice(CORE_PRELUDE_ALWAYS);
    if !opts.fpu_forbid {
        names.extend_from_slice(CORE_PRELUDE_FPU);
    }
    if opts.alloc {
        names.extend_from_slice(CORE_PRELUDE_ALLOC);
    }
    if opts.profile != CompileProfile::NoStd {
        names.extend_from_slice(STD_PRELUDE);
        if !opts.fpu_forbid {
            names.extend_from_slice(aoclang_core::math::NAMES);
        }
    }
    if opts.profile == CompileProfile::Aoc {
        names.extend_from_slice(AOC_PRELUDE);
    }
    names.into_iter().map(builtin_entry).collect()
}

pub fn lookup_builtin(name: &str, opts: &CompileOptions) -> Option<BuiltinEntry> {
    if opts.profile != CompileProfile::NoStd
        && !opts.fpu_forbid
        && let Some(f) = aoclang_core::math::lookup(name)
    {
        return Some(builtin_entry(f.name));
    }
    let found = CORE_PRELUDE_ALWAYS
        .iter()
        .find(|&&b| b == name)
        .or_else(|| {
            (!opts.fpu_forbid)
                .then(|| CORE_PRELUDE_FPU.iter().find(|&&b| b == name))
                .flatten()
        })
        .or_else(|| {
            opts.alloc
                .then(|| CORE_PRELUDE_ALLOC.iter().find(|&&b| b == name))
                .flatten()
        })
        .or_else(|| {
            (opts.profile != CompileProfile::NoStd)
                .then(|| STD_PRELUDE.iter().find(|&&b| b == name))
                .flatten()
        })
        .or_else(|| {
            (opts.profile == CompileProfile::Aoc)
                .then(|| AOC_PRELUDE.iter().find(|&&b| b == name))
                .flatten()
        })?;
    Some(builtin_entry(found))
}

pub fn builtin_types(opts: &CompileOptions) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![
        ("int", "64-bit signed integer (`i64`)"),
        ("i8", "8-bit signed integer"),
        ("i16", "16-bit signed integer"),
        ("i32", "32-bit signed integer"),
        ("i64", "64-bit signed integer"),
        ("i128", "128-bit signed integer"),
        ("isize", "Pointer-sized signed integer"),
        ("u8", "8-bit unsigned integer"),
        ("u16", "16-bit unsigned integer"),
        ("u32", "32-bit unsigned integer"),
        ("u64", "64-bit unsigned integer"),
        ("u128", "128-bit unsigned integer"),
        ("usize", "Pointer-sized unsigned integer"),
        ("bool", "Boolean type"),
        ("char", "Unicode scalar character"),
        ("Opt", "Optional value `Opt<T>` (alias for `T?`)"),
        ("Option", "Optional value `Option<T>` (alias for `T?`)"),
        ("Result", "Result type `Result<T, E>`"),
    ];
    if !opts.fpu_forbid {
        out.push(("float", "64-bit IEEE-754 float (`f64`)"));
        out.push(("f32", "32-bit IEEE-754 float"));
        out.push(("f64", "64-bit IEEE-754 float"));
    }
    if opts.alloc {
        out.push(("str", "Owned UTF-8 string (`Str`)"));
        out.push(("List", "Growable list `List<T>`"));
        out.push(("Set", "Ordered set `Set<T>`"));
        out.push(("Dict", "Key-value map `Dict<K, V>`"));
        out.push(("Bytes", "Owned byte buffer"));
    }
    if matches!(opts.profile, CompileProfile::Core | CompileProfile::NoStd) {
        out.push(("NonNull", "Non-null mutable pointer `NonNull<T>`"));
        out.push(("CStr", "Borrowed NUL-terminated C string"));
        if opts.alloc {
            out.push(("CString", "Owned NUL-terminated C string"));
        }
        out.extend_from_slice(&[
            ("c_char", "Platform C `char` (`i8` or `u8`)"),
            ("c_int", "Platform C `int` (`i32`)"),
            ("c_uint", "Platform C `unsigned int` (`u32`)"),
            ("c_long", "Platform C `long`"),
            ("c_ulong", "Platform C `unsigned long`"),
            ("c_size_t", "Platform C `size_t` (`usize`)"),
            ("c_void", "Opaque C `void` target for raw pointers"),
            (
                "CAllocated",
                "C-heap-allocated pointer wrapper `CAllocated<T>`",
            ),
        ]);
    }
    if opts.profile != CompileProfile::NoStd {
        if opts.profile == CompileProfile::Aoc {
            out.extend_from_slice(&[
                ("Grid", "2D character grid"),
                ("RectIndex", "2D prefix-sum point index"),
                ("Bits", "Hybrid SIMD bitmask / bitboard of arbitrary width"),
                ("AABox", "Axis-aligned 2D bounding box (`Rectangle`)"),
            ]);
        }
        out.push(("VisScene", "Visualization scene handle (`vis::VisScene`)"));
    }
    out
}

pub fn lookup_keyword_or_special(
    name: &str,
    opts: &CompileOptions,
) -> Option<(&'static str, &'static str)> {
    let is_core = matches!(opts.profile, CompileProfile::Core | CompileProfile::NoStd);
    let is_aoc = opts.profile == CompileProfile::Aoc;
    match name {
        "fn" => Some((
            "keyword fn",
            "Declares a function (`fn name(params): body`).",
        )),
        "const" => Some((
            "keyword const",
            "Compile-time constant declaration or `const:` section in AoC profile.",
        )),
        "if" => Some((
            "keyword if",
            "Conditional branch (`if cond:` or `if pat = opt_expr:`).",
        )),
        "elif" => Some(("keyword elif", "Else-if branch.")),
        "else" => Some((
            "keyword else",
            "Fallback branch in `if`/`while` or ternary expression `a if cond else b`.",
        )),
        "while" => Some((
            "keyword while",
            "Loop (`while cond:` or `while pat = opt_expr:`).",
        )),
        "for" => Some(("keyword for", "Iterator loop (`for x in iter:`).")),
        "in" => Some(("keyword in", "Membership test or loop iterator clause.")),
        "return" => Some(("keyword return", "Returns from the current function.")),
        "break" => Some(("keyword break", "Exits the enclosing loop.")),
        "continue" => Some((
            "keyword continue",
            "Advances to the next iteration of the enclosing loop.",
        )),
        "pass" => Some(("keyword pass", "No-op statement.")),
        "assert" => Some(("keyword assert", "Runtime assertion (`assert cond`).")),
        "match" => Some(("keyword match", "Pattern matching statement or expression.")),
        "case" => Some(("keyword case", "Pattern arm inside a `match` statement.")),
        "do" => Some((
            "keyword do",
            "Inline block expression (`do { stmts; expr }`).",
        )),
        "and" | "or" | "not" => Some(("logical operator", "Short-circuit boolean operator.")),
        "null" => Some(("null", "Absence value for `T?` optional types.")),
        "true" | "false" => Some(("bool literal", "Boolean literal.")),
        "it" => Some((
            "it",
            "Implicit pipeline topic variable inside `|>`, `|?>`, `|>>`, `|?>>`.",
        )),
        "Ok" => Some(("Ok(value)", "Success constructor for `Result<T, E>`.")),
        "Err" => Some(("Err(error)", "Error constructor for `Result<T, E>`.")),
        "VisScene" if opts.profile != CompileProfile::NoStd => Some((
            "type VisScene",
            "Opaque handle to an open visualization scene.",
        )),
        "common" if is_aoc => Some((
            "section common:",
            "Shared state and helper functions visible to `part1` and `part2`.",
        )),
        "part1" if is_aoc => Some(("section part1:", "First puzzle part entry block.")),
        "part2" if is_aoc => Some(("section part2:", "Second puzzle part entry block.")),
        "X" if is_aoc => Some((
            "const X: Int = 0",
            "Tuple index constant for the X coordinate.",
        )),
        "Y" if is_aoc => Some((
            "const Y: Int = 1",
            "Tuple index constant for the Y coordinate.",
        )),
        "Z" if is_aoc => Some((
            "const Z: Int = 2",
            "Tuple index constant for the Z coordinate.",
        )),
        "use" if opts.profile != CompileProfile::NoStd => Some((
            "keyword use",
            "Imports the built-in visualization module (`use vis`) or another package/module.",
        )),
        "import" if is_core || is_aoc => Some((
            "keyword import",
            "Imports a local `.aoc` module (`./foo`), built-in `vis` (`import vis`), or external package (`std::`, `rust::`, `c::`, `cpp::`).",
        )),
        "pub" if is_core || is_aoc => Some((
            "keyword pub",
            "Marks a function, struct, enum, union, bitfield, const, type alias, or import as public.",
        )),
        "struct" if is_core || is_aoc => {
            Some(("keyword struct", "Declares a nominal struct type."))
        }
        "enum" if is_core || is_aoc => Some((
            "keyword enum",
            "Declares a nominal tagged union / enum type.",
        )),
        "union" if is_core || is_aoc => Some((
            "keyword union",
            "Declares an untagged C-compatible union type.",
        )),
        "bitfield" if is_core || is_aoc => Some((
            "keyword bitfield",
            "Declares a packed bitfield type over an unsigned integer backing type.",
        )),
        "impl" if is_core || is_aoc => Some((
            "keyword impl",
            "Defines methods on a `struct`, `enum`, `union`, or `bitfield`.",
        )),
        "type" if is_core || is_aoc => Some((
            "keyword type",
            "Declares a type alias (`type Name = Target`).",
        )),
        "as" if is_core || is_aoc => Some((
            "keyword as",
            "Explicit primitive/pointer cast or import alias.",
        )),
        "unsafe" if is_core => Some((
            "keyword unsafe",
            "Marks an unsafe block, statement, or function.",
        )),
        "extern" if is_core => Some((
            "keyword extern",
            "Declares an external FFI block or ABI function (`extern \"C\"`).",
        )),
        "when" if is_core => Some((
            "keyword when",
            "Compile-time conditional block (`when target(...)` or `when cfg(...)`).",
        )),
        "let" if is_core => Some((
            "keyword let",
            "Explicit local variable binding (`let x: T = val`).",
        )),
        "mut" if is_core => Some(("keyword mut", "Mutable parameter or pointer modifier.")),
        "async" if is_core => Some(("keyword async", "Async function or async block.")),
        "await" if is_core => Some(("keyword await", "Awaits a `Future<T>` (`expr.await`).")),
        "test" if is_core => Some((
            "keyword test",
            "Declares a unit test block (`test \"name\":`).",
        )),
        _ => None,
    }
}

pub fn ray_static_members() -> Vec<MemberEntry> {
    vec![m(
        "through",
        "fn(a, b) -> Ray",
        "Creates a 2D/3D ray starting at `a` passing through `b`.",
    )]
}

pub fn members_for_type(ty: &Type) -> Vec<MemberEntry> {
    match ty {
        Type::List(inner) => {
            let mut entries = vec![
                m(
                    "append",
                    "fn(x)",
                    "Appends element `x` to the list in place.",
                ),
                m("extend", "fn(xs)", "Appends all elements of `xs` in place."),
                m(
                    "pop",
                    "fn([idx]) -> T",
                    "Removes and returns the last element or element at `idx`.",
                ),
                m("insert", "fn(idx, x)", "Inserts `x` at index `idx`."),
                m("remove", "fn(x)", "Removes first occurrence of `x`."),
                m("index", "fn(x) -> Int", "Index of first `x`, or `-1`."),
                m("count", "fn(x) -> Int", "Counts occurrences of `x`."),
                m(
                    "sort",
                    "fn([key=...], [reverse=false])",
                    "Sorts the list in place.",
                ),
                m(
                    "sorted",
                    "fn([key=...], [reverse=false], [first=k]) -> List<T>",
                    "Returns a sorted copy.",
                ),
                m(
                    "sorted!",
                    "fn([key=...], [reverse=false], [first=k])",
                    "Sorts the list in place (supports `first=k`).",
                ),
                m("reverse", "fn()", "Reverses the list in place."),
                m(
                    "rotate",
                    "fn(k, [dir=LEFT]) -> List<T>",
                    "Returns a cyclically rotated copy shifted by `k` steps.",
                ),
                m(
                    "roll",
                    "fn(k, [dir=LEFT]) -> List<T>",
                    "Alias for `rotate(k, [dir=LEFT])`.",
                ),
                m(
                    "rotate!",
                    "fn(k, [dir=LEFT])",
                    "Cyclically rotates the list in place by `k` steps.",
                ),
                m(
                    "roll!",
                    "fn(k, [dir=LEFT])",
                    "Alias for `rotate!(k, [dir=LEFT])`.",
                ),
                m(
                    "rotate_to",
                    "fn(val, [dir=LEFT]) -> (List<T>, Int)",
                    "Returns `(rotated_list, steps)` bringing `val` to index 0.",
                ),
                m(
                    "roll_to",
                    "fn(val, [dir=LEFT]) -> (List<T>, Int)",
                    "Alias for `rotate_to(val, [dir=LEFT])`.",
                ),
                m(
                    "rotate_to!",
                    "fn(val, [dir=LEFT]) -> Int",
                    "Rotates the list in place until `val` is at index 0 and returns step count.",
                ),
                m(
                    "roll_to!",
                    "fn(val, [dir=LEFT]) -> Int",
                    "Alias for `rotate_to!(val, [dir=LEFT])`.",
                ),
                m(
                    "repeat_to",
                    "fn(n) -> List<T>",
                    "Repeats elements cyclically to length `n`.",
                ),
                m(
                    "period",
                    "fn([wild=val], [fill=val]) -> List<T>",
                    "Minimal repeating period template of the list.",
                ),
                m(
                    "period_len",
                    "fn([wild=val]) -> Int",
                    "Length of the minimal repeating period.",
                ),
                m("map", "fn(f) -> List<U>", "Maps `f` over every element."),
                m(
                    "filter",
                    "fn(pred) -> List<T>",
                    "Keeps elements matching `pred`.",
                ),
                m(
                    "flat_map",
                    "fn(f) -> List<U>",
                    "Maps `f(x) -> List<U> | Set<U>` and flattens one level.",
                ),
                m(
                    "filter_map",
                    "fn(f) -> List<U>",
                    "Maps `f(x) -> U?` and keeps non-null results.",
                ),
                m(
                    "fold",
                    "fn(init, f) -> A",
                    "Left fold `f(acc, x)` starting from `init`.",
                ),
                m(
                    "reduce",
                    "fn(f, init) -> A",
                    "Left fold `f(acc, x)` taking `f` first.",
                ),
                m(
                    "scan",
                    "fn(init, f) -> List<A>",
                    "Prefix fold returning all intermediate accumulators.",
                ),
                m(
                    "windows",
                    "fn(k) -> List<List<T>>",
                    "Sliding windows of size `k`.",
                ),
                m(
                    "chunks",
                    "fn(k) -> List<List<T>>",
                    "Non-overlapping chunks of size `k`.",
                ),
                m("take", "fn(n) -> List<T>", "First `n` elements."),
                m("drop", "fn(n) -> List<T>", "All elements after first `n`."),
                m(
                    "enumerate",
                    "fn() -> List<(Int, T)>",
                    "Pairs `(index, element)`.",
                ),
                m("indices", "fn() -> List<Int>", "Indices `0..len`."),
                m(
                    "find",
                    "fn(pred) -> T?",
                    "First matching element or `null`.",
                ),
                m(
                    "partition",
                    "fn(pred) -> (List<T>, List<T>)",
                    "Splits into `(matching, non_matching)`.",
                ),
                m(
                    "rle",
                    "fn() -> List<(T, Int)>",
                    "Run-length encoding pairs `(element, run_len)`.",
                ),
                m(
                    "any",
                    "fn(pred) -> Bool",
                    "True if any element matches `pred`.",
                ),
                m(
                    "all",
                    "fn(pred) -> Bool",
                    "True if all elements match `pred`.",
                ),
                m(
                    "count_if",
                    "fn(pred) -> Int",
                    "Counts elements matching `pred`.",
                ),
                m(
                    "count_distinct_by",
                    "fn(key_fn) -> Int",
                    "Counts distinct `key_fn(x)` values.",
                ),
                m("to_set", "fn() -> Set<T>", "Converts to `Set<T>`."),
                m("to_list", "fn() -> List<T>", "Returns a shallow copy."),
                m(
                    "join",
                    "fn([sep=\"\"]) -> Str",
                    "Joins elements into a string.",
                ),
            ];
            if matches!(**inner, Type::Str | Type::Var(_)) {
                entries.push(m(
                    "nums",
                    "fn() -> List<Int>",
                    "Extracts all signed integers from `List<Str>`.",
                ));
            }
            entries
        }
        Type::Str => vec![
            m("lines", "fn() -> List<Str>", "Splits text into lines."),
            m("nums", "fn() -> List<Int>", "Extracts all signed integers."),
            m(
                "blocks",
                "fn() -> List<List<Str>>",
                "Splits paragraphs separated by blank lines.",
            ),
            m("words", "fn() -> List<Str>", "Splits on whitespace."),
            m(
                "split",
                "fn([sep]) -> List<Str>",
                "Splits by `sep` or whitespace.",
            ),
            m("chars", "fn() -> List<Char>", "Characters as `List<Char>`."),
            m("int", "fn() -> Int", "Parses string as integer."),
            m("float", "fn() -> Float", "Parses string as float."),
            m(
                "parse",
                "fn(tpl) -> Opt<...>",
                "Parses string against template pattern.",
            ),
            m(
                "scan",
                "fn(tpl) -> List<...>",
                "Finds all non-overlapping template matches.",
            ),
            m(
                "matches",
                "fn(tpl) -> Bool",
                "Checks if string matches template.",
            ),
            m(
                "strip",
                "fn() -> Str",
                "Trims leading and trailing whitespace.",
            ),
            m(
                "replace",
                "fn(old, new) -> Str",
                "Replaces all occurrences of `old` with `new`.",
            ),
            m("starts", "fn(prefix) -> Bool", "Checks prefix."),
            m("ends", "fn(suffix) -> Bool", "Checks suffix."),
            m(
                "find",
                "fn(sub) -> Int",
                "Index of substring `sub` or `-1`.",
            ),
            m(
                "join",
                "fn(parts) -> Str",
                "Joins `parts` using this string as separator.",
            ),
            m("upper", "fn() -> Str", "Converts to uppercase."),
            m("lower", "fn() -> Str", "Converts to lowercase."),
            m(
                "code",
                "fn() -> Int",
                "Unicode scalar code of single-char string.",
            ),
            m(
                "rotate",
                "fn(k, [dir=LEFT]) -> Str",
                "Returns a cyclically rotated copy shifted by `k` chars.",
            ),
            m(
                "roll",
                "fn(k, [dir=LEFT]) -> Str",
                "Alias for `rotate(k, [dir=LEFT])`.",
            ),
            m(
                "rotate!",
                "fn(k, [dir=LEFT])",
                "Cyclically rotates the string in place by `k` chars.",
            ),
            m(
                "roll!",
                "fn(k, [dir=LEFT])",
                "Alias for `rotate!(k, [dir=LEFT])`.",
            ),
            m(
                "rotate_to",
                "fn(ch, [dir=LEFT]) -> (Str, Int)",
                "Returns `(rotated_str, steps)` bringing `ch` to index 0.",
            ),
            m(
                "roll_to",
                "fn(ch, [dir=LEFT]) -> (Str, Int)",
                "Alias for `rotate_to(ch, [dir=LEFT])`.",
            ),
            m(
                "rotate_to!",
                "fn(ch, [dir=LEFT]) -> Int",
                "Rotates the string in place until `ch` is at index 0 and returns step count.",
            ),
            m(
                "roll_to!",
                "fn(ch, [dir=LEFT]) -> Int",
                "Alias for `rotate_to!(ch, [dir=LEFT])`.",
            ),
            m(
                "repeat_to",
                "fn(n) -> Str",
                "Repeats string cyclically to length `n` chars.",
            ),
            m(
                "period",
                "fn([wild=ch], [fill=ch]) -> Str",
                "Minimal repeating period template of the string.",
            ),
            m(
                "period_len",
                "fn([wild=ch]) -> Int",
                "Length of the minimal repeating period in chars.",
            ),
            m("as_bytes", "fn() -> &[u8]", "Borrowed UTF-8 byte slice."),
            m("as_str", "fn() -> &str", "Borrowed string slice."),
        ],
        Type::StrSlice => vec![
            m("as_bytes", "fn() -> &[u8]", "Borrowed UTF-8 byte slice."),
            m("as_str", "fn() -> &str", "Borrowed string slice."),
        ],
        Type::Dict(_, val) => {
            let mut entries = vec![
                m(
                    "get",
                    "fn(key, default) -> V",
                    "Value for `key` or `default`.",
                ),
                m("items", "fn() -> List<(K, V)>", "Key-value pairs."),
                m("keys", "fn() -> List<K>", "List of keys."),
                m("values", "fn() -> List<V>", "List of values."),
                m(
                    "pop",
                    "fn(key) -> V",
                    "Removes `key` and returns its value.",
                ),
                m(
                    "update",
                    "fn(other)",
                    "Merges entries from `other` in place.",
                ),
            ];
            if matches!(**val, Type::Int | Type::Var(_)) {
                entries.push(m(
                    "most_common",
                    "fn([k]) -> List<(K, Int)>",
                    "Entries sorted by descending frequency.",
                ));
                entries.push(m(
                    "least_common",
                    "fn([k]) -> List<(K, Int)>",
                    "Entries sorted by ascending frequency.",
                ));
            }
            entries
        }
        Type::Set(inner) => {
            let mut entries = vec![
                m("add", "fn(x)", "Adds `x` to the set."),
                m("discard", "fn(x)", "Removes `x` if present."),
                m("remove", "fn(x)", "Removes `x` (fails if absent)."),
                m("extend", "fn(xs)", "Adds all items from `xs`."),
                m(
                    "count",
                    "fn(x) -> Int",
                    "Returns 1 if `x` is in the set, else 0.",
                ),
                m(
                    "sorted",
                    "fn([key=...], [reverse=false], [first=k]) -> List<T>",
                    "Returns a sorted list of elements.",
                ),
                m("to_list", "fn() -> List<T>", "Sorted list of elements."),
                m("to_set", "fn() -> Set<T>", "Returns a copy."),
                m("map", "fn(f) -> List<U>", "Maps `f` in sorted order."),
                m(
                    "filter",
                    "fn(pred) -> Set<T>",
                    "Filters elements matching `pred`.",
                ),
                m(
                    "flat_map",
                    "fn(f) -> List<U>",
                    "Maps `f(x) -> List<U> | Set<U>` in sorted order and flattens.",
                ),
                m(
                    "filter_map",
                    "fn(f) -> List<U>",
                    "Maps `f(x) -> U?` in sorted order and keeps non-null results.",
                ),
                m(
                    "fold",
                    "fn(init, f) -> A",
                    "Left fold `f(acc, x)` over sorted elements.",
                ),
                m(
                    "reduce",
                    "fn(f, init) -> A",
                    "Left fold `f(acc, x)` taking `f` first.",
                ),
                m(
                    "scan",
                    "fn(init, f) -> List<A>",
                    "Prefix fold over sorted elements.",
                ),
                m(
                    "windows",
                    "fn(k) -> List<List<T>>",
                    "Sliding windows of size `k` over sorted elements.",
                ),
                m(
                    "chunks",
                    "fn(k) -> List<List<T>>",
                    "Non-overlapping chunks of size `k` over sorted elements.",
                ),
                m("take", "fn(n) -> List<T>", "First `n` smallest elements."),
                m(
                    "drop",
                    "fn(n) -> List<T>",
                    "All elements after the first `n` smallest.",
                ),
                m(
                    "enumerate",
                    "fn() -> List<(Int, T)>",
                    "Pairs `(index, element)` in sorted order.",
                ),
                m(
                    "find",
                    "fn(pred) -> T?",
                    "Smallest matching element or `null`.",
                ),
                m(
                    "partition",
                    "fn(pred) -> (Set<T>, Set<T>)",
                    "Splits into `(matching, non_matching)` sets.",
                ),
                m(
                    "rle",
                    "fn() -> List<(T, Int)>",
                    "Run-length encoding pairs `(element, 1)` in sorted order.",
                ),
                m(
                    "any",
                    "fn(pred) -> Bool",
                    "True if any element matches `pred`.",
                ),
                m(
                    "all",
                    "fn(pred) -> Bool",
                    "True if all elements match `pred`.",
                ),
                m(
                    "count_if",
                    "fn(pred) -> Int",
                    "Counts elements matching `pred`.",
                ),
                m(
                    "count_distinct_by",
                    "fn(key_fn) -> Int",
                    "Counts distinct `key_fn(x)` values.",
                ),
                m(
                    "join",
                    "fn([sep=\"\"]) -> Str",
                    "Joins elements in sorted order into a string.",
                ),
            ];
            if matches!(**inner, Type::Str | Type::Var(_)) {
                entries.push(m(
                    "nums",
                    "fn() -> List<Int>",
                    "Extracts all signed integers from `Set<Str>`.",
                ));
            }
            entries
        }
        Type::Grid => vec![
            f("w", "Int", "Grid width in columns."),
            f("h", "Int", "Grid height in rows."),
            f("rows", "List<Str>", "Grid rows as `List<Str>`."),
            f("cols", "List<Str>", "Grid columns as `List<Str>`."),
            m(
                "find",
                "fn(ch) -> (Int, Int)?",
                "First coordinates of `ch`, or `null`.",
            ),
            m(
                "find_all",
                "fn(ch) -> List<(Int, Int)>",
                "All coordinates equal to `ch`.",
            ),
            m(
                "only",
                "fn(ch) -> (Int, Int)",
                "Unique coordinates of `ch` (fails if absent or duplicated).",
            ),
            m(
                "get",
                "fn(pos, default) | get(x, y, default) -> Char",
                "Reads cell at `(x, y)` or returns `default` if out of bounds.",
            ),
            m("count", "fn(ch) -> Int", "Counts cells equal to `ch`."),
            m(
                "neighbors",
                "fn(pos, [diag=false]) -> List<(Int, Int)>",
                "In-bounds 4-connected neighbors (8-connected when `diag=true`).",
            ),
            m("show", "fn()", "Prints the grid row by row."),
            m("rotate", "fn() -> Grid", "Rotates grid 90° clockwise."),
            m("flip", "fn() -> Grid", "Flips grid horizontally."),
            m("transpose", "fn() -> Grid", "Transposes rows and columns."),
            m(
                "bfs",
                "fn(start, [passable=...], [diag=false]) -> Dict<(Int, Int), Int>",
                "Shortest-distance BFS from `start` over the grid.",
            ),
            m(
                "bfs_multi",
                "fn(starts, [passable=...], [diag=false]) -> Dict<(Int, Int), Int>",
                "Multi-source BFS from `starts` over the grid.",
            ),
            m(
                "dijkstra",
                "fn(start, cost_fn, [diag=false]) -> Dict<(Int, Int), Int>",
                "Weighted Dijkstra shortest distances using `cost_fn(from_ch, to_ch)`.",
            ),
            m(
                "path",
                "fn(start, goal, [passable=...], [diag=false]) -> List<(Int, Int)>?",
                "Shortest grid path from `start` to `goal`, or `null`.",
            ),
            m(
                "regions",
                "fn([diag=false]) -> List<List<(Int, Int)>>",
                "Connected components of identical cells.",
            ),
        ],
        Type::Bits => vec![
            f("empty", "Bool", "True if no bits are set."),
            m(
                "with_bit",
                "fn(idx: Int) -> Bits",
                "Copy with bit `idx` set.",
            ),
            m(
                "without_bit",
                "fn(idx: Int) -> Bits",
                "Copy with bit `idx` cleared.",
            ),
            m(
                "flip_bit",
                "fn(idx: Int) -> Bits",
                "Copy with bit `idx` toggled.",
            ),
            m("get", "fn(idx: Int) -> Bool", "True if bit `idx` is set."),
            m(
                "contains",
                "fn(idx: Int) -> Bool",
                "True if bit `idx` is set (`idx in b`).",
            ),
            m("count", "fn() -> Int", "Number of set bits (`popcount`)."),
            m("any", "fn() -> Bool", "True if at least one bit is set."),
            m(
                "overlaps",
                "fn(other: Bits) -> Bool",
                "True if `(self & other)` has any set bit.",
            ),
            m(
                "invert",
                "fn(width: Int) -> Bits",
                "Bitwise complement within `0..width`.",
            ),
            m(
                "first",
                "fn() -> Int?",
                "Lowest set bit index, or `null` if empty.",
            ),
            m(
                "last",
                "fn() -> Int?",
                "Highest set bit index, or `null` if empty.",
            ),
            m(
                "bits",
                "fn() -> List<Int>",
                "Sorted list of all set bit indices.",
            ),
            m(
                "max_at",
                "fn(weights: List<Int>) -> Int",
                "Maximum `weights[i]` across set bits `i`.",
            ),
            m(
                "min_at",
                "fn(weights: List<Int>) -> Int",
                "Minimum `weights[i]` across set bits `i`.",
            ),
            m(
                "sum_at",
                "fn(weights: List<Int>) -> Int",
                "Sum of `weights[i]` across set bits `i`.",
            ),
        ],
        Type::RectIndex => vec![
            m(
                "any",
                "fn(rect | a, b, [border=true]) -> Bool",
                "True if any indexed point lies inside `rect` or `[a, b]`.",
            ),
            m(
                "count",
                "fn(rect | a, b, [border=true]) -> Int",
                "Counts indexed points inside `rect` or `[a, b]` via 2D prefix sums.",
            ),
        ],
        Type::AABox(2) => vec![
            f("lo", "(Int, Int)", "Minimum corner `(left, top)`."),
            f("hi", "(Int, Int)", "Maximum corner `(right, bottom)`."),
            f("size", "(Int, Int)", "Continuous extents `(w, h)`."),
            f("left", "Int", "Minimum X coordinate (`lo[0]`)."),
            f("top", "Int", "Minimum Y coordinate (`lo[1]`)."),
            f("right", "Int", "Maximum X coordinate (`hi[0]`)."),
            f("bottom", "Int", "Maximum Y coordinate (`hi[1]`)."),
            f("w", "Int", "Continuous width `max(0, right - left)`."),
            f("h", "Int", "Continuous height `max(0, bottom - top)`."),
            f("area", "Int", "Continuous area `w * h`."),
            f("perimeter", "Int", "Perimeter `2 * (w + h)`."),
            f(
                "cells",
                "Int",
                "Integer lattice cell count `(right - left + 1) * (bottom - top + 1)`.",
            ),
            f("center", "(Float, Float)", "Geometric center."),
            f("empty", "Bool", "True if the rectangle is empty."),
            m(
                "resize",
                "fn(offset) -> Rectangle",
                "Expands or shrinks by scalar, `(dx, dy)`, or `[d_lo, d_hi]`.",
            ),
            m(
                "shift",
                "fn(delta) -> Rectangle",
                "Translates rectangle by integer vector `(dx, dy)`.",
            ),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if point `pt` lies inside the rectangle.",
            ),
            m(
                "overlaps",
                "fn(other, [border=true]) -> Bool",
                "True if two rectangles overlap.",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if rectangle intersects another 2D primitive.",
            ),
            m(
                "intersect",
                "fn(other, [border=true]) -> Rectangle? | List<(Float, Float)>",
                "Intersection rectangle or list of intersection points.",
            ),
            m(
                "corners",
                "fn() -> List<(Int, Int)>",
                "4 corner coordinates (empty list if empty).",
            ),
        ],
        Type::AABox(_) => vec![
            f(
                "lo",
                "(Int, Int, Int)",
                "Minimum corner `(x_min, y_min, z_min)`.",
            ),
            f(
                "hi",
                "(Int, Int, Int)",
                "Maximum corner `(x_max, y_max, z_max)`.",
            ),
            f(
                "size",
                "(Int, Int, Int)",
                "Continuous extents `(dx, dy, dz)`.",
            ),
            f("volume", "Int", "Continuous volume `dx * dy * dz`."),
            f(
                "surface",
                "Int",
                "Surface area `2 * (dx*dy + dy*dz + dz*dx)`.",
            ),
            f(
                "cells",
                "Int",
                "Integer voxel count `(dx+1) * (dy+1) * (dz+1)`.",
            ),
            f("center", "(Float, Float, Float)", "Geometric center."),
            f("empty", "Bool", "True if the box is empty."),
            m(
                "resize",
                "fn(offset) -> Box<3>",
                "Expands or shrinks by scalar, `(dx, dy, dz)`, or `[d_lo, d_hi]`.",
            ),
            m(
                "shift",
                "fn(delta) -> Box<3>",
                "Translates box by integer vector `(dx, dy, dz)`.",
            ),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if 3D point `pt` lies inside the box.",
            ),
            m(
                "overlaps",
                "fn(other, [border=true]) -> Bool",
                "True if two 3D boxes overlap.",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if box intersects another `Box<3>` or `Sphere`.",
            ),
            m(
                "intersect",
                "fn(other, [border=true]) -> Box<3>?",
                "Intersection box or `null`.",
            ),
            m(
                "corners",
                "fn() -> List<(Int, Int, Int)>",
                "8 corner coordinates (empty list if empty).",
            ),
        ],
        Type::Segment(2) => vec![
            f("a", "(Float, Float)", "Segment start point."),
            f("b", "(Float, Float)", "Segment end point."),
            f("dir", "(Float, Float)", "Direction vector `b - a`."),
            f("mid", "(Float, Float)", "Segment midpoint."),
            f("len", "Float", "Euclidean length."),
            f("len2", "Float", "Squared Euclidean length."),
            m("at", "fn(t) -> (Float, Float)", "Point `a + t * (b - a)`."),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if `pt` lies on the segment.",
            ),
            m(
                "project",
                "fn(pt) -> (Float, Float)",
                "Closest point on the segment to `pt`.",
            ),
            m("dist", "fn(pt) -> Float", "Distance from `pt` to segment."),
            m(
                "perp_at",
                "fn(pt) -> Line",
                "Line perpendicular to this segment through `pt`.",
            ),
            m(
                "lattice_points",
                "fn() -> List<(Int, Int)>",
                "All integer lattice points along the segment from `a` to `b`.",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if segment intersects another 2D primitive.",
            ),
            m(
                "intersect",
                "fn(other, [border=true]) -> (Float, Float)? | List<(Float, Float)>",
                "Intersection point(s) with another 2D primitive.",
            ),
        ],
        Type::Segment(_) => vec![
            f("a", "(Float, Float, Float)", "3D segment start point."),
            f("b", "(Float, Float, Float)", "3D segment end point."),
            f("dir", "(Float, Float, Float)", "Direction vector `b - a`."),
            f("mid", "(Float, Float, Float)", "3D segment midpoint."),
            f("len", "Float", "Euclidean length."),
            f("len2", "Float", "Squared Euclidean length."),
            m(
                "at",
                "fn(t) -> (Float, Float, Float)",
                "Point `a + t * (b - a)`.",
            ),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if 3D point `pt` lies on the segment.",
            ),
            m(
                "project",
                "fn(pt) -> (Float, Float, Float)",
                "Closest point on the 3D segment to `pt`.",
            ),
            m(
                "dist",
                "fn(pt) -> Float",
                "Distance from 3D point `pt` to segment.",
            ),
        ],
        Type::Ray(2) => vec![
            f("origin", "(Float, Float)", "Ray origin point."),
            f("dir", "(Float, Float)", "Ray direction vector."),
            m("at", "fn(t) -> (Float, Float)", "Point `origin + t * dir`."),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if `pt` lies on the ray (`t >= 0` or `t > 0`).",
            ),
            m(
                "project",
                "fn(pt) -> (Float, Float)",
                "Closest point on the ray to `pt`.",
            ),
            m("dist", "fn(pt) -> Float", "Distance from `pt` to ray."),
            m(
                "perp_at",
                "fn(pt) -> Line",
                "Line perpendicular to this ray through `pt`.",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if ray intersects another 2D primitive.",
            ),
            m(
                "intersect",
                "fn(other, [border=true]) -> (Float, Float)? | List<(Float, Float)>",
                "Intersection point(s) with another 2D primitive.",
            ),
        ],
        Type::Ray(_) => vec![
            f("origin", "(Float, Float, Float)", "3D ray origin point."),
            f("dir", "(Float, Float, Float)", "3D ray direction vector."),
            m(
                "at",
                "fn(t) -> (Float, Float, Float)",
                "Point `origin + t * dir`.",
            ),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if 3D point `pt` lies on the ray.",
            ),
            m(
                "project",
                "fn(pt) -> (Float, Float, Float)",
                "Closest point on the 3D ray to `pt`.",
            ),
            m(
                "dist",
                "fn(pt) -> Float",
                "Distance from 3D point `pt` to ray.",
            ),
        ],
        Type::Line(2) => vec![
            f("a", "(Float, Float)", "Anchor point on the line."),
            f("dir", "(Float, Float)", "Direction vector of the line."),
            m("at", "fn(t) -> (Float, Float)", "Point `a + t * dir`."),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if `pt` lies on the line.",
            ),
            m(
                "project",
                "fn(pt) -> (Float, Float)",
                "Orthogonal projection of `pt` onto the line.",
            ),
            m(
                "dist",
                "fn(pt) -> Float",
                "Perpendicular distance from `pt` to line.",
            ),
            m(
                "perp_at",
                "fn(pt) -> Line",
                "Perpendicular line through `pt`.",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if line intersects another 2D primitive.",
            ),
            m(
                "intersect",
                "fn(other, [border=true]) -> (Float, Float)? | List<(Float, Float)>",
                "Intersection point(s) with another 2D primitive.",
            ),
        ],
        Type::Line(_) => vec![
            f("a", "(Float, Float, Float)", "Anchor point on the 3D line."),
            f(
                "dir",
                "(Float, Float, Float)",
                "Direction vector of the 3D line.",
            ),
            m(
                "at",
                "fn(t) -> (Float, Float, Float)",
                "Point `a + t * dir`.",
            ),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if 3D point `pt` lies on the line.",
            ),
            m(
                "project",
                "fn(pt) -> (Float, Float, Float)",
                "Orthogonal projection of 3D point `pt` onto the line.",
            ),
            m(
                "dist",
                "fn(pt) -> Float",
                "Distance from 3D point `pt` to line.",
            ),
        ],
        Type::Ball(2) => vec![
            f("center", "(Float, Float)", "Circle center."),
            f("r", "Float", "Circle radius."),
            f("area", "Float", "Circle area `pi * r^2`."),
            f("perimeter", "Float", "Circle circumference `2 * pi * r`."),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if `pt` lies inside (or on) the circle.",
            ),
            m(
                "tangents_from",
                "fn(pt) -> List<(Float, Float)>",
                "Tangent touch points from `pt` to the circle (0, 1, or 2).",
            ),
            m(
                "tangent_lines",
                "fn(pt) -> List<Line>",
                "Tangent lines from `pt` to the circle (0, 1, or 2).",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if circle intersects another 2D primitive.",
            ),
            m(
                "intersect",
                "fn(other, [border=true]) -> List<(Float, Float)>",
                "Intersection points with another 2D primitive.",
            ),
        ],
        Type::Ball(_) => vec![
            f("center", "(Float, Float, Float)", "Sphere center."),
            f("r", "Float", "Sphere radius."),
            f("volume", "Float", "Sphere volume `(4/3) * pi * r^3`."),
            f("surface", "Float", "Sphere surface area `4 * pi * r^2`."),
            m(
                "contains",
                "fn(pt, [border=true]) -> Bool",
                "True if 3D point `pt` lies inside (or on) the sphere.",
            ),
            m(
                "intersects",
                "fn(other, [border=true]) -> Bool",
                "True if sphere intersects another `Sphere` or `Box<3>`.",
            ),
        ],
        Type::Char => vec![m(
            "code",
            "fn() -> Int",
            "Unicode scalar value of this character.",
        )],
        Type::Bytes => vec![
            m("len", "fn() -> usize", "Number of bytes."),
            m("is_empty", "fn() -> Bool", "True if length is 0."),
            m(
                "as_slice",
                "fn() -> &[u8]",
                "Borrowed immutable byte slice.",
            ),
            m(
                "as_bytes",
                "fn() -> &[u8]",
                "Borrowed immutable byte slice.",
            ),
            m("push", "fn(b: u8)", "Appends one byte."),
            m("get", "fn(idx) -> u8?", "Returns byte at `idx` or `null`."),
            m(
                "split_at_checked",
                "fn(idx) -> (&[u8], &[u8])?",
                "Splits at byte index `idx`, returning `null` if out of bounds.",
            ),
        ],
        Type::Slice { .. } | Type::Array { .. } => vec![
            m("len", "fn() -> usize", "Element count."),
            m("is_empty", "fn() -> Bool", "True if empty."),
            m(
                "get",
                "fn(idx) -> T?",
                "Safe indexed lookup returning `T?`.",
            ),
            m(
                "split_at_checked",
                "fn(idx) -> (&[T], &[T])?",
                "Splits at index `idx`, returning `null` if out of bounds.",
            ),
        ],
        Type::Result(_, _) => vec![
            m("is_ok", "fn() -> Bool", "True if `Ok`."),
            m("is_err", "fn() -> Bool", "True if `Err`."),
            m(
                "unwrap",
                "fn() -> T",
                "Returns `Ok` value or fails at runtime.",
            ),
            m(
                "unwrap_or",
                "fn(default: T) -> T",
                "Returns `Ok` value or `default`.",
            ),
            m("ok", "fn() -> T?", "Converts to optional `T?`."),
            m("err", "fn() -> E?", "Extracts error as `E?`."),
        ],
        Type::Ptr { mutable, .. } => {
            let mut entries = vec![
                m("is_null", "fn() -> Bool", "True if pointer is null."),
                m("add", "fn(n) -> Self", "Unsafe pointer arithmetic (+n)."),
                m("sub", "fn(n) -> Self", "Unsafe pointer arithmetic (-n)."),
                m("offset", "fn(n) -> Self", "Unsafe signed pointer offset."),
                m(
                    "wrapping_add",
                    "fn(n) -> Self",
                    "Wrapping pointer arithmetic (+n).",
                ),
                m(
                    "wrapping_sub",
                    "fn(n) -> Self",
                    "Wrapping pointer arithmetic (-n).",
                ),
                m("read", "fn() -> T", "Unsafe dereference read."),
                m("read_unaligned", "fn() -> T", "Unsafe unaligned read."),
                m("read_volatile", "fn() -> T", "Unsafe volatile read."),
                m("cast", "fn() -> *const/*", "Casts pointer target type."),
                m(
                    "as_ref",
                    "fn() -> T?",
                    "Unsafe conversion to optional value.",
                ),
            ];
            if *mutable {
                entries.push(m("write", "fn(val: T)", "Unsafe dereference write."));
                entries.push(m(
                    "write_unaligned",
                    "fn(val: T)",
                    "Unsafe unaligned write.",
                ));
                entries.push(m("write_volatile", "fn(val: T)", "Unsafe volatile write."));
            }
            entries
        }
        Type::NonNull(_) => vec![
            m("as_ptr", "fn() -> *mut T", "Extracts raw mutable pointer."),
            m("as_ref", "fn() -> T", "Unsafe dereference."),
            m("as_mut", "fn() -> T", "Unsafe mutable dereference."),
            m("cast", "fn() -> NonNull<U>", "Casts pointer target type."),
        ],
        Type::CStr => vec![
            m(
                "to_str",
                "fn() -> Result<&str, Utf8Error>",
                "Validates UTF-8 C string.",
            ),
            m(
                "to_string_lossy",
                "fn() -> Str",
                "Converts C string lossily to `Str`.",
            ),
            m("as_ptr", "fn() -> *const i8", "Raw C string pointer."),
            m("to_bytes", "fn() -> &[u8]", "Bytes without trailing NUL."),
            m(
                "to_bytes_with_nul",
                "fn() -> &[u8]",
                "Bytes including trailing NUL.",
            ),
        ],
        Type::CString => vec![
            m("as_ptr", "fn() -> *const i8", "Raw C string pointer."),
            m(
                "into_raw",
                "fn() -> *mut i8",
                "Transfers ownership as raw pointer.",
            ),
            m("as_c_str", "fn() -> CStr", "Borrows as `CStr`."),
        ],
        Type::Future(_) => vec![f(
            "await",
            "T",
            "Awaits completion of the `Future<T>` inside an `async` function or block.",
        )],
        Type::VisScene => vis_scene_members(),
        t if t.is_signed_int() => {
            let mut entries = Vec::new();
            if matches!(t, Type::Int) {
                entries.push(m(
                    "chr",
                    "fn() -> Char",
                    "Unicode character for this integer code point.",
                ));
            }
            entries.extend_from_slice(&[
                m("div_trunc", "fn(b) -> Self", "Truncating integer division."),
                m("rem_trunc", "fn(b) -> Self", "Truncating remainder."),
                m("checked_add", "fn(b) -> Self?", "Checked addition."),
                m("checked_sub", "fn(b) -> Self?", "Checked subtraction."),
                m("checked_mul", "fn(b) -> Self?", "Checked multiplication."),
                m("checked_div", "fn(b) -> Self?", "Checked division."),
                m("checked_rem", "fn(b) -> Self?", "Checked remainder."),
                m("wrapping_add", "fn(b) -> Self", "Wrapping addition."),
                m("wrapping_sub", "fn(b) -> Self", "Wrapping subtraction."),
                m("wrapping_mul", "fn(b) -> Self", "Wrapping multiplication."),
                m("saturating_add", "fn(b) -> Self", "Saturating addition."),
                m("saturating_sub", "fn(b) -> Self", "Saturating subtraction."),
                m(
                    "saturating_mul",
                    "fn(b) -> Self",
                    "Saturating multiplication.",
                ),
            ]);
            entries
        }
        t if t.is_unsigned_int() => vec![
            m("checked_add", "fn(b) -> Self?", "Checked addition."),
            m("checked_sub", "fn(b) -> Self?", "Checked subtraction."),
            m("checked_mul", "fn(b) -> Self?", "Checked multiplication."),
            m("checked_div", "fn(b) -> Self?", "Checked division."),
            m("checked_rem", "fn(b) -> Self?", "Checked remainder."),
            m("wrapping_add", "fn(b) -> Self", "Wrapping addition."),
            m("wrapping_sub", "fn(b) -> Self", "Wrapping subtraction."),
            m("wrapping_mul", "fn(b) -> Self", "Wrapping multiplication."),
            m("saturating_add", "fn(b) -> Self", "Saturating addition."),
            m("saturating_sub", "fn(b) -> Self", "Saturating subtraction."),
            m(
                "saturating_mul",
                "fn(b) -> Self",
                "Saturating multiplication.",
            ),
        ],
        _ => Vec::new(),
    }
}

const fn m(name: &'static str, signature: &'static str, doc: &'static str) -> MemberEntry {
    MemberEntry {
        name,
        signature,
        doc,
        is_field: false,
    }
}

const fn f(name: &'static str, signature: &'static str, doc: &'static str) -> MemberEntry {
    MemberEntry {
        name,
        signature,
        doc,
        is_field: true,
    }
}

pub const VIS_MODULE_ENTRIES: &[BuiltinEntry] = &[
    BuiltinEntry {
        name: "scene",
        signature: "fn scene(name, [kind=\"plane\"], [scale=...], [y_axis=\"auto\"], [accumulate=true], [grid=true], [caption=\"\"]) -> VisScene",
        doc: "Opens a new scene and makes it active. The default scale is `auto` for charts and `1:1` for plane, grid and graph scenes.",
        is_const: false,
    },
    BuiltinEntry {
        name: "view",
        signature: "fn view(name, [kind=\"plane\"], [scale=...], [y_axis=\"auto\"], [accumulate=true], [grid=true], [caption=\"\"]) -> VisScene",
        doc: "Alias for `vis.scene(...)`. The default scale is `auto` for charts and `1:1` for plane, grid and graph scenes.",
        is_const: false,
    },
    BuiltinEntry {
        name: "title",
        signature: "fn title(text)",
        doc: "Sets the run-level visualization header title.",
        is_const: false,
    },
    BuiltinEntry {
        name: "step",
        signature: "fn step([caption], [focus=...], [ms=800])",
        doc: "Advances the scene timeline to a new animation step.",
        is_const: false,
    },
    BuiltinEntry {
        name: "caption",
        signature: "fn caption(text)",
        doc: "Sets the scene caption shown for steps without their own caption.",
        is_const: false,
    },
    BuiltinEntry {
        name: "clear",
        signature: "fn clear()",
        doc: "Clears foreground items for the next frame. Background items and committed frames are preserved.",
        is_const: false,
    },
    BuiltinEntry {
        name: "point",
        signature: "fn point(pt, [label=\"\"], [group=\"\"], [color=\"\"], [coords=...], [target=false], [axes=false], [size=...], [id=\"\"], [bg=false], [once=false])",
        doc: "Draws a 2D point marker with optional badge, coordinates, target beacon, and axes drop-lines.",
        is_const: false,
    },
    BuiltinEntry {
        name: "points",
        signature: "fn points(pts, [group=\"\"], [color=\"\"], [size=...], [bg=false], [once=false])",
        doc: "Draws a high-volume 2D point cloud (`List<Pt>` or `Set<Pt>`).",
        is_const: false,
    },
    BuiltinEntry {
        name: "segment",
        signature: "fn segment(seg | a, b, [label=\"\"], [color=\"\"], [dashed=false], [width=...], [group=\"\"], [bg=false], [once=false])",
        doc: "Draws a 2D segment from a single `Segment` or from two points.",
        is_const: false,
    },
    BuiltinEntry {
        name: "midpoint",
        signature: "fn midpoint(a, b, [mid], [label=\"середина\"], [color=\"\"], [group=\"\"], [once=false])",
        doc: "Draws a chord between `a` and `b` with tick marks and a midpoint marker.",
        is_const: false,
    },
    BuiltinEntry {
        name: "arrow",
        signature: "fn arrow(from, to, [label=\"\"], [delta=false], [color=\"\"], [curve=0.0], [dashed=false], [group=\"\"], [once=false])",
        doc: "Draws a directed vector or curved arrow between two 2D points.",
        is_const: false,
    },
    BuiltinEntry {
        name: "measure",
        signature: "fn measure(a, b, [label=\"\"], [color=\"\"], [once=false])",
        doc: "Draws ΔX / ΔY / Euclidean distance callouts between `a` and `b`.",
        is_const: false,
    },
    BuiltinEntry {
        name: "poly",
        signature: "fn poly(pts, [label=\"\"], [color=\"\"], [closed=true], [fill=true], [dashed=false], [group=\"\"], [bg=false], [once=false])",
        doc: "Draws a polygon or open polyline.",
        is_const: false,
    },
    BuiltinEntry {
        name: "rect",
        signature: "fn rect(box | a, b, [label=\"\"], [color=\"\"], [fill=true], [dashed=false], [group=\"\"], [bg=false], [once=false])",
        doc: "Draws an axis-aligned rectangle from `Rectangle` or two opposite corners.",
        is_const: false,
    },
    BuiltinEntry {
        name: "grid",
        signature: "fn grid(g, [palette=\"terrain\"], [chars=true], [bg=true])",
        doc: "Renders a character grid with a named palette (terrain, elevation or heat) or a symbol-to-color dict. Automatic Y orientation points down. An explicit `y_axis` is preserved.",
        is_const: false,
    },
    BuiltinEntry {
        name: "cell",
        signature: "fn cell(pt, [label=\"\"], [color=\"\"], [group=\"\"], [target=false], [once=false])",
        doc: "Highlights a single grid cell `(x, y)`.",
        is_const: false,
    },
    BuiltinEntry {
        name: "cells",
        signature: "fn cells(pts_or_rect, [color=\"\"], [group=\"\"], [bg=false], [once=false])",
        doc: "Highlights a batch of grid cells (`List`, `Set`, or `Rectangle`).",
        is_const: false,
    },
    BuiltinEntry {
        name: "path",
        signature: "fn path(pts, [label=\"\"], [color=\"\"], [group=\"\"], [arrows=false], [dashed=false], [once=false])",
        doc: "Draws an ordered route across 2D coordinates or grid cells.",
        is_const: false,
    },
    BuiltinEntry {
        name: "graph",
        signature: "fn graph(adj_or_edges, [directed=false], [layout=\"auto\"])",
        doc: "Renders an adjacency dict or edge list. Layout choices are `auto`, `layered`, `force` and `circle`.",
        is_const: false,
    },
    BuiltinEntry {
        name: "node",
        signature: "fn node(key, [label=\"\"], [color=\"\"], [group=\"\"], [pos=...], [target=false], [once=false])",
        doc: "Adds or updates a graph node.",
        is_const: false,
    },
    BuiltinEntry {
        name: "edge",
        signature: "fn edge(u, v, [label=\"\"], [color=\"\"], [directed=...], [dashed=false], [curve=0.0], [group=\"\"], [once=false])",
        doc: "Adds or highlights a graph edge between `u` and `v`. By default it inherits the direction of the visible graph.",
        is_const: false,
    },
    BuiltinEntry {
        name: "chart",
        signature: "fn chart(values_or_pairs, [kind=\"bar\"], [label=\"\"], [color=\"\"], [group=\"\"], [once=false])",
        doc: "Plots a 1D bar, line, or area chart.",
        is_const: false,
    },
    BuiltinEntry {
        name: "intervals",
        signature: "fn intervals(spans, [label=\"\"], [color=\"\"], [group=\"\"], [track=0], [once=false])",
        doc: "Draws 1D `(lo, hi)` intervals on a horizontal track.",
        is_const: false,
    },
];

pub fn lookup_vis_op(name: &str) -> Option<BuiltinEntry> {
    VIS_MODULE_ENTRIES.iter().copied().find(|e| e.name == name)
}

fn vis_scene_members() -> Vec<MemberEntry> {
    VIS_MODULE_ENTRIES
        .iter()
        .filter(|e| !matches!(e.name, "scene" | "view" | "title"))
        .map(|e| MemberEntry {
            name: e.name,
            signature: e.signature,
            doc: e.doc,
            is_field: false,
        })
        .collect()
}

fn builtin_entry(name: &'static str) -> BuiltinEntry {
    let is_const = matches!(
        name,
        "DIRS4"
            | "DIRS8"
            | "NORTH"
            | "EAST"
            | "SOUTH"
            | "WEST"
            | "LEFT"
            | "RIGHT"
            | "FORWARD"
            | "BACK"
    );
    let (signature, doc) = match name {
        "int" => (
            "fn int(x) -> Int",
            "Converts value (`Str`, `Float`, `Bool`, `Char`, sized int) to `Int`.",
        ),
        "float" => (
            "fn float(x) -> Float",
            "Converts number or string to `Float`.",
        ),
        "abs" => (
            "fn abs(x) -> T",
            "Absolute value of a number or elementwise over a list/set of numbers.",
        ),
        "min" => (
            "fn min(a, b, ...) | min(seq, [key=...])",
            "Minimum of arguments, sequence elements, or elementwise minimum with a scalar.",
        ),
        "max" => (
            "fn max(a, b, ...) | max(seq, [key=...])",
            "Maximum of arguments, sequence elements, or elementwise maximum with a scalar.",
        ),
        "sign" => (
            "fn sign(x) -> Int | List<Int>",
            "Sign of `x` (`-1`, `0`, or `1`), scalar or elementwise.",
        ),
        "isqrt" => (
            "fn isqrt(n) -> Int",
            "Integer square root (`floor(sqrt(n))`).",
        ),
        "divmod" => (
            "fn divmod(a, b) -> (Int, Int)",
            "Euclidean quotient and remainder pair `(a // b, a % b)`.",
        ),
        "gcd" => ("fn gcd(a, b) -> Int", "Greatest common divisor."),
        "lcm" => ("fn lcm(a, b) -> Int", "Least common multiple."),
        "clamp" => ("fn clamp(x, lo, hi) -> T", "Clamps `x` to `[lo, hi]`."),
        "len" => (
            "fn len(x) -> Int",
            "Length of list, string, dict, set, grid, `RectIndex`, or box cell count.",
        ),
        "fail" => ("fn fail(msg) -> !", "Aborts execution with message `msg`."),
        "sqrt" => (
            "fn sqrt(x) -> Float | List<Float>",
            "Square root (scalar or elementwise).",
        ),
        "floor" => (
            "fn floor(x) -> Int | List<Int>",
            "Largest integer <= `x` (scalar or elementwise).",
        ),
        "ceil" => (
            "fn ceil(x) -> Int | List<Int>",
            "Smallest integer >= `x` (scalar or elementwise).",
        ),
        "round" => (
            "fn round(x) -> Int | List<Int>",
            "Rounds `x` to nearest integer (scalar or elementwise).",
        ),
        "str" => ("fn str(x) -> Str", "Formats value as `Str`."),
        "list" => (
            "fn list([xs_or_str]) -> List<T>",
            "Creates an empty list or materializes a list, set, or string (`List<Char>`).",
        ),
        "set" => (
            "fn set([iter]) -> Set<T>",
            "Creates an empty set or constructs a `Set<T>` from a list/set.",
        ),
        "range" => (
            "fn range(stop) | range(start, stop[, step])",
            "Integer range for `for` loops and comprehensions.",
        ),
        "repeat" => (
            "fn repeat(val, count) -> List<T> | repeat(seed, step_fn, count) -> T",
            "Builds a list of `count` copies of `val`, or applies `step_fn` `count` times from `seed`.",
        ),
        "print" => ("fn print(args...)", "Prints values to stdout."),
        "dbg" => (
            "fn dbg(x) -> T | dbg(a, b, ...) -> Str",
            "Pass-through print without trailing newline: 1 arg returns `x`; 2+ args concatenate and return `Str`.",
        ),
        "tap" => (
            "fn tap(val, f) -> T",
            "Calls `f(val)` for side effects and returns `val`.",
        ),
        "sum" => (
            "fn sum(iter) -> T",
            "Sum of elements (booleans sum as `Int`).",
        ),
        "prod" => ("fn prod(iter) -> T", "Product of elements."),
        "sorted" => (
            "fn sorted(iter, [key=...], [reverse=false], [first=k]) -> List<T>",
            "Returns a new sorted list.",
        ),
        "sorted!" => (
            "fn sorted!(list, [key=...], [reverse=false], [first=k])",
            "Sorts a list in place.",
        ),
        "reversed" => (
            "fn reversed(seq) -> List<T> | Str",
            "Returns elements or string characters in reverse order.",
        ),
        "zip" => (
            "fn zip(a, b[, c[, d]]) -> List<(A, B, ...)>",
            "Zips 2 to 4 sequences into tuples.",
        ),
        "pairs" => (
            "fn pairs(seq) -> List<(T, T)>",
            "Adjacent pairs `(seq[i], seq[i+1])`.",
        ),
        "triples" => ("fn triples(seq) -> List<(T, T, T)>", "Adjacent triples."),
        "count_by" => (
            "fn count_by(iter) -> Dict<T, Int>",
            "Frequency histogram of elements.",
        ),
        "group_by" => (
            "fn group_by(iter, key_fn) -> Dict<K, List<T>>",
            "Groups elements by `key_fn(x)`.",
        ),
        "unique" => (
            "fn unique(iter) -> List<T>",
            "Deduplicates preserving first-seen order.",
        ),
        "transpose" => (
            "fn transpose(matrix) -> List<List<T>>",
            "Transposes rows and columns.",
        ),
        "flatten" => (
            "fn flatten(nested) -> List<T>",
            "Flattens one level of nesting.",
        ),
        "find" => (
            "fn find(mask) -> List<Int>",
            "Indices where boolean mask `List<Bool>` is `true`.",
        ),
        "all" => (
            "fn all(mask) -> Bool",
            "True if all elements in boolean sequence `mask` are `true`.",
        ),
        "any" => (
            "fn any(mask) -> Bool",
            "True if any element in boolean sequence `mask` is `true`.",
        ),
        "mean" => ("fn mean(nums) -> Float", "Arithmetic mean."),
        "median" => (
            "fn median(nums) -> T",
            "Median value (same numeric type as input).",
        ),
        "cumsum" => ("fn cumsum(nums) -> List<T>", "Prefix sums."),
        "diff" => (
            "fn diff(nums) -> List<T>",
            "Adjacent differences `xs[i+1] - xs[i]`.",
        ),
        "bsearch" => (
            "fn bsearch(lo, hi, pred) -> Int",
            "Smallest integer `x` in `[lo, hi)` where `pred(x)` is `true` (or `hi`).",
        ),
        "windows" => (
            "fn windows(seq, k) -> List<List<T>>",
            "Sliding windows of width `k`.",
        ),
        "chunks" => ("fn chunks(seq, k) -> List<List<T>>", "Chunks of size `k`."),
        "take" => ("fn take(seq, n) -> List<T>", "First `n` elements."),
        "drop" => ("fn drop(seq, n) -> List<T>", "Skips first `n` elements."),
        "enumerate" => (
            "fn enumerate(seq) -> List<(Int, T)>",
            "Pairs `(index, item)`.",
        ),
        "rle" => ("fn rle(seq) -> List<(T, Int)>", "Run-length encoding."),
        "count" => (
            "fn count(mask) -> Int | count(seq, pred) -> Int",
            "Counts `true` entries in `mask` or elements satisfying `pred(x)`.",
        ),
        "most_common" => (
            "fn most_common(seq_or_dict, [k]) -> List<(K, Int)>",
            "Most frequent items sorted by descending count.",
        ),
        "least_common" => (
            "fn least_common(seq_or_dict, [k]) -> List<(K, Int)>",
            "Least frequent items sorted by ascending count.",
        ),
        "input" => (
            "fn input([year] | [file] | [year, file]) -> Str",
            "Reads Advent of Code puzzle input.",
        ),
        "Grid" => (
            "fn Grid(text_or_lines) -> Grid",
            "Constructs a 2D character grid.",
        ),
        "RectIndex" => (
            "fn RectIndex(points) -> RectIndex",
            "2D prefix-sum/coordinate-compression index for rectangle queries.",
        ),
        "Bits" => (
            "fn Bits([indices]) -> Bits",
            "Constructs a hybrid SIMD bitmask/bitboard of arbitrary width (512-bit NEON/SSE2 inline, sparse inline, or dense).",
        ),
        "in_rect" => (
            "fn in_rect(target, rect | a, b, [border=true]) -> Bool",
            "True if point, any point in collection, or `RectIndex` intersects rectangle.",
        ),
        "count_in_rect" => (
            "fn count_in_rect(target, rect | a, b, [border=true]) -> Int",
            "Counts points inside rectangle for a point, collection, or `RectIndex`.",
        ),
        "dot" => ("fn dot(a, b) -> Int | Float", "2D or 3D dot product."),
        "cross" => (
            "fn cross(a, b) -> Int | Float | (Int, Int, Int) | (Float, Float, Float)",
            "2D scalar cross product or 3D vector cross product.",
        ),
        "ccw" => (
            "fn ccw(a, b, c) -> Int",
            "2D orientation test (`+1` CCW, `0` collinear, `-1` CW).",
        ),
        "perp" => (
            "fn perp(v) -> (Int, Int) | (Float, Float)",
            "90° counter-clockwise perpendicular 2D vector `(-y, x)`.",
        ),
        "is_parallel" => (
            "fn is_parallel(a, b) -> Bool",
            "True if two vectors/segments/rays/lines are parallel.",
        ),
        "is_perp" => (
            "fn is_perp(a, b) -> Bool",
            "True if two vectors/segments/rays/lines are perpendicular.",
        ),
        "unit_step" => (
            "fn unit_step(v) -> (Int, Int) | (Int, Int, Int)",
            "Primitive integer direction step dividing `v` by `gcd` of components.",
        ),
        "dist" => (
            "fn dist(a, b) -> Float",
            "Euclidean distance between 2D/3D points.",
        ),
        "dist2" => (
            "fn dist2(a, b) -> Int | Float",
            "Squared Euclidean distance between 2D/3D points.",
        ),
        "Rectangle" | "Rect" => (
            "fn Rectangle([a, b]) -> Rectangle",
            "Axis-aligned 2D rectangle (empty with 0 args, or spanning corners `a` and `b`).",
        ),
        "Box" => (
            "fn Box(a, b) -> Rectangle | Box<3>",
            "Axis-aligned 2D/3D bounding box.",
        ),
        "bbox" => (
            "fn bbox(points) -> Rectangle | Box<3>",
            "Bounding box of 2D or 3D integer points.",
        ),
        "Segment" => (
            "fn Segment(a, b) -> Segment",
            "2D or 3D line segment from `a` to `b`.",
        ),
        "Ray" => (
            "fn Ray(origin, dir, [through=false]) -> Ray",
            "2D/3D ray from `origin` along `dir` (or through `dir` when `through=true`).",
        ),
        "ray_through" => (
            "fn ray_through(a, b) -> Ray",
            "2D/3D ray starting at `a` passing through `b`.",
        ),
        "Line" => (
            "fn Line(a, b) | Line(a, dir=d) -> Line",
            "2D/3D infinite line through `a` and `b` or along direction `dir`.",
        ),
        "Circle" => (
            "fn Circle(center, r) -> Circle",
            "2D circle with `center` and radius `r`.",
        ),
        "Sphere" => (
            "fn Sphere(center, r) -> Sphere",
            "3D sphere with `center` and radius `r`.",
        ),
        "intersects" => (
            "fn intersects(a, b, [border=true]) -> Bool",
            "Tests geometric intersection between two primitives.",
        ),
        "intersect" => (
            "fn intersect(a, b, [border=true])",
            "Computes intersection point(s) or overlap box between two primitives.",
        ),
        "bfs" => (
            "fn bfs(start, neighbors) -> Dict<N, Int>",
            "Breadth-first search returning shortest distances from `start`.",
        ),
        "bfs_multi" => (
            "fn bfs_multi(starts, neighbors) -> Dict<N, Int>",
            "Multi-source BFS returning shortest distances from `starts`.",
        ),
        "dfs" => (
            "fn dfs(start, neighbors) -> List<N>",
            "Depth-first search returning reachable nodes in visit order.",
        ),
        "path" => (
            "fn path(start, goal_or_pred, neighbors) -> List<N>?",
            "Shortest unweighted path from `start` to `goal_or_pred`, or `null`.",
        ),
        "dijkstra" => (
            "fn dijkstra(start, step) -> Dict<N, Int>",
            "Dijkstra shortest weighted distances from `start`.",
        ),
        "dijkstra_path" => (
            "fn dijkstra_path(start, goal_or_pred, step) -> (Int, List<N>)?",
            "Shortest weighted cost and one optimal path, or `null`.",
        ),
        "dijkstra_best" => (
            "fn dijkstra_best(start, goal_or_pred, step) -> (Int, Set<N>)?",
            "Shortest weighted cost and set of all nodes on optimal paths, or `null`.",
        ),
        "astar" => (
            "fn astar(start, goal_or_pred, step, heuristic) -> (Int, List<N>)?",
            "A* search returning `(cost, path)` or `null`.",
        ),
        "components" => (
            "fn components(nodes, neighbors) -> List<List<N>>",
            "Connected components over `nodes`.",
        ),
        "toposort" => (
            "fn toposort(nodes, adj) -> List<N>?",
            "Topological ordering of DAG `adj`, or `null` if a cycle exists.",
        ),
        "graph" => (
            "fn graph(edges) -> Dict<N, List<N>>",
            "Builds an undirected adjacency dict from `(u, v)` edges.",
        ),
        "digraph" => (
            "fn digraph(edges) -> Dict<N, List<N>>",
            "Builds a directed adjacency dict from `(u, v)` edges.",
        ),
        "wgraph" => (
            "fn wgraph(edges) -> Dict<N, List<(N, Int)>>",
            "Builds a weighted undirected adjacency dict from `(u, v, w)` edges.",
        ),
        "wdigraph" => (
            "fn wdigraph(edges) -> Dict<N, List<(N, Int)>>",
            "Builds a weighted directed adjacency dict from `(u, v, w)` edges.",
        ),
        "count_paths" => (
            "fn count_paths(start, goal, neighbors) -> Int",
            "Memoized count of all paths from `start` to `goal` in a DAG.",
        ),
        "max_clique" => (
            "fn max_clique(adj) -> List<N>",
            "Finds a maximum clique via Bron-Kerbosch.",
        ),
        "merge_intervals" => (
            "fn merge_intervals(ivs) -> List<(Int, Int)>",
            "Merges overlapping and adjacent half-open `[lo, hi)` intervals.",
        ),
        "subtract_intervals" => (
            "fn subtract_intervals(a, b) -> List<(Int, Int)>",
            "Subtracts interval set `b` from interval set `a`.",
        ),
        "covered_len" => (
            "fn covered_len(ivs) -> Int",
            "Total covered length of half-open `[lo, hi)` intervals.",
        ),
        "turn_left" => (
            "fn turn_left(dir) -> (Int, Int)",
            "Rotates a 2D direction vector 90° counter-clockwise.",
        ),
        "turn_right" => (
            "fn turn_right(dir) -> (Int, Int)",
            "Rotates a 2D direction vector 90° clockwise.",
        ),
        "turn_back" => (
            "fn turn_back(dir) -> (Int, Int)",
            "Reverses a 2D direction vector 180°.",
        ),
        "manhattan" => (
            "fn manhattan(a, b) -> Int",
            "Manhattan distance between two 2D or 3D integer points.",
        ),
        "rotate" => (
            "fn rotate(seq, k, [dir=LEFT]) -> List<T> | Str",
            "Returns a cyclically rotated copy of list or string.",
        ),
        "roll" => (
            "fn roll(seq, k, [dir=LEFT]) -> List<T> | Str",
            "Alias for `rotate(seq, k, [dir=LEFT])`.",
        ),
        "rotate!" => (
            "fn rotate!(seq, k, [dir=LEFT])",
            "Cyclically rotates list or string in place.",
        ),
        "roll!" => (
            "fn roll!(seq, k, [dir=LEFT])",
            "Alias for `rotate!(seq, k, [dir=LEFT])`.",
        ),
        "rotate_to" => (
            "fn rotate_to(seq, val, [dir=LEFT]) -> (Seq, Int)",
            "Returns `(rotated_seq, steps)` bringing `val` to the front.",
        ),
        "roll_to" => (
            "fn roll_to(seq, val, [dir=LEFT]) -> (Seq, Int)",
            "Alias for `rotate_to(seq, val, [dir=LEFT])`.",
        ),
        "rotate_to!" => (
            "fn rotate_to!(seq, val, [dir=LEFT]) -> Int",
            "Rotates list or string in place until `val` is at front and returns steps.",
        ),
        "roll_to!" => (
            "fn roll_to!(seq, val, [dir=LEFT]) -> Int",
            "Alias for `rotate_to!(seq, val, [dir=LEFT])`.",
        ),
        "repeat_to" => (
            "fn repeat_to(seq, n) -> List<T> | Str",
            "Repeats list or string cyclically to length `n`.",
        ),
        "period" => (
            "fn period(seq, [wild=...], [fill=...]) -> List<T> | Str",
            "Minimal repeating period template of list or string.",
        ),
        "period_len" => (
            "fn period_len(seq, [wild=...]) -> Int",
            "Length of minimal repeating period of list or string.",
        ),
        "divisors" => (
            "fn divisors(n) -> List<Int>",
            "Sorted list of positive divisors of `n`.",
        ),
        "permutations" => (
            "fn permutations(xs, [k]) -> List<List<T>>",
            "All permutations of `xs` (or `k`-permutations).",
        ),
        "combinations" => (
            "fn combinations(xs, k) -> List<List<T>>",
            "All `k`-combinations without repetition.",
        ),
        "comb_rep" => (
            "fn comb_rep(xs, k) -> List<List<T>>",
            "All `k`-combinations with repetition.",
        ),
        "product" => (
            "fn product(a, b, [c]) -> List<(A, B, ...)>",
            "Cartesian product of 2 or 3 sequences.",
        ),
        "choices" => (
            "fn choices(xs, k) -> List<List<T>>",
            "All length-`k` tuples with replacement (`xs^k`).",
        ),
        "subsets" => (
            "fn subsets(xs) -> List<List<T>>",
            "All `2^n` subsets of `xs`.",
        ),
        "all_pairs" => (
            "fn all_pairs(xs) -> List<(T, T)>",
            "All unordered pairs `(xs[i], xs[j])` with `i < j`.",
        ),
        "choose" => ("fn choose(n, k) -> Int", "Binomial coefficient `C(n, k)`."),
        "factorial" => ("fn factorial(n) -> Int", "Factorial `n!`."),
        "mod_pow" => (
            "fn mod_pow(base, exp, modulus) -> Int",
            "Modular exponentiation `base^exp mod modulus`.",
        ),
        "mod_inv" => (
            "fn mod_inv(a, modulus) -> Int?",
            "Modular multiplicative inverse of `a mod modulus`, or `null`.",
        ),
        "digits" => (
            "fn digits(n, [base=10]) -> List<Int>",
            "Digits of non-negative integer `n` in `base` (most-significant first).",
        ),
        "from_digits" => (
            "fn from_digits(ds, [base=10]) -> Int",
            "Reconstructs integer from digit list `ds` in `base`.",
        ),
        "shoelace" => (
            "fn shoelace(pts) -> Float",
            "Polygon area from ordered 2D vertices via shoelace formula.",
        ),
        "shoelace2" => (
            "fn shoelace2(pts) -> Int",
            "Twice the polygon area (`2 * area`) as exact integer.",
        ),
        "fixpoint" => (
            "fn fixpoint(start, step) -> (T, Int)",
            "Iterates `step` until value stops changing; returns `(final_val, steps)`.",
        ),
        "cycle" => (
            "fn cycle(start, step) -> (Int, Int)",
            "Cycle detection returning `(mu, lambda)`.",
        ),
        "crt" => (
            "fn crt(congruences) -> (Int, Int)?",
            "Chinese Remainder Theorem returning `(x, modulus)` or `null`.",
        ),
        "solve" => (
            "fn solve(A, b) -> List<Float>?",
            "Solves linear system `A x = b`, or `null` if singular.",
        ),
        "extrapolate" => (
            "fn extrapolate(seq, steps) -> Int",
            "Polynomial finite-difference extrapolation.",
        ),
        "DIRS4" => (
            "const DIRS4: List<(Int, Int)>",
            "4 cardinal directions `[NORTH, EAST, SOUTH, WEST]`.",
        ),
        "DIRS8" => (
            "const DIRS8: List<(Int, Int)>",
            "8 cardinal + diagonal directions.",
        ),
        "NORTH" | "EAST" | "SOUTH" | "WEST" => {
            ("const (Int, Int)", "Cardinal unit direction vector.")
        }
        "LEFT" | "RIGHT" | "FORWARD" | "BACK" => (
            "const Int",
            "Relative shift direction constant for `rotate`/`roll`.",
        ),
        _ => aoclang_core::math::lookup(name)
            .map(|f| (f.signature, f.description))
            .unwrap_or(("builtin", "Built-in aoclang function or constant.")),
    };
    BuiltinEntry {
        name,
        signature,
        doc,
        is_const,
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use aoclang_core::{infer, lexer, module_graph::ModuleGraph, parser};

    #[test]
    fn every_compiler_prelude_entry_has_real_signature() {
        let opts = CompileOptions::aoc_default();
        let all = active_builtins(&opts);
        assert_eq!(
            all.len(),
            CORE_PRELUDE_ALWAYS.len()
                + CORE_PRELUDE_FPU.len()
                + CORE_PRELUDE_ALLOC.len()
                + aoclang_core::math::NAMES.len()
                + STD_PRELUDE.len()
                + AOC_PRELUDE.len()
        );
        for entry in all {
            assert_ne!(
                entry.signature, "builtin",
                "prelude item `{}` fell through to generic fallback",
                entry.name
            );
            assert!(
                !entry.doc.contains("Built-in aoclang function or constant."),
                "prelude item `{}` missing doc",
                entry.name
            );
        }
    }

    fn check_src(src: &str, profile: CompileProfile) -> Result<(), String> {
        let mut opts = CompileOptions::for_profile(profile);
        if profile == CompileProfile::Core {
            opts.alloc = true;
        }
        let tokens = lexer::lex_with_profile(src, profile).map_err(|e| e.message)?;
        let prog = parser::parse_with_profile(&tokens, profile).map_err(|e| e.message)?;
        infer::analyze_with_options(&prog, &opts, &ModuleGraph::default())
            .map(|_| ())
            .map_err(|es| {
                es.into_iter()
                    .map(|e| format!("{}: {}", e.line, e.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            })
    }

    fn member_call_expr(recv_name: &str, ty: &Type, entry: &MemberEntry) -> String {
        if entry.is_field {
            return format!("{recv_name}.{}", entry.name);
        }
        let args = match (ty, entry.name) {
            // List<Str>
            (Type::List(_), "append" | "remove" | "index" | "count") => "\"a\"",
            (Type::List(_), "extend") => "[\"a\"]",
            (
                Type::List(_),
                "pop" | "sort" | "sorted" | "sorted!" | "reverse" | "enumerate" | "indices" | "rle"
                | "to_set" | "to_list" | "join" | "nums" | "period" | "period_len",
            ) => "",
            (Type::List(_), "insert") => "0, \"a\"",
            (
                Type::List(_),
                "rotate" | "roll" | "rotate!" | "roll!" | "repeat_to" | "windows" | "chunks"
                | "take" | "drop",
            ) => "1",
            (Type::List(_), "rotate_to" | "roll_to" | "rotate_to!" | "roll_to!") => "\"a\"",
            (Type::List(_), "map" | "count_distinct_by") => "x => x",
            (Type::List(_), "filter" | "find" | "partition" | "any" | "all" | "count_if") => {
                "x => x == \"a\""
            }
            (Type::List(_), "flat_map") => "x => [x]",
            (Type::List(_), "filter_map") => "x => x if true else null",
            (Type::List(_), "fold" | "scan") => "0, (a, x) => a + len(x)",
            (Type::List(_), "reduce") => "(a, x) => a + len(x), 0",

            // Str / StrSlice
            (
                Type::Str,
                "lines" | "nums" | "blocks" | "words" | "split" | "chars" | "int" | "float"
                | "strip" | "upper" | "lower" | "code" | "period" | "period_len" | "as_bytes"
                | "as_str",
            ) => "",
            (Type::Str, "parse" | "scan" | "matches") => "\"{int}\"",
            (Type::Str, "replace") => "\"a\", \"b\"",
            (Type::Str, "starts" | "ends" | "find") => "\"a\"",
            (Type::Str, "join") => "[\"a\"]",
            (Type::Str, "rotate" | "roll" | "rotate!" | "roll!" | "repeat_to") => "1",
            (Type::Str, "rotate_to" | "roll_to" | "rotate_to!" | "roll_to!") => "\"a\"",
            (Type::StrSlice, "as_bytes" | "as_str") => "",

            // Dict<Str, Int>
            (Type::Dict(_, _), "get") => "\"k\", 0",
            (Type::Dict(_, _), "items" | "keys" | "values" | "most_common" | "least_common") => "",
            (Type::Dict(_, _), "pop") => "\"k\"",
            (Type::Dict(_, _), "update") => "{\"a\": 1}",

            // Set<Str>
            (Type::Set(_), "add" | "discard" | "remove" | "count") => "\"a\"",
            (Type::Set(_), "extend") => "[\"a\"]",
            (
                Type::Set(_),
                "sorted" | "to_list" | "to_set" | "enumerate" | "rle" | "join" | "nums",
            ) => "",
            (Type::Set(_), "map" | "count_distinct_by") => "x => x",
            (Type::Set(_), "filter" | "find" | "partition" | "any" | "all" | "count_if") => {
                "x => x == \"a\""
            }
            (Type::Set(_), "flat_map") => "x => [x]",
            (Type::Set(_), "filter_map") => "x => x if true else null",
            (Type::Set(_), "fold" | "scan") => "0, (a, x) => a + len(x)",
            (Type::Set(_), "reduce") => "(a, x) => a + len(x), 0",
            (Type::Set(_), "windows" | "chunks" | "take" | "drop") => "1",

            // Grid
            (Type::Grid, "find" | "find_all" | "only" | "count") => "\"#\"",
            (Type::Grid, "get") => "(0, 0), \".\"",
            (Type::Grid, "neighbors" | "bfs") => "(0, 0)",
            (Type::Grid, "show" | "rotate" | "flip" | "transpose" | "regions") => "",
            (Type::Grid, "bfs_multi") => "[(0, 0)]",
            (Type::Grid, "dijkstra") => "(0, 0), (a, b) => 1",
            (Type::Grid, "path") => "(0, 0), (1, 1)",

            // RectIndex
            (Type::RectIndex, "any" | "count") => "(0, 0), (1, 1)",

            // Bits
            (
                Type::Bits,
                "with_bit" | "without_bit" | "flip_bit" | "get" | "contains" | "invert",
            ) => "1",
            (Type::Bits, "count" | "any" | "first" | "last" | "bits") => "",
            (Type::Bits, "overlaps") => "Bits([1])",
            (Type::Bits, "max_at" | "min_at" | "sum_at") => "[10, 20]",

            // AABox(2) & AABox(3)
            (Type::AABox(2), "resize") => "1",
            (Type::AABox(2), "shift" | "contains") => "(1, 2)",
            (Type::AABox(2), "overlaps" | "intersects" | "intersect") => {
                "Rectangle((0, 0), (2, 2))"
            }
            (Type::AABox(2), "corners") => "",
            (Type::AABox(3), "resize") => "1",
            (Type::AABox(3), "shift" | "contains") => "(1, 2, 3)",
            (Type::AABox(3), "overlaps" | "intersects" | "intersect") => {
                "Box((0, 0, 0), (2, 2, 2))"
            }
            (Type::AABox(3), "corners") => "",

            // Segment / Ray / Line / Ball
            (Type::Segment(2) | Type::Ray(2) | Type::Line(2), "at") => "0.5",
            (
                Type::Segment(2) | Type::Ray(2) | Type::Line(2),
                "contains" | "project" | "dist" | "perp_at",
            ) => "(1, 2)",
            (Type::Segment(2), "lattice_points") => "",
            (
                Type::Segment(2) | Type::Ray(2) | Type::Line(2) | Type::Ball(2),
                "intersects" | "intersect",
            ) => "Segment((0, 0), (2, 2))",
            (Type::Segment(3) | Type::Ray(3) | Type::Line(3), "at") => "0.5",
            (Type::Segment(3) | Type::Ray(3) | Type::Line(3), "contains" | "project" | "dist") => {
                "(1, 2, 3)"
            }
            (Type::Ball(2), "contains" | "tangents_from" | "tangent_lines") => "(3, 4)",
            (Type::Ball(3), "contains") => "(1, 2, 3)",
            (Type::Ball(3), "intersects") => "Sphere((0, 0, 0), 2)",

            // Char / Int / Sized Ints
            (Type::Char, "code") => "",
            (Type::Int, "chr") => "",
            (t, _) if t.is_int() => "1",

            // Bytes / Slice / Array / Result
            (Type::Bytes, "len" | "is_empty" | "as_slice" | "as_bytes") => "",
            (Type::Bytes, "push") => "1",
            (Type::Bytes, "get" | "split_at_checked") => "0",
            (Type::Slice { .. } | Type::Array { .. }, "len" | "is_empty") => "",
            (Type::Slice { .. } | Type::Array { .. }, "get" | "split_at_checked") => "0",
            (Type::Result(_, _), "is_ok" | "is_err" | "unwrap" | "ok" | "err") => "",
            (Type::Result(_, _), "unwrap_or") => "0",

            // Ptr / NonNull / CStr / CString
            (
                Type::Ptr { .. },
                "is_null" | "read" | "read_unaligned" | "read_volatile" | "cast" | "as_ref",
            ) => "",
            (Type::Ptr { .. }, "add" | "sub" | "offset" | "wrapping_add" | "wrapping_sub") => "1",
            (Type::Ptr { .. }, "write" | "write_unaligned" | "write_volatile") => "1",
            (Type::NonNull(_), "as_ptr" | "as_ref" | "as_mut" | "cast") => "",
            (
                Type::CStr,
                "to_str" | "to_string_lossy" | "as_ptr" | "to_bytes" | "to_bytes_with_nul",
            ) => "",
            (Type::CString, "as_ptr" | "into_raw" | "as_c_str") => "",

            // VisScene
            (Type::VisScene, "step" | "clear") => "",
            (Type::VisScene, "caption") => "\"hi\"",
            (Type::VisScene, "point" | "cell") => "(0, 0)",
            (Type::VisScene, "points" | "poly" | "cells" | "path") => "[(0, 0), (1, 1)]",
            (Type::VisScene, "segment" | "midpoint" | "arrow" | "measure" | "rect") => {
                "(0, 0), (1, 1)"
            }
            (Type::VisScene, "grid") => "Grid([\"#\"])",
            (Type::VisScene, "graph") => "[(0, 1)]",
            (Type::VisScene, "node") => "0",
            (Type::VisScene, "edge") => "0, 1",
            (Type::VisScene, "chart") => "[1, 2]",
            (Type::VisScene, "intervals") => "[(0, 2)]",
            _ => "",
        };
        format!("{recv_name}.{}({args})", entry.name)
    }

    #[test]
    fn every_lsp_builtin_member_typechecks_in_compiler() {
        let aoc_cases: Vec<(Type, &str)> = vec![
            (Type::List(Box::new(Type::Str)), "v = [\"1\"]"),
            (Type::Str, "v = \"1\""),
            (
                Type::Dict(Box::new(Type::Str), Box::new(Type::Int)),
                "v = {\"k\": 1}",
            ),
            (Type::Set(Box::new(Type::Str)), "v = {\"1\"}"),
            (Type::Grid, "v = Grid([\"#.\"])"),
            (Type::RectIndex, "v = RectIndex([(0, 0)])"),
            (Type::Bits, "v = Bits([0, 1])"),
            (Type::AABox(2), "v = Rectangle((0, 0), (2, 2))"),
            (Type::AABox(3), "v = Box((0, 0, 0), (2, 2, 2))"),
            (Type::Segment(2), "v = Segment((0, 0), (2, 2))"),
            (Type::Segment(3), "v = Segment((0, 0, 0), (2, 2, 2))"),
            (Type::Ray(2), "v = Ray((0, 0), (1, 0))"),
            (Type::Ray(3), "v = Ray((0, 0, 0), (1, 0, 0))"),
            (Type::Line(2), "v = Line((0, 0), (1, 0))"),
            (Type::Line(3), "v = Line((0, 0, 0), (1, 0, 0))"),
            (Type::Ball(2), "v = Circle((0, 0), 2)"),
            (Type::Ball(3), "v = Sphere((0, 0, 0), 2)"),
            (Type::Char, "v = Grid([\"a\"])[0, 0]"),
            (Type::Int, "v = 65"),
            (Type::VisScene, "v = vis.scene(\"S\")"),
        ];
        for (ty, init) in aoc_cases {
            let members = members_for_type(&ty);
            assert!(!members.is_empty(), "empty members for {ty:?}");
            for entry in &members {
                let expr = member_call_expr("v", &ty, entry);
                let src = format!("use vis\npart1:\n    {init}\n    _ = {expr}\n");
                check_src(&src, CompileProfile::Aoc).unwrap_or_else(|e| {
                    panic!(
                        "LSP member `{}` on {ty:?} rejected by AoC compiler: {e}\nsrc:\n{src}",
                        entry.name
                    )
                });
            }
        }

        // Core-only types (StrSlice, Bytes, Slice, Array, Result, Ptr const/mut, NonNull, CStr, CString, Future, u32)
        let core_cases: Vec<(Type, &str, bool)> = vec![
            (Type::StrSlice, "fn f(v: &str):", false),
            (Type::Bytes, "fn f(mut v: Bytes):", false),
            (
                Type::Slice {
                    elem: Box::new(Type::I32),
                    mutable: false,
                },
                "fn f(v: &[i32]):",
                false,
            ),
            (
                Type::Array {
                    elem: Box::new(Type::I32),
                    len: 4,
                },
                "fn f(v: [i32; 4]):",
                false,
            ),
            (
                Type::Result(Box::new(Type::Int), Box::new(Type::Str)),
                "fn f(v: Result<i64, str>):",
                false,
            ),
            (
                Type::Ptr {
                    mutable: false,
                    inner: Box::new(Type::I32),
                },
                "unsafe fn f(v: *const i32):",
                false,
            ),
            (
                Type::Ptr {
                    mutable: true,
                    inner: Box::new(Type::I32),
                },
                "unsafe fn f(v: *mut i32):",
                false,
            ),
            (
                Type::NonNull(Box::new(Type::I32)),
                "unsafe fn f(v: NonNull<i32>):",
                false,
            ),
            (Type::CStr, "fn f(v: CStr):", false),
            (Type::CString, "fn f(v: CString):", false),
            (Type::U32, "fn f(v: u32):", false),
            (Type::I32, "fn f(v: i32):", false),
            (
                Type::Future(Box::new(Type::Int)),
                "async fn make() -> i64:\n    return 1\nasync fn f():\n    v = make()",
                true,
            ),
        ];
        for (ty, header, is_async) in core_cases {
            let members = members_for_type(&ty);
            assert!(!members.is_empty(), "empty members for {ty:?}");
            for entry in &members {
                let expr = member_call_expr("v", &ty, entry);
                let body_line = if matches!(ty, Type::Ptr { .. } | Type::NonNull(_))
                    && matches!(entry.name, "cast")
                {
                    format!("    _ = {expr}\n    pass")
                } else {
                    format!("    _ = {expr}")
                };
                let src = format!("{header}\n{body_line}\n");
                let _ = is_async;
                check_src(&src, CompileProfile::Core).unwrap_or_else(|e| {
                    panic!(
                        "LSP member `{}` on {ty:?} rejected by Core compiler: {e}\nsrc:\n{src}",
                        entry.name
                    )
                });
            }
        }

        // Verify negative invariants: no phantom members on Grid / RectIndex / Rectangle / Box / *const / StrSlice / List<Int>
        let grid_names: Vec<_> = members_for_type(&Type::Grid)
            .into_iter()
            .map(|e| e.name)
            .collect();
        for phantom in [
            "in_bounds",
            "neighbors4",
            "neighbors8",
            "rotate_cw",
            "rotate_ccw",
            "flip_h",
            "flip_v",
        ] {
            assert!(
                !grid_names.contains(&phantom),
                "phantom Grid member `{phantom}`"
            );
        }
        let ri_names: Vec<_> = members_for_type(&Type::RectIndex)
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(ri_names, vec!["any", "count"]);
        let rect_names: Vec<_> = members_for_type(&Type::AABox(2))
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert!(!rect_names.contains(&"volume"));
        let box3_names: Vec<_> = members_for_type(&Type::AABox(3))
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert!(!box3_names.contains(&"area"));
        let const_ptr_names: Vec<_> = members_for_type(&Type::Ptr {
            mutable: false,
            inner: Box::new(Type::U8),
        })
        .into_iter()
        .map(|e| e.name)
        .collect();
        assert!(!const_ptr_names.contains(&"write"));
        assert!(!const_ptr_names.contains(&"write_volatile"));
        let str_slice_names: Vec<_> = members_for_type(&Type::StrSlice)
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(str_slice_names, vec!["as_bytes", "as_str"]);
        let list_int_names: Vec<_> = members_for_type(&Type::List(Box::new(Type::Int)))
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert!(!list_int_names.contains(&"nums"));
    }

    #[test]
    fn every_builtin_type_annotation_resolves_in_compiler() {
        for profile in [
            CompileProfile::Aoc,
            CompileProfile::Core,
            CompileProfile::NoStd,
        ] {
            let mut opts = match profile {
                CompileProfile::Aoc => CompileOptions::aoc_default(),
                CompileProfile::Core => CompileOptions::core_default(),
                CompileProfile::NoStd => CompileOptions::nostd_default(),
            };
            if profile == CompileProfile::NoStd {
                opts.alloc = false;
            }
            for (name, _) in builtin_types(&opts) {
                let ty_expr = match name {
                    "List" | "Set" | "Opt" | "Option" | "NonNull" | "CAllocated" => {
                        format!("{name}<i32>")
                    }
                    "Dict" | "Result" => format!("{name}<i32, i32>"),
                    "c_void" => "*const c_void".to_string(),
                    _ => name.to_string(),
                };
                let src = match profile {
                    CompileProfile::Aoc => {
                        format!(
                            "common:\n    fn f(x: {ty_expr}):\n        pass\npart1:\n    pass\n"
                        )
                    }
                    CompileProfile::Core | CompileProfile::NoStd => {
                        format!("fn f(x: {ty_expr}):\n    pass\n")
                    }
                };
                let tokens = aoclang_core::lexer::lex_with_profile(&src, profile)
                    .unwrap_or_else(|e| panic!("lex failed for {name} in {profile:?}: {e:?}"));
                let mut prog = aoclang_core::parser::parse_with_profile(&tokens, profile)
                    .unwrap_or_else(|e| panic!("parse failed for {name} in {profile:?}: {e:?}"));
                let graph = aoclang_core::module_graph::load_module_graph_with_options(
                    &mut prog, &opts, None,
                )
                .unwrap_or_else(|e| panic!("graph failed for {name} in {profile:?}: {e:?}"));
                aoclang_core::infer::analyze_with_options(&prog, &opts, &graph).unwrap_or_else(
                    |e| {
                        panic!(
                            "builtin_types entry `{name}` rejected by compiler in {profile:?}: {e:?}\nsrc:\n{src}"
                        )
                    },
                );
            }
        }
    }
}
