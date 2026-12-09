//! Сквозные тесты модуля визуализации `vis` в `aoclang-core` (парсер, HM-вывод типов, кодогенерация и нативный рантайм).

use std::path::PathBuf;
use std::process::Command;

use aoclang_core::{CompileOptions, CompileProfile, infer, lexer, module_graph, parser};

fn lang_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf()
}

fn analyze_src(src: &str, profile: CompileProfile) -> Result<infer::Analysis, Vec<String>> {
    let opts = CompileOptions::for_profile(profile);
    let tokens = lexer::lex_with_profile(src, profile).map_err(|e| vec![e.message])?;
    let mut program = parser::parse_with_profile(&tokens, profile).map_err(|e| vec![e.message])?;
    let graph = module_graph::load_module_graph_with_options(&mut program, &opts, None)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())?;
    infer::analyze_with_options(&program, &opts, &graph)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())
}

const DAY7_SOLVER_AOC: &str = r##"// AoC 2026 · Day 7 — Анимация появления точек + пошаговый вывод X
use vis

const:
    WAVE_SIZE = 20

common:
    pivots = {}
    shown = set()
    batch = []

    vis.title("X Location")
    live = vis.scene("Появление и путь к X", scale="1:1")

    for line in input(2026).lines():
        match line:
            parse("{word} is at {float},{float}", (id, x, y)) => add_eq({id: 1.0, "~x": x, "~y": y})
            parse("{word} is {float},{float} from {word}", (id, dx, dy, src)) => add_eq({id: 1.0, src: -1.0, "~x": dx, "~y": dy})
            parse("{word} is between {word} and {word}", (id, a, b)) => add_eq({id: 2.0, a: -1.0, b: -1.0})

    if len(batch) > 0:
        flush_wave()

    fn pt(id):
        return (pivots[id]["~x", default=0.0], pivots[id]["~y", default=0.0])

    fn is_resolved(id):
        return len(pivots[id]) == 0 or pivots[id].keys()[0][0] == "~"

    fn flush_wave():
        live.points(batch, group="Разрезолвенные точки", color="blue")
        live.step("Найдено точек: " + str(len(shown)), ms=45)
        while len(batch) > 0:
            batch.pop()

    fn record_resolved():
        for p in pivots:
            if p not in shown and is_resolved(p):
                shown.add(p)
                batch.append(pt(p))
                if len(batch) >= WAVE_SIZE:
                    flush_wave()

    fn add_eq(row):
        for k in row.keys():
            if k in pivots: elim(row, k, pivots[k])
        return if len(row) == 0
        c = row.keys()[0]
        return if c[0] == "~"
        f = row.pop(c)
        row = {k: v / f for k, v in row if abs(v) > 1e-9}
        for p in pivots.keys():
            if c in pivots[p]: elim(pivots[p], c, row)
        pivots[c] = row
        record_resolved()

    fn elim(row, k, other):
        f = row.pop(k)
        for m, v in other.items():
            row[m, default=0.0] -= f * v
            row.pop(m) if abs(row[m]) < 1e-9

    fn get_loc(id):
        p = pt(id)
        return [round(p[0]), round(p[1])].join(",")

part1:
    print(get_loc("SHOVEL"))
    live.point(pt("SHOVEL"), label="SHOVEL", color="emerald", coords=true)
    live.step("Part 1: SHOVEL = (" + get_loc("SHOVEL") + ")", ms=700)

part2:
    print(get_loc("X"))

    // ── Вкладка 1: Пошаговая цепочка вывода X (< Шаг 1..5 / 5 >) ──
    vis.scene("Цепочка к X", scale="1:1")
    vis.points([pt(k) for k in shown], color="muted", bg=true)

    vis.point(pt("KJB"), label="KJB", group="Опорные (KJB, WNMBTQ)", color="orange")
    vis.point(pt("WNMBTQ"), label="WNMBTQ", group="Опорные (KJB, WNMBTQ)", color="orange")

    vis.midpoint(pt("KJB"), pt("WNMBTQ"), pt("JDK"), label="1: середина", color="amber")
    vis.point(pt("JDK"), label="JDK = SBD = THRSQN", group="Шаги вывода 1–5", color="amber")
    vis.step("Шаг 1: JDK is between KJB and WNMBTQ")

    vis.arrow(pt("JDK"), pt("SJCVG"), label="2: -165, +26", color="amber", curve=0.35)
    vis.point(pt("SJCVG"), label="SJCVG", group="Шаги вывода 1–5", color="amber")
    vis.step("Шаг 2: SJCVG = JDK + (-165, +26)")

    vis.arrow(pt("SJCVG"), pt("QJM"), label="3: -131, +8", color="amber", curve=0.35)
    vis.point(pt("QJM"), label="QJM = GP", group="Шаги вывода 1–5", color="amber")
    vis.step("Шаг 3: SJCVG is +131,-8 from QJM ⇒ QJM = GP")

    vis.arrow(pt("QJM"), pt("QRVB"), label="4: +54, +10", color="amber", curve=0.35)
    vis.point(pt("QRVB"), label="QRVB", group="Шаги вывода 1–5", color="amber")
    vis.step("Шаг 4: сокращение параллелограмма ⇒ QRVB = GP + (+54, +10)")

    vis.arrow(pt("QRVB"), pt("X"), label="5: -39, +224", color="red")
    vis.point(pt("X"), label="X", group="Точка X", color="red", target=true, axes=true)
    vis.step("Шаг 5: X is -39,+224 from QRVB ⇒ X = (" + get_loc("X") + ")")

    // ── Вкладка 2: Все 622 точки (SHOVEL ↔ X + линейка расстояния) ──
    vis.scene("Все 622 (SHOVEL ↔ X)", scale="1:1")
    vis.points([pt(k) for k in shown], group="Определённые точки (622)", color="amber")
    vis.point(pt("SHOVEL"), label="SHOVEL", group="SHOVEL", color="emerald", coords=true)
    vis.point(pt("X"), label="X", group="X", color="red", target=true, axes=true)
    vis.measure(pt("SHOVEL"), pt("X"))
"##;

fn synthetic_day7_input() -> String {
    let mut lines = vec![
        // Кластер 1 (вокруг SHOVEL = 13156, 4865)
        "ANC0 is at 13100,4800".to_string(),
        "ANC1 is at 13212,4930".to_string(),
        "SHOVEL is between ANC0 and ANC1".to_string(),
    ];
    for i in 0..16 {
        lines.push(format!(
            "CL1_{i} is {},{} from SHOVEL",
            (i as i64 - 8) * 15,
            (i as i64 - 7) * 12
        ));
    }
    // Кластер 2 + цепочка вывода X = (18726, 5000) с недоопределённым гаджетом параллелограмма (U1, U2, PMID)
    lines.extend([
        "KJB is at 18907,4702".to_string(),
        "WNMBTQ is at 19107,4762".to_string(),
        "JDK is between KJB and WNMBTQ".to_string(),
        "SBD is between KJB and WNMBTQ".to_string(),
        "THRSQN is between KJB and WNMBTQ".to_string(),
        "SJCVG is -165,26 from JDK".to_string(),
        "SJCVG is 131,-8 from QJM".to_string(),
        // Недоопределённый параллелограмм: U1 и U2 не имеют опорных координат, но сокращаются!
        "U2 is 54,10 from U1".to_string(),
        "GA_MID is between QJM and U2".to_string(),
        "GA_MID is between GP and U2".to_string(),
        "PMID is between GP and U2".to_string(),
        "PMID is between U1 and QRVB".to_string(),
        "X is -39,224 from QRVB".to_string(),
    ]);
    lines.join("\n") + "\n"
}

#[test]
fn vis_import_forms_prelude_coexistence_and_nostd_rejection() {
    let forms = [
        "use vis\npart1:\n    sc = vis.scene(\"A\")\n    sc.point((1, 2))\n",
        "import vis\npart1:\n    sc = vis::scene(\"A\")\n    vis::point((1, 2))\n",
        "use std::vis\npart1:\n    vis.title(\"T\")\n    vis.point((1, 2))\n",
        "import std::vis\npart1:\n    vis::title(\"T\")\n    vis.point((1, 2))\n",
        "use vis as v\npart1:\n    sc = v.scene(\"A\")\n    v::step(\"s\")\n    sc.clear()\n",
        "import std::vis as v\npart1:\n    v.point((1.5, 2.5))\n",
        "use vis::{scene, point, step, VisScene}\npart1:\n    fn draw(s: VisScene):\n        s.point((0, 0))\n    sc = scene(\"A\")\n    draw(sc)\n    point((1, 2))\n    step(\"ok\")\n",
        "use vis.{scene, point}\npart1:\n    sc = scene(\"A\")\n    point((3, 4))\n    print(sc)\n",
        "use vis::*\npart1:\n    sc = view(\"A\")\n    point((3, 4))\n    g = graph([(1, 2), (2, 3)])\n    p = path(1, v => v == 3, v => g[v])\n    vis.path([(0, 0), (1, 1)])\n    vis.graph(g)\n    print(sc)\n",
        "use vis::{path}\nuse vis::*\npart1:\n    path([(0, 0), (1, 1)])\n",
        "use vis::*\nuse vis::{graph}\npart1:\n    graph({\"a\": [\"b\"]})\n",
        // `use` остаётся обычным идентификатором внутри секций, а `AOC_PRELUDE` `path`/`graph` не затеняются при `use vis`
        "use vis\npart1:\n    use = 42\n    g = graph([(1, 2), (2, 3)])\n    p = path(1, v => v == 3, v => g[v])\n    vis.graph(g)\n    vis.point((use, 1))\n    print(p)\n",
    ];
    for src in forms {
        let res = analyze_src(src, CompileProfile::Aoc);
        assert!(
            res.is_ok(),
            "ожидался успешный разбор/вывод типов для:\n{src}\nошибки: {:?}",
            res.err()
        );
    }

    for src in [
        "use vis::*\nfn main():\n    path([(0, 0), (1, 1)])\n",
        "use vis::*\nimport std::aoc::*\nfn main():\n    g = graph([(1, 2)])\n    vis.graph(g)\n",
    ] {
        analyze_src(src, CompileProfile::Core).expect("Core: приоритет glob с прелюдией и без неё");
    }

    // Profile::Core также поддерживает `use vis` и аннотации `VisScene` / `vis::VisScene`
    let core_src = r#"
use std::vis

fn helper(sc: vis::VisScene):
    sc.point((1.25, -3.5), label="P")

fn main():
    let sc: VisScene = vis.scene("Core")
    helper(sc)
    vis.step("done", ms=120)
"#;
    let core_analysis = analyze_src(core_src, CompileProfile::Core).expect("Core use std::vis");
    let opts = CompileOptions::for_profile(CompileProfile::Core);
    let tokens = lexer::lex_with_profile(core_src, CompileProfile::Core).unwrap();
    let prog = parser::parse_with_profile(&tokens, CompileProfile::Core).unwrap();
    let rust =
        aoclang_core::codegen::generate_with_options("core_vis", &prog, &core_analysis, &opts, &[]);
    assert!(
        rust.contains("__AocVisFlush"),
        "ожидался RAII flush guard в Core main:\n{rust}"
    );

    // Profile::NoStd отвергает `use vis` / `import vis` / `import std::vis`
    for nostd_src in [
        "use vis\nfn main():\n    pass\n",
        "import std::vis\nfn main():\n    pass\n",
    ] {
        let errs = analyze_src(nostd_src, CompileProfile::NoStd)
            .expect_err("NoStd должен отвергать модуль vis");
        assert!(
            errs.iter()
                .any(|m| m.contains("недоступен в профиле no_std")),
            "неожиданная диагностика NoStd: {errs:?}"
        );
    }
}

#[test]
fn vis_hm_polymorphic_float_dict_without_annotations_and_pipes() {
    // Критическое требование HM-вывода: вызов `vis.point(vals[c])` стоит ПЕРЕД `vals[c] = (1.5, 2.5)`
    // и не должен преждевременно прибивать координаты к `(Int, Int)` на первом проходе!
    let src = r#"
use vis

common:
    vals = {}

    fn draw_item(c):
        vis.point(vals[c], label=c)

    fn insert_item(c):
        vals[c] = (1.5, 2.5)

part1:
    insert_item("A")
    draw_item("A")

    // Пустые контейнеры и конвейеры `|>`
    vis.points([])
    vis.points(set())
    vis.poly([])
    vis.cells([])
    vis.path([])
    vis.graph({"A": []})
    vis.chart([])
    vis.intervals([])

    grid_adj = {(0, 0): [(1, 0), (0, 1)]}
    weighted_grid_adj = {(0, 0): [((1, 0), 5)]}
    vis.graph(grid_adj)
    vis.graph(weighted_grid_adj, directed=true, layout="layered")

    sc = vis.scene("Pipe")
    (10, 20) |> vis.point(label="piped")
    [(0, 0), (1, 1)] |> sc.cells(color="emerald")
    [(0, 0), (2, 2)] |> vis::points(color="cyan")
"#;
    let analysis = analyze_src(src, CompileProfile::Aoc)
        .expect("полиморфный словарь (float, float) + пустые контейнеры + |> должны выводиться без аннотаций");
    let tokens = lexer::lex(src).unwrap();
    let prog = parser::parse(&tokens).unwrap();
    let rust = aoclang_core::codegen::generate("poly_vis", &prog, &analysis);
    assert!(
        rust.contains("BTreeMap<String, (f64, f64,)>"),
        "ожидался выведенный тип BTreeMap<String, (f64, f64,)>:\n{rust}"
    );
    assert!(
        rust.contains("aoclang::vis::graph_adj_unweighted(")
            && rust.contains("aoclang::vis::graph_adj_weighted("),
        "ожидалось точное различение взвешенного и невзвешенного графа координатных пар:\n{rust}"
    );
}

#[test]
fn vis_native_day7_end_to_end_eval_order_and_zero_rustc_warnings() {
    let dir = std::env::temp_dir().join(format!("aoclang-vis-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/bin")).expect("временный каталог создан");

    let manifest = format!(
        "[package]\nname = \"probe-vis-e2e\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
        lang_dir().join("aoclang")
    );
    std::fs::write(dir.join("Cargo.toml"), manifest).expect("Cargo.toml записан");

    // `#![deny(warnings)]` проверяет, что `const: WAVE_SIZE = 20` + `use vis` компилируются с 0 предупреждений rustc!
    let day7_rs = format!(
        "#![deny(warnings)]\nuse aoclang::aoc;\n\naoc! {{ day07 r###\"\n{DAY7_SOLVER_AOC}\n\"### }}\n"
    );
    std::fs::write(dir.join("src/bin/day07.rs"), day7_rs).expect("day07.rs записан");

    let order_rs = r##"#![deny(warnings)]
use aoclang::aoc;

aoc! { eval_order r#"
use vis

common:
    events = []

part1:
    sc = vis.scene(
        do { events.append("scene_name"); "Order" },
        scale=do { events.append("scale"); "1:1" }
    )
    do { events.append("recv"); sc }.arrow(
        do { events.append("from"); (1, 2) },
        do { events.append("to"); (3, 4) },
        color=do { events.append("color"); "red" },
        label=do { events.append("label"); "edge" },
        curve=do { events.append("curve"); 0.25 }
    )
    print(events.join(","))
"# }
"##;
    std::fs::write(dir.join("src/bin/eval_order.rs"), order_rs).expect("eval_order.rs записан");

    let target_dir = lang_dir().join("target/e2e");
    let build = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("CARGO_TERM_COLOR", "never")
        .args(["build", "--offline", "--bins", "--color", "never"])
        .output()
        .expect("cargo build запущен");
    assert!(
        build.status.success(),
        "сборка с #![deny(warnings)] должна проходить без единого предупреждения:\n{}{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let input_path = dir.join("day07_input.txt");
    std::fs::write(&input_path, synthetic_day7_input()).expect("входные данные записаны");
    let trace_path = dir.join("day07_trace.json");
    let exe_suffix = std::env::consts::EXE_SUFFIX;
    let day07_bin = target_dir.join("debug").join(format!("day07{exe_suffix}"));
    let order_bin = target_dir
        .join("debug")
        .join(format!("eval_order{exe_suffix}"));

    // 1. Запуск БЕЗ `AOC_VIS_OUT`: короткое замыкание, файл трассы не создаётся
    let run_off = Command::new(&day07_bin)
        .env("AOC_INPUT", &input_path)
        .env_remove("AOC_VIS_OUT")
        .env_remove("AOC_PART")
        .output()
        .expect("day07 запущен без AOC_VIS_OUT");
    assert!(
        run_off.status.success(),
        "day07 без AOC_VIS_OUT упал: {}",
        String::from_utf8_lossy(&run_off.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_off.stdout),
        "13156,4865\n18726,5000\n"
    );
    assert!(
        !trace_path.exists(),
        "при пустом AOC_VIS_OUT файл трассы не должен создаваться"
    );

    // 2. Запуск С `AOC_VIS_OUT`: идентичный stdout + запись валидного VisTrace v1 JSON
    let run_on = Command::new(&day07_bin)
        .env("AOC_INPUT", &input_path)
        .env("AOC_VIS_OUT", &trace_path)
        .env_remove("AOC_PART")
        .output()
        .expect("day07 запущен с AOC_VIS_OUT");
    assert!(
        run_on.status.success(),
        "day07 с AOC_VIS_OUT упал: {}",
        String::from_utf8_lossy(&run_on.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_on.stdout),
        "13156,4865\n18726,5000\n"
    );
    let trace_json = std::fs::read_to_string(&trace_path).expect("файл VisTrace JSON создан");
    assert!(trace_json.starts_with("{\"version\":1,\"title\":\"X Location\",\"scenes\":["));
    assert!(trace_json.contains("\"name\":\"Появление и путь к X\",\"section\":\"common\""));
    assert!(trace_json.contains("\"name\":\"Цепочка к X\",\"section\":\"part2\",\"kind\":\"plane\",\"scale\":\"1:1\",\"yAxis\":\"up\""));
    assert!(trace_json.contains("\"name\":\"Все 622 (SHOVEL ↔ X)\",\"section\":\"part2\""));
    assert!(trace_json.contains("\"op\":\"midpoint\""));
    assert!(trace_json.contains("\"label\":\"1: середина\""));
    assert!(trace_json.contains("\"op\":\"arrow\""));
    assert!(trace_json.contains("\"curve\":0.35"));
    assert!(trace_json.contains("\"target\":true,\"axes\":true"));
    assert!(trace_json.contains("\"op\":\"measure\",\"a\":[13156,4865],\"b\":[18726,5000]"));

    // 3. Проверка строгого порядка вычисления аргументов слева направо
    let order_trace = dir.join("order_trace.json");
    let run_order = Command::new(&order_bin)
        .env("AOC_VIS_OUT", &order_trace)
        .output()
        .expect("eval_order запущен");
    assert!(run_order.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_order.stdout).trim(),
        "scene_name,scale,recv,from,to,color,label,curve"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
