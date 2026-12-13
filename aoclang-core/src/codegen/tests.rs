use super::generate;
use crate::{infer, lexer, parser};

fn generated(text: &str) -> String {
    let tokens = lexer::lex(text).expect("лексика без ошибок");
    let program = parser::parse(&tokens).expect("разбор без синтаксических ошибок");
    let analysis = infer::analyze(&program).expect("вывод типов без ошибок");
    generate("day01", &program, &analysis)
}

/// Значащие строки сгенерированного кода: без заголовка блока и атрибутов.
fn lines(text: &str) -> Vec<String> {
    generated(text)
        .lines()
        .filter(|line| !line.starts_with("//") && !line.starts_with("#["))
        .map(str::to_string)
        .collect()
}

/// Строки `expected` идут подряд где-то в коде программы.
fn assert_contains(text: &str, expected: &[&str]) {
    let all = lines(text);
    let trimmed: Vec<&str> = all.iter().map(|line| line.trim()).collect();
    assert!(
        trimmed
            .windows(expected.len())
            .any(|window| window == expected),
        "нет фрагмента {expected:?} в:\n{}",
        all.join("\n")
    );
}

fn assert_absent(text: &str, fragment: &str) {
    let code = generated(text);
    assert!(
        !code.contains(fragment),
        "не ожидается {fragment:?} в:\n{code}"
    );
}

const SMALL: &str = "common:\n    n = 5\n\npart1:\n    print(n * 2)\n";

#[test]
fn a_small_program_in_full() {
    let allow = "#[allow(unused_mut, unused_variables, unused_assignments, unused_parens, \
     unused_braces, unreachable_code, non_snake_case, dead_code, arithmetic_overflow, clippy::all)]";
    let expected = format!(
        r#"// aoclang: блок «day01», сгенерировано макросом aoc!
const AOC_NAME: &str = "day01";
#[derive(Clone)]
#[allow(non_snake_case, dead_code)]
struct AocCommon {{
    c_n: i64,
}}

{allow}
fn aoc_common() -> AocCommon {{
    let mut c = AocCommon {{
        c_n: 0,
    }};
    c.c_n = 5i64;
    c
}}

{allow}
fn aoc_part1(__ctx: &mut AocCommon) {{
    aoclang::print(&[&((__ctx.c_n * 2i64))]);
}}

{allow}
fn main() {{
    aoclang::rt::set_program(AOC_NAME);
    let _aoc_vis_flush = aoclang::vis::FlushGuard;
    let __common = aoc_common();
    aoclang::rt::run_part(&__common, "part1", 1, aoc_part1);
}}
"#
    );
    assert_eq!(generated(SMALL), expected);
}

#[test]
fn calls_are_evaluated_left_to_right_into_temporaries() {
    let text = "part1:\n    fn f(a, b):\n        return a + b\n    fn g(x):\n        return x * 2\n    print(f(g(1), g(2)))\n";
    assert_contains(
        text,
        &[
            "fn aoc_part1(__ctx: &mut AocCommon) {",
            "let mut __t1 = aoc_fn_part1_g(1i64);",
            "let mut __t2 = aoc_fn_part1_g(2i64);",
            "let mut __t3 = aoc_fn_part1_f(__t1, __t2);",
            "aoclang::print(&[&(__t3)]);",
            "}",
        ],
    );
}

#[test]
fn a_checked_optional_is_unwrapped_and_null_is_none() {
    let text = "part1:\n    p = null\n    if p != null:\n        print(p + 1)\n    q = p\n";
    assert_contains(
        text,
        &[
            "let mut v_p: Option<i64> = None;",
            "let mut v_q: Option<i64> = None;",
            "v_p = None::<i64>;",
            "if v_p.is_some() {",
            "aoclang::print(&[&(((*v_p.as_ref().unwrap()) + 1i64))]);",
            "}",
            "v_q = v_p;",
        ],
    );
    // после присваивания значения имя обозначает само значение
    let text = "part1:\n    p = null\n    p = 3\n    print(p + 1)\n";
    assert_contains(
        text,
        &[
            "v_p = Some(3i64);",
            "aoclang::print(&[&(((*v_p.as_ref().unwrap()) + 1i64))]);",
        ],
    );
    // значение без «может отсутствовать» никогда не равно null
    let text = "part1:\n    x = 1\n    if x == null:\n        print(1)\n";
    assert!(lines(text).contains(&"    if { let _ = &v_x; false } {".to_string()));
}

#[test]
fn only_functions_reading_common_get_the_hidden_parameter() {
    let text = "common:\n    base = 10\n    fn uses():\n        return base\n    fn plain(x):\n        return x\n\npart1:\n    print(uses() + plain(1))\n";
    assert_contains(
        text,
        &[
            "fn aoc_fn_common_uses(__ctx: &AocCommon) -> i64 {",
            "return __ctx.c_base;",
        ],
    );
    assert_contains(
        text,
        &[
            "fn aoc_fn_common_plain(mut v_x: i64) -> i64 {",
            "return v_x;",
        ],
    );
    assert_contains(
        text,
        &[
            "let mut __t1 = aoc_fn_common_uses(__ctx);",
            "let mut __t2 = aoc_fn_common_plain(1i64);",
            "aoclang::print(&[&((__t1 + __t2))]);",
        ],
    );
}

#[test]
fn a_part_assigns_to_its_own_copy_of_a_common_variable() {
    let text = "common:\n    base = 10\n\npart2:\n    base = 100\n    print(base)\n";
    assert_contains(
        text,
        &[
            "fn aoc_part2(__ctx: &mut AocCommon) {",
            "__ctx.c_base = 100i64;",
            "aoclang::print(&[&__ctx.c_base]);",
        ],
    );
    assert_absent(text, "let mut v_base");
}

#[test]
fn for_range_evaluates_bounds_once_and_steps_before_the_body() {
    let text = "part1:\n    n = 3\n    for i in range(n - 1, n + 1):\n        print(i)\n";
    assert_contains(
        text,
        &[
            "let __t1 = (v_n - 1i64);",
            "let __t2 = (v_n + 1i64);",
            "for __t3 in (__t1..__t2) {",
            "scoped_1_i = __t3;",
            "aoclang::print(&[&scoped_1_i]);",
            "}",
        ],
    );
    let text = "part1:\n    for i in range(3):\n        pass\n";
    assert_contains(text, &["let __t1 = 0i64;", "let __t2 = 3i64;"]);
}

#[test]
fn division_remainder_and_powers_are_checked_calls() {
    let text = "part1:\n    x = -7\n    print(x / 2, x % 3, x ** 2, 7.5 / 2, x * 2 - 1)\n";
    assert_contains(
        text,
        &[
            "aoclang::print(&[&(aoclang::rt::idiv(v_x, 2i64, 3)), &(aoclang::rt::imod(v_x, 3i64, 3)), \
             &(aoclang::rt::ipow(v_x, 2i64, 3)), &(aoclang::rt::fdiv(7.5f64, 2f64, 3)), &(((v_x * 2i64) - 1i64))]);",
        ],
    );
    // литерал подстраивается под дробного соседа
    let text = "part1:\n    x = 1.5 + 1\n    print(x)\n";
    assert_contains(text, &["let mut v_x: f64 = 0.0;", "v_x = (1.5f64 + 1f64);"]);
    // возведение в степень сильнее унарного минуса
    let text = "part1:\n    print(-2 ** 2)\n";
    assert_contains(
        text,
        &["aoclang::print(&[&((-aoclang::rt::ipow(2i64, 2i64, 2)))]);"],
    );
}

#[test]
fn strings_are_joined_repeated_and_owned() {
    let text = "part1:\n    s = \"ab\" * 3 ++ \"c\"\n    t = \"x\" + s\n    print(t)\n";
    assert_contains(
        text,
        &[
            "v_s = aoclang::rt::str_add(aoclang::rt::repeat_str_at(&(String::from(\"ab\")), 3i64, 2), \
             &(String::from(\"c\")));",
            "v_t = aoclang::rt::str_add(String::from(\"x\"), &v_s);",
        ],
    );
    // строка печатается по ссылке, без копирования
    assert_absent(text, "v_t.clone()");
}

#[test]
fn assert_with_a_comparison_keeps_both_operands_for_the_message() {
    let text =
        "part1:\n    a = 1\n    b = 2\n    assert a == b\n    assert a > 0\n    assert a == null\n";
    assert_contains(
        text,
        &[
            "if !(v_a == v_b) {",
            "aoclang::rt::assert_failed(4, || format!(\"{} == {}\", aoclang::to_str(&v_a), \
             aoclang::to_str(&v_b)));",
            "}",
            "if !(v_a > 0i64) {",
            "aoclang::rt::assert_failed(5, || format!(\"{} > {}\", aoclang::to_str(&v_a), \
             aoclang::to_str(&0i64)));",
            "}",
            "if !(false) {",
            "aoclang::rt::assert_failed(6, || format!(\"{} == {}\", aoclang::to_str(&v_a), aoclang::to_str(&None::<()>)));",
        ],
    );
}

#[test]
fn the_right_side_of_and_is_evaluated_lazily() {
    let text = "part1:\n    a = 1\n    fn f(x):\n        return x * 2\n    if a == 1 and f(a) == 2:\n        print(a)\n";
    assert_contains(
        text,
        &[
            "if ((v_a == 1i64) && {",
            "let mut __t1 = aoc_fn_part1_f(v_a);",
            "(__t1 == 2i64)",
            "}) {",
            "aoclang::print(&[&v_a]);",
        ],
    );
}

#[test]
fn parts_run_by_number_and_only_those_that_exist() {
    let text = "part2:\n    print(2)\n";
    let code = generated(text);
    assert!(code.contains("fn aoc_part2("));
    assert!(code.contains("aoclang::rt::run_part(&__common, \"part2\", 2, aoc_part2);"));
    assert_absent(text, "aoc_part1");
    // порядок запуска — по номеру, а не по порядку в тексте
    let text = "part2:\n    print(2)\n\npart1:\n    print(1)\n";
    let code = generated(text);
    let first = code.find("\"part1\", 1, aoc_part1)").expect("есть part1");
    let second = code.find("\"part2\", 2, aoc_part2)").expect("есть part2");
    assert!(first < second, "{code}");
}

#[test]
fn a_function_that_can_return_nothing_is_optional() {
    let text = "part1:\n    fn pick(n):\n        if n > 0:\n            return n\n        return null\n    print(pick(3))\n    print(pick(0))\n";
    assert_contains(
        text,
        &[
            "fn aoc_fn_part1_pick(mut v_n: i64) -> Option<i64> {",
            "if (v_n > 0i64) {",
            "return Some(v_n);",
            "}",
            "return None;",
        ],
    );
}

#[test]
fn containers_are_passed_by_how_the_function_uses_them() {
    let text = "part1:\n    fn push(xs):\n        xs.append(1)\n    fn size(xs):\n        return len(xs)\n    xs = [1]\n    push(xs)\n    print(size(xs))\n";
    assert_contains(
        text,
        &[
            "fn aoc_fn_part1_push(v_xs: &mut Vec<i64>) {",
            "(*v_xs).push(1i64);",
        ],
    );
    assert_contains(
        text,
        &[
            "fn aoc_fn_part1_size(v_xs: &Vec<i64>) -> i64 {",
            "let mut __t1 = ((*v_xs).len() as i64);",
            "return __t1;",
        ],
    );
    assert_contains(
        text,
        &[
            "aoc_fn_part1_push(&mut v_xs);",
            "let mut __t1 = aoc_fn_part1_size(&v_xs);",
        ],
    );
}

#[test]
fn a_comprehension_is_a_loop_with_an_accumulator() {
    let text = "part1:\n    xs = [1, 2]\n    ys = [x * 2 for x in xs if x > 1]\n";
    assert_contains(
        text,
        &[
            "v_xs = vec![1i64, 2i64];",
            "let mut __t1: Vec<i64> = Vec::new();",
            "let mut __t2: usize = 0;",
            "while __t2 < v_xs.len() {",
            "scoped_1_x = v_xs[__t2];",
            "__t2 += 1;",
            "if (scoped_1_x > 1i64) {",
            "__t1.push((scoped_1_x * 2i64));",
            "}",
            "}",
            "v_ys = __t1;",
        ],
    );
}

#[test]
fn lambdas_are_closures_with_reference_parameters() {
    let text = "part1:\n    print([1].map(x => x + 1))\n";
    assert_contains(
        text,
        &[
            "let mut __t1 = aoclang::seq::map(&(vec![1i64]), |v_x: &i64| {",
            "((*v_x) + 1i64)",
            "});",
            "aoclang::print(&[&(__t1)]);",
        ],
    );
}

#[test]
fn writing_into_a_dictionary_binds_key_and_value_first() {
    let text = "part1:\n    m = {\"a\": 1}\n    m[\"b\"] = m[\"a\"] + 1\n";
    assert_contains(
        text,
        &[
            "let mut __t1 = String::from(\"b\");",
            "let mut __t2 = ((*aoclang::rt::dict_at(&v_m, &(String::from(\"a\")), 3)) + 1i64);",
            "aoclang::rt::dict_insert(&mut v_m, __t1, __t2);",
        ],
    );
}

#[test]
fn earlier_operands_are_materialized_before_later_side_effects() {
    let text = "part1:\n    xs = [2, 4]\n    print(xs[0] + xs.pop(0))\n";
    let code = generated(text);
    let read_pos = code
        .find("aoclang::rt::at(&v_xs, 0i64, 3)")
        .expect("чтение xs[0]");
    let pop_pos = code
        .find("aoclang::seq::pop_at(&mut v_xs, Some(0i64), 3)")
        .expect("вызов pop");
    assert!(read_pos < pop_pos, "xs[0] должен читаться до pop:\n{code}");

    let text = "part1:\n    xs = [2, 4]\n    print(xs[1], xs.pop(0))\n";
    let code = generated(text);
    let read_pos = code
        .find("aoclang::rt::at(&v_xs, 1i64, 3)")
        .expect("чтение xs[1]");
    let pop_pos = code
        .find("aoclang::seq::pop_at(&mut v_xs, Some(0i64), 3)")
        .expect("вызов pop");
    assert!(read_pos < pop_pos, "xs[1] должен читаться до pop:\n{code}");

    // литералы списков, словарей, срезы и индексация тоже материализуют левые операнды до побочных эффектов
    let text = "part1:\n    xs = [2, 4]\n    ys = [xs[0], xs.pop(0)]\n    m = {xs[0]: xs.pop(0)}\n    print(ys, m)\n";
    let code = generated(text);
    assert!(
        code.contains("let mut __t2 = (*aoclang::rt::at(&v_xs, 0i64, 3));"),
        "элемент списка должен замораживаться до pop:\n{code}"
    );
    assert!(
        code.contains("let mut __t4 = (*aoclang::rt::at(&v_xs, 0i64, 4));"),
        "ключ словаря должен замораживаться до pop:\n{code}"
    );

    // чистые выражения без побочных эффектов не плодят лишних временных переменных
    let text = "part1:\n    xs = [2, 4]\n    print(xs[0] + xs[1])\n";
    assert_absent(text, "let mut __t");
}

#[test]
fn mutating_index_freezes_index_before_later_arguments() {
    let text = "common:\n    idx = [0]\n    fn bump():\n        idx[0] += 1\n        return 99\n\npart1:\n    groups = [[1], [2]]\n    groups[idx[0]].append(bump())\n";
    let code = generated(text);
    let idx_pos = code
        .find("let mut __t1 = (*aoclang::rt::at(&__ctx.c_idx, 0i64, 9));")
        .expect("индекс заморожен");
    let bump_pos = code.find("aoc_fn_common_bump(__ctx)").expect("вызов bump");
    assert!(
        idx_pos < bump_pos,
        "индекс должен замораживаться до bump():\n{code}"
    );

    // изменяемый параметр-элемент сохраняет место и замораживает индекс до правого аргумента
    let text = "common:\n    idx = [0]\n    fn bump():\n        idx[0] += 1\n        return 99\n    fn push_val(xs, v):\n        xs.append(v)\n\npart1:\n    groups = [[1], [2]]\n    push_val(groups[idx[0]], bump())\n";
    let code = generated(text);
    let idx_pos = code
        .find("let mut __t1 = (*aoclang::rt::at(&__ctx.c_idx, 0i64, 11));")
        .expect("индекс заморожен");
    let bump_pos = code.find("aoc_fn_common_bump(__ctx)").expect("вызов bump");
    assert!(
        idx_pos < bump_pos,
        "индекс в mut-аргументе должен замораживаться до bump():\n{code}"
    );
    assert!(
        code.contains(
            "aoc_fn_common_push_val(&mut *aoclang::rt::at_mut(&mut v_groups, __t1, 11), __t2);"
        ),
        "mut-параметр передаётся по изменяемой ссылке с замороженным индексом:\n{code}"
    );
}

#[test]
fn aug_assign_evaluates_index_once_and_reads_before_rhs() {
    let text = "part1:\n    xs = [10, 30]\n    indices = [1, 0]\n    xs[indices.pop()] += 5\n";
    let code = generated(text);
    assert_eq!(
        code.matches("v_indices.pop()").count(),
        1,
        "indices.pop() должен вычисляться ровно один раз:\n{code}"
    );
    assert!(code.contains("aoclang::rt::at(&v_xs,"));
    assert!(code.contains("aoclang::rt::at_mut(&mut v_xs,"));

    let text = "part1:\n    xs = [10, 20]\n    xs[0] += xs.pop()\n";
    let code = generated(text);
    let read_pos = code.find("aoclang::rt::at(&v_xs,").expect("чтение до pop");
    let pop_pos = code.find("v_xs.pop()").expect("вызов pop");
    let write_pos = code
        .find("aoclang::rt::at_mut(&mut v_xs,")
        .expect("запись после pop");
    assert!(
        read_pos < pop_pos && pop_pos < write_pos,
        "порядок чтение -> pop -> запись:\n{code}"
    );

    // вложенная индексация словаря и списка в +=
    let text = "part1:\n    m = {\"a\": [10, 20]}\n    ks = [\"a\"]\n    m[ks.pop()][1] += 5\n";
    let code = generated(text);
    assert_eq!(
        code.matches("v_ks.pop()").count(),
        1,
        "ks.pop() должен вычисляться ровно один раз:\n{code}"
    );
    assert!(code.contains("aoclang::rt::dict_at(&v_m,"));
    assert!(code.contains("aoclang::rt::dict_at_mut(&mut v_m,"));
    assert!(code.contains("aoclang::rt::at_mut(&mut *aoclang::rt::dict_at_mut("));
}

#[test]
fn chained_comparison_short_circuits_tail_operands() {
    let text = "part1:\n    xs = [1]\n    print(3 < 2 < xs.pop())\n";
    let code = generated(text);
    let first_cmp = code
        .find("if !((&__t2) < (&__t3)) { break '__cmp1 false; }")
        .expect("короткое замыкание через плоский блок");
    let pop_pos = code.find("v_xs.pop()").expect("pop внутри ленивого блока");
    assert!(
        first_cmp < pop_pos,
        "xs.pop() должен быть после проверки первого сравнения:\n{code}"
    );
}

#[test]
fn mutating_dict_index_uses_strict_dict_at_mut() {
    let text = "part1:\n    m = {\"a\": [1]}\n    m[\"b\"].append(2)\n";
    let code = generated(text);
    assert!(
        code.contains("aoclang::rt::dict_at_mut(&mut v_m, &(String::from(\"b\")), 3)"),
        "ожидается dict_at_mut:\n{code}"
    );
    assert_absent(text, "or_default");
}

#[test]
fn if_exp_with_null_wraps_non_optional_branch_in_some() {
    let text = "part1:\n    p = 1 if true else null\n    q = null if false else \"ok\"\n    r = \"ok\" if true else null\n    print(p, q, r)\n";
    assert_contains(
        text,
        &[
            "v_p = if true { Some(1i64) } else { None::<i64> };",
            "v_q = if false { None::<String> } else { Some(String::from(\"ok\")) };",
            "v_r = if true { Some(String::from(\"ok\")) } else { None::<String> };",
        ],
    );
}

#[test]
fn stored_lambda_snapshots_loop_vars_common_vars_and_ref_params() {
    // несколько циклов с одинаковым именем переменной: захватывается точное внутреннее имя
    let text = "part1:\n    for s in [\"a\"]:\n        pass\n    for s in [\"x\", \"y\"]:\n        g = k => s + k\n        print(s, g(\"!\"))\n";
    let code = generated(text);
    assert!(
        code.contains("let mut scoped_2_s = (scoped_2_s).clone();"),
        "должна захватываться переменная второго цикла scoped_2_s:\n{code}"
    );
    assert_absent(text, "let mut scoped_1_s = (scoped_1_s).clone()");

    // захват переменных common по значению без заимствования __ctx
    let text = "common:\n    p = 1\n    xs = [10]\n\npart1:\n    g = x => p + xs[0] + x\n    p = 2\n    xs.append(20)\n    print(g(5))\n";
    let code = generated(text);
    assert!(
        code.contains("let mut v_p = (__ctx.c_p).clone();"),
        "снимок common-переменной p:\n{code}"
    );
    assert!(
        code.contains("let mut v_xs = (__ctx.c_xs).clone();"),
        "снимок common-переменной xs:\n{code}"
    );
    assert!(
        code.contains("aoclang::rt::at(&v_xs, 0i64,"),
        "внутри лямбды обращение к локальному снимку v_xs:\n{code}"
    );
    assert_absent(text, "let __ctx = &*__ctx;");

    // захват &mut-параметра функции по значению (снимку)
    let text = "part1:\n    fn f(xs):\n        xs.append(1)\n        g = i => xs[i]\n        xs.append(2)\n        print(g(0), xs)\n    xs = [10]\n    f(xs)\n";
    let code = generated(text);
    assert!(
        code.contains("let mut v_xs = (*v_xs).clone();"),
        "снимок &mut-параметра xs:\n{code}"
    );
    assert!(
        code.contains("aoclang::rt::at(&v_xs, (*v_i),"),
        "внутри лямбды v_xs — владеющий контейнер:\n{code}"
    );
    assert!(
        code.contains("(*v_xs).push(2i64);"),
        "после лямбды параметр xs снова по ссылке:\n{code}"
    );

    // сохранённая лямбда, вызывающая функцию, читающую common
    let text = "common:\n    base = 10\n    fn add_base(x):\n        return base + x\n\npart1:\n    g = x => add_base(x)\n    base = 100\n    print(g(1))\n";
    let code = generated(text);
    assert!(
        code.contains("let mut __ctx = (*__ctx).clone();"),
        "снимок __ctx для вызова функции, читающей common:\n{code}"
    );
    assert!(
        code.contains("aoc_fn_common_add_base((*v_x), &__ctx)"),
        "передача &__ctx внутри сохранённой лямбды:\n{code}"
    );
}

#[test]
fn set_operations_sort_and_float_div_use_runtime_helpers() {
    let text = "part1:\n    a = {1, 2}\n    b = {2, 3}\n    print(a -- b, a & b, a | b, a ^ b)\n    c = a | [4]\n    print(c)\n";
    let code = generated(text);
    assert!(
        code.contains("aoclang::seq::set_exclude(&v_a, &v_b)"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::seq::set_intersect(&v_a, &v_b)"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::seq::set_union(&v_a, &v_b)"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::seq::set_symdiff(&v_a, &v_b)"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::seq::to_set(&aoclang::seq::union("),
        "{code}"
    );

    let text = "part1:\n    xs = [1.5, 0.5]\n    xs.sort()\n    xs.sort(reverse=true)\n    print(xs / 2.0)\n";
    let code = generated(text);
    assert!(
        code.contains("aoclang::seq::sort(&mut v_xs, false);"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::seq::sort(&mut v_xs, true);"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::rt::fdiv((*__item), __scalar, 5)"),
        "{code}"
    );
}

#[test]
fn parenthesized_nested_for_patterns_destructure_tuples_and_dict_values() {
    let text = "part1:\n    for (a, (b, c)) in [(1, (2, 3))]:\n        print(a, b, c)\n    for (k, (s, n)) in {\"k\": (\"hi\", 20)}:\n        print(k, s, n)\n";
    let code = generated(text);
    assert!(
        code.contains("].1.0"),
        "вложенный элемент кортежа .1.0:\n{code}"
    );
    assert!(
        code.contains("].1.1"),
        "вложенный элемент кортежа .1.1:\n{code}"
    );
    assert!(
        code.contains(").0.clone();"),
        "строковое поле значения словаря без лишнего *:\n{code}"
    );
    assert_absent(text, "(*aoclang::rt::dict_at(");
}

#[test]
fn wildcards_skip_declarations_and_emit_underscore_params() {
    let text = concat!(
        "part1:\n",
        "    _ = 1 + 2\n",
        "    a, (_, b) = (10, (20, 30))\n",
        "    for _ in 0..3:\n",
        "        pass\n",
        "    for _, v in {\"k\": 7}:\n",
        "        print(v)\n",
        "    xs = [1, 2]\n",
        "    ys = [x for _ in 0..2 for x in xs]\n",
        "    print(a, b, ys, xs.map(_ => 9), xs.fold(0, (_, x) => x))\n",
    );
    let code = generated(text);
    assert!(code.contains("let _ = (1i64 + 2i64);"), "{code}");
    assert!(code.contains("for _ in ("), "{code}");
    assert!(code.contains("aoclang::rt::dict_at(&"), "{code}");
    assert!(code.contains("|_: &i64|"), "{code}");
    assert!(code.contains("|_: &i64, v_x: &i64|"), "{code}");
    assert_absent(text, "v__");
}

#[test]
fn ranges_emit_direct_loops_in_range_and_range_vec() {
    let text = concat!(
        "part1:\n",
        "    for x in 1..5:\n",
        "        print(x)\n",
        "    for i, x in 5..=8:\n",
        "        print(i, x)\n",
        "    print(3 in 0..5, 5 not in 0..=5)\n",
        "    xs = 0..4\n",
        "    ys = 1..=3\n",
        "    print(xs, ys)\n",
    );
    let code = generated(text);
    assert!(code.contains("for __t3 in (__t1..__t2) {"), "{code}");
    assert!(code.contains("in (__t4..=__t5).enumerate() {"), "{code}");
    assert!(
        code.contains("aoclang::rt::in_range(3i64, 0i64, 5i64, false)"),
        "{code}"
    );
    assert!(
        code.contains("(!aoclang::rt::in_range(5i64, 0i64, 5i64, true))"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::rt::range_vec_at(0i64, 4i64, false, 7)"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::rt::range_vec_at(1i64, 3i64, true, 8)"),
        "{code}"
    );
}

#[test]
fn unwrap_coalesce_and_index_default_are_lazy_and_ordered() {
    let text = concat!(
        "part1:\n",
        "    fn maybe(x):\n",
        "        if x > 0:\n",
        "            return x\n",
        "        return null\n",
        "    fn fallback():\n",
        "        return 99\n",
        "    p = maybe(1)\n",
        "    print(p!)\n",
        "    print(p ?? fallback())\n",
        "    q = p ?? maybe(2)\n",
        "    print(q)\n",
        "    m = {\"a\": 1}\n",
        "    print(m[\"b\", default=fallback()])\n",
        "    m[\"c\", default=0] += 5\n",
        "    m[\"c\", default=0] /= 2\n",
        "    print(m)\n",
    );
    let code = generated(text);
    assert!(code.contains("aoclang::rt::unwrap_opt(v_p, 9)"), "{code}");
    assert!(code.contains("match v_p { Some("), "{code}");
    assert!(code.contains("None => {\n"), "{code}");
    assert!(
        code.contains("(&v_m).get(&(String::from(\"b\"))).cloned();"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::rt::dict_insert(&mut v_m,"),
        "{code}"
    );
    assert!(code.contains("aoclang::rt::idiv("), "{code}");
}

#[test]
fn index_default_releases_map_borrow_before_default_and_rhs() {
    let text = concat!(
        "common:\n",
        "    m = {\"a\": 5}\n",
        "    fn bump():\n",
        "        m[\"x\"] = 99\n",
        "        return len(m)\n",
        "part1:\n",
        "    print(m[\"b\", default=bump()])\n",
        "    m[\"c\", default=bump()] += 10\n",
        "    local = {\"a\": 1}\n",
        "    local[\"b\", default=len(local)] += 10\n",
        "    print(m, local)\n",
    );
    let code = generated(text);
    assert!(!code.contains("dict_get_lazy("), "{code}");
    assert!(!code.contains("dict_entry_mut("), "{code}");
    assert!(
        code.contains("(&__ctx.c_m).get(&(String::from(\"b\"))).cloned();"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::rt::dict_insert(&mut __ctx.c_m,"),
        "{code}"
    );
    assert!(
        code.contains("aoclang::rt::dict_insert(&mut v_local,"),
        "{code}"
    );
}

#[test]
fn null_typed_values_coerce_across_coalesce_match_if_and_calls() {
    let text = concat!(
        "part1:\n",
        "    fn f(x):\n",
        "        return x ?? 5\n",
        "    a = null\n",
        "    b = null\n",
        "    c = a ?? b\n",
        "    d = match 1 {\n",
        "        1 => a,\n",
        "        _ => null,\n",
        "    }\n",
        "    e = a if true else b\n",
        "    g = x => x ?? 5\n",
        "    print(c ?? 5, d ?? 5, e ?? 5, f(a), f(3), g(a), g(3))\n",
    );
    let code = generated(text);
    assert!(code.contains("Some(_) => unreachable!()"), "{code}");
    assert!(code.contains("None::<i64>"), "{code}");
}

#[test]
fn str_plus_char_borrows_converted_char_string() {
    let text = concat!(
        "part1:\n",
        "    c = \"xyz\"[1]\n",
        "    s = \"ab\"\n",
        "    print(s + c)\n",
        "    m = {\"k\": \"\"}\n",
        "    m[\"s\", default=\"\"] += c\n",
        "    print(m)\n",
    );
    let code = generated(text);
    assert!(
        code.contains("aoclang::rt::str_add((v_s).clone(), &(v_c.to_string()))"),
        "{code}"
    );
    assert!(code.contains("&(v_c.to_string()))"), "{code}");
}

#[test]
fn bitwise_ops_and_tuple_coordinate_arithmetic() {
    let text = concat!(
        "part1:\n",
        "    a = (1 << 4) | (3 & 6) ^ 1\n",
        "    b = a >> 1\n",
        "    p = (1, 2) + NORTH * 3\n",
        "    q = 2 * (3, 4, 5) - (1, 1, 1)\n",
        "    print(a, b, p, q)\n",
    );
    let code = generated(text);
    assert!(code.contains("aoclang::rt::ishl(1i64, 4i64, 2)"), "{code}");
    assert!(code.contains("aoclang::rt::ishr(v_a, 1i64, 3)"), "{code}");
    assert!(
        code.contains("((3i64 & 6i64))") || code.contains("(3i64 & 6i64)"),
        "{code}"
    );
    assert!(code.contains("aoclang::grid::north()"), "{code}");
    assert!(code.contains("((__p.0 * __k), (__p.1 * __k))"), "{code}");
    assert!(
        code.contains("((__a.0 - __b.0), (__a.1 - __b.1), (__a.2 - __b.2))"),
        "{code}"
    );
}

#[test]
fn multi_clause_list_set_and_dict_comprehensions() {
    let text = concat!(
        "part1:\n",
        "    pairs_v = [(x, y) for x in 0..3 for y in x..3 if x != y]\n",
        "    uniq = {x + y for x in 0..3 for y in 0..2}\n",
        "    sq = {x: x * x for x in 1..=4 if x % 2 == 0}\n",
        "    print(pairs_v, uniq, sq)\n",
    );
    let code = generated(text);
    assert!(
        code.contains("std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();"),
        "{code}"
    );
    assert!(code.contains(".insert((scoped_"), "{code}");
    assert!(
        code.contains("std::collections::BTreeMap<i64, i64> = std::collections::BTreeMap::new();"),
        "{code}"
    );
    assert!(code.contains(".insert(scoped_"), "{code}");
}

#[test]
fn match_stmt_expr_subjectless_parse_and_loop_control() {
    let text = concat!(
        "part1:\n",
        "    for x in [1, 2, 3]:\n",
        "        match x:\n",
        "            case 1:\n",
        "                continue\n",
        "            case 2:\n",
        "                break\n",
        "            case n if n > 2:\n",
        "                print(n)\n",
        "    res = match [1, 2, 3] {\n",
        "        [] => 0,\n",
        "        [a, ..rest] => a + len(rest),\n",
        "    }\n",
        "    xs = [\"addx 5\", \"noop\"]\n",
        "    ys = xs.map(match {\n",
        "        parse(\"addx {int}\", d) => d,\n",
        "        parse(\"noop\") => 0,\n",
        "        _ => fail(\"bad\"),\n",
        "    })\n",
        "    print(res, ys)\n",
    );
    let code = generated(text);
    assert!(code.contains("break '__m"), "{code}");
    assert!(code.contains("= false;"), "{code}");
    assert!(code.contains("= true;"), "{code}");
    assert!(code.contains("continue;"), "{code}");
    assert!(code.contains("break;"), "{code}");
    assert!(code.contains("aoclang::rt::match_failed("), "{code}");
    assert!(code.contains("[1..].to_vec()"), "{code}");
    assert!(
        code.contains("aoclang::text::Field::Lit(\"addx \")"),
        "{code}"
    );
    assert!(code.contains("aoclang::text::Field::Int"), "{code}");
    assert!(code.contains("aoclang::rt::fail("), "{code}");
}

#[test]
fn templates_combinatorics_graphs_sequences_and_grid_builtins() {
    let text = concat!(
        "part1:\n",
        "    s = \"a=1, b=2\"\n",
        "    print(s.parse(\"a={int}, b={int}\"), s.scan(\"{word}={int}\"), s.matches(\"{_}b={uint}\"))\n",
        "    print(permutations([1, 2]), permutations([1, 2, 3], 2), combinations([1, 2, 3], 2))\n",
        "    print(comb_rep([1, 2], 2), product([1], [2]), product([1], [2], [3]))\n",
        "    print(choices([0, 1], 2), subsets([1, 2]), all_pairs([1, 2, 3]), choose(5, 2), factorial(5))\n",
        "    adj = graph([(1, 2), (2, 3)])\n",
        "    dadj = digraph([(1, 2)])\n",
        "    wadj = wgraph([(1, 2, 5)])\n",
        "    wdadj = wdigraph([(1, 2, 5)])\n",
        "    print(bfs_multi([1], v => adj[v]), path(1, v => v == 3, v => adj[v]))\n",
        "    print(dijkstra_path(1, 2, v => wadj[v]), dijkstra_best(1, v => v == 2, v => wadj[v]))\n",
        "    print(astar(1, 2, v => wadj[v], _ => 0), count_paths(1, 2, v => dadj[v]), max_clique(adj))\n",
        "    print(bsearch(0, 10, x => x * x >= 25), merge_intervals([(1, 3), (2, 4)]))\n",
        "    print(subtract_intervals([(0, 10)], [(2, 5)]), covered_len([(1, 4), (3, 6)]))\n",
        "    print(turn_left(NORTH), turn_right(EAST), turn_back(SOUTH), WEST)\n",
        "    print(manhattan((0, 0), (1, 2)), manhattan((0, 0, 0), (1, 2, 3)))\n",
        "    print(mod_pow(2, 10, 1000), mod_inv(3, 11), digits(42), digits(42, 2))\n",
        "    print(from_digits([4, 2]), from_digits([1, 0, 1], 2), isqrt(10), divmod(7, 3))\n",
        "    print(clamp(5, 0, 3), clamp(1.5, 0.0, 1.0), shoelace([(0, 0), (2, 0), (0, 2)]), shoelace2([(0, 0), (2, 0), (0, 2)]))\n",
        "    xs = [1, 2, 2, 3]\n",
        "    print(windows(xs, 2), chunks(xs, 2), take(xs, 2), drop(xs, 1), enumerate(xs), rle(xs))\n",
        "    print(count([true, false]), count(xs, x => x > 1), most_common(xs), least_common(xs, 1))\n",
        "    print(sorted(xs, first=2), sorted(xs, key=x => -x, first=2, reverse=true))\n",
        "    print(xs.windows(2), xs.chunks(2), xs.take(2), xs.drop(1), xs.enumerate(), xs.indices())\n",
        "    print(xs.flat_map(x => [x, x]), xs.filter_map(x => x if x > 1 else null), xs.find(x => x == 2))\n",
        "    print(xs.fold(\"\", (s, x) => s + str(x)), xs.reduce((s, x) => s + str(x), \"\"), xs.scan(0, (a, x) => a + x))\n",
        "    print(xs.partition(x => x > 1), xs.rle(), xs.any(x => x == 2), xs.all(x => x > 0))\n",
        "    print(xs.count_if(x => x == 2), xs.count_distinct_by(x => x % 2), xs.to_set())\n",
        "    c = count_by(xs)\n",
        "    print(c.items(), c.most_common(1), c.least_common(), most_common(c), least_common(c, 1))\n",
        "    g = Grid(\"S.\\n.#\")\n",
        "    print((0, 0) in g, (9, 9) not in g, g.only(\"S\"), g.get((0, 0), \"?\"), g.get(9, 9, \"?\"))\n",
        "    print(g.bfs_multi([(0, 0)]), g.dijkstra((0, 0), (_, b) => 1 if b != \"#\" else null))\n",
        "    print(g.dijkstra((0, 0), (_, _) => 1), len(wdadj))\n",
    );
    let code = generated(text);
    for expected in [
        "aoclang::text::scan_template(",
        "aoclang::comb::permutations_at(",
        "aoclang::comb::permutations_k(",
        "aoclang::comb::combinations(",
        "aoclang::comb::comb_rep(",
        "aoclang::comb::product2_at(",
        "aoclang::comb::product3_at(",
        "aoclang::comb::choices(",
        "aoclang::comb::subsets(",
        "aoclang::comb::all_pairs_at(",
        "aoclang::comb::choose(",
        "aoclang::comb::factorial(",
        "aoclang::algo::bfs_multi(",
        "aoclang::algo::path_by(",
        "aoclang::algo::dijkstra_path(",
        "aoclang::algo::dijkstra_best(",
        "aoclang::algo::astar(",
        "aoclang::algo::graph(",
        "aoclang::algo::digraph(",
        "aoclang::algo::wgraph(",
        "aoclang::algo::wdigraph(",
        "aoclang::algo::count_paths(",
        "aoclang::algo::max_clique(",
        "aoclang::algo::bsearch(",
        "aoclang::algo::merge_intervals(",
        "aoclang::algo::subtract_intervals(",
        "aoclang::algo::covered_len_at(",
        "aoclang::grid::turn_left(",
        "aoclang::grid::turn_right(",
        "aoclang::grid::turn_back(",
        "aoclang::grid::manhattan2_at(",
        "aoclang::grid::manhattan3_at(",
        "aoclang::seq::mod_pow(",
        "aoclang::seq::mod_inv(",
        "aoclang::seq::digits(",
        "aoclang::seq::from_digits(",
        "aoclang::seq::isqrt(",
        "aoclang::seq::divmod(",
        "aoclang::seq::clamp_int(",
        "aoclang::seq::clamp_float(",
        "aoclang::seq::shoelace(",
        "aoclang::seq::shoelace2_at(",
        "aoclang::seq::windows(",
        "aoclang::seq::chunks(",
        "aoclang::seq::take(",
        "aoclang::seq::drop(",
        "aoclang::seq::enumerate(",
        "aoclang::seq::indices(",
        "aoclang::seq::flat_map(",
        "aoclang::seq::filter_map(",
        "aoclang::seq::find_first(",
        "aoclang::seq::fold(",
        "aoclang::seq::reduce(",
        "aoclang::seq::scan(",
        "aoclang::seq::partition(",
        "aoclang::seq::rle(",
        "aoclang::seq::any_by(",
        "aoclang::seq::all_by(",
        "aoclang::seq::count_if(",
        "aoclang::seq::count_distinct_by(",
        "aoclang::seq::to_set(",
        "aoclang::seq::dict_items(",
        "aoclang::seq::most_common_list(",
        "aoclang::seq::least_common_list(",
        "aoclang::seq::most_common_dict(",
        "aoclang::seq::least_common_dict(",
        "aoclang::seq::sorted_first(",
        "aoclang::seq::sorted_by_first(",
        ".has(__p.0, __p.1)",
        ".only('S',",
        ".get_or(",
        ".bfs_multi(",
        ".dijkstra(",
    ] {
        assert!(code.contains(expected), "нет {expected:?} в:\n{code}");
    }
}

#[test]
fn codegen_input_forms() {
    let source = concat!(
        "part1:\n",
        "    a = input()\n",
        "    b = input(2026)\n",
        "    c = input(\"day01.test.txt\")\n",
        "    d = input(2026, \"day01.test.txt\")\n",
        "    print(a, b, c, d)\n",
    );
    let code = crate::compile("day01", source).expect("компилируется");
    for expected in [
        "aoclang::input::read(AOC_NAME, env!(\"CARGO_MANIFEST_DIR\"), 2)",
        "aoclang::input::read_year(AOC_NAME, env!(\"CARGO_MANIFEST_DIR\"), 2026i64, 3)",
        "aoclang::input::read_file(env!(\"CARGO_MANIFEST_DIR\"), &(String::from(\"day01.test.txt\")), 4)",
        "aoclang::input::read_year_file(env!(\"CARGO_MANIFEST_DIR\"), 2026i64, &(String::from(\"day01.test.txt\")), 5)",
    ] {
        assert!(code.contains(expected), "нет {expected:?} в:\n{code}");
    }
}

#[test]
fn pure_index_and_stored_lambda_do_not_clone_the_receiver() {
    let code = generated(
        "part1:\n    xs = [2, 1]\n    m = {2: 8}\n    k = \"2\"\n    f = x => xs[0] + x\n    print(m[k.int()], m[abs(-2)], f(1))\n",
    );
    assert!(!code.contains("(v_m).clone()"), "{code}");
    assert!(!code.contains("(v_f).clone()"), "{code}");
}

#[test]
fn an_endless_loop_skips_unreachable_statements() {
    let code = generated(
        "part1:\n    while true:\n        while true:\n            break\n    print(unknown)\n",
    );
    assert!(!code.contains("unknown"), "{code}");
}

#[test]
fn header_comment_strips_control_characters_and_types_empty_literals() {
    let code = crate::compile(
        "day01\nfn injected() {}\r\t",
        "part1:\n    print(\",\".join([]), len([]), len({}), len(set()))\n",
    )
    .expect("компилируется");
    let first_line = code.lines().next().expect("первая строка есть");
    assert_eq!(
        first_line,
        "// aoclang: блок «day01fn injected() {}», сгенерировано макросом aoc!"
    );
    assert!(code.contains("Vec::<String>::new()"), "{code}");
    assert!(code.contains("Vec::<()>::new()"), "{code}");
    assert!(
        code.contains("std::collections::BTreeMap::<(), ()>::new()"),
        "{code}"
    );
    assert!(
        code.contains("std::collections::BTreeSet::<()>::new()"),
        "{code}"
    );
}

#[test]
fn in_rect_hoists_loop_cache_only_when_invariant() {
    // 1. Инвариантный список (даже если заполнялся до цикла!) — кэш выносится за цикл
    let hoisted = generated(concat!(
        "part1:\n",
        "    pts = []\n",
        "    pts.append((0, 0))\n",
        "    pts.append((5, 5))\n",
        "    pts.append((10, 10))\n",
        "    ans = 0\n",
        "    for a, b in all_pairs(pts):\n",
        "        if in_rect(pts, a, b, border=false):\n",
        "            ans += count_in_rect(pts, a, b, border=false)\n",
        "    print(ans)\n",
    ));
    assert!(
        hoisted.contains("aoclang::rt::LoopRectCache::new()"),
        "ожидался вынесенный LoopRectCache:\n{hoisted}"
    );
    assert!(
        hoisted.contains(".any_slice(") && hoisted.contains(".count_slice("),
        "ожидались обращения к кэшу в цикле:\n{hoisted}"
    );

    // 2. Генератор/включение — кэш тоже выносится перед включением
    let comp = generated(concat!(
        "part1:\n",
        "    pts = [(0, 0), (5, 5), (10, 10)]\n",
        "    res = [a for a, b in all_pairs(pts) if in_rect(pts, a, b, border=false)]\n",
        "    print(len(res))\n",
    ));
    assert!(
        comp.contains("aoclang::rt::LoopRectCache::new()"),
        "ожидался вынесенный LoopRectCache перед включением:\n{comp}"
    );

    // 3. Мутация через пользовательскую функцию внутри цикла запрещает вынос кэша
    let mutated = generated(concat!(
        "part1:\n",
        "    fn push_pt(xs, p):\n",
        "        xs.append(p)\n",
        "    pts = [(0, 0), (10, 10)]\n",
        "    for i in 0..3:\n",
        "        print(in_rect(pts, (0, 0), (10, 10), border=false))\n",
        "        push_pt(pts, (5, 5))\n",
    ));
    assert!(
        !mutated.contains("LoopRectCache"),
        "при мутации pts через fn внутри цикла кэш выносить нельзя:\n{mutated}"
    );
    assert!(
        mutated.contains("aoclang::rt::in_rect_slice("),
        "должен остаться прямой вызов in_rect_slice:\n{mutated}"
    );

    // 4. Одиночная точка — прямой O(1) вызов без кэша
    let single = generated(concat!(
        "part1:\n",
        "    p = (5, 5)\n",
        "    for i in 0..3:\n",
        "        print(in_rect(p, (0, 0), (10, 10), border=false))\n",
    ));
    assert!(single.contains("aoclang::rt::in_rect_point("), "{single}");
    assert!(!single.contains("LoopRectCache"), "{single}");
}

#[test]
fn k05_generics_inferred_bounds_defaults_and_uninit_locals() {
    // k05a + k05b + k05c + k05d + local T/W<T> + generic enum + sorted([a]) + impl <T> W<T>
    let code = generated(concat!(
        "struct NoDef:\n",
        "    x: int\n",
        "struct W<T>:\n",
        "    v: T\n",
        "    n: int\n",
        "enum Boxed<T>:\n",
        "    Val(T)\n",
        "impl <T> W<T>:\n",
        "    fn fst(self) -> T:\n",
        "        return self.v\n",
        "    fn show(self) -> str:\n",
        "        return \"W(\" + str(self.v) + \")\"\n",
        "common:\n",
        "    fn ident<T>(x: T) -> T:\n",
        "        y = x\n",
        "        w = W { v: y, n: 1 }\n",
        "        return w.v\n",
        "    fn show_it<T: PartialEq>(a: T):\n",
        "        print(a)\n",
        "    fn key<T: Hash>(a: T) -> int:\n",
        "        d = {a: 1}\n",
        "        return d[a]\n",
        "    fn srt<T>(xs: List<T>) -> List<T>:\n",
        "        return sorted(xs)\n",
        "part1:\n",
        "    w = W { v: 1, n: 2 }\n",
        "    b = Boxed::Val(NoDef { x: 7 })\n",
        "    print(w, b, ident(1), ident(\"a\"), key(42), srt([2, 1]), w.fst())\n",
        "    show_it(1)\n",
    ));
    assert!(
        code.contains("fn aoc_fn_common_ident<T: Clone>"),
        "ident<T> должен получить выведенное ограничение Clone:\n{code}"
    );
    assert!(
        code.contains("let mut v_y: T;") && code.contains("let mut v_w: W<T>;"),
        "локальные переменные типов T и W<T> не должны требовать Default::default():\n{code}"
    );
    assert!(
        code.contains("let mut v_w: W<i64> = W::<i64> { v: 0, n: 0 };"),
        "обобщённая структура должна инициализироваться по полям:\n{code}"
    );
    assert!(
        code.contains("Boxed::<NoDef>::Val(NoDef { x: 0 })"),
        "обобщённый enum должен подставлять аргументы типа в default_value:\n{code}"
    );
    assert!(
        code.contains("aoclang::Show")
            && code.contains("fn aoc_fn_common_show_it<T: PartialEq + aoclang::Show>"),
        "show_it должен получить выведенное ограничение Show:\n{code}"
    );
    assert!(
        code.contains("fn aoc_fn_common_key<T:")
            && code.contains("Ord")
            && code.contains("core::fmt::Debug")
            && code.contains("Clone"),
        "key<T: Hash> должен получить выведенные Ord + Debug + Clone:\n{code}"
    );
    assert!(
        code.contains("fn aoc_fn_common_srt<T:") && code.contains("aoclang::seq::AocCmp"),
        "srt<T> должен получить выведенное ограничение AocCmp:\n{code}"
    );
    assert!(
        code.contains("impl<T: Clone + aoclang::Show> aoclang::Show for W<T>"),
        "custom Show override должен включать выведенные ограничения метода show:\n{code}"
    );
    assert!(
        !code.contains("Default::default()"),
        "не должно быть Default::default() для W<i64>, Boxed<NoDef> или локальных T:\n{code}"
    );
}

#[test]
fn s01_and_s03_packed_derives_and_zero_unsafe_under_forbid_unsafe() {
    let src = "\
@repr(C, packed)
@derive(Debug, PartialEq)
struct PInt:
    a: u8
    b: u32
    words: [u16; 2]

@repr(C, packed)
struct PFloat:
    a: u8
    b: float

fn main():
    p = PInt { a: 1, b: 2, words: [3, 4] }
    q = PInt { a: 1, b: 2, words: [3, 4] }
    p.b += 1
    p.words[1] += 2
    f1 = PFloat { a: 1, b: 0.5 }
    f2 = PFloat { a: 1, b: 0.5 }
    print(p, p == q, f1 == f2, p.words[1])
    match p:
        PInt { a: 1, b } => print(b)
        _ => pass
";
    let mut opts = crate::CompileOptions::core_default();
    opts.forbid_unsafe_in_app = true;
    let art = crate::compile_with_options("packed_safe", src, &opts)
        .expect("packed struct под forbid_unsafe_in_app должен компилироваться");
    let code = &art.rust_code;
    assert!(code.contains("#![forbid(unsafe_code)]"), "{code}");
    assert!(
        !code.contains("unsafe {"),
        "в сгенерированном коде для packed struct не должно быть unsafe:\n{code}"
    );
    assert!(
        code.contains("#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]"),
        "PInt должен получить полный набор derive без дублей:\n{code}"
    );
    assert!(
        code.contains("#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]"),
        "PFloat должен получить PartialEq и PartialOrd:\n{code}"
    );
    assert!(
        !code.contains("impl core::fmt::Debug for PInt"),
        "не должно быть дублирующей ручной реализации Debug для packed struct:\n{code}"
    );
    assert!(
        code.contains("Show for PInt") && code.contains("AocCmp for PInt"),
        "Show и AocCmp должны генерироваться и при forbid_unsafe_in_app = true:\n{code}"
    );
}

#[test]
fn s02_negative_int_literals_in_float_const_opt_match_and_i64_min() {
    let aoc_code = generated("part1:\n    print(-3000000000 * 1.5, -9223372036854775808 * 1.0)\n");
    assert!(
        aoc_code.contains("(-3000000000f64)") && aoc_code.contains("(-9223372036854775808f64)"),
        "отрицательные большие целые в float-контексте должны использовать f64-суффикс:\n{aoc_code}"
    );
    assert!(
        !aoc_code.contains("-(3000000000 as f64)"),
        "не должно быть нетипизированного -(3000000000 as f64):\n{aoc_code}"
    );

    let core_src = "\
const C64: float = -3000000000
const C32: f32 = -3000000000

fn main():
    o: float? = -3000000000
    f: f32 = -3000000000
    g: float = -3000000000
    match g:
        1.5 => print(1)
        -3000000000.0 => print(2)
        _ => print(0)
    x: i128 = -(-9223372036854775808)
    print(C64, C32, o!, f, x)
";
    let art =
        crate::compile_with_options("s02_core", core_src, &crate::CompileOptions::core_default())
            .expect("С-02 Core-программа должна компилироваться");
    let code = &art.rust_code;
    assert!(
        code.contains("const C64: f64 = (-3000000000f64);"),
        "{code}"
    );
    assert!(
        code.contains("const C32: f32 = (-3000000000f32);"),
        "{code}"
    );
    assert!(code.contains("Some((-3000000000f64))"), "{code}");
    assert!(code.contains("(-3000000000f32)"), "{code}");
    assert!(code.contains("9223372036854775808i128"), "{code}");
}

#[test]
fn s06a_fnptr_lowering_and_upward_coercions() {
    let code = generated(concat!(
        "common:\n",
        "    fn apply(g, x):\n",
        "        return g(x)\n",
        "part1:\n",
        "    c = 5\n",
        "    print(apply(x => x + c, 2))\n",
        "    print(apply(x => x + 1, 2))\n",
        "    t = (x => x + c, 1)\n",
        "    t = (x => x + 1, 2)\n",
        "    print(t[0](3))\n",
    ));
    assert!(
        code.contains("LocalFunc1::new("),
        "FnPtr -> Local в call_user_fn и tuple_literal должен оборачиваться в LocalFunc1::new:\n{code}"
    );
}

#[test]
fn annotated_void_functions_do_not_emit_no_return() {
    let code = generated(concat!(
        "common:\n",
        "    fn show<T: PartialEq>(a: T):\n",
        "        print(a)\n",
        "    fn log(x: int):\n",
        "        print(x)\n",
        "part1:\n",
        "    show(1)\n",
        "    log(2)\n",
    ));
    assert!(
        !code.contains("no_return"),
        "процедуры с явными типами параметров не должны вызывать no_return:\n{code}"
    );
    assert!(
        !code.contains("-> ()"),
        "процедуры не должны генерировать лишний -> ():\n{code}"
    );
}

#[test]
fn bits_and_zero_alloc_astar_lowering() {
    let code = generated(concat!(
        "part1:\n",
        "    start = Bits([0, 600])\n",
        "    goal = Bits([2, 602])\n",
        "    mask = Bits(0..700)\n",
        "    ws = [10 - (i % 10) for i in 0..700]\n",
        "    cost, _ = astar(\n",
        "        start,\n",
        "        goal,\n",
        "        b => [(((b & mask) << 1) | (b -- mask), 1), (((b & mask) >> 1) | (b -- mask), 1)],\n",
        "        b => b.max_at(ws),\n",
        "    )!\n",
        "    c2 = astar(0, 4, v => [(v + d, 1) for d in [-1, 1]], v => abs(4 - v))![0]\n",
        "    res = astar(0, 3, v => [(v + 1, 2)], v => 3 - v)!\n",
        "    dc, _ = dijkstra_path(0, 3, v => [(v + 1, 2)])!\n",
        "    inv = start.invert(8)\n",
        "    print(cost, c2, res[0], dc, len(start), 600 in start, start.overlaps(mask), inv)\n",
    ));
    assert!(
        code.contains("aoclang::Bits::from_slice")
            && code.contains(".shift_masked_left(")
            && code.contains(".shift_masked_right(")
            && code.contains(".max_at("),
        "должны генерироваться вызовы Bits и слитые сдвиги:\n{code}"
    );
    assert_eq!(
        code.matches("aoclang::algo::astar_unit_each(").count(),
        2,
        "cost, _ = astar(...)! и astar(...)![0] с весом 1 должны понижаться в astar_unit_each ровно по одному разу:\n{code}"
    );
    assert_eq!(
        code.matches("aoclang::algo::astar_each(").count(),
        1,
        "astar с сохранением пути и литералом соседей должен понижаться в astar_each ровно один раз:\n{code}"
    );
    assert_eq!(
        code.matches("aoclang::algo::dijkstra_cost_each(").count(),
        1,
        "dc, _ = dijkstra_path(...)! должен понижаться в dijkstra_cost_each ровно один раз:\n{code}"
    );
}

#[test]
fn bits_masked_shift_purity_and_sized_int_shift_lowering() {
    let pure_and_impure = generated(concat!(
        "common:\n",
        "    log = [0]\n",
        "    fn bump():\n",
        "        log.append(1)\n",
        "        return 1\n",
        "part1:\n",
        "    b = Bits([0, 4, 600])\n",
        "    m = Bits([4, 600])\n",
        "    w = 2\n",
        "    k = 1\n",
        "    p1 = ((b & m) >> w) | (b -- m)\n",
        "    p2 = ((b & m) << (k + 1)) | (b -- m)\n",
        "    i1 = ((b & m) << do { b = b.with_bit(60); 1 }) | (b -- m)\n",
        "    i2 = ((b & m) << bump()) | (b -- m)\n",
        "    print(p1, p2, i1, i2, len(log))\n",
    ));
    assert_eq!(
        pure_and_impure.matches(".shift_masked_right(").count(),
        1,
        "чистый ((b & m) >> w) | (b -- m) должен сливаться ровно один раз:\n{pure_and_impure}"
    );
    assert_eq!(
        pure_and_impure.matches(".shift_masked_left(").count(),
        1,
        "сливаться должен только чистый ((b & m) << (k + 1)) | (b -- m), но не do/call:\n{pure_and_impure}"
    );

    let shifts = generated(concat!(
        "part1:\n",
        "    b = Bits([5])\n",
        "    m = Bits([5])\n",
        "    u32v: u32 = 2\n",
        "    u64v: u64 = 2\n",
        "    u128v: u128 = 2\n",
        "    i128v: i128 = 2\n",
        "    x = 1\n",
        "    print(b << u32v, b >> u64v, b << u128v, b >> i128v)\n",
        "    print(((b & m) << u128v) | (b -- m))\n",
        "    print(x << u32v, x << u128v, x >> i128v)\n",
        "    print(u128v << x, u128v >> u32v)\n",
    ));
    assert!(
        shifts.contains("i64::from(v_u32v)")
            && shifts.contains("i64::try_from(v_u64v).unwrap_or(i64::MAX)")
            && shifts.contains("i64::try_from(v_u128v).unwrap_or(i64::MAX)")
            && shifts.contains(
                "i128::clamp(v_i128v, i128::from(i64::MIN), i128::from(i64::MAX)) as i64"
            )
            && shifts.contains("i64::try_from(v_u128v).unwrap_or(64i64)")
            && shifts.contains("i64::try_from(v_i128v).unwrap_or(-1i64)")
            && shifts.contains(".checked_shl(")
            && shifts.contains(".checked_shr(")
            && shifts.contains("сдвиг вне допустимого диапазона"),
        "ожидались безопасные приведения сдвигов Bits/Int/SizedInt:\n{shifts}"
    );

    let nostd_opts = crate::CompileOptions::nostd_default();
    let nostd_art = crate::compile_with_options_and_entry(
        "nostd_shift",
        "fn main():\n    u: u32 = 1\n    k: u8 = 3\n    _ = u << k\n",
        &nostd_opts,
        None,
    )
    .expect("NoStd wrapping shift compiles");
    assert!(
        nostd_art.rust_code.contains(".wrapping_shl(u32::from("),
        "в NoStd (Wrapping) ожидался wrapping_shl:\n{}",
        nostd_art.rust_code
    );

    let generic_astar = generated(concat!(
        "common:\n",
        "    fn solve<T>(s: T, g: T) -> Opt<(int, List<T>)>:\n",
        "        return astar(s, g, v => [(g, 1)] if v == s else [], _ => 0)\n",
        "part1:\n",
        "    print(solve(0, 1)!)\n",
    ));
    assert!(
        generic_astar.contains("core::hash::Hash"),
        "обобщённый astar должен генерировать ограничение core::hash::Hash:\n{generic_astar}"
    );
}
