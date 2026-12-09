//! Интеграционные тесты модуля визуализации `vis` в `aoclang-wasm`:
//! - нулевой оверхед при отсутствии вызовов `vis` (поле `vis` опущено в `RunResult` JSON);
//! - сквозной запуск полного примера AoC 2026 Day 7 (`use vis`) и проверка `VisTrace` v1 JSON + паритета с нативным рантаймом;
//! - все 22 операции `vis` (`scene`/`view`, `title`, `step`, `caption`, `clear`, `point`, `points`, `segment`, `midpoint`,
//!   `arrow`, `measure`, `poly`, `rect`, `grid`, `cell`, `cells`, `path`, `graph`, `node`, `edge`, `chart`, `intervals`);
//! - мягкие лимиты безопасности (`32` сцены, `10_000` шагов, `16 MiB` байт -> `truncated: true` без обрыва `part1`/`part2`).

use serde_json::Value as Json;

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

    vis.arrow(pt("SJCVG") if false else pt("QJM"), pt("QRVB"), label="4: +54, +10", color="amber", curve=0.35)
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
    lines.extend([
        "KJB is at 18907,4702".to_string(),
        "WNMBTQ is at 19107,4762".to_string(),
        "JDK is between KJB and WNMBTQ".to_string(),
        "SBD is between KJB and WNMBTQ".to_string(),
        "THRSQN is between KJB and WNMBTQ".to_string(),
        "SJCVG is -165,26 from JDK".to_string(),
        "SJCVG is 131,-8 from QJM".to_string(),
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
fn unused_vis_omits_vis_key_from_run_result_json() {
    let raw = aoclang_wasm::run_program("plain", "part1:\n    print(2 + 2)\n", "", 0);
    let parsed: Json = serde_json::from_str(&raw).expect("valid RunResult JSON");
    assert_eq!(parsed["ok"], true);
    assert!(
        parsed.get("vis").is_none(),
        "поле `vis` должно полностью отсутствовать в JSON, когда нет вызовов vis: {raw}"
    );
}

#[test]
fn day7_use_vis_example_produces_exact_vis_trace_and_symbols() {
    // 1. `lint_program` возвращает `detail == "VisScene"` для дескриптора `live`
    let lint = aoclang_wasm::lint_program_result("day07", DAY7_SOLVER_AOC);
    assert!(lint.ok, "ошибки lint Day 7: {:?}", lint.diagnostics);
    assert!(
        lint.symbols
            .iter()
            .any(|s| s.name == "live" && s.scope == "common" && s.detail == "VisScene"),
        "ожидался символ live: VisScene в таблице символов: {:?}",
        lint.symbols
    );

    // 2. Полный прогон `run_program` (common -> part1 -> part2)
    let input = synthetic_day7_input();
    let raw = aoclang_wasm::run_program("day07", DAY7_SOLVER_AOC, &input, 0);
    let root: Json = serde_json::from_str(&raw).expect("valid RunResult JSON");
    assert_eq!(
        root["ok"], true,
        "runtime_error: {:?}",
        root["runtime_error"]
    );
    assert_eq!(root["part1"]["output"], "13156,4865\n");
    assert_eq!(root["part2"]["output"], "18726,5000\n");

    let vis = &root["vis"];
    assert_eq!(vis["version"], 1);
    assert_eq!(vis["title"], "X Location");
    assert!(vis.get("truncated").is_none());

    let scenes = vis["scenes"].as_array().expect("scenes array");
    assert_eq!(scenes.len(), 3);

    // Сцена 1: открыта в `common:`, дополнена в `part1:`
    let s1 = &scenes[0];
    assert_eq!(s1["id"], 1);
    assert_eq!(s1["name"], "Появление и путь к X");
    assert_eq!(s1["section"], "common");
    assert_eq!(s1["kind"], "plane");
    assert_eq!(s1["scale"], "1:1");
    assert_eq!(s1["yAxis"], "up");
    assert_eq!(s1["showGrid"], true);
    assert_eq!(s1["accumulate"], true);
    let s1_steps = s1["steps"].as_array().unwrap();
    assert_eq!(s1_steps.len(), 3); // волна 20 точек + остаток 8 точек + шаг Part 1
    assert_eq!(s1_steps[0]["ms"], 45);
    assert_eq!(s1_steps[2]["caption"], "Part 1: SHOVEL = (13156,4865)");
    assert_eq!(s1_steps[2]["ms"], 700);

    // Сцена 2: 5-шаговая цепочка вывода X в `part2:`
    let s2 = &scenes[1];
    assert_eq!(s2["id"], 2);
    assert_eq!(s2["name"], "Цепочка к X");
    assert_eq!(s2["section"], "part2");
    assert_eq!(s2["scale"], "1:1");
    assert_eq!(s2["yAxis"], "up");
    let s2_steps = s2["steps"].as_array().unwrap();
    assert_eq!(s2_steps.len(), 5);
    assert_eq!(
        s2_steps[0]["caption"],
        "Шаг 1: JDK is between KJB and WNMBTQ"
    );
    assert_eq!(
        s2_steps[4]["caption"],
        "Шаг 5: X is -39,+224 from QRVB ⇒ X = (18726,5000)"
    );

    let s2_groups = s2["groups"].as_array().unwrap();
    assert_eq!(s2_groups.len(), 3);
    assert_eq!(s2_groups[0]["name"], "Опорные (KJB, WNMBTQ)");
    assert_eq!(s2_groups[0]["color"], "orange");
    assert_eq!(s2_groups[1]["name"], "Шаги вывода 1–5");
    assert_eq!(s2_groups[1]["color"], "amber");
    assert_eq!(s2_groups[2]["name"], "Точка X");
    assert_eq!(s2_groups[2]["color"], "red");

    let s2_items = s2["items"].as_array().unwrap();
    // Первый элемент — фоновое облако `bg=true` -> `bornStep == 0`
    assert_eq!(s2_items[0]["op"], "points");
    assert_eq!(s2_items[0]["bg"], true);
    assert_eq!(s2_items[0]["bornStep"], 0);

    // Проверка midpoint на шаге 1
    let mid_item = s2_items
        .iter()
        .find(|it| it["op"] == "midpoint")
        .expect("midpoint item");
    assert_eq!(mid_item["bornStep"], 1);
    assert_eq!(mid_item["a"], serde_json::json!([18907.0, 4702.0]));
    assert_eq!(mid_item["b"], serde_json::json!([19107.0, 4762.0]));
    assert_eq!(mid_item["mid"], serde_json::json!([19007.0, 4732.0]));
    assert_eq!(mid_item["label"], "1: середина");

    // Проверка изогнутых стрелок и финальной точки X (`target: true, axes: true`)
    let curved_arrows: Vec<_> = s2_items
        .iter()
        .filter(|it| it["op"] == "arrow" && it["curve"] == 0.35)
        .collect();
    assert_eq!(curved_arrows.len(), 3);

    let x_item = s2_items
        .iter()
        .find(|it| it["op"] == "point" && it["label"] == "X")
        .expect("X target point");
    assert_eq!(x_item["bornStep"], 5);
    assert_eq!(x_item["x"], 18726.0);
    assert_eq!(x_item["y"], 5000.0);
    assert_eq!(x_item["target"], true);
    assert_eq!(x_item["axes"], true);

    // Сцена 3: обзор SHOVEL ↔ X с линейкой `measure` (статическая сцена без steps)
    let s3 = &scenes[2];
    assert_eq!(s3["id"], 3);
    assert_eq!(s3["name"], "Все 622 (SHOVEL ↔ X)");
    assert_eq!(s3["section"], "part2");
    assert_eq!(s3["steps"].as_array().unwrap().len(), 0);
    let measure_item = s3["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["op"] == "measure")
        .expect("measure item");
    assert_eq!(measure_item["a"], serde_json::json!([13156.0, 4865.0]));
    assert_eq!(measure_item["b"], serde_json::json!([18726.0, 5000.0]));
}

#[cfg(not(target_arch = "wasm32"))]
mod native_ops {
    include!("fixtures/vis_ops.rs");

    pub fn trace() -> aoclang_wasm::vis::VisTrace {
        let (_, trace) = aoclang::vis::with_captured_trace(main);
        serde_json::from_str(&trace.expect("native VisTrace")).expect("valid native VisTrace")
    }
}

#[test]
fn all_22_vis_operations_step_lifecycle_nan_sanitization_and_eval_order() {
    let src = include_str!("fixtures/vis_ops.rs");

    let raw = aoclang_wasm::run_program("all_ops", src, "", 0);
    let root: Json = serde_json::from_str(&raw).expect("valid RunResult JSON");
    assert_eq!(
        root["ok"], true,
        "diagnostics={:?} err={:?}",
        root["diagnostics"], root["runtime_error"]
    );
    assert_eq!(root["part1"]["output"], "name,kind,scale,yaxis,cap\n");

    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(
        serde_json::to_value(native_ops::trace()).unwrap(),
        root["vis"],
        "native and WASM traces must agree for all operations",
    );

    let scenes = root["vis"]["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), 4);

    // Scene 1: Plane lifecycle
    let s1 = &scenes[0];
    let s1_steps = s1["steps"].as_array().unwrap();
    assert_eq!(s1_steps.len(), 2); // S1 + auto-finalized step 2 ("Final auto-step")
    assert_eq!(s1_steps[0]["ms"], 10); // clamped from 1 -> 10
    assert_eq!(
        s1_steps[0]["focus"],
        serde_json::json!([0.0, 0.0, 4.0, 5.0])
    );
    assert_eq!(s1_steps[1]["index"], 2);
    assert_eq!(s1_steps[1]["caption"], "Final auto-step");

    let s1_groups = s1["groups"].as_array().unwrap();
    assert_eq!(s1_groups[0]["name"], "G1");
    assert_eq!(s1_groups[0]["color"], "blue"); // cycling default #0
    assert_eq!(s1_groups[1]["name"], "G2");
    assert_eq!(s1_groups[1]["color"], "red"); // replaces the initial default on reuse
    assert_eq!(s1_groups.len(), 2);

    let s1_items = s1["items"].as_array().unwrap();
    assert!(
        !s1_items.iter().any(|it| it["label"] == "temp_before_step"),
        "элемент до первого step должен удаляться вызовом clear()"
    );
    assert_eq!(s1_items[0]["label"], "bg0");
    assert_eq!(s1_items[0]["bornStep"], 0);
    assert!(s1_items[0].get("untilStep").is_none());

    let pt_a = s1_items.iter().find(|it| it["id"] == "pt-a").unwrap();
    assert_eq!(pt_a["bornStep"], 1);
    assert_eq!(pt_a["untilStep"], 1); // скрыт вторым clear() после S1

    let once_pts = s1_items.iter().find(|it| it["op"] == "points").unwrap();
    assert_eq!(once_pts["bornStep"], 1);
    assert_eq!(once_pts["untilStep"], 1);

    let def_mid = s1_items.iter().find(|it| it["op"] == "midpoint").unwrap();
    assert_eq!(def_mid["label"], "середина");
    assert_eq!(def_mid["mid"], serde_json::json!([2.0, 2.0]));

    let sanitized = s1_items
        .iter()
        .find(|it| it["label"] == "sanitized")
        .unwrap();
    assert_eq!(sanitized["x"], 0.0);
    assert_eq!(sanitized["y"], 0.0);

    let after_clear = s1_items
        .iter()
        .find(|it| it["label"] == "after_clear")
        .unwrap();
    assert_eq!(after_clear["bornStep"], 2);
    assert!(after_clear.get("untilStep").is_none());

    // Scene 2: Grid auto yAxis="down" & bg=true
    let s2 = &scenes[1];
    assert_eq!(s2["yAxis"], "down");
    assert_eq!(s2["steps"][0]["ms"], 60000); // clamped from 999999 -> 60000
    let grid_it = &s2["items"][0];
    assert_eq!(grid_it["op"], "grid");
    assert_eq!(grid_it["bg"], true);
    assert_eq!(grid_it["bornStep"], 0);
    assert_eq!(grid_it["w"], 3);
    assert_eq!(grid_it["h"], 2);
    assert_eq!(grid_it["palette"]["S"], "emerald");

    // Scene 3: Graph edges tuple `[u, v, label | null]`
    let s3 = &scenes[2];
    assert_eq!(s3["kind"], "graph");
    let g_it = &s3["items"][0];
    assert_eq!(g_it["op"], "graph");
    assert_eq!(g_it["directed"], true);
    assert_eq!(g_it["layout"], "layered");
    assert_eq!(g_it["edges"][0], serde_json::json!(["A", "B", "7"]));

    // Scene 4: Chart (`scale: "auto"` default for `kind="chart"`) & Intervals
    let s4 = &scenes[3];
    assert_eq!(s4["kind"], "chart");
    assert_eq!(s4["scale"], "auto");
    assert_eq!(s4["items"][0]["chartKind"], "line");
    assert_eq!(s4["items"][1]["chartKind"], "bar");
    assert_eq!(s4["items"][1]["labels"], serde_json::json!(["p1", "p2"]));
    assert_eq!(s4["items"][2]["op"], "intervals");
    assert_eq!(s4["items"][2]["track"], 2);
    assert_eq!(
        s4["items"][2]["spans"],
        serde_json::json!([[2.0, 10.0], [15.0, 25.0]])
    );
}

#[test]
fn soft_caps_set_truncated_without_aborting_part1_or_part2() {
    // 1. Превышение лимита 32 сцен (`35` сцен -> `32` записаны, `truncated: true`, обе части успешны)
    let many_scenes = r#"
use vis
part1:
    for i in 0..35:
        sc = vis.scene("S" + str(i))
        sc.point((i, i))
    print("p1_ok")
part2:
    vis.point((99, 99))
    print("p2_ok")
"#;
    let res1 = aoclang_wasm::run_program_result("cap_scenes", many_scenes, "", 0);
    assert!(res1.ok, "{:?}", res1.runtime_error);
    assert_eq!(res1.part1.unwrap().output, "p1_ok\n");
    assert_eq!(res1.part2.unwrap().output, "p2_ok\n");
    let vis1 = res1.vis.expect("vis trace present");
    assert_eq!(vis1.truncated, Some(true));
    assert_eq!(vis1.scenes.len(), 32);

    // Неявный последний кадр тоже подчиняется лимиту в 10_000 шагов.
    let many_steps = r#"
use vis
part1:
    vis.scene("Steps")
    for i in 0..10000:
        vis.step("s")
    vis.point((0, 0))
    print("steps_ok")
"#;
    let res2 = aoclang_wasm::run_program_result("cap_steps", many_steps, "", 0);
    assert!(res2.ok, "{:?}", res2.runtime_error);
    assert_eq!(res2.part1.unwrap().output, "steps_ok\n");
    let vis2 = res2.vis.expect("vis trace present");
    assert_eq!(vis2.truncated, Some(true));
    assert_eq!(vis2.scenes[0].steps.len(), 10_000);
    // Trailing item after the 10_000th step is folded onto step 10_000 instead of being dropped (К-23).
    assert_eq!(vis2.scenes[0].items.len(), 1);
    assert_eq!(vis2.scenes[0].items[0].base.born_step, 10_000);

    // 3. Превышение лимита 16 MiB (`vis.cells(Rectangle((0, 0), (2000, 2000)))` -> 4M клеток > 16 MiB)
    let huge_cells = r#"
use vis
part1:
    vis.scene("Huge")
    vis.cells(Rectangle((0, 0), (2000, 2000)))
    print("huge_ok")
part2:
    print("huge_p2_ok")
"#;
    let res3 = aoclang_wasm::run_program_result("cap_bytes", huge_cells, "", 0);
    assert!(res3.ok, "{:?}", res3.runtime_error);
    assert_eq!(res3.part1.unwrap().output, "huge_ok\n");
    assert_eq!(res3.part2.unwrap().output, "huge_p2_ok\n");
    let vis3 = res3.vis.expect("vis trace present");
    assert_eq!(vis3.truncated, Some(true));
}

#[test]
fn chart_grid_and_weighted_edges_obey_the_trace_byte_budget() {
    // Each chart value occupies eight bytes, and each ASCII grid cell encodes to one.
    let result = aoclang_wasm::run_program_result(
        "chart_grid_budget",
        r#"use vis
part1:
    vis.chart(repeat(1, 1_050_000))
    vis.grid(Grid("." * 4_200_000))
"#,
        "",
        5_000_000,
    );
    assert!(
        result.ok,
        "{:?} {:?}",
        result.diagnostics, result.runtime_error
    );
    let trace = result.vis.unwrap();
    assert_eq!(trace.truncated, None);
    assert_eq!(trace.scenes[0].items.len(), 2);

    // Two one-byte node IDs, one one-byte weight: 50 + 59 + 64 = 173 bytes.
    // Leave precisely 172 bytes after the title and scene have been collected.
    let result = aoclang_wasm::run_program_result(
        "weighted_graph_budget",
        r#"use vis
part1:
    vis.title("x" * (16_777_216 - 129 - 172))
    vis.scene("A")
    vis.graph([("A", "B", 1)])
    vis.edge("A", "B", label="x" * 74)
"#,
        "",
        100_000,
    );
    assert!(
        result.ok,
        "{:?} {:?}",
        result.diagnostics, result.runtime_error
    );
    let trace = result.vis.unwrap();
    assert_eq!(trace.truncated, Some(true));
    assert_eq!(trace.scenes[0].items.len(), 1);
    assert!(matches!(
        trace.scenes[0].items[0].kind,
        aoclang_wasm::vis::VisItemKind::Edge { .. }
    ));
}

#[test]
fn scene_ids_are_monotonic_and_sortable_across_caps_and_parts() {
    // К-02 + К-04: implicit draw before explicit scenes, >32 scene cap, dict keys, sorted/min/max,
    // and part1/part2 persistence.
    let src = r#"
use vis
common:
    a = vis.scene("a")
    b = vis.scene("b")
    counts = {a: 1}
    counts[b] = 2
part1:
    print(a, b, a == b, a < b)
    print(counts[a], counts[b], len(counts))
    print(sorted([b, a]))
    print(min([b, a]), max([b, a]))
part2:
    c = vis.scene("c")
    print(a, b, c, a < c)
    extra = []
    for i in 0..35:
        extra.append(vis.scene("S" + str(i)))
    print(extra[33], extra[34], extra[33] == extra[34], extra[33] < extra[34])
"#;
    let res = aoclang_wasm::run_program_result("k02_k04", src, "", 0);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "VisScene(1) VisScene(2) false true\n1 2 2\n[VisScene(1), VisScene(2)]\nVisScene(1) VisScene(2)\n"
    );
    assert_eq!(
        res.part2.unwrap().output,
        "VisScene(1) VisScene(2) VisScene(3) true\nVisScene(37) VisScene(38) false true\n"
    );
    let trace = res.vis.expect("vis trace");
    assert_eq!(trace.truncated, Some(true));
    assert_eq!(trace.scenes.len(), 32);

    // Implicit draw before `vis.scene("first")` uses reserved `id = 0`, so `first` is `VisScene(1)`.
    let implicit_first = r#"
use vis
part1:
    vis.point((1, 2))
    s = vis.scene("first")
    print(s)
"#;
    let res2 = aoclang_wasm::run_program_result("k02_implicit", implicit_first, "", 0);
    assert!(res2.ok, "{:?} {:?}", res2.diagnostics, res2.runtime_error);
    assert_eq!(res2.part1.unwrap().output, "VisScene(1)\n");
    let trace2 = res2.vis.expect("vis trace");
    assert_eq!(trace2.scenes.len(), 2);
    assert_eq!(trace2.scenes[0].id, 0);
    assert_eq!(trace2.scenes[1].id, 1);
}

#[test]
fn finalize_byte_cap_and_chart_boundary_match_native_and_wasm() {
    // К-23: `p_fin_ok` / `p_fin_deny` preserve all 99_272 items on step 1 when auto-step hits 16 MiB.
    for (name, last_call) in [
        ("p_fin_ok", "vis.point((1, 1))"),
        ("p_fin_deny", "vis.point((1, 1), label=\"z\")"),
    ] {
        let src = format!(
            "use vis\npart1:\n    vis.scene(\"s\")\n    vis.step(\"\")\n    for i in range(0, 99_270):\n        vis.point((0, 0), label=\"{}\")\n    vis.point((0, 0), label=\"{}\")\n    {last_call}\n",
            "x".repeat(73),
            "y".repeat(141),
        );
        let res = aoclang_wasm::run_program_result(name, &src, "", 5_000_000);
        assert!(
            res.ok,
            "{name}: {:?} {:?}",
            res.diagnostics, res.runtime_error
        );
        let wasm_trace = res.vis.expect("wasm vis trace");
        assert_eq!(wasm_trace.truncated, Some(true), "{name}");
        assert_eq!(wasm_trace.scenes[0].steps.len(), 1, "{name}");
        assert_eq!(wasm_trace.scenes[0].items.len(), 99_272, "{name}");
        assert!(
            wasm_trace.scenes[0]
                .items
                .iter()
                .all(|it| it.base.born_step == 1),
            "{name}"
        );

        #[cfg(not(target_arch = "wasm32"))]
        {
            let (_, native_json) = aoclang::vis::with_captured_trace(|| {
                aoclang::vis::set_section("part1");
                aoclang::vis::scene("s", "plane", None, "auto", true, true, "");
                aoclang::vis::step(None, "", None, None);
                let l73 = "x".repeat(73);
                for _ in 0..99_270 {
                    aoclang::vis::point(
                        None,
                        (0i64, 0i64),
                        &l73,
                        "",
                        "",
                        None,
                        false,
                        false,
                        None,
                        "",
                        false,
                        false,
                    );
                }
                let l141 = "y".repeat(141);
                aoclang::vis::point(
                    None,
                    (0i64, 0i64),
                    &l141,
                    "",
                    "",
                    None,
                    false,
                    false,
                    None,
                    "",
                    false,
                    false,
                );
                let tail_lbl = if name == "p_fin_deny" { "z" } else { "" };
                aoclang::vis::point(
                    None,
                    (1i64, 1i64),
                    tail_lbl,
                    "",
                    "",
                    None,
                    false,
                    false,
                    None,
                    "",
                    false,
                    false,
                );
            });
            let native_trace: aoclang_wasm::vis::VisTrace =
                serde_json::from_str(&native_json.expect("native json")).expect("valid json");
            assert_eq!(native_trace, wasm_trace, "{name} native/WASM trace parity");
        }
    }

    // Exact 16 MiB chart boundary (`p_chart2097127` passes, `p_chart2097128` truncates).
    let ok_src =
        "use vis\npart1:\n    vis.scene(\"s\")\n    vis.chart(repeat(1, 2097127), label=\"\")\n";
    let ok_res = aoclang_wasm::run_program_result("chart_2097127", ok_src, "", 5_000_000);
    assert!(
        ok_res.ok,
        "{:?} {:?}",
        ok_res.diagnostics, ok_res.runtime_error
    );
    let ok_vis = ok_res.vis.expect("vis trace");
    assert_eq!(ok_vis.truncated, None);
    assert_eq!(ok_vis.scenes[0].items.len(), 1);

    let trunc_src =
        "use vis\npart1:\n    vis.scene(\"s\")\n    vis.chart(repeat(1, 2097128), label=\"\")\n";
    let trunc_res = aoclang_wasm::run_program_result("chart_2097128", trunc_src, "", 5_000_000);
    assert!(
        trunc_res.ok,
        "{:?} {:?}",
        trunc_res.diagnostics, trunc_res.runtime_error
    );
    let trunc_vis = trunc_res.vis.expect("vis trace");
    assert_eq!(trunc_vis.truncated, Some(true));
    assert_eq!(trunc_vis.scenes[0].items.len(), 0);
}
