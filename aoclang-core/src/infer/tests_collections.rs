//! Юнит-тесты вывода типов для данных: типы переменных в эталонных программах и тексты ошибок.

use std::collections::BTreeSet;

use crate::ast::SectionKind;
use crate::infer::{ParamMode, Scope, analyze};
use crate::lexer::lex;
use crate::parser::parse;
use crate::types::Type;

fn analyze_src(text: &str) -> Result<super::Analysis, Vec<crate::diag::CompileError>> {
    let tokens = lex(text).expect("лексика без ошибок");
    let program = parse(&tokens).expect("разбор без синтаксических ошибок");
    analyze(&program)
}

fn messages(text: &str) -> Vec<(u32, String)> {
    analyze_src(text)
        .expect_err("ожидалась ошибка компиляции")
        .into_iter()
        .map(|e| (e.line, e.message))
        .collect()
}

/// Тип переменной: имя цикла или включения хранится с внутренним суффиксом `x#3` — ищем и его.
fn var(analysis: &super::Analysis, scope: Scope, name: &str) -> Type {
    let exact = analysis.vars.get(&(scope.clone(), name.to_string()));
    exact
        .or_else(|| {
            analysis
                .vars
                .iter()
                .find(|((s, n), _)| *s == scope && n.starts_with(&format!("{name}#")))
                .map(|(_, ty)| ty)
        })
        .unwrap_or_else(|| panic!("нет переменной «{name}»"))
        .clone()
}

fn part1(name: &str) -> (Scope, String) {
    (Scope::Part(SectionKind::Part1), name.to_string())
}

fn int() -> Type {
    Type::Int
}

fn list(t: Type) -> Type {
    Type::List(Box::new(t))
}

fn tuple(items: Vec<Type>) -> Type {
    Type::Tuple(items)
}

const MAYBE_NULL: &str = "значение может оказаться null: проверьте его на null до использования";
const NO_NULL_IN_COLLECTION: &str =
    "в коллекции не может храниться null: проверьте значение на null до использования";
const NOT_A_KEY: &str = "ключом словаря и элементом множества может быть число, строка, символ, логическое значение или кортеж из них, а здесь";

#[test]
fn list_literals_and_arithmetic() {
    let text = "part1:\n    xs = [1, 2, 3]\n    ys = [x * 2 for x in xs if x > 1]\n    print(sum(ys))\n    zs = [1, 2.5]\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "xs"), list(int()));
    assert_eq!(var(&a, scope.clone(), "ys"), list(int()));
    assert_eq!(var(&a, scope, "zs"), list(Type::Float));
}

#[test]
fn list_elements_must_agree() {
    assert_eq!(
        messages("part1:\n    xs = [1, \"a\"]\n"),
        vec![(2, "ожидался тип Int, а получен Str".to_string())]
    );
    // пустой список получает тип от первого добавленного элемента
    let text = "part1:\n    xs = []\n    xs.append(1)\n    print(xs[0] + 1)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope, "xs"), list(int()));
}

#[test]
fn indexing_rules() {
    let ok = "part1:\n    xs = [1, 2]\n    a = xs[0]\n    m = {\"k\": 5}\n    b = m[\"k\"]\n    t = (1, \"s\")\n    c = t[1]\n    s = \"abc\"\n    d = s[1]\n    e = xs[-1]\n    xs[0] = 7\n    m[\"k\"] = 8\n";
    let a = analyze_src(ok).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "a"), int());
    assert_eq!(var(&a, scope.clone(), "b"), int());
    assert_eq!(var(&a, scope.clone(), "c"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "d"), Type::Char);
    assert_eq!(var(&a, scope, "e"), int());
    assert_eq!(
        messages("part1:\n    xs = [1]\n    a = xs[1.5]\n"),
        vec![(3, "индекс — целое число, а здесь дробное".to_string())]
    );
    assert_eq!(
        messages("part1:\n    xs = [1]\n    a = xs[\"0\"]\n"),
        vec![(3, "строковый литерал не может быть целое число".to_string())]
    );
    assert_eq!(
        messages("part1:\n    m = {\"k\": 5}\n    a = m[1]\n"),
        vec![(3, "ожидался тип Str, а получен Int".to_string())]
    );
    assert_eq!(
        messages("part1:\n    t = (1, 2)\n    a = t[2]\n"),
        vec![(
            3,
            "в кортеже из 2 элементов нет элемента с номером 2".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    s = {1, 2}\n    a = s[0]\n"),
        vec![(
            3,
            "элементы множества не выбираются по индексу: переберите их в цикле for".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    s = \"ab\"\n    s[0] = \"x\"\n"),
        vec![(
            3,
            "строка не меняется по индексу: соберите новую строку".to_string()
        )]
    );
}

#[test]
fn slices() {
    let text = "part1:\n    xs = [1, 2, 3]\n    a = xs[0:2]\n    b = xs[1:]\n    c = xs[:2]\n    s = \"abcdef\"\n    d = s[1:3]\n    e = s[2:]\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "a"), list(int()));
    assert_eq!(var(&a, scope.clone(), "b"), list(int()));
    assert_eq!(var(&a, scope.clone(), "c"), list(int()));
    assert_eq!(var(&a, scope.clone(), "d"), Type::Str);
    assert_eq!(var(&a, scope, "e"), Type::Str);
}

#[test]
fn dict_and_set_literals() {
    let text = "part1:\n    m = {\"a\": 1, \"b\": 2}\n    s = {1, 2, 3}\n    empty = set()\n    t = {(1, 2): \"x\"}\n    from_list = set([1])\n    empty.add(1)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(
        var(&a, scope.clone(), "m"),
        Type::Dict(Box::new(Type::Str), Box::new(int()))
    );
    assert_eq!(var(&a, scope.clone(), "s"), Type::Set(Box::new(int())));
    assert_eq!(
        var(&a, scope.clone(), "from_list"),
        Type::Set(Box::new(int()))
    );
    assert_eq!(
        var(&a, scope, "t"),
        Type::Dict(Box::new(tuple(vec![int(), int()])), Box::new(Type::Str))
    );
}

#[test]
fn key_types_are_restricted() {
    let text = "part1:\n    m = {1.5: 2}\n";
    assert_eq!(
        messages(text),
        vec![(2, format!("{NOT_A_KEY} дробное число"))]
    );
    let text = "part1:\n    s = {[1]}\n";
    assert_eq!(
        messages(text),
        vec![(2, format!("{NOT_A_KEY} список из целое число"))]
    );
}

#[test]
fn tuples_unpacking_and_swap() {
    // у переменной один тип: обмен меняет местами значения одного типа
    let text = "part1:\n    p = (1, \"a\")\n    x, y = p\n    m, n = 3, 4\n    m, n = n, m\n    a, b = \"x y\".split()\n    (c, d) = p\n    e, f = [1]\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "p"), tuple(vec![int(), Type::Str]));
    assert_eq!(var(&a, scope.clone(), "x"), int());
    assert_eq!(var(&a, scope.clone(), "y"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "m"), int());
    assert_eq!(var(&a, scope.clone(), "n"), int());
    assert_eq!(var(&a, scope.clone(), "a"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "c"), int());
    assert_eq!(var(&a, scope.clone(), "d"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "e"), int());
    // обмен значений разных типов — ошибка типов
    assert_eq!(
        messages("part1:\n    x = 1\n    y = \"a\"\n    x, y = y, x\n"),
        vec![(
            4,
            "«x» (строка 2) — целое число, а «y» (строка 3) — строка".to_string()
        ),]
    );
}

#[test]
fn unpacking_mismatch() {
    assert_eq!(
        messages("part1:\n    x, y = 5\n"),
        vec![(
            2,
            "значение нельзя разобрать на 2 части: это целое число".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    x, y, z = (1, 2)\n"),
        vec![(
            2,
            "значение нельзя разобрать на 3 части: это кортеж из целое число, целое число"
                .to_string()
        )]
    );
}

#[test]
fn for_rules_from_the_specification_table() {
    let text = "part1:\n    xs = [1, 2]\n    pts = [(1, 2), (3, 4)]\n    m = {\"a\": 1}\n    s = {1, 2}\n    total = 0\n    for x in xs:\n        total += x\n    for i, x in xs:\n        total += i + x\n    for a, b in pts:\n        total += a + b\n    for (a, b) in pts:\n        total += a * b\n    for i, (a, b) in pts:\n        total += i\n    for k, v in m:\n        print(k + \"!\")\n        total += v\n    for z in s:\n        total += z\n    for c in \"abc\":\n        print(c)\n    print(total)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "x"), int());
    assert_eq!(var(&a, scope.clone(), "i"), int());
    assert_eq!(var(&a, scope.clone(), "a"), int());
    assert_eq!(var(&a, scope.clone(), "b"), int());
    assert_eq!(var(&a, scope.clone(), "k"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "v"), int());
    assert_eq!(var(&a, scope.clone(), "z"), int());
    assert_eq!(var(&a, scope, "c"), Type::Char);
}

#[test]
fn for_pattern_errors() {
    // в скобках — всегда разбор элемента на части
    assert_eq!(
        messages("part1:\n    for (a, b) in [1]:\n        pass\n"),
        vec![(
            2,
            "элемент нельзя разобрать на 2 части: это целое число".to_string()
        )]
    );
    // три имени по элементу-паре не разбираются
    assert_eq!(
        messages("part1:\n    for a, b, c in [(1, 2)]:\n        pass\n"),
        vec![(
            2,
            "элемент нельзя разобрать на 3 части: это кортеж из целое число, целое число"
                .to_string()
        )]
    );
    // тройка — не пара: два имени дают номер и весь элемент
    let text = "part1:\n    for i, t in triples([1, 2, 3]):\n        print(i, t[0])\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(
        var(&a, scope.clone(), "t"),
        tuple(vec![int(), int(), int()])
    );
    assert_eq!(var(&a, scope, "i"), int());
    // число нельзя перебрать
    assert_eq!(
        messages("part1:\n    for x in 5:\n        pass\n"),
        vec![(2, "целое число нельзя перебрать в цикле: ожидается список, строка, словарь, множество или range(…)".to_string())]
    );
}

#[test]
fn loop_variables_shadow_outer_names() {
    // внешняя x — строка; переменная цикла x — число
    let text =
        "part1:\n    x = \"s\"\n    for x in [1, 2]:\n        print(x + 1)\n    print(x + \"!\")\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    let names: BTreeSet<String> = a
        .vars
        .keys()
        .filter(|(s, _)| *s == scope)
        .map(|(_, n)| n.clone())
        .collect();
    assert!(names.contains("x"), "{names:?}");
    assert!(names.iter().any(|n| n.starts_with("x#")), "{names:?}");
    assert_eq!(a.vars[&(scope.clone(), "x".to_string())], Type::Str);
    assert_eq!(var(&a, scope.clone(), "x"), Type::Str);
    // то же во включении
    let text = "part1:\n    x = \"s\"\n    ys = [x * 2 for x in [1, 2]]\n    print(x + \"!\")\n";
    assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
    // имя цикла снаружи не видно
    assert_eq!(
        messages("part1:\n    for x in [1]:\n        pass\n    print(x)\n"),
        vec![(
            4,
            "имя «x» принадлежит циклу for: снаружи оно не видно".to_string()
        )]
    );
}

#[test]
fn membership_operator() {
    let text = "part1:\n    xs = [1, 2]\n    m = {\"a\": 1}\n    s = {1}\n    print(1 in xs, \"a\" in m, 2 in s, \"bc\" in \"abcd\", \"b\" not in \"abcd\", 3 not in xs)\n";
    assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
    assert_eq!(
        messages("part1:\n    xs = [1]\n    print(\"a\" in xs)\n"),
        vec![(3, "несовместимые типы: Int и Str".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(1 in 5)\n"),
        vec![(
            2,
            "операция in определена для списка, словаря, множества и строки, а это целое число"
                .to_string()
        )]
    );
}

#[test]
fn comprehension_types() {
    let text = "part1:\n    xs = [1, 2, 3]\n    ys = [x * 2 for x in xs if x > 1]\n    zs = [(x, y) for x, y in [(1, 2)]]\n    ws = [k + \"!\" for k in {\"a\": 1}]\n    vs = [c + \"\" for c in \"ab\"]\n    ns = [i for i, x in xs]\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "ys"), list(int()));
    assert_eq!(
        var(&a, scope.clone(), "zs"),
        list(tuple(vec![int(), int()]))
    );
    assert_eq!(var(&a, scope.clone(), "ws"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "vs"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "ns"), list(int()));
    // условие включения проверяется как любое условие
    assert_eq!(
        messages("part1:\n    ys = [x for x in [1] if x + \"s\"]\n"),
        vec![(
            2,
            "«x» здесь используется как строка, но в строке 2 это целое число".to_string()
        )]
    );
}

#[test]
fn lambdas_as_callbacks() {
    let text = "part1:\n    xs = [1, 2]\n    ys = xs.map(x => x * 2)\n    zs = xs.filter(x => x > 1)\n    total = xs.reduce((a, b) => a + b, 0)\n    f = x => x + 1\n    print(ys, zs, total, f(3), (x => x * 2)(5))\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "ys"), list(int()));
    assert_eq!(var(&a, scope.clone(), "zs"), list(int()));
    assert_eq!(var(&a, scope.clone(), "total"), int());
    assert_eq!(
        var(&a, scope.clone(), "f"),
        Type::Func {
            tier: crate::types::FuncTier::FnPtr,
            params: vec![int()],
            ret: Box::new(int()),
        }
    );
    assert_eq!(
        messages("part1:\n    xs = [1]\n    ys = xs.map(x => x + \"s\")\n"),
        vec![(3, "числовой литерал не может быть строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    f = x => x + 1\n    print(f(1, 2))\n"),
        vec![(3, "функция принимает 1 аргумент, а передано 2".to_string())]
    );
    // параметр стрелочной функции затеняет внешнее имя
    let text = "part1:\n    x = \"s\"\n    ys = [1].map(x => x * 2)\n    print(x + \"!\")\n";
    assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
    // стрелочная функция видит внешние переменные
    let text = "part1:\n    n = 3\n    ys = [1].map(x => x + n)\n";
    assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
    assert_eq!(
        messages("part1:\n    f = 5\n    print(f(1))\n"),
        vec![(
            3,
            "«f» — это целое число, а не функция: вызвать его нельзя".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    f = (x, y) => x + y\n    print(f(1))\n"),
        vec![(3, "функция принимает 2 аргумента, а передано 1".to_string())]
    );
}

#[test]
fn string_methods() {
    let text = "part1:\n    text = \"a b\\n c\\n\\n d\"\n    ls = text.lines()\n    ns = text.nums()\n    bs = text.blocks()\n    ws = text.words()\n    parts = \"x,y\".split(\",\")\n    words = \"x y\".split()\n    n = \"42\".int()\n    f = \"2.5\".float()\n    u = text.strip().upper().lower()\n    r = text.replace(\"a\", \"b\")\n    st = text.starts(\"a\")\n    en = text.ends(\"d\")\n    p = text.find(\"b\")\n    j = \",\".join([\"a\", \"b\"])\n    cs = \"abc\".chars()\n    print(ls, ns, bs, ws, parts, words, n, f, u, r, st, en, p, j, cs)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "ls"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "ns"), list(int()));
    assert_eq!(var(&a, scope.clone(), "bs"), list(list(Type::Str)));
    assert_eq!(var(&a, scope.clone(), "parts"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "words"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "n"), int());
    assert_eq!(var(&a, scope.clone(), "f"), Type::Float);
    assert_eq!(var(&a, scope.clone(), "u"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "st"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "p"), int());
    assert_eq!(var(&a, scope.clone(), "j"), Type::Str);
    assert_eq!(var(&a, scope, "cs"), list(Type::Char));
    assert_eq!(
        messages("part1:\n    s = \"a\"\n    print(s.jon(\"x\"))\n"),
        vec![(3, "у строки нет метода «jon»; может, «join»?".to_string())]
    );
}

#[test]
fn list_methods() {
    let text = "part1:\n    xs = [1, 2]\n    xs.append(3)\n    xs.extend([4])\n    last = xs.pop()\n    first = xs.pop(0)\n    xs.insert(0, 9)\n    xs.remove(2)\n    p = xs.index(1)\n    c = xs.count(1)\n    xs.sort()\n    xs.sort(reverse=true)\n    xs.sort(key=x => -x)\n    xs.reverse()\n    print(last, first, p, c)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "last"), int());
    assert_eq!(var(&a, scope.clone(), "first"), int());
    assert_eq!(var(&a, scope.clone(), "p"), int());
    assert_eq!(var(&a, scope.clone(), "c"), int());
    let scope = Scope::Part(SectionKind::Part1);
    assert!(a.mutated.contains(&(scope, "xs".to_string())));
    assert_eq!(
        messages("part1:\n    xs = [1]\n    xs.apend(2)\n"),
        vec![(
            3,
            "у списка нет метода «apend»; может, «append»?".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    xs = [1]\n    xs.append(\"s\")\n"),
        vec![(3, "ожидался тип Int, а получен Str".to_string())]
    );
    assert_eq!(
        messages("part1:\n    xs = [1]\n    xs.append(1, 2)\n"),
        vec![(3, "«append» принимает 1 аргумент, а передано 2".to_string())]
    );
    assert_eq!(
        messages("part1:\n    xs = [1]\n    xs.append(1, fast=true)\n"),
        vec![(
            3,
            "у «append» нет именованного аргумента «fast»".to_string()
        )]
    );
}

#[test]
fn dict_and_set_methods() {
    let text = "part1:\n    m = {\"a\": 1}\n    v = m.get(\"b\", 0)\n    ks = m.keys()\n    vs = m.values()\n    m.update({\"c\": 3})\n    x = m.pop(\"c\")\n    s = {1}\n    s.add(2)\n    s.discard(3)\n    print(v, ks, vs, x)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "v"), int());
    assert_eq!(var(&a, scope.clone(), "ks"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "vs"), list(int()));
    assert_eq!(var(&a, scope.clone(), "x"), int());
    let scope = Scope::Part(SectionKind::Part1);
    assert!(a.mutated.contains(&(scope.clone(), "m".to_string())));
    assert!(a.mutated.contains(&(scope, "s".to_string())));
    assert_eq!(
        messages("part1:\n    m = {\"a\": 1}\n    v = m.get(\"b\")\n"),
        vec![(3, "«get» принимает 2 аргумента, а передано 1".to_string())]
    );
}

#[test]
fn collections_do_not_store_null() {
    assert_eq!(
        messages("part1:\n    x = null\n    xs = [1, x]\n"),
        vec![(3, NO_NULL_IN_COLLECTION.to_string())]
    );
    assert_eq!(
        messages("part1:\n    x = null\n    m = {1: x}\n"),
        vec![(3, NO_NULL_IN_COLLECTION.to_string())]
    );
    assert_eq!(
        messages("part1:\n    x = null\n    xs = [1]\n    xs.append(x)\n"),
        vec![(4, NO_NULL_IN_COLLECTION.to_string())]
    );
    // проверенное значение — можно, когда известен его тип
    let ok = "part1:\n    fn find(i):\n        if i > 0:\n            return [i]\n        return null\n    xs = find(1)\n    if xs != null:\n        ys = [xs]\n        print(ys)\n";
    assert!(analyze_src(ok).is_ok(), "{:?}", messages(ok));
    // переменная, которая бывает только null, в мёртвой ветке даёт список неизвестного типа — это допустимо
    let dead = "part1:\n    x = null\n    if x != null:\n        xs = [x]\n        print(xs)\n";
    assert!(analyze_src(dead).is_ok(), "{:?}", messages(dead));
}

#[test]
fn an_unchecked_container_cannot_be_used() {
    let text = "part1:\n    fn find(i):\n        if i > 0:\n            return [i]\n        return null\n    xs = find(1)\n    print(xs[0])\n";
    assert_eq!(messages(text), vec![(7, MAYBE_NULL.to_string())]);
    let text = "part1:\n    fn find(i):\n        if i > 0:\n            return [i]\n        return null\n    xs = find(1)\n    print(len(xs))\n";
    assert_eq!(messages(text), vec![(7, MAYBE_NULL.to_string())]);
    let text = "part1:\n    fn find(i):\n        if i > 0:\n            return [i]\n        return null\n    xs = find(1)\n    if xs != null:\n        print(xs[0], len(xs))\n";
    assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
}

#[test]
fn collection_functions() {
    let text = "part1:\n    xs = [3, 1, 2]\n    n = len(xs)\n    total = sum(xs)\n    p = prod(xs)\n    lo = min(xs)\n    hi = max(xs)\n    avg = mean(xs)\n    med = median(xs)\n    cs = cumsum(xs)\n    d = diff(xs)\n    sr = sorted(xs)\n    sk = sorted(xs, key=x => -x, reverse=true)\n    rv = reversed(xs)\n    z = zip([1, 2], [\"a\", \"b\"])\n    pr = pairs(xs)\n    tr = triples(xs)\n    cb = count_by([\"a\", \"b\", \"a\"])\n    gb = group_by(xs, x => x % 2)\n    u = unique(xs)\n    tp = transpose([[1, 2], [3, 4]])\n    fl = flatten([[1], [2]])\n    rp = repeat(\"x\", 3)\n    st = set(xs)\n    flags = find([true, false])\n    e = all([true])\n    y = any([false])\n    g = gcd(12, 18)\n    l = lcm([4, 6])\n    sn = sign(xs)\n    sq = sqrt(xs)\n    flr = floor(2.5)\n    cl = ceil(xs)\n    rd = round(2.5)\n    ab = abs(xs)\n    t = sum([true, false])\n    print(n, total, p, lo, hi, avg, med, cs, d, sr, sk, rv, z, pr, tr, cb, gb, u, tp, fl, rp, st, flags, e, y, g, l, sn, sq, flr, cl, rd, ab, t)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    let str = Type::Str;
    assert_eq!(var(&a, scope.clone(), "n"), int());
    assert_eq!(var(&a, scope.clone(), "total"), int());
    assert_eq!(var(&a, scope.clone(), "p"), int());
    assert_eq!(var(&a, scope.clone(), "lo"), int());
    assert_eq!(var(&a, scope.clone(), "avg"), Type::Float);
    assert_eq!(var(&a, scope.clone(), "cs"), list(int()));
    assert_eq!(var(&a, scope.clone(), "d"), list(int()));
    assert_eq!(var(&a, scope.clone(), "sr"), list(int()));
    assert_eq!(
        var(&a, scope.clone(), "z"),
        list(tuple(vec![int(), str.clone()]))
    );
    assert_eq!(
        var(&a, scope.clone(), "pr"),
        list(tuple(vec![int(), int()]))
    );
    assert_eq!(
        var(&a, scope.clone(), "tr"),
        list(tuple(vec![int(), int(), int()]))
    );
    assert_eq!(
        var(&a, scope.clone(), "cb"),
        Type::Dict(Box::new(str), Box::new(int()))
    );
    assert_eq!(
        var(&a, scope.clone(), "gb"),
        Type::Dict(Box::new(int()), Box::new(list(int())))
    );
    assert_eq!(var(&a, scope.clone(), "u"), list(int()));
    assert_eq!(var(&a, scope.clone(), "tp"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "fl"), list(int()));
    assert_eq!(var(&a, scope.clone(), "rp"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "st"), Type::Set(Box::new(int())));
    assert_eq!(var(&a, scope.clone(), "flags"), list(int()));
    assert_eq!(var(&a, scope.clone(), "e"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "g"), int());
    assert_eq!(var(&a, scope.clone(), "l"), int());
    assert_eq!(var(&a, scope.clone(), "sn"), list(int()));
    assert_eq!(var(&a, scope.clone(), "sq"), list(Type::Float));
    assert_eq!(var(&a, scope.clone(), "flr"), int());
    assert_eq!(var(&a, scope.clone(), "cl"), list(int()));
    assert_eq!(var(&a, scope.clone(), "ab"), list(int()));
    // сумма логических значений — число
    assert_eq!(var(&a, scope, "t"), int());
    assert_eq!(
        messages("part1:\n    print(len(5))\n"),
        vec![(
            2,
            "в len(…) ожидается список, строка, словарь, множество, сетка или RectIndex, а это целое число"
                .to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    print(sum([\"a\"]))\n"),
        vec![(2, "ожидалось число, а получено строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(zip([1]))\n"),
        vec![(
            2,
            "«zip» принимает от 2 до 4 аргументов, а передано 1".to_string()
        )]
    );
}

#[test]
fn parameters_are_passed_by_how_the_function_uses_them() {
    let text = "part1:\n    fn push(xs):\n        xs.append(1)\n    fn size(xs):\n        return len(xs)\n    fn replace(xs):\n        xs = [1]\n        return xs\n    fn plain(n):\n        return n + 1\n    fn outer(ys):\n        push(ys)\n    fn reader(zs):\n        return size(zs)\n    fn word(w):\n        return w.upper()\n    xs = [1]\n    push(xs)\n    size(xs)\n    replace(xs)\n    plain(1)\n    outer(xs)\n    reader(xs)\n    word(\"a\")\n";
    let a = analyze_src(text).expect("без ошибок");
    let key = |name: &str| part1(name);
    assert_eq!(a.param_modes[&key("push")], vec![ParamMode::Mutate]);
    assert_eq!(a.param_modes[&key("size")], vec![ParamMode::Read]);
    assert_eq!(a.param_modes[&key("replace")], vec![ParamMode::Value]);
    assert_eq!(a.param_modes[&key("plain")], vec![ParamMode::Value]);
    // изменение распространяется через вызов
    assert_eq!(a.param_modes[&key("outer")], vec![ParamMode::Mutate]);
    assert_eq!(a.param_modes[&key("reader")], vec![ParamMode::Read]);
    // строка — контейнер: по ссылке для чтения
    assert_eq!(a.param_modes[&key("word")], vec![ParamMode::Read]);
}

#[test]
fn optional_values_in_tuples_are_allowed() {
    // кортеж — запись, а не коллекция: значение, которое «может отсутствовать», в нём допустимо
    let text = "part1:\n    x = null\n    p = (x, 1)\n    print(p)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "p"), tuple(vec![Type::Null, int()]));
}

#[test]
fn dataset_operations() {
    let text = "part1:\n    xs = [3, 1, 4, 1, 5]\n    ys = xs * 2 + 1\n    big = xs[xs > 2]\n    xs[0] = xs[0] * 2\n    parts = [1, 2] ++ [3] ++ xs\n    rest = xs -- [1] & [1, 4] | [9] ^ [9]\n    qs = xs / 2 % 3 ** 2\n    a = {1, 2}\n    b = a -- {2} & {2, 3} | {4} ^ {4}\n    mask = xs == [3, 1, 4, 1, 5]\n    small = 2 - xs\n    fl = [1.5] * 2\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    for name in ["ys", "big", "parts", "rest", "qs", "small"] {
        assert_eq!(var(&a, scope.clone(), name), list(int()), "{name}");
    }
    assert_eq!(var(&a, scope.clone(), "fl"), list(Type::Float));
    assert_eq!(var(&a, scope.clone(), "b"), Type::Set(Box::new(int())));
    assert_eq!(var(&a, scope.clone(), "mask"), list(Type::Bool));
    // маска — не логическое значение: условием стать не может
    assert_eq!(
        messages("part1:\n    xs = [1]\n    if xs == [1]:\n        print(1)\n"),
        vec![(
            3,
            "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)"
                .to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    a = {1}\n    b = a ++ {2}\n"),
        vec![(
            3,
            "++ сцепляет два списка (для строк + и ++ соединяют)".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    xs = [1]\n    ys = xs ++ 2\n"),
        vec![(
            3,
            "операции ++ -- & | ^ определены для двух списков или двух множеств".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    xs = [\"a\"]\n    ys = xs * 2\n"),
        vec![(3, "ожидалось число, а получено строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    a = {1}\n    b = a * 2\n"),
        vec![(
            3,
            "арифметика определена для списка и числа; у множества элементы не пронумерованы"
                .to_string()
        )]
    );
}

fn grid_type() -> Type {
    Type::Grid
}

#[test]
fn grid_types() {
    let text = "part1:\n    g = Grid(\"ab\\ncd\")\n    h = Grid([\"ab\", \"cd\"])\n    start = g.find(\"a\")\n    all = g.find_all(\"a\")\n    n = g.count(\"a\")\n    nb = g.neighbors((0, 0))\n    nb8 = g.neighbors((0, 0), diag=true)\n    rows = g.rows\n    w = g.w\n    r = g.rotate().flip().transpose()\n    if start != null:\n        print(g[start], g.bfs(start), g.path(start, (1, 1)), g.path(start, (1, 1), passable=(a, b) => a == b), g.bfs(start, diag=true))\n    print(all, n, nb, nb8, rows, w, r, g.regions(), len(g), DIRS4, DIRS8, \"A\".code(), 66.chr())\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "g"), grid_type());
    assert_eq!(var(&a, scope.clone(), "h"), grid_type());
    let point = || tuple(vec![int(), int()]);
    assert_eq!(
        var(&a, scope.clone(), "start"),
        Type::Opt(Box::new(point()))
    );
    assert_eq!(var(&a, scope.clone(), "all"), list(point()));
    assert_eq!(var(&a, scope.clone(), "n"), int());
    assert_eq!(var(&a, scope.clone(), "nb"), list(point()));
    assert_eq!(var(&a, scope.clone(), "w"), int());
    assert_eq!(var(&a, scope.clone(), "rows"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "r"), grid_type());
    // непроверенный результат find нельзя передавать в path
    assert_eq!(
        messages("part1:\n    g = Grid(\"ab\")\n    print(g.path(g.find(\"a\"), (0, 0)))\n"),
        vec![(3, MAYBE_NULL.to_string())]
    );
    assert_eq!(
        messages("part1:\n    g = Grid(\"ab\")\n    print(g.find(\"ab\"))\n"),
        vec![(3, "ожидался тип Char, а получен Str".to_string())]
    );
    assert_eq!(
        messages(
            "part1:\n    g = Grid(\"ab\")\n    print(g.path((0, 0), passable=(a, b) => a.code()))\n"
        ),
        vec![(3, "«path» принимает 2 аргумента, а передано 1".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(Grid([1]))\n"),
        vec![(2, "числовой литерал не может быть строка".to_string())]
    );
}

#[test]
fn graph_and_simulation_types() {
    let text = "part1:\n    edges = {\"a\": [\"b\"]}\n    d = bfs(\"a\", v => edges[v])\n    o = dfs(\"a\", v => edges[v])\n    p = path(\"a\", \"b\", v => edges[v])\n    w = dijkstra((0, 0), v => [((1, 0), 2)])\n    c = components([1, 2], v => [])\n    t = toposort([1, 2], {1: [2]})\n    f = fixpoint(3, x => x / 2)\n    y = cycle(3, x => x * 2 % 7)\n    z = repeat(3, x => x + 1, 4)\n    k = crt(2, 3, 3, 5)\n    s = solve([[2, 1]], [3])\n    e = extrapolate([1, 4], 3)\n    print(d, o, p, w, c, t, f, y, z, k, s, e)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    let point = || tuple(vec![int(), int()]);
    assert_eq!(
        var(&a, scope.clone(), "d"),
        Type::Dict(Box::new(Type::Str), Box::new(int()))
    );
    assert_eq!(var(&a, scope.clone(), "o"), list(Type::Str));
    assert_eq!(
        var(&a, scope.clone(), "p"),
        Type::Opt(Box::new(list(Type::Str)))
    );
    assert_eq!(
        var(&a, scope.clone(), "w"),
        Type::Dict(Box::new(point()), Box::new(int()))
    );
    assert_eq!(var(&a, scope.clone(), "c"), list(list(int())));
    assert_eq!(
        var(&a, scope.clone(), "t"),
        Type::Opt(Box::new(list(int())))
    );
    assert_eq!(var(&a, scope.clone(), "f"), tuple(vec![int(), int()]));
    assert_eq!(var(&a, scope.clone(), "y"), tuple(vec![int(), int()]));
    assert_eq!(var(&a, scope.clone(), "z"), int());
    assert_eq!(
        var(&a, scope.clone(), "k"),
        Type::Opt(Box::new(tuple(vec![int(), int()])))
    );
    assert_eq!(
        var(&a, scope.clone(), "s"),
        Type::Opt(Box::new(list(Type::Float)))
    );
    assert_eq!(var(&a, scope, "e"), Type::Float);
    // `and` передаёт факт о null правой части
    assert!(
        analyze_src("part1:\n    p = null\n    if p != null and p > 0:\n        print(p)\n")
            .is_ok()
    );
}

#[test]
fn grid_iteration_and_pairs() {
    let text = "part1:\n    g = Grid(\"ab\")\n    for x, y in g:\n        print(g[x, y])\n    for p in [(1, 2)]:\n        print(p[0])\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "x"), int());
    assert_eq!(var(&a, scope, "y"), int());
}

#[test]
fn min_and_max_with_a_list_and_a_number() {
    let text = "part1:\n    xs = [3, 1, 4]\n    a = min(xs, 2)\n    b = max(2, xs)\n    c = max([1.5], 2)\n";
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "a"), list(int()));
    assert_eq!(var(&a, scope.clone(), "b"), list(int()));
    assert_eq!(var(&a, scope, "c"), list(Type::Float));
    assert_eq!(
        messages("part1:\n    print(min([1], \"a\"))\n"),
        vec![(
            2,
            "«min» со списком принимает вторым аргументом число, а здесь строка".to_string()
        )]
    );
}

#[test]
fn a_function_needing_two_type_sets_asks_for_a_second_name() {
    assert_eq!(
        messages("part1:\n    fn f(x):\n        return x + 1\n    print(f(1), f(\"a\"))\n"),
        vec![(4, "параметр «x» функции «f» нужен с разными типами: целое число и строка: функция имеет один набор типов, дайте функции с другими типами второе имя".to_string())]
    );
}

#[test]
fn indirect_param_mutation_through_index() {
    let text = "part1:\n    fn push(xs):\n        xs.append(1)\n    fn update(groups):\n        push(groups[0])\n    fn deep(cube):\n        push(cube[0][1])\n    gs = [[1]]\n    update(gs)\n    cs = [[[1], [2]]]\n    deep(cs)\n";
    let a = analyze_src(text).expect("без ошибок");
    assert_eq!(a.param_modes[&part1("push")], vec![ParamMode::Mutate]);
    assert_eq!(a.param_modes[&part1("update")], vec![ParamMode::Mutate]);
    assert_eq!(a.param_modes[&part1("deep")], vec![ParamMode::Mutate]);
}

#[test]
fn hidden_common_parameter_aliasing() {
    // общий контейнер меняется и через параметр, и напрямую
    assert_eq!(
        messages(
            "common:\n    xs = [1, 2]\n\npart1:\n    fn add_to(p):\n        xs.append(9)\n        p.append(10)\n    add_to(xs)\n"
        ),
        vec![(
            8,
            "общий контейнер «xs» передан параметром функции «add_to», которая сама обращается к «xs»".to_string()
        )]
    );
    // параметр меняется, функция читает тот же общий контейнер
    assert_eq!(
        messages(
            "common:\n    xs = [1, 2]\n\npart1:\n    fn f(p):\n        p.append(len(xs))\n    f(xs)\n"
        ),
        vec![(
            7,
            "общий контейнер «xs» передан параметром функции «f», которая сама обращается к «xs»"
                .to_string()
        )]
    );
    // параметр только читается, но функция меняет тот же общий контейнер (в том числе транзитивно)
    assert_eq!(
        messages(
            "common:\n    xs = [1, 2]\n\npart1:\n    fn h():\n        xs.append(1)\n    fn f(p):\n        h()\n        return len(p)\n    print(f(xs))\n"
        ),
        vec![(
            10,
            "общий контейнер «xs» передан параметром функции «f», которая сама обращается к «xs»"
                .to_string()
        )]
    );
    // косвенная мутация общего контейнера через вспомогательную функцию
    assert_eq!(
        messages(
            "common:\n    xs = [1, 2]\n\npart1:\n    fn push(a):\n        a.append(1)\n    fn h():\n        push(xs)\n    fn f(p):\n        h()\n        return len(p)\n    print(f(xs))\n"
        ),
        vec![(
            12,
            "общий контейнер «xs» передан параметром функции «f», которая сама обращается к «xs»"
                .to_string()
        )]
    );
    // элемент общего контейнера по индексу
    assert_eq!(
        messages(
            "common:\n    grid = [[1]]\n\npart1:\n    fn f(row):\n        row.append(2)\n        return len(grid)\n    print(f(grid[0]))\n"
        ),
        vec![(
            8,
            "общий контейнер «grid» передан параметром функции «f», которая сама обращается к «grid»".to_string()
        )]
    );
    // оба только читают — допустимо
    assert!(
        analyze_src(
            "common:\n    xs = [1, 2]\n\npart1:\n    fn f(p):\n        return len(p) + len(xs)\n    print(f(xs))\n"
        )
        .is_ok()
    );
    // разные общие контейнеры — допустимо
    assert!(
        analyze_src(
            "common:\n    best = []\n    seen = set()\n\npart1:\n    fn visit(path):\n        path.append(1)\n        seen.add(7)\n    visit(best)\n"
        )
        .is_ok()
    );
    // параметр передаётся по значению (переприсваивается) — допустимо
    assert!(
        analyze_src(
            "common:\n    xs = [1, 2]\n\npart1:\n    fn f(p):\n        p = [0]\n        xs.append(3)\n        return len(p)\n    print(f(xs))\n"
        )
        .is_ok()
    );
    // затенение параметром, локальной переменной, переменной цикла или параметром лямбды — допустимо
    let shadowed = concat!(
        "common:\n    xs = [1, 2]\n\npart1:\n",
        "    fn same_param(xs):\n        xs.append(1)\n",
        "    same_param(xs)\n",
        "    fn mut_common(p):\n        xs.append(1)\n        return len(p)\n",
        "    fn via_param(xs):\n        return mut_common(xs)\n",
        "    fn via_local():\n        xs = [3]\n        return mut_common(xs)\n",
        "    for xs in [[1]]:\n        print(mut_common(xs))\n",
        "    print([[1]].map(xs => mut_common(xs)))\n",
        "    print(via_param([5]), via_local())\n"
    );
    assert!(analyze_src(shadowed).is_ok(), "{:?}", messages(shadowed));
}

#[test]
fn stored_lambda_null_captures_in_callbacks_and_nested_lambdas() {
    let find_fn = "    fn f(i):\n        if i > 0:\n            return i\n        return null\n";
    // передача в map/sorted/min/fixpoint после обнуления захваченной переменной
    let map_case = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        p = null\n        print([1].map(g))\n{find_fn}"
    );
    assert_eq!(
        messages(&map_case),
        vec![(
            6,
            "стрелочная функция «g» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    let sorted_case = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        p = null\n        print(sorted([1], key=g))\n{find_fn}"
    );
    assert_eq!(
        messages(&sorted_case),
        vec![(
            6,
            "стрелочная функция «g» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    let min_case = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        p = null\n        print(min([1], key=g))\n{find_fn}"
    );
    assert_eq!(
        messages(&min_case),
        vec![(
            6,
            "стрелочная функция «g» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    let fixpoint_case = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        p = null\n        print(fixpoint(1, g))\n{find_fn}"
    );
    assert_eq!(
        messages(&fixpoint_case),
        vec![(
            6,
            "стрелочная функция «g» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    // вызов сохранённой лямбды из вложенной лямбды
    let nested_call = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        p = null\n        print([1].map(y => g(y)))\n{find_fn}"
    );
    assert_eq!(
        messages(&nested_call),
        vec![(
            6,
            "стрелочная функция «g» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    // сохранённая лямбда h, вызывающая сохранённую лямбду g, наследует её захваты
    let wrapped_call = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        h = y => g(y)\n        p = null\n        print(h(1))\n{find_fn}"
    );
    assert_eq!(
        messages(&wrapped_call),
        vec![(
            7,
            "стрелочная функция «h» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    let wrapped_map = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        h = y => g(y)\n        p = null\n        print([1].map(h))\n{find_fn}"
    );
    assert_eq!(
        messages(&wrapped_map),
        vec![(
            7,
            "стрелочная функция «h» использует «p», которое здесь может оказаться null: проверьте «p» до вызова".to_string()
        )]
    );
    // когда p проверено — вызов и передача в map законны
    let ok = format!(
        "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n        h = y => g(y)\n        print([1].map(g), [1].map(h), h(2))\n{find_fn}"
    );
    assert!(analyze_src(&ok).is_ok(), "{:?}", messages(&ok));
    // затенение имени p параметром вложенной лямбды не вызывает ложного срабатывания
    let shadowed_param = format!(
        "part1:\n    p = f(1)\n    h = x => [1].map(p => p + x)\n    p = null\n    print(h(1))\n{find_fn}"
    );
    assert!(
        analyze_src(&shadowed_param).is_ok(),
        "{:?}",
        messages(&shadowed_param)
    );
}

#[test]
fn set_arithmetic_and_builtin_element_checks() {
    let set_arith = "арифметика определена для списков; у множества элементы не пронумерованы";
    assert_eq!(
        messages("part1:\n    a = {1, 2} + {3, 4}\n"),
        vec![(2, set_arith.to_string())]
    );
    assert_eq!(
        messages("part1:\n    a = {1, 2} + [3, 4]\n"),
        vec![(2, set_arith.to_string())]
    );
    assert_eq!(
        messages("part1:\n    a = [1, 2] + {3, 4}\n"),
        vec![(2, set_arith.to_string())]
    );
    // смешанные операции -- & | ^ сохраняют форму левого операнда
    let mixed =
        analyze_src("part1:\n    a = [1, 2] -- {2}\n    b = {1, 2} -- [2]\n").expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&mixed, scope.clone(), "a"), list(int()));
    assert_eq!(var(&mixed, scope, "b"), Type::Set(Box::new(int())));

    // проверки типов элементов встроенных функций
    assert_eq!(
        messages("part1:\n    print(mean([\"a\"]))\n"),
        vec![(2, "ожидалось число, а получено строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(median([\"a\"]))\n"),
        vec![(2, "ожидалось число, а получено строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(cumsum([\"a\"]))\n"),
        vec![(2, "ожидалось число, а получено строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(diff([true]))\n"),
        vec![(
            2,
            "ожидалось число, а получено логическое значение".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    print(lcm([1.5]))\n"),
        vec![(2, "несовместимые типы: Int и Float".to_string())]
    );
    let add_float = messages("part1:\n    s = set()\n    s.add(1.5)\n");
    assert!(
        add_float
            .iter()
            .any(|(_, m)| m == &format!("{NOT_A_KEY} дробное число")),
        "{add_float:?}"
    );
    let add_list = messages("part1:\n    s = set()\n    s.add([1])\n");
    assert!(
        add_list
            .iter()
            .any(|(_, m)| m == &format!("{NOT_A_KEY} список из целое число")),
        "{add_list:?}"
    );
}

#[test]
fn tuple_length_limit_and_nested_for_patterns() {
    let ok12 = "part1:\n    t = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)\n    print(t)\n";
    assert!(analyze_src(ok12).is_ok(), "{:?}", messages(ok12));
    assert_eq!(
        messages("part1:\n    t = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13)\n"),
        vec![(
            2,
            "кортеж может содержать не более 12 элементов".to_string()
        )]
    );

    // вложенные образцы со внешними скобками в for
    let nested = "part1:\n    for (a, (b, c)) in [(1, (2, 3))]:\n        print(a + b + c)\n    for (k, (s, n)) in {\"k\": (10, 20)}:\n        print(k + \"!\", s + n)\n";
    let a = analyze_src(nested).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "a"), int());
    assert_eq!(var(&a, scope.clone(), "b"), int());
    assert_eq!(var(&a, scope.clone(), "c"), int());
    assert_eq!(var(&a, scope.clone(), "k"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "s"), int());
    assert_eq!(var(&a, scope, "n"), int());

    // без внешних скобок сохраняется семантика «номер и элемент»
    let unparen = "part1:\n    for idx, (k, pair) in {\"k\": (10, 20)}:\n        print(idx + 1, k + \"!\", pair[0] + pair[1])\n";
    let a = analyze_src(unparen).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "idx"), int());
    assert_eq!(var(&a, scope.clone(), "k"), Type::Str);
    assert_eq!(var(&a, scope, "pair"), tuple(vec![int(), int()]));
}

#[test]
fn wildcards_in_assign_for_comp_and_lambda() {
    let text = concat!(
        "part1:\n",
        "    _ = 42\n",
        "    _, _, z = (1, \"a\", true)\n",
        "    a, (_, b) = (10, (\"hi\", 20))\n",
        "    for _ in 0..5:\n",
        "        pass\n",
        "    for _, y in [(1, \"x\")]:\n",
        "        print(y + \"!\")\n",
        "    for _, v in {\"k\": 7}:\n",
        "        print(v + 1)\n",
        "    cs = [x for _ in 0..2 for x in 0..3]\n",
        "    ds = [1, 2].map(_ => 9)\n",
        "    print(z, a, b, cs, ds)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "z"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "a"), int());
    assert_eq!(var(&a, scope.clone(), "b"), int());
    assert_eq!(var(&a, scope.clone(), "cs"), list(int()));
    assert_eq!(var(&a, scope.clone(), "ds"), list(int()));
    // `_` никогда не регистрируется как переменная
    assert!(
        !a.vars.keys().any(|(_, n)| n == "_" || n.starts_with("_#")),
        "{:?}",
        a.vars.keys().collect::<Vec<_>>()
    );
    assert!(a.loop_vars.values().any(|vs| vs.iter().any(|v| v == "_")));
    assert!(
        a.comp_clauses
            .values()
            .any(|cs| cs.iter().any(|(vs, _)| vs == &vec!["_".to_string()]))
    );
    assert_eq!(
        messages("part1:\n    print(_)\n"),
        vec![(
            2,
            "«_» нельзя использовать как значение: оно служит только для пропуска".to_string()
        )]
    );
}

#[test]
fn ranges_and_membership() {
    let text = concat!(
        "part1:\n",
        "    r1 = 0..5\n",
        "    r2 = 1..=5\n",
        "    ok1 = 3 in 0..10\n",
        "    ok2 = 5 not in 1..=4\n",
        "    s = sum(0..5)\n",
        "    sq = (0..5).map(x => x * x)\n",
        "    total = 0\n",
        "    for i in 1..=4:\n",
        "        total += i\n",
        "    print(r1, r2, ok1, ok2, s, sq, total)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "r1"), list(int()));
    assert_eq!(var(&a, scope.clone(), "r2"), list(int()));
    assert_eq!(var(&a, scope.clone(), "ok1"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "ok2"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "s"), int());
    assert_eq!(var(&a, scope.clone(), "sq"), list(int()));
    assert_eq!(var(&a, scope, "total"), int());

    assert_eq!(
        messages("part1:\n    r = 0..1.5\n"),
        vec![(2, "ожидался тип Int, а получен Float".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(\"a\" in 0..5)\n"),
        vec![(2, "строковый литерал не может быть целое число".to_string())]
    );
}

#[test]
fn unwrap_and_coalesce_operators() {
    let find_fn = "    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
    let text = format!(
        concat!(
            "part1:\n",
            "    g = Grid(\"ab\")\n",
            "    p = g.find(\"a\")!\n",
            "    x = find(1)\n",
            "    y = x!\n",
            "    if x != null:\n",
            "        z = x!\n",
            "        print(z + 1)\n",
            "    a = find(1) ?? 0\n",
            "    b = find(1) ?? find(2) ?? 0\n",
            "    c = find(1) ?? find(2)\n",
            "    d = c ?? 5\n",
            "    base = 10\n",
            "    e = find(1) ?? base\n",
            "    f = v => x ?? v\n",
            "    print(p, y, a, b, d, e, base + 1, f(3))\n",
            "{}"
        ),
        find_fn
    );
    let a = analyze_src(&text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "p"), tuple(vec![int(), int()]));
    assert_eq!(var(&a, scope.clone(), "y"), int());
    assert_eq!(var(&a, scope.clone(), "a"), int());
    assert_eq!(var(&a, scope.clone(), "b"), int());
    assert_eq!(var(&a, scope.clone(), "c"), Type::Opt(Box::new(int())));
    assert_eq!(var(&a, scope.clone(), "d"), int());
    assert_eq!(var(&a, scope.clone(), "base"), int());
    assert_eq!(var(&a, scope, "e"), int());

    // `x = null; y = x! + 1` и `x = null; y = x ?? 1` заполняют null_inner
    let null_unwrap = analyze_src(
        "part1:\n    x = null\n    y = x! + 1\n    z = null\n    w = z ?? 2\n    print(y, w)\n",
    )
    .expect("без ошибок");
    assert_eq!(null_unwrap.null_inner[&part1("x")], int());
    assert_eq!(null_unwrap.null_inner[&part1("z")], int());

    // ленивость `??`: `a` не считается не-null внутри правой части
    let lazy_err = format!("part1:\n    a = find(1)\n    print(a ?? (a + 1))\n{find_fn}");
    assert_eq!(messages(&lazy_err), vec![(3, MAYBE_NULL.to_string())]);

    // цепочка `a ?? b` остаётся Opt, если правая часть Opt
    let chain_opt = format!("part1:\n    c = find(1) ?? find(2)\n    print(c + 1)\n{find_fn}");
    assert_eq!(messages(&chain_opt), vec![(3, MAYBE_NULL.to_string())]);

    // ошибки на не-опциональных значениях
    assert_eq!(
        messages("part1:\n    print(5!)\n"),
        vec![(
            2,
            "«!» применяется к значению, которое может быть null".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    x = 5\n    print(x!)\n"),
        vec![(
            3,
            "«!» применяется к значению, которое может быть null".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    print(5 ?? 1)\n"),
        vec![(
            2,
            "«??» применяется к значению, которое может быть null".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    x = 5\n    print(x ?? 1)\n"),
        vec![(
            3,
            "«??» применяется к значению, которое может быть null".to_string()
        )]
    );
}

#[test]
fn index_default_read_and_aug_assign() {
    let text = concat!(
        "part1:\n",
        "    m = {\"a\": 1}\n",
        "    v = m[\"b\", default=0]\n",
        "    cnt = {}\n",
        "    cnt[\"x\", default=0] += 1\n",
        "    fn bump(d, k):\n",
        "        d[k, default=0] += 1\n",
        "    bump(cnt, \"y\")\n",
        "    print(v, cnt)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "v"), int());
    assert_eq!(
        var(&a, scope.clone(), "cnt"),
        Type::Dict(Box::new(Type::Str), Box::new(int()))
    );
    assert!(a.mutated.contains(&(scope, "cnt".to_string())));
    assert_eq!(
        a.param_modes[&part1("bump")],
        vec![ParamMode::Mutate, ParamMode::Read]
    );

    assert_eq!(
        messages("part1:\n    xs = [1]\n    print(xs[0, default=0])\n"),
        vec![(
            3,
            "индекс с default= определён только для словаря, а это список из целое число"
                .to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    m = {\"a\": 1}\n    x = null\n    print(m[\"b\", default=x])\n"),
        vec![(4, NO_NULL_IN_COLLECTION.to_string())]
    );
}

#[test]
fn bitwise_ops_and_tuple_coordinate_arithmetic() {
    let text = concat!(
        "part1:\n",
        "    a = 1 << 4\n",
        "    b = a >> 2\n",
        "    c = (a & 255) | (b ^ 3)\n",
        "    d = 1 | 2\n",
        "    fn bxor(x, y):\n",
        "        return x ^ y\n",
        "    fn sxor(x, y):\n",
        "        return x ^ y\n",
        "    e = bxor(5, 3)\n",
        "    f = sxor({1, 2}, {2, 3})\n",
        "    p = (1, 2) + NORTH\n",
        "    q = p - EAST\n",
        "    r = p * 3\n",
        "    s = 2 * p\n",
        "    p += SOUTH\n",
        "    p3 = (1, 2, 3) + (4, 5, 6)\n",
        "    q3 = p3 * 2\n",
        "    r3 = 3 * p3\n",
        "    print(a, b, c, d, e, f, p, q, r, s, p3, q3, r3)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    for name in ["a", "b", "c", "d", "e"] {
        assert_eq!(var(&a, scope.clone(), name), int(), "{name}");
    }
    assert_eq!(var(&a, scope.clone(), "f"), Type::Set(Box::new(int())));
    let pt2 = tuple(vec![int(), int()]);
    let pt3 = tuple(vec![int(), int(), int()]);
    for name in ["p", "q", "r", "s"] {
        assert_eq!(var(&a, scope.clone(), name), pt2, "{name}");
    }
    for name in ["p3", "q3", "r3"] {
        assert_eq!(var(&a, scope.clone(), name), pt3, "{name}");
    }

    assert_eq!(
        messages("part1:\n    x = 1.5 << 2\n"),
        vec![(2, "ожидался тип Int, а получен Float".to_string())]
    );
    assert_eq!(
        messages("part1:\n    x = 1.5 & 2\n"),
        vec![(
            2,
            "операции & | ^ определены для целых чисел, списков и множеств".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    x = (1, 2) + (1, 2, 3)\n"),
        vec![(
            2,
            "сложение и вычитание кортежей определены для пар и троек чисел одинаковой длины"
                .to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    x = (1, 2) * (3, 4)\n"),
        vec![(
            2,
            "умножение кортежа определено для пары или тройки чисел и скаляра".to_string()
        )]
    );
    // Литеральный кортеж продвигается до дробного при умножении на Float, а закреплённый Int-кортеж — нет
    let af = analyze_src("part1:\n    x = (1, 2) * 1.5\n").expect("float tuple mul");
    assert_eq!(
        var(&af, Scope::Part(SectionKind::Part1), "x"),
        Type::Tuple(vec![Type::Float, Type::Float])
    );
    assert!(
        messages("part1:\n    p = (1, 2)\n    xs = [10, 20]\n    _ = xs[p[0]]\n    x = p * 1.5\n")
            .iter()
            .any(|(_, m)| m.contains("Int") && m.contains("Float"))
    );
}

#[test]
fn multi_clause_set_dict_and_call_comprehensions() {
    let text = concat!(
        "part1:\n",
        "    pairs_xy = [(x, y) for x in 0..3 for y in 0..x if x + y > 1]\n",
        "    sc = {x + y for x in [1, 2] for y in [10, 20]}\n",
        "    dc = {k: v * 2 for k, v in {\"a\": 1, \"b\": 2} if v > 0}\n",
        "    total = sum(x * x for x in 0..5)\n",
        "    print(pairs_xy, sc, dc, total)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(
        var(&a, scope.clone(), "pairs_xy"),
        list(tuple(vec![int(), int()]))
    );
    assert_eq!(var(&a, scope.clone(), "sc"), Type::Set(Box::new(int())));
    assert_eq!(
        var(&a, scope.clone(), "dc"),
        Type::Dict(Box::new(Type::Str), Box::new(int()))
    );
    assert_eq!(var(&a, scope, "total"), int());
    assert!(a.comp_clauses.values().any(|cs| cs.len() == 2));

    assert_eq!(
        messages("part1:\n    s = {1.5 for _ in 0..2}\n"),
        vec![(2, format!("{NOT_A_KEY} дробное число"))]
    );
    assert_eq!(
        messages("part1:\n    m = {1.5: 1 for _ in 0..2}\n"),
        vec![(2, format!("{NOT_A_KEY} дробное число"))]
    );
    assert_eq!(
        messages("part1:\n    x = null\n    m = {i: x for i in 0..2}\n"),
        vec![(3, NO_NULL_IN_COLLECTION.to_string())]
    );
}

#[test]
fn match_stmt_expr_patterns_opt_and_flow() {
    let find_fn = "    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
    let text = format!(
        concat!(
            "part1:\n",
            "    opt = find(1)\n",
            "    v1 = match opt {{\n",
            "        null => 0,\n",
            "        x => x + 1,\n",
            "    }}\n",
            "    v2 = match opt {{\n",
            "        x => x + 2,\n",
            "        null => 0,\n",
            "    }}\n",
            "    v3 = match opt {{\n",
            "        null => 0,\n",
            "        _ => opt + 3,\n",
            "    }}\n",
            "    g = Grid(\"ab\")\n",
            "    ch = match g[0, 0] {{\n",
            "        \"a\" => 1,\n",
            "        \"b\" => 2,\n",
            "        _ => 0,\n",
            "    }}\n",
            "    line = \"x=10, y=20\"\n",
            "    parsed = match line {{\n",
            "        parse(\"x={{int}}, y={{int}}\", (px, py)) if px > 0 => px + py,\n",
            "        parse(\"done\") => 0,\n",
            "        _ => -1,\n",
            "    }}\n",
            "    lst = match [1, 2, 3] {{\n",
            "        [] => 0,\n",
            "        [h, ..t] => h + len(t),\n",
            "    }}\n",
            "    rng = match 4 {{\n",
            "        1 | 2 => 10,\n",
            "        3..=5 => 20,\n",
            "        _ => fail(\"bad\"),\n",
            "    }}\n",
            "    nested = match (find(1), 5) {{\n",
            "        (null, y) => y,\n",
            "        (x, y) => x + y,\n",
            "    }}\n",
            "    mapped = [(1, 2), (3, 4)].map(match {{\n",
            "        (a, b) => a + b,\n",
            "    }})\n",
            "    fm = match {{\n",
            "        null => 0,\n",
            "        n => n * 2,\n",
            "    }}\n",
            "    fr = fm(find(3)) + fm(4)\n",
            "    base = 7\n",
            "    maybe = match 1 {{\n",
            "        0 => null,\n",
            "        _ => base,\n",
            "    }}\n",
            "    match opt:\n",
            "        case null => fail(\"missing\")\n",
            "        case _ => pass\n",
            "    after_opt = opt + 10\n",
            "    match 2:\n",
            "        case 1 => out = 10\n",
            "        case _ => out = 20\n",
            "    print(v1, v2, v3, ch, parsed, lst, rng, nested, mapped, fr, base + 1, maybe, after_opt, out)\n",
            "{}"
        ),
        find_fn
    );
    let a = analyze_src(&text).expect("без ошибок");
    let (scope, _) = part1("");
    for name in [
        "v1",
        "v2",
        "v3",
        "ch",
        "parsed",
        "lst",
        "rng",
        "nested",
        "fr",
        "base",
        "after_opt",
        "out",
    ] {
        assert_eq!(var(&a, scope.clone(), name), int(), "{name}");
    }
    assert_eq!(var(&a, scope.clone(), "mapped"), list(int()));
    assert_eq!(var(&a, scope, "maybe"), Type::Opt(Box::new(int())));
    assert!(!a.match_expr_vars.is_empty());
    assert!(!a.match_stmt_vars.is_empty());

    // `_` без предшествующего `null` НЕ делает `opt` проверенным
    let wild_unchecked =
        format!("part1:\n    opt = find(1)\n    print(match opt {{ _ => opt + 1 }})\n{find_fn}");
    assert_eq!(messages(&wild_unchecked), vec![(3, MAYBE_NULL.to_string())]);

    // переменная образца не видна после `match`
    let leak = "part1:\n    match 1:\n        case v => print(v)\n    print(v)\n";
    assert_eq!(
        messages(leak),
        vec![(
            4,
            "имя «v» принадлежит ветви match: снаружи оно не видно".to_string()
        )]
    );

    // `fail` в ветке `if` завершает ветку, поэтому `x` проверен после `if`
    let fail_flow = format!(
        "part1:\n    x = find(1)\n    if x == null:\n        fail(\"no\")\n    print(x + 1)\n{find_fn}"
    );
    assert!(
        analyze_src(&fail_flow).is_ok(),
        "{:?}",
        messages(&fail_flow)
    );
}

#[test]
fn combinatorics_graph_intervals_directions_and_math_builtins() {
    let text = concat!(
        "part1:\n",
        "    xs = [1, 2, 3]\n",
        "    p1 = permutations(xs)\n",
        "    p2 = permutations(xs, 2)\n",
        "    c1 = combinations(xs, 2)\n",
        "    c2 = comb_rep(xs, 2)\n",
        "    pr2 = product(xs, [\"a\", \"b\"])\n",
        "    pr3 = product(xs, [\"a\"], [true])\n",
        "    ch = choices(xs, 2)\n",
        "    sb = subsets(xs)\n",
        "    ap = all_pairs(xs)\n",
        "    bn = choose(10, 3)\n",
        "    fc = factorial(6)\n",
        "    g1 = graph([(1, 2), (2, 3)])\n",
        "    g2 = digraph([(1, 2)])\n",
        "    wg1 = wgraph([(1, 2, 5)])\n",
        "    wg2 = wdigraph([(1, 2, 5)])\n",
        "    bm = bfs_multi([1, 2], v => g1[v])\n",
        "    pv = path(1, 3, v => g1[v])\n",
        "    is_three = v => v == 3\n",
        "    pp = path(1, is_three, v => g1[v])\n",
        "    dp = dijkstra_path(1, v => v == 3, v => wg1[v])\n",
        "    db = dijkstra_best(1, 3, v => wg1[v])\n",
        "    as1 = astar(1, 3, v => wg1[v], v => abs(3 - v))\n",
        "    cp = count_paths(1, 3, v => g2[v])\n",
        "    mc = max_clique(g1)\n",
        "    bs = bsearch(0, 100, x => x * x >= 50)\n",
        "    mi = merge_intervals([(1, 3), (2, 5)])\n",
        "    si = subtract_intervals([(0, 10)], [(2, 4)])\n",
        "    cl = covered_len(mi)\n",
        "    tl = turn_left(NORTH)\n",
        "    tr = turn_right(EAST)\n",
        "    tb = turn_back(SOUTH)\n",
        "    m2 = manhattan(NORTH, WEST)\n",
        "    m3 = manhattan((1, 2, 3), (4, 5, 6))\n",
        "    mp = mod_pow(2, 10, 1000)\n",
        "    mv = mod_inv(3, 11)\n",
        "    dg1 = digits(1234)\n",
        "    dg2 = digits(255, 16)\n",
        "    fd1 = from_digits(dg1)\n",
        "    fd2 = from_digits(dg2, 16)\n",
        "    sq = isqrt(100)\n",
        "    dm = divmod(17, 5)\n",
        "    ci = clamp(15, 0, 10)\n",
        "    cf = clamp(1.5, 0, 10)\n",
        "    sh1 = shoelace([(0, 0), (4, 0), (4, 3)])\n",
        "    sh2 = shoelace2([(0, 0), (4, 0), (4, 3)])\n",
        "    print(p1, p2, c1, c2, pr2, pr3, ch, sb, ap, bn, fc, g1, g2, wg1, wg2, bm, pv, pp, dp, db, as1, cp, mc, bs, mi, si, cl, tl, tr, tb, m2, m3, mp, mv, dg1, dg2, fd1, fd2, sq, dm, ci, cf, sh1, sh2)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    let pt2 = tuple(vec![int(), int()]);
    assert_eq!(var(&a, scope.clone(), "p1"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "p2"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "c1"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "c2"), list(list(int())));
    assert_eq!(
        var(&a, scope.clone(), "pr2"),
        list(tuple(vec![int(), Type::Str]))
    );
    assert_eq!(
        var(&a, scope.clone(), "pr3"),
        list(tuple(vec![int(), Type::Str, Type::Bool]))
    );
    assert_eq!(var(&a, scope.clone(), "ch"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "sb"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "ap"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "bn"), int());
    assert_eq!(var(&a, scope.clone(), "fc"), int());
    assert_eq!(
        var(&a, scope.clone(), "g1"),
        Type::Dict(Box::new(int()), Box::new(list(int())))
    );
    assert_eq!(
        var(&a, scope.clone(), "wg1"),
        Type::Dict(Box::new(int()), Box::new(list(pt2.clone())))
    );
    assert_eq!(
        var(&a, scope.clone(), "bm"),
        Type::Dict(Box::new(int()), Box::new(int()))
    );
    assert_eq!(
        var(&a, scope.clone(), "pv"),
        Type::Opt(Box::new(list(int())))
    );
    assert_eq!(
        var(&a, scope.clone(), "pp"),
        Type::Opt(Box::new(list(int())))
    );
    assert_eq!(
        var(&a, scope.clone(), "dp"),
        Type::Opt(Box::new(tuple(vec![int(), list(int())])))
    );
    assert_eq!(
        var(&a, scope.clone(), "db"),
        Type::Opt(Box::new(tuple(vec![int(), Type::Set(Box::new(int()))])))
    );
    assert_eq!(
        var(&a, scope.clone(), "as1"),
        Type::Opt(Box::new(tuple(vec![int(), list(int())])))
    );
    assert_eq!(var(&a, scope.clone(), "cp"), int());
    assert_eq!(var(&a, scope.clone(), "mc"), list(int()));
    assert_eq!(var(&a, scope.clone(), "bs"), int());
    assert_eq!(var(&a, scope.clone(), "mi"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "si"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "cl"), int());
    assert_eq!(var(&a, scope.clone(), "tl"), pt2.clone());
    assert_eq!(var(&a, scope.clone(), "tr"), pt2.clone());
    assert_eq!(var(&a, scope.clone(), "tb"), pt2.clone());
    assert_eq!(var(&a, scope.clone(), "m2"), int());
    assert_eq!(var(&a, scope.clone(), "m3"), int());
    assert_eq!(var(&a, scope.clone(), "mp"), int());
    assert_eq!(var(&a, scope.clone(), "mv"), Type::Opt(Box::new(int())));
    assert_eq!(var(&a, scope.clone(), "dg1"), list(int()));
    assert_eq!(var(&a, scope.clone(), "fd2"), int());
    assert_eq!(var(&a, scope.clone(), "sq"), int());
    assert_eq!(var(&a, scope.clone(), "dm"), pt2);
    assert_eq!(var(&a, scope.clone(), "ci"), int());
    assert_eq!(var(&a, scope.clone(), "cf"), Type::Float);
    assert_eq!(var(&a, scope.clone(), "sh1"), Type::Float);
    assert_eq!(var(&a, scope, "sh2"), int());
}

#[test]
fn sequences_counters_grid_and_string_template_methods() {
    let text = concat!(
        "part1:\n",
        "    xs = [1, 2, 2, 3]\n",
        "    w1 = windows(xs, 2)\n",
        "    w2 = xs.windows(2)\n",
        "    ch1 = chunks(xs, 2)\n",
        "    ch2 = xs.chunks(2)\n",
        "    tk = take(xs, 2)\n",
        "    dr = drop(xs, 1)\n",
        "    en = enumerate(xs)\n",
        "    en2 = xs.enumerate()\n",
        "    idx = xs.indices()\n",
        "    rl1 = rle(xs)\n",
        "    rl2 = xs.rle()\n",
        "    ct1 = count([true, false, true])\n",
        "    ct2 = count(xs, x => x > 1)\n",
        "    mc1 = most_common(xs)\n",
        "    mc2 = most_common(xs, 2)\n",
        "    lc1 = least_common({\"a\": 3, \"b\": 1}, 1)\n",
        "    sf = sorted(xs, key=x => -x, reverse=false, first=2)\n",
        "    fm = xs.flat_map(x => [x, x + 1])\n",
        "    flt = [\"1\", \"no\", \"2\"].filter_map(s => s.parse(\"{int}\"))\n",
        "    flt2 = xs.filter_map(x => later_opt(x))\n",
        "    fnd = xs.find(x => x > 2)\n",
        "    fld = xs.fold(\"\", (acc, x) => acc + str(x))\n",
        "    red = xs.reduce((acc, x) => acc + str(x), \"\")\n",
        "    scn = xs.scan(0, (acc, x) => acc + x)\n",
        "    prt = xs.partition(x => x % 2 == 0)\n",
        "    an = xs.any(x => x > 2)\n",
        "    al = xs.all(x => x > 0)\n",
        "    ci = xs.count_if(x => x == 2)\n",
        "    cd = xs.count_distinct_by(x => x % 2)\n",
        "    ts = xs.to_set()\n",
        "    m = {\"a\": 3, \"b\": 1}\n",
        "    its = m.items()\n",
        "    dmc = m.most_common()\n",
        "    dlc = m.least_common(1)\n",
        "    g = Grid(\"S.\\n#E\")\n",
        "    inside = (0, 0) in g\n",
        "    outside = NORTH not in g\n",
        "    start = g.only(\"S\")\n",
        "    c_pt = g.get(start, \"#\")\n",
        "    c_xy = g.get(0, 1, \"#\")\n",
        "    gbm = g.bfs_multi([start], passable=(a, b) => b != \"#\", diag=false)\n",
        "    gd1 = g.dijkstra(start, (a, b) => 1 if b != \"#\" else null, diag=true)\n",
        "    step = 2\n",
        "    gd2 = g.dijkstra(start, (a, b) => step)\n",
        "    p0 = \"hello\".parse(\"hello\")\n",
        "    p1 = \"x=42\".parse(\"x={int}\")\n",
        "    p2 = \"A: 1, 2.5, c, w\".parse(\"{ident}: {uint}, {float}, {char}, {word}\")\n",
        "    sc0 = \"ab ab\".scan(\"ab\")\n",
        "    sc1 = \"10 20\".scan(\"{int}\")\n",
        "    sc2 = \"mul(2,3) mul(4,5)\".scan(\"mul({int},{int})\")\n",
        "    mt = \"abc 123\".matches(\"{word}{ws}{int}\")\n",
        "    print(w1, w2, ch1, ch2, tk, dr, en, en2, idx, rl1, rl2, ct1, ct2, mc1, mc2, lc1, sf, fm, flt, flt2, fnd, fld, red, scn, prt, an, al, ci, cd, ts, its, dmc, dlc, inside, outside, start, c_pt, c_xy, gbm, gd1, gd2, step + 1, p0, p1, p2, sc0, sc1, sc2, mt)\n",
        "    fn later_opt(v):\n",
        "        if v > 1:\n",
        "            return v\n",
        "        return null\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    let pt2 = tuple(vec![int(), int()]);
    assert_eq!(var(&a, scope.clone(), "w1"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "w2"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "ch1"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "ch2"), list(list(int())));
    assert_eq!(var(&a, scope.clone(), "tk"), list(int()));
    assert_eq!(var(&a, scope.clone(), "dr"), list(int()));
    assert_eq!(var(&a, scope.clone(), "en"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "en2"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "idx"), list(int()));
    assert_eq!(var(&a, scope.clone(), "rl1"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "rl2"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "ct1"), int());
    assert_eq!(var(&a, scope.clone(), "ct2"), int());
    assert_eq!(var(&a, scope.clone(), "mc1"), list(pt2.clone()));
    assert_eq!(var(&a, scope.clone(), "mc2"), list(pt2.clone()));
    assert_eq!(
        var(&a, scope.clone(), "lc1"),
        list(tuple(vec![Type::Str, int()]))
    );
    assert_eq!(var(&a, scope.clone(), "sf"), list(int()));
    assert_eq!(var(&a, scope.clone(), "fm"), list(int()));
    assert_eq!(var(&a, scope.clone(), "flt"), list(int()));
    assert_eq!(var(&a, scope.clone(), "flt2"), list(int()));
    assert_eq!(var(&a, scope.clone(), "fnd"), Type::Opt(Box::new(int())));
    assert_eq!(var(&a, scope.clone(), "fld"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "red"), Type::Str);
    assert_eq!(var(&a, scope.clone(), "scn"), list(int()));
    assert_eq!(
        var(&a, scope.clone(), "prt"),
        tuple(vec![list(int()), list(int())])
    );
    assert_eq!(var(&a, scope.clone(), "an"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "al"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "ci"), int());
    assert_eq!(var(&a, scope.clone(), "cd"), int());
    assert_eq!(var(&a, scope.clone(), "ts"), Type::Set(Box::new(int())));
    assert_eq!(
        var(&a, scope.clone(), "its"),
        list(tuple(vec![Type::Str, int()]))
    );
    assert_eq!(
        var(&a, scope.clone(), "dmc"),
        list(tuple(vec![Type::Str, int()]))
    );
    assert_eq!(
        var(&a, scope.clone(), "dlc"),
        list(tuple(vec![Type::Str, int()]))
    );
    assert_eq!(var(&a, scope.clone(), "inside"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "outside"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "start"), pt2.clone());
    assert_eq!(var(&a, scope.clone(), "c_pt"), Type::Char);
    assert_eq!(var(&a, scope.clone(), "c_xy"), Type::Char);
    assert_eq!(
        var(&a, scope.clone(), "gbm"),
        Type::Dict(Box::new(pt2.clone()), Box::new(int()))
    );
    assert_eq!(
        var(&a, scope.clone(), "gd1"),
        Type::Dict(Box::new(pt2.clone()), Box::new(int()))
    );
    assert_eq!(
        var(&a, scope.clone(), "gd2"),
        Type::Dict(Box::new(pt2.clone()), Box::new(int()))
    );
    // `g.dijkstra` с возвратом обычной переменной `step` не превращает `step` в Opt
    assert_eq!(var(&a, scope.clone(), "step"), int());
    assert_eq!(var(&a, scope.clone(), "p0"), Type::Bool);
    assert_eq!(var(&a, scope.clone(), "p1"), Type::Opt(Box::new(int())));
    assert_eq!(
        var(&a, scope.clone(), "p2"),
        Type::Opt(Box::new(tuple(vec![
            Type::Str,
            int(),
            Type::Float,
            Type::Char,
            Type::Str
        ])))
    );
    assert_eq!(var(&a, scope.clone(), "sc0"), list(Type::Str));
    assert_eq!(var(&a, scope.clone(), "sc1"), list(int()));
    assert_eq!(var(&a, scope.clone(), "sc2"), list(pt2));
    assert_eq!(var(&a, scope, "mt"), Type::Bool);
    // 8 вызовов parse/scan/matches (включая один внутри filter_map)
    assert_eq!(a.parsed_templates.len(), 8);

    // ошибки: не-литеральный шаблон, плохой шаблон, не-опциональный filter_map, словарь не из чисел в most_common
    assert_eq!(
        messages("part1:\n    tpl = '{int}'\n    print(\"1\".parse(tpl))\n"),
        vec![(
            3,
            "аргумент «parse» должен быть строковым литералом-шаблоном".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    print(\"1\".parse(\"{unknown}\"))\n")[0].0,
        2
    );
    assert_eq!(
        messages("part1:\n    print([1, 2].filter_map(x => x + 1))\n"),
        vec![(
            2,
            "функция в filter_map должна возвращать значение, которое может быть null".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    m = {\"a\": \"xx\"}\n    print(m.most_common())\n"),
        vec![(3, "несовместимые типы: Str и Int".to_string())]
    );
}

#[test]
fn fn_param_set_and_list_of_tuples_in_comp_and_for() {
    let text = concat!(
        "part1:\n",
        "    fn fold_x(points, k):\n",
        "        return {(2 * k - x if x > k else x, y) for x, y in points}\n",
        "    fn fold_y(points, k):\n",
        "        return {(x, 2 * k - y if y > k else y) for (x, y) in points}\n",
        "    fn sum_pairs(xs):\n",
        "        total = 0\n",
        "        for x, y in xs:\n",
        "            total += x + y\n",
        "        return total\n",
        "    pts = {(0, 0), (4, 0)}\n",
        "    r1 = fold_x(pts, 2)\n",
        "    r2 = fold_y(r1, 1)\n",
        "    s = sum_pairs([(1, 2), (3, 4)])\n",
        "    print(r1, r2, s)\n",
    );
    let a = analyze_src(text).expect("без ошибок");
    let (scope, _) = part1("");
    let pt2 = tuple(vec![int(), int()]);
    assert_eq!(
        var(&a, scope.clone(), "r1"),
        Type::Set(Box::new(pt2.clone()))
    );
    assert_eq!(var(&a, scope.clone(), "r2"), Type::Set(Box::new(pt2)));
    assert_eq!(var(&a, scope, "s"), int());
}

#[test]
fn verifier_regressions_map_null_char_concat_and_lambda_internal_narrowing() {
    let find_fn = "    fn find(i):\n        if i > 0:\n            return i\n        return null\n";

    // 1. `xs.map(...)` и `xs.scan(...)` запрещают null / Opt в элементах коллекции
    assert_eq!(
        messages(
            "part1:\n    xs = [\"1\", \"x\", \"2\"]\n    ys = xs.map(s => s.parse(\"{int}\"))\n    print(ys)\n"
        ),
        vec![(3, NO_NULL_IN_COLLECTION.to_string())]
    );
    assert_eq!(
        messages("part1:\n    ys = [1, 2].map(x => null)\n    print(ys)\n"),
        vec![(2, NO_NULL_IN_COLLECTION.to_string())]
    );
    assert_eq!(
        messages(&format!(
            "part1:\n    ys = [1, 2].map(x => find(x))\n    print(ys)\n{find_fn}"
        )),
        vec![(2, NO_NULL_IN_COLLECTION.to_string())]
    );

    // 2. Цикл по строке: `s += c`, `m["s", default=""] += c`, `c + "!"`, `"!" + c`, `s = "a"; s += c`
    let char_concat = concat!(
        "part1:\n",
        "    s = \"\"\n",
        "    m = {}\n",
        "    t = \"a\"\n",
        "    for c in \"abc\":\n",
        "        s += c\n",
        "        m[\"s\", default=\"\"] += c\n",
        "        t += c\n",
        "        print(c + \"!\", \"!\" + c, c + \"ab\")\n",
        "    print(s, m, t)\n",
    );
    let a = analyze_src(char_concat).expect("без ошибок");
    let (scope, _) = part1("");
    assert_eq!(var(&a, scope.clone(), "s"), Type::Str);
    assert_eq!(var(&a, scope, "t"), Type::Str);
    // Но сложение двух символов и строки с числом по-прежнему запрещены
    assert_eq!(
        messages("part1:\n    c = \"abc\"[0]\n    d = \"xyz\"[0]\n    print(c + d)\n"),
        vec![(
            4,
            "сложение двух символов не определено: сделайте один из них строкой — str(…)"
                .to_string()
        )]
    );

    // 3. Сохранённая лямбда, сужающая опциональную переменную внутри себя, не требует внешней проверки
    let internal_narrow = format!(
        concat!(
            "part1:\n",
            "    x = find(0)\n",
            "    f1 = y => match x {{ null => y, _ => x + y }}\n",
            "    f2 = y => (x + y if x != null else y)\n",
            "    f3 = y => (x + y if x else y)\n",
            "    f4 = y => (x != null and x > y)\n",
            "    f5 = y => (x == null or x > y)\n",
            "    f6 = y => [x + z for z in [y] if x != null]\n",
            "    f7 = y => ([y].map(z => x + z) if x != null else [])\n",
            "    print(f1(5), f2(5), f3(5), f4(5), f5(5), f6(5), f7(5))\n",
            "{}"
        ),
        find_fn
    );
    assert!(
        analyze_src(&internal_narrow).is_ok(),
        "{:?}",
        messages(&internal_narrow)
    );
}

#[test]
fn input_accepts_zero_year_file_or_year_and_file() {
    let ok_src = concat!(
        "part1:\n",
        "    a = input()\n",
        "    b = input(2026)\n",
        "    c = input(\"day01.test.txt\")\n",
        "    d = input(2026, \"day01.test.txt\")\n",
        "    e = input(\"x\")\n",
        "    y = 2026\n",
        "    f = input(y)\n",
        "    print(a, b, c, d, e, f)\n",
    );
    let a = analyze_src(ok_src).expect("все формы input допустимы");
    let (scope, _) = part1("");
    for name in ["a", "b", "c", "d", "e", "f"] {
        assert_eq!(var(&a, scope.clone(), name), Type::Str, "{name}");
    }

    assert_eq!(
        messages("part1:\n    print(input(1.5))\n"),
        vec![(
            2,
            "input(…) ожидает год (целое число) или путь к файлу (строку), а это дробное число"
                .to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    print(input(2026, 1))\n"),
        vec![(2, "числовой литерал не может быть строка".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(input(\"2026\", \"day01.test.txt\"))\n"),
        vec![(2, "ожидался тип Int, а получен Str".to_string())]
    );
    assert_eq!(
        messages("part1:\n    print(input(2026, \"a.txt\", 3))\n"),
        vec![(
            2,
            "«input» принимает от 0 до 2 аргументов, а передано 3".to_string()
        )]
    );
}

#[test]
fn review_builtin_call_shapes_and_element_types() {
    for call in [
        "len(key=[1])",
        "reversed(key=[1])",
        "min(key=[1])",
        "max(key=[1])",
        "min([2, 3], foo=1)",
    ] {
        assert!(
            !messages(&format!("part1:\n    print({call})\n")).is_empty(),
            "{call}"
        );
    }
    for call in ["min([])", "max([])", "sorted([])", "zip([], [])"] {
        assert!(
            messages(&format!("part1:\n    print({call})\n"))
                .iter()
                .any(|(_, msg)| msg.contains("тип элемента списка")),
            "{call}"
        );
    }
    assert!(
        messages("part1:\n    g = Grid(\"abc\")\n    g[1] = \"x\"\n")
            .iter()
            .any(|(_, msg)| msg.contains("пара координат"))
    );
}

#[test]
fn empty_list_siblings_and_lambda_mutation_checks() {
    for expr in [
        "reversed([])",
        "rotate([], 1)",
        "roll([], 1)",
        "transpose([])",
        "flatten([])",
        "abs([])",
        "sign([])",
        "sqrt([])",
        "floor([])",
        "ceil([])",
        "round([])",
        "solve([], [])",
        "extrapolate([], 1)",
        "max_clique({})",
        "toposort([], {})",
        "[].sorted()",
        "[].windows(2)",
        "[].chunks(2)",
        "[].take(1)",
        "[].drop(1)",
        "[].enumerate()",
        "[].rle()",
        "[].rotate(1)",
        "[].roll(1)",
        "[].to_set()",
    ] {
        assert!(
            messages(&format!("part1:\n    print({expr})\n"))
                .iter()
                .any(|(_, msg)| msg.contains("тип элемента списка")),
            "{expr}"
        );
    }

    // прямое и косвенное изменение параметра стрелочной функции запрещено
    assert!(
        messages("part1:\n    f = (ys, v) => ys.append(v)\n    xs = [1]\n    f(xs, 2)\n")
            .iter()
            .any(|(_, msg)| msg
                .contains("параметр «ys» стрелочной функции нельзя изменять на месте"))
    );
    assert!(
        messages("part1:\n    f = ys => rotate!(ys, 1)\n    xs = [1]\n    f(xs)\n")
            .iter()
            .any(|(_, msg)| msg
                .contains("параметр «ys» стрелочной функции нельзя изменять на месте"))
    );
    assert!(
        messages(
            "part1:\n    fn push(a, v):\n        a.append(v)\n    f = (ys, v) => push(ys, v)\n    xs = [1]\n    f(xs, 2)\n"
        )
        .iter()
        .any(|(_, msg)| msg.contains("параметр «ys» стрелочной функции нельзя передавать в «push»"))
    );

    // изменение контейнера внутри переданной ему же стрелочной функции запрещено
    assert!(
        messages("part1:\n    xs = [1, 2]\n    print(xs.filter(x => xs.pop() > 0))\n")
            .iter()
            .any(|(_, msg)| msg.contains(
                "нельзя изменять контейнер «xs» внутри переданной ему стрелочной функции"
            ))
    );
    assert!(
        messages("part1:\n    xs = [1, 2]\n    print(sorted(xs, key=x => xs.pop()))\n")
            .iter()
            .any(|(_, msg)| msg.contains(
                "нельзя изменять контейнер «xs» внутри переданной ему стрелочной функции"
            ))
    );

    // затенённое локальное имя включения внутри лямбды — собственная копия и разрешено
    assert!(
        analyze_src(
            "part1:\n    xs = [1, 2]\n    print(xs.map(x => [xs.pop() for xs in [[x]]][0]))\n"
        )
        .is_ok()
    );
}

#[test]
fn rect_index_and_in_rect_inference() {
    let src = concat!(
        "part1:\n",
        "    pts = [(0, 0), (5, 5), (10, 10)]\n",
        "    pset = set(pts)\n",
        "    idx = RectIndex(pts)\n",
        "    idx2 = RectIndex(pset)\n",
        "    b1 = in_rect((5, 5), (0, 0), (10, 10))\n",
        "    b2 = in_rect((5, 5), (0, 0), (10, 10), border=false)\n",
        "    b3 = in_rect(pts, (0, 0), (10, 10), border=false)\n",
        "    b4 = in_rect(pset, (0, 0), (10, 10), border=true)\n",
        "    b5 = in_rect(idx, (0, 0), (10, 10), border=false)\n",
        "    b6 = idx.any((0, 0), (10, 10), border=false)\n",
        "    b7 = (5, 5) in idx\n",
        "    c1 = count_in_rect((5, 5), (0, 0), (10, 10), border=true)\n",
        "    c2 = count_in_rect(pts, (0, 0), (10, 10))\n",
        "    c3 = count_in_rect(pset, (0, 0), (10, 10), border=false)\n",
        "    c4 = count_in_rect(idx, (0, 0), (10, 10), border=true)\n",
        "    c5 = idx.count((0, 0), (10, 10), border=false)\n",
        "    n = len(idx)\n",
        "    ok = true if idx else false\n",
        "    print(idx2, b1, b2, b3, b4, b5, b6, b7, c1, c2, c3, c4, c5, n, ok)\n",
    );
    let a = analyze_src(src).expect("типы RectIndex и in_rect должны выводиться без ошибок");
    let scope = Scope::Part(SectionKind::Part1);
    assert_eq!(var(&a, scope.clone(), "idx"), Type::RectIndex);
    assert_eq!(var(&a, scope.clone(), "idx2"), Type::RectIndex);
    for b in ["b1", "b2", "b3", "b4", "b5", "b6", "b7", "ok"] {
        assert_eq!(var(&a, scope.clone(), b), Type::Bool);
    }
    for c in ["c1", "c2", "c3", "c4", "c5", "n"] {
        assert_eq!(var(&a, scope.clone(), c), Type::Int);
    }

    // Ошибки типов
    assert!(
        messages("part1:\n    print(in_rect(42, (0, 0), (10, 10)))\n")
            .iter()
            .any(|(_, m)| m.contains("in_rect"))
    );
    assert!(
        messages("part1:\n    print(RectIndex([1, 2, 3]))\n")
            .iter()
            .any(|(_, m)| m.contains("кортеж"))
    );
    assert!(
        messages("part1:\n    print(in_rect((1, 2), (0, 0), (10, 10), border=1))\n")
            .iter()
            .any(|(_, m)| m.contains("логическое"))
    );
    assert!(
        messages("part1:\n    print(count_in_rect((1, 2), (0, 0), (10, 10), border=1))\n")
            .iter()
            .any(|(_, m)| m.contains("логическое"))
    );
    assert!(
        messages("part1:\n    idx = RectIndex([(0, 0)])\n    print(idx.coun((0, 0), (1, 1)))\n")
            .iter()
            .any(|(_, m)| m.contains("индекса точек") && m.contains("count"))
    );
}

#[test]
fn if_elif_while_let_unwrap_and_typo_guard() {
    let src = concat!(
        "common:\n",
        "    fn find_pair(k):\n",
        "        return (k, k * 10) if k > 0 else null\n",
        "part1:\n",
        "    s = \"12,34\"\n",
        "    if x, y = s.parse(\"{int},{int}\"):\n",
        "        print(x + y)\n",
        "    elif a, b = find_pair(2):\n",
        "        print(a, b)\n",
        "    if u, v = solve([[1, 0], [0, 1]], [3, 4]):\n",
        "        print(u + v)\n",
        "    g = Grid(\"#.#\")\n",
        "    while pos = g.find(\"#\"):\n",
        "        g[pos] = \".\"\n",
    );
    assert!(analyze_src(src).is_ok());

    // Опечатка `if x = 0:` ловится компилятором с подсказкой про `==`
    assert!(
        messages("part1:\n    x = 5\n    if x = 0:\n        print(x)\n")
            .iter()
            .any(|(_, m)| m.contains("==") && m.contains("null"))
    );
    // Переменная привязки не утекает наружу из ветки if
    assert!(
        messages("part1:\n    s = \"1,2\"\n    if p = s.parse(\"{int},{int}\"):\n        pass\n    print(p)\n")
            .iter()
            .any(|(_, m)| m.contains("снаружи оно не видно"))
    );
    // Дублирующиеся имена в шаблоне запрещены
    assert!(
        crate::parser::parse(
            &crate::lexer::lex(
                "part1:\n    if a, a = \"1,2\".parse(\"{int},{int}\"):\n        pass\n"
            )
            .unwrap()
        )
        .is_err()
    );
}

#[test]
fn geometry_2d_3d_vectors_primitives_and_intersections() {
    let src = concat!(
        "part1:\n",
        "    p1 = (0, 0)\n",
        "    p2 = (10, 20)\n",
        "    rect = Rectangle(p1, p2)\n",
        "    offset = [(-1, -1), (1, 1)]\n",
        "    grown = rect.resize(offset)\n",
        "    shifted = (rect + (2, 3)) - (1, 1)\n",
        "    sub = rect & shifted\n",
        "    d_int = dot((1, 2, 3), (4, 5, 6))\n",
        "    c3 = cross((1, 0, 0), (0, 1, 0))\n",
        "    orient = ccw((0, 0), (2, 0), (2, 2))\n",
        "    step = unit_step((6, -9))\n",
        "    r1 = Ray((19, 13), (-2, 1))\n",
        "    r2 = Ray.through((18, 19), (17, 18))\n",
        "    if hit = r1.intersect(r2):\n",
        "        in_box = hit in grown\n",
        "    circ = Circle((0, 0), 5)\n",
        "    tans = circ.tangents_from((10, 0))\n",
        "    tlines = circ.tangent_lines((10, 0))\n",
        "    b3 = Box((0, 0, 0), (5, 5, 5))\n",
        "    sph = Sphere((0, 0, 0), 3)\n",
        "    ov3 = sph.intersects(b3)\n",
    );
    let a = analyze_src(src).expect("geometry inference");
    let scope = Scope::Part(SectionKind::Part1);
    assert_eq!(var(&a, scope.clone(), "rect"), Type::AABox(2));
    assert_eq!(var(&a, scope.clone(), "grown"), Type::AABox(2));
    assert_eq!(
        var(&a, scope.clone(), "sub"),
        Type::Opt(Box::new(Type::AABox(2)))
    );
    assert_eq!(var(&a, scope.clone(), "d_int"), Type::Int);
    assert_eq!(
        var(&a, scope.clone(), "c3"),
        Type::Tuple(vec![Type::Int, Type::Int, Type::Int])
    );
    assert_eq!(var(&a, scope.clone(), "orient"), Type::Int);
    assert_eq!(var(&a, scope.clone(), "r1"), Type::Ray(2));
    assert_eq!(var(&a, scope.clone(), "r2"), Type::Ray(2));
    assert_eq!(var(&a, scope.clone(), "circ"), Type::Ball(2));
    assert_eq!(
        var(&a, scope.clone(), "tans"),
        Type::List(Box::new(Type::Tuple(vec![Type::Float, Type::Float])))
    );
    assert_eq!(
        var(&a, scope.clone(), "tlines"),
        Type::List(Box::new(Type::Line(2)))
    );
    assert_eq!(var(&a, scope.clone(), "b3"), Type::AABox(3));
    assert_eq!(var(&a, scope.clone(), "sph"), Type::Ball(3));
    assert_eq!(var(&a, scope, "ov3"), Type::Bool);
}

#[test]
fn collection_transforms_reject_unit_callbacks() {
    let map_unit =
        "функция в map не возвращает значения (для побочных эффектов используйте цикл for)";
    let pipe_map_unit =
        "шаг «|>>» не возвращает значения (для побочных эффектов используйте цикл for)";
    let filter_map_unit =
        "функция в filter_map не возвращает значения (для побочных эффектов используйте цикл for)";
    let pipe_filter_map_unit =
        "шаг «|?>>» не возвращает значения (для побочных эффектов используйте цикл for)";

    assert_eq!(
        messages("part1:\n    [1, 2].map(print)\n"),
        vec![(2, map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    g = Grid(\"ab\\ncd\")\n    g.rows |> map(print)\n"),
        vec![(3, map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    set([1, 2]).map(x => print(x))\n"),
        vec![(2, map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [1, 2].map(log)\n    fn log(x):\n        print(x)\n"),
        vec![(2, map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    g = Grid(\"ab\\ncd\")\n    g.rows |>> print\n"),
        vec![(3, pipe_map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [[1, 2]] |>> map(print)\n"),
        vec![(2, map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [1, 2].filter_map(print)\n"),
        vec![(2, filter_map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [1, 2].filter_map(x => print(x) if x > 0 else null)\n"),
        vec![(2, filter_map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [1, 2] |?>> print\n"),
        vec![(2, pipe_filter_map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [1, 2] |?>> (print(it) if it > 0 else null)\n"),
        vec![(2, pipe_filter_map_unit.to_string())]
    );
    assert_eq!(
        messages("part1:\n    [1, 2].scan(print(0), (a, x) => print(x))\n"),
        vec![(
            2,
            "вызов не возвращает значения: его нельзя поместить в коллекцию".to_string()
        )]
    );
    assert_eq!(
        messages(
            "part1:\n    fn f(init, xs):\n        return xs.scan(init, (a, x) => print(x))\n    f(print(0), [1, 2])\n"
        ),
        vec![(
            3,
            "вызов не возвращает значения: его нельзя поместить в коллекцию".to_string()
        )]
    );
}

#[test]
fn readable_type_mismatch_and_pipe_map_hints() {
    let hint = " (слева от «|>» список: для обработки каждого элемента используйте «|>>»)";

    assert_eq!(
        messages(
            "part1:\n    g = Grid(\"..#\\n#..\")\n    g |> find_all(\".\") |> g.neighbors(it)\n"
        ),
        vec![(
            3,
            format!("ожидался тип (Int, Int), а получен List<(Int, Int)>{hint}")
        )]
    );
    assert_eq!(
        messages("part1:\n    g = Grid(\"..#\\n#..\")\n    g |> find_all(\".\") |> g.neighbors\n"),
        vec![(
            3,
            format!("ожидался тип (Int, Int), а получен List<(Int, Int)>{hint}")
        )]
    );
    assert_eq!(
        messages(
            "part1:\n    g = Grid(\"..#\\n#..\")\n    pts = g.find_all(\".\")\n    pts |> g.neighbors(it)\n"
        ),
        vec![(
            4,
            format!(
                "«pts» здесь используется как (Int, Int), но в строке 3 это List<(Int, Int)>{hint}"
            )
        )]
    );
    assert_eq!(
        messages(
            "part1:\n    g = Grid(\"..#\\n#..\")\n    print(g.neighbors(g.find_all(\".\")))\n"
        ),
        vec![(
            3,
            "ожидался тип (Int, Int), а получен List<(Int, Int)>".to_string()
        )]
    );
    assert_eq!(
        messages(
            "part1:\n    fn first(p: (int, int)) -> int:\n        return p[0]\n    g = Grid(\"..#\\n#..\")\n    g |> find_all(\".\") |> first(it)\n"
        ),
        vec![(
            5,
            format!("ожидался тип (Int, Int), а получен List<(Int, Int)>{hint}")
        )]
    );
    assert_eq!(
        messages(
            "part1:\n    g = Grid(\"..#\\n#..\")\n    g |> find_all(\".\") |> (x, y) => x + y\n"
        ),
        vec![(
            3,
            format!("функция принимает 2 аргумента, а передано 1{hint}")
        )]
    );
    assert_eq!(
        messages("part1:\n    g = Grid(\"a,b\\nc,d\")\n    g.rows |> split(\",\")\n"),
        vec![(
            3,
            "«split» — метод элемента Str, а слева от «|>» список List<Str>: используйте поэлементный конвейер «|>>»".to_string()
        )]
    );
    assert_eq!(
        messages("part1:\n    g = Grid(\"12\\n34\")\n    g.rows |> parse(\"{int}\")\n"),
        vec![(
            3,
            "«parse» — метод элемента Str, а слева от «|>» список List<Str>: используйте поэлементный конвейер «|>>»".to_string()
        )]
    );
}

#[test]
fn string_interpolation_preserves_typed_patterns() {
    let a = analyze_src(
        r#"part1:
    row = 2
    column = "D"
    print("Данные!{column}{row}".matches("{ident}!{char}{int}"))
    print("42".parse("{int}"), "ab".scan("{char}"))
"#,
    )
    .unwrap();
    assert_eq!(a.parsed_templates.len(), 3);
    assert!(a.needs_aoc_runtime);
    let diagnostics = messages("part1:\n    print(\"{missing_column}\")\n");
    assert!(
        diagnostics
            .iter()
            .any(|(line, msg)| *line == 2 && msg.contains("missing_column"))
    );
}
