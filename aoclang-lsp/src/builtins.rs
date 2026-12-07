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
    }
    if opts.profile == CompileProfile::Aoc {
        names.extend_from_slice(AOC_PRELUDE);
    }
    names.into_iter().map(builtin_entry).collect()
}

pub fn lookup_builtin(name: &str, opts: &CompileOptions) -> Option<BuiltinEntry> {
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
        "import" if is_core => Some((
            "keyword import",
            "Imports a local `.aoc` module (`./foo`) or external package (`std::`, `rust::`, `c::`, `cpp::`).",
        )),
        "pub" if is_core => Some((
            "keyword pub",
            "Marks a function, struct, enum, const, type alias, or import as public.",
        )),
        "struct" if is_core => Some(("keyword struct", "Declares a nominal struct type.")),
        "enum" if is_core => Some((
            "keyword enum",
            "Declares a nominal tagged union / enum type.",
        )),
        "impl" if is_core => Some(("keyword impl", "Defines methods on a `struct` or `enum`.")),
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
        "type" if is_core => Some((
            "keyword type",
            "Declares a type alias (`type Name = Target`).",
        )),
        "as" if is_core => Some((
            "keyword as",
            "Explicit primitive/pointer cast or import alias.",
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

pub fn members_for_type(ty: &Type) -> Vec<MemberEntry> {
    match ty {
        Type::List(_) => vec![
            m(
                "append",
                "fn(x)",
                "Appends element `x` to the list in place.",
            ),
            m(
                "pop",
                "fn([idx]) -> T",
                "Removes and returns the last element or element at `idx`.",
            ),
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
            m("map", "fn(f) -> List<U>", "Maps `f` over every element."),
            m(
                "filter",
                "fn(pred) -> List<T>",
                "Keeps elements matching `pred`.",
            ),
            m("extend", "fn(xs)", "Appends all elements of `xs` in place."),
            m("to_set", "fn() -> Set<T>", "Converts to `Set<T>`."),
            m("to_list", "fn() -> List<T>", "Returns a shallow copy."),
            m(
                "join",
                "fn([sep=\"\"]) -> Str",
                "Joins elements into a string.",
            ),
            m("count", "fn(x) -> Int", "Counts occurrences of `x`."),
            m(
                "count_if",
                "fn(pred) -> Int",
                "Counts elements matching `pred`.",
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
                "find",
                "fn(pred) -> T?",
                "First matching element or `null`.",
            ),
            m(
                "fold",
                "fn(init, f) -> A",
                "Left fold `f(acc, x)` from `init`.",
            ),
            m(
                "reduce",
                "fn(f, init) -> A",
                "Left fold `f(acc, x)` taking `f` first.",
            ),
            m("insert", "fn(idx, x)", "Inserts `x` at index `idx`."),
            m("remove", "fn(x)", "Removes first occurrence of `x`."),
            m("reverse", "fn()", "Reverses in place."),
            m(
                "enumerate",
                "fn() -> List<(Int, T)>",
                "Pairs `(index, element)`.",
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
            m("index", "fn(x) -> Int", "Index of first `x`, or `-1`."),
            m("indices", "fn() -> List<Int>", "Indices `0..len`."),
            m(
                "partition",
                "fn(pred) -> (List<T>, List<T>)",
                "Splits into `(matching, non_matching)`.",
            ),
            m(
                "nums",
                "fn() -> List<Int>",
                "Parses all signed ints (on `List<Str>`).",
            ),
        ],
        Type::Str | Type::StrSlice => vec![
            m("lines", "fn() -> List<Str>", "Splits text into lines."),
            m("nums", "fn() -> List<Int>", "Extracts all signed integers."),
            m(
                "split",
                "fn([sep]) -> List<Str>",
                "Splits by `sep` or whitespace.",
            ),
            m(
                "blocks",
                "fn() -> List<List<Str>>",
                "Splits paragraphs separated by blank lines.",
            ),
            m("words", "fn() -> List<Str>", "Splits on whitespace."),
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
        ],
        Type::Dict(_, _) => vec![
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
            m(
                "most_common",
                "fn([k]) -> List<(K, Int)>",
                "Entries sorted by descending frequency.",
            ),
            m(
                "least_common",
                "fn([k]) -> List<(K, Int)>",
                "Entries sorted by ascending frequency.",
            ),
        ],
        Type::Set(_) => vec![
            m("add", "fn(x)", "Adds `x` to the set."),
            m("discard", "fn(x)", "Removes `x` if present."),
            m("remove", "fn(x)", "Removes `x` (fails if absent)."),
            m("extend", "fn(xs)", "Adds all items from `xs`."),
            m("to_list", "fn() -> List<T>", "Sorted list of elements."),
            m("to_set", "fn() -> Set<T>", "Returns a copy."),
            m("map", "fn(f) -> List<U>", "Maps `f` in sorted order."),
            m(
                "filter",
                "fn(pred) -> Set<T>",
                "Filters elements matching `pred`.",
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
                "find",
                "fn(pred) -> T?",
                "Smallest matching element or `null`.",
            ),
        ],
        Type::Grid => vec![
            f("w", "Int", "Grid width in columns."),
            f("h", "Int", "Grid height in rows."),
            f("rows", "List<List<Char>>", "Grid rows."),
            m(
                "in_bounds",
                "fn(pos) -> Bool",
                "True if `(x, y)` is inside the grid.",
            ),
            m(
                "find",
                "fn(ch) -> (Int, Int)?",
                "First coordinates of `ch`.",
            ),
            m(
                "find_all",
                "fn(ch) -> List<(Int, Int)>",
                "All coordinates equal to `ch`.",
            ),
            m(
                "neighbors4",
                "fn(pos) -> List<(Int, Int)>",
                "4-connected neighbors inside bounds.",
            ),
            m(
                "neighbors8",
                "fn(pos) -> List<(Int, Int)>",
                "8-connected neighbors inside bounds.",
            ),
            m("rotate_cw", "fn() -> Grid", "Rotates grid 90° clockwise."),
            m(
                "rotate_ccw",
                "fn() -> Grid",
                "Rotates grid 90° counter-clockwise.",
            ),
            m("flip_h", "fn() -> Grid", "Flips grid horizontally."),
            m("flip_v", "fn() -> Grid", "Flips grid vertically."),
            m("transpose", "fn() -> Grid", "Transposes rows and columns."),
            m("count", "fn(ch) -> Int", "Counts cells equal to `ch`."),
        ],
        Type::Bytes => vec![
            m("len", "fn() -> usize", "Number of bytes."),
            m("is_empty", "fn() -> Bool", "True if length is 0."),
            m(
                "as_slice",
                "fn() -> &[u8]",
                "Borrowed immutable byte slice.",
            ),
            m("push", "fn(b: u8)", "Appends one byte."),
            m("get", "fn(idx) -> u8?", "Returns byte at `idx` or `null`."),
        ],
        Type::Slice { .. } | Type::Array { .. } => vec![
            m("len", "fn() -> usize", "Element count."),
            m("is_empty", "fn() -> Bool", "True if empty."),
            m(
                "get",
                "fn(idx) -> T?",
                "Safe indexed lookup returning `T?`.",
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
        Type::Ptr { .. } => vec![
            m("is_null", "fn() -> Bool", "True if pointer is null."),
            m("add", "fn(n) -> Self", "Unsafe pointer arithmetic (+n)."),
            m("sub", "fn(n) -> Self", "Unsafe pointer arithmetic (-n)."),
            m("offset", "fn(n) -> Self", "Unsafe signed pointer offset."),
            m("read", "fn() -> T", "Unsafe dereference read."),
            m("read_unaligned", "fn() -> T", "Unsafe unaligned read."),
            m("read_volatile", "fn() -> T", "Unsafe volatile read."),
            m("write", "fn(val: T)", "Unsafe dereference write."),
            m("write_unaligned", "fn(val: T)", "Unsafe unaligned write."),
            m("write_volatile", "fn(val: T)", "Unsafe volatile write."),
            m("cast", "fn() -> *const/*", "Casts pointer target type."),
            m(
                "as_ref",
                "fn() -> T?",
                "Unsafe conversion to optional value.",
            ),
        ],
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
        Type::AABox(_) => vec![
            f("area", "Int", "Area (2D) or surface/extent."),
            f("volume", "Int", "Volume (3D)."),
            m("contains", "fn(pt) -> Bool", "True if point is inside box."),
            m("overlaps", "fn(other) -> Bool", "True if boxes intersect."),
            m("corners", "fn() -> List<(Int, Int)>", "Corner coordinates."),
        ],
        Type::RectIndex => vec![
            m("area", "fn(rect) -> Int", "Area of rectangle."),
            m("corners", "fn() -> List<(Int, Int)>", "Indexed corners."),
        ],
        t if t.is_signed_int() => vec![
            m("div_trunc", "fn(b) -> Self", "Truncating integer division."),
            m("rem_trunc", "fn(b) -> Self", "Truncating remainder."),
            m("checked_add", "fn(b) -> Self?", "Checked addition."),
            m("checked_sub", "fn(b) -> Self?", "Checked subtraction."),
            m("checked_mul", "fn(b) -> Self?", "Checked multiplication."),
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
        t if t.is_unsigned_int() => vec![
            m("checked_add", "fn(b) -> Self?", "Checked addition."),
            m("checked_sub", "fn(b) -> Self?", "Checked subtraction."),
            m("checked_mul", "fn(b) -> Self?", "Checked multiplication."),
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
            "Converts integer or string to `Float`.",
        ),
        "abs" => ("fn abs(x) -> T", "Absolute value."),
        "min" => (
            "fn min(a, b, ...) | min(seq)",
            "Minimum of arguments or sequence.",
        ),
        "max" => (
            "fn max(a, b, ...) | max(seq)",
            "Maximum of arguments or sequence.",
        ),
        "sign" => ("fn sign(x) -> Int", "Sign of `x` (`-1`, `0`, or `1`)."),
        "isqrt" => (
            "fn isqrt(n) -> Int",
            "Integer square root (`floor(sqrt(n))`).",
        ),
        "divmod" => (
            "fn divmod(a, b) -> (Int, Int)",
            "Quotient and remainder pair `(a // b, a % b)`.",
        ),
        "gcd" => ("fn gcd(a, b) -> Int", "Greatest common divisor."),
        "lcm" => ("fn lcm(a, b) -> Int", "Least common multiple."),
        "clamp" => ("fn clamp(x, lo, hi) -> T", "Clamps `x` to `[lo, hi]`."),
        "len" => (
            "fn len(x) -> Int",
            "Length of list, string, dict, set, bytes, grid, or rect.",
        ),
        "fail" => ("fn fail(msg) -> !", "Aborts execution with message `msg`."),
        "sqrt" => ("fn sqrt(x) -> Float", "Square root."),
        "floor" => ("fn floor(x) -> Int", "Largest integer <= `x`."),
        "ceil" => ("fn ceil(x) -> Int", "Smallest integer >= `x`."),
        "round" => ("fn round(x) -> Int", "Rounds `x` to nearest integer."),
        "str" => ("fn str(x) -> Str", "Formats value as `Str`."),
        "list" => (
            "fn list(iter) -> List<T>",
            "Materializes sequence/range/set into a `List<T>`.",
        ),
        "set" => (
            "fn set(iter) -> Set<T>",
            "Constructs a `Set<T>` from an iterable.",
        ),
        "range" => (
            "fn range([start,] stop [, step]) -> List<Int>",
            "Integer range list.",
        ),
        "repeat" => (
            "fn repeat(val, count) -> List<T>",
            "List of `count` copies of `val`.",
        ),
        "print" => ("fn print(args...)", "Prints values to stdout."),
        "dbg" => (
            "fn dbg(args...) -> T",
            "Debug-prints values with source location and returns last value.",
        ),
        "tap" => (
            "fn tap(val, fn) -> T",
            "Calls `fn(val)` for side effects and returns `val`.",
        ),
        "sum" => ("fn sum(iter) -> T", "Sum of elements."),
        "prod" => ("fn prod(iter) -> T", "Product of elements."),
        "sorted" => (
            "fn sorted(iter, [key=...], [reverse=false]) -> List<T>",
            "Returns a new sorted list.",
        ),
        "sorted!" => (
            "fn sorted!(list, [key=...], [reverse=false])",
            "Sorts a list in place.",
        ),
        "reversed" => (
            "fn reversed(seq) -> List<T>",
            "Returns elements in reverse order.",
        ),
        "zip" => (
            "fn zip(a, b) -> List<(A, B)>",
            "Zips two sequences into pairs.",
        ),
        "pairs" => (
            "fn pairs(seq) -> List<(T, T)>",
            "Adjacent pairs `(seq[i], seq[i+1])`.",
        ),
        "triples" => ("fn triples(seq) -> List<(T, T, T)>", "Adjacent triples."),
        "count_by" => (
            "fn count_by(iter, [key]) -> Dict<K, Int>",
            "Frequency histogram.",
        ),
        "group_by" => (
            "fn group_by(iter, key) -> Dict<K, List<T>>",
            "Groups elements by key.",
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
            "fn find(iter, pred) -> T?",
            "First matching element or `null`.",
        ),
        "all" => (
            "fn all(iter, [pred]) -> Bool",
            "True if all elements are truthy / satisfy `pred`.",
        ),
        "any" => (
            "fn any(iter, [pred]) -> Bool",
            "True if any element is truthy / satisfies `pred`.",
        ),
        "mean" => ("fn mean(nums) -> Float", "Arithmetic mean."),
        "median" => ("fn median(nums) -> Float", "Median value."),
        "cumsum" => ("fn cumsum(nums) -> List<T>", "Prefix sums."),
        "diff" => (
            "fn diff(nums) -> List<T>",
            "Adjacent differences `xs[i+1] - xs[i]`.",
        ),
        "bsearch" => (
            "fn bsearch(lo, hi, pred) -> Int?",
            "Binary search on `[lo, hi)`.",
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
        "count" => ("fn count(seq, val) -> Int", "Counts occurrences of `val`."),
        "most_common" => (
            "fn most_common(seq_or_dict, [k]) -> List<(K, Int)>",
            "Most frequent items.",
        ),
        "least_common" => (
            "fn least_common(seq_or_dict, [k]) -> List<(K, Int)>",
            "Least frequent items.",
        ),
        "input" => (
            "fn input([year, day]) -> Str",
            "Reads Advent of Code puzzle input.",
        ),
        "Grid" => ("fn Grid(lines_or_str) -> Grid", "2D character grid."),
        "RectIndex" => (
            "fn RectIndex(points) -> RectIndex",
            "Prefix-sum/index structure for rectangle queries.",
        ),
        "Rectangle" | "Rect" => (
            "fn Rectangle(a, b) -> Rectangle",
            "Axis-aligned 2D rectangle.",
        ),
        "Box" => ("fn Box(a, b) -> Box", "Axis-aligned 3D box."),
        "bbox" => (
            "fn bbox(points) -> Rectangle | Box",
            "Bounding box of points.",
        ),
        "Segment" => ("fn Segment(a, b) -> Segment", "Line segment."),
        "Ray" => ("fn Ray(origin, dir) -> Ray", "Geometric ray."),
        "ray_through" => (
            "fn ray_through(a, b) -> Ray",
            "Ray starting at `a` through `b`.",
        ),
        "Line" => ("fn Line(a, b) -> Line", "Infinite line."),
        "Circle" => ("fn Circle(center, r) -> Circle", "2D circle."),
        "Sphere" => ("fn Sphere(center, r) -> Sphere", "3D sphere."),
        "intersects" => (
            "fn intersects(a, b) -> Bool",
            "Tests geometric intersection.",
        ),
        "intersect" => ("fn intersect(a, b)", "Computes intersection point/region."),
        "bfs" => ("fn bfs(start, neighbors, [goal])", "Breadth-first search."),
        "bfs_multi" => ("fn bfs_multi(starts, neighbors)", "Multi-source BFS."),
        "dfs" => ("fn dfs(start, neighbors)", "Depth-first search."),
        "path" => (
            "fn path(start, goal, neighbors) -> List<N>?",
            "Shortest unweighted path.",
        ),
        "dijkstra" => (
            "fn dijkstra(start, step, [goal])",
            "Dijkstra shortest distances/path.",
        ),
        "dijkstra_path" => (
            "fn dijkstra_path(start, goal, step)",
            "Shortest weighted path.",
        ),
        "dijkstra_best" => ("fn dijkstra_best(start, goal, step)", "Best cost and path."),
        "astar" => ("fn astar(start, goal, step, heuristic)", "A* search."),
        "components" => (
            "fn components(nodes, neighbors) -> List<List<N>>",
            "Connected components.",
        ),
        "toposort" => ("fn toposort(nodes, edges) -> List<N>?", "Topological sort."),
        "fixpoint" => (
            "fn fixpoint(start, step) -> (T, Int)",
            "Iterates until value stops changing.",
        ),
        "cycle" => (
            "fn cycle(start, step) -> (Int, Int)",
            "Floyd/Brent cycle detection `(mu, lambda)`.",
        ),
        "crt" => (
            "fn crt(congruences) -> (Int, Int)?",
            "Chinese Remainder Theorem.",
        ),
        "solve" => (
            "fn solve(A, b) -> List<Float>?",
            "Solves linear system `A x = b`.",
        ),
        "extrapolate" => (
            "fn extrapolate(seq, steps) -> Int",
            "Polynomial difference extrapolation.",
        ),
        "DIRS4" => (
            "const DIRS4: List<(Int, Int)>",
            "4 cardinal directions `[(0,-1), (1,0), (0,1), (-1,0)]`.",
        ),
        "DIRS8" => (
            "const DIRS8: List<(Int, Int)>",
            "8 cardinal + diagonal directions.",
        ),
        "NORTH" | "EAST" | "SOUTH" | "WEST" => {
            ("const (Int, Int)", "Cardinal unit direction vector.")
        }
        "LEFT" | "RIGHT" | "FORWARD" | "BACK" => ("const", "Relative direction constant."),
        _ => ("builtin", "Built-in aoclang function or constant."),
    };
    BuiltinEntry {
        name,
        signature,
        doc,
        is_const,
    }
}
