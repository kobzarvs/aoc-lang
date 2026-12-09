use aoclang::aoc;

aoc! { all_ops {
import std::vis

common:
    order_log = []
    fn tr(tag, val):
        order_log.append(tag)
        return val

part1:
    vis::title("All Ops")

    // 1. Плоскость + lifecycle (`once`, `clear`, `finalize`, `focus`, `ms` clamping) + порядок вычисления
    p = vis.scene(
        tr("name", "Plane"),
        kind=tr("kind", "plane"),
        scale=tr("scale", "1:1"),
        y_axis=tr("yaxis", "up"),
        accumulate=true,
        grid=true,
        caption=tr("cap", "plane-cap")
    )
    p.point((0, 0), label="bg0", bg=true)
    p.point((1, 1), label="temp_before_step")
    p.clear()
    p.point((2, 3), label="A", group="G1", coords=true, size=6.0, id="pt-a")
    p.points({(4, 5), (6, 7)}, group="G2", once=true)
    p.segment((0, 0), (2, 3), label="seg1", dashed=true, width=2.0)
    p.segment(Segment((2, 3), (4, 5)), label="seg2")
    p.midpoint((0, 0), (4, 4))
    p.arrow((0, 0), (4, 5), delta=true, dashed=true, group="G2", color="red")
    p.measure((0, 0), (3, 4), label="d=5")
    p.poly([(0, 0), (4, 0), (2, 3)], label="tri", fill=true)
    p.rect(Rectangle((1, 1), (3, 4)), label="box", fill=false, dashed=true)
    p.rect((10, 20), (5, 15), label="corners")
    // NaN / Inf санитизируются в 0.0, не ломая JSON сериализацию
    nan_v = sqrt(-1.0)
    inf_v = 1e308 * 10.0
    p.point((nan_v, inf_v), label="sanitized")
    p.step("S1", focus=[(0, 0), (4, 5)], ms=1)
    p.clear()
    p.caption("Final auto-step")
    p.point((9, 9), label="after_clear")

    // 2. Grid (авто-переключение yAxis -> "down" и bg=true по умолчанию) + cell + cells + path
    gs = vis.view("GridScene")
    g = Grid("S.#\n..G")
    gs.grid(g, palette={"S": "emerald", "#": "slate", ".": "muted", "G": "red"}, chars=true)
    gs.cell((0, 0), label="Start", color="emerald", target=true)
    gs.cells([(1, 0), (1, 1)], group="Frontier")
    gs.cells(Rectangle((0, 1), (1, 1)), color="cyan")
    gs.path([(0, 0), (1, 0), (1, 1), (2, 1)], label="route", arrows=true, dashed=true)
    gs.step("GridStep", focus=Rectangle((0, 0), (2, 1)), ms=999999)

    // 3. Graph (невзвешенный, взвешенный, список рёбер, координатные ключи) + node + edge
    gr = vis.scene("GraphScene", kind="graph")
    gr.graph({"A": [("B", 7)], "B": []}, directed=true, layout="layered")
    gr.graph([("B", "C", 3)])
    gr.node("A", label="Start A", pos=(0, 0), target=true)
    gr.edge("A", "C", label="shortcut", directed=true, dashed=true, curve=0.2)

    // 4. Chart + Intervals
    ch = vis.scene("ChartScene", kind="chart")
    ch.chart([10, 25, 15], kind="line", label="vals")
    ch.chart([("p1", 12.5), ("p2", 30.0)], kind="bar", label="parts")
    ch.intervals([(10, 2), (15, 25)], label="spans", track=2)

    print(order_log.join(","))
}}
