use aoclang::{module, program, tests};

module! { metrics {
    pub const SPEED_BONUS: int = 5

    pub fn route_score(steps: int, cost: int) -> int:
        raw = 200 - cost - steps + SPEED_BONUS
        if raw < 0:
            return 0
        return raw
} }

program! { warehouse_nav {
    import ./routing
    import rust::crate::metrics
    import std::aoc::*

    fn count_turns(route: List<(int, int)>) -> int:
        if len(route) < 3:
            return 0
        turns = 0
        for i in 1..(len(route) - 1):
            dx1 = route[i][0] - route[i - 1][0]
            dy1 = route[i][1] - route[i - 1][1]
            dx2 = route[i + 1][0] - route[i][0]
            dy2 = route[i + 1][1] - route[i][1]
            if dx1 != dx2 or dy1 != dy2:
                turns += 1
        return turns

    fn main():
        warehouse = Grid("S..#.\n.#.#.\n.#...\n...#E")
        start = warehouse.find("S")
        goal = warehouse.find("E")
        if start == null or goal == null:
            print("карта склада некорректна")
            return

        dist = warehouse.bfs(start, passable=(_, cell) => cell != "#")
        route = warehouse.path(start, goal, passable=(_, cell) => cell != "#")
        if route == null:
            print("путь не найден")
            return

        steps = len(route) - 1
        turns = count_turns(route)
        cost = routing::route_cost(steps, turns)
        score: int = metrics::route_score(steps, cost)
        print(routing::format_route(steps, cost))
        print(
            "поворотов: "
                + str(turns)
                + ", достижимых клеток: "
                + str(len(dist))
                + ", рейтинг: "
                + str(score),
        )
} }

tests! { nav_tests {
    import ./routing
    import rust::crate::metrics
    import std::aoc::*

    test "стоимость маршрута учитывает базовый штраф":
        assert routing::route_cost(7, 3) == 70 + 3 * routing::BASE_PENALTY

    test "поиск пути по складу и расчёт рейтинга":
        warehouse = Grid("S..#.\n.#.#.\n.#...\n...#E")
        start = warehouse.only("S")
        goal = warehouse.only("E")
        route = warehouse.path(start, goal, passable=(_, cell) => cell != "#")
        if route != null:
            steps = len(route) - 1
            assert steps == 7
            cost = routing::route_cost(steps, 3)
            score: int = metrics::route_score(steps, cost)
            assert score == 122
        else:
            assert false
} }

#[cfg(test)]
mod rust_interop_tests {
    use super::metrics;

    #[test]
    fn rust_can_call_aoclang_module_directly() {
        assert_eq!(metrics::SPEED_BONUS, 5);
        assert_eq!(metrics::route_score(7, 76), 122);
        assert_eq!(metrics::route_score(100, 300), 0);
    }
}
