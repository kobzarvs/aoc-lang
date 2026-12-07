import rawPresets from './presets.json';

export type PresetCategory = 'Тур' | 'Язык Core' | 'Алгоритмы' | 'Примеры AoC';
export type PresetProfile = 'aoc' | 'core';

export interface PlaygroundPreset {
  id: string;
  title: string;
  category: PresetCategory;
  blockName: string;
  profile?: PresetProfile;
  files?: Record<string, string>;
  description: string;
  hint: string;
  code: string;
  input: string;
  initialPart1?: string;
  initialPart2?: string;
}

const CORE_PRESETS: PlaygroundPreset[] = [
  {
    id: 'core-structs-result',
    title: 'Core: struct, enum, Result и ?',
    category: 'Язык Core',
    blockName: 'geometry_app',
    profile: 'core',
    description:
      'Самостоятельная программа в профиле Core (fn main()): структуры, методы impl, перечисления enum, точные типы u32/int и обработка ошибок Result<T, E> с оператором «?».',
    hint: 'Переключите профиль (AoC / Core) в панели инструментов или попробуйте добавить новый вариант в enum Action.',
    code: [
      'struct Point:',
      '    x: int',
      '    y: int',
      '',
      'enum Action:',
      '    Move(Point)',
      '    Stop',
      '',
      'impl Point:',
      '    fn manhattan(self) -> int:',
      '        return abs(self.x) + abs(self.y)',
      '',
      'fn parse_step(tag: str, dx: int, dy: int) -> Result<Action, str>:',
      '    if tag == "stop":',
      '        return Ok(Action::Stop)',
      '    if tag == "move":',
      '        return Ok(Action::Move(Point { x: dx, y: dy }))',
      '    return Err("неизвестная команда: " + tag)',
      '',
      'fn run_step(tag: str, dx: int, dy: int) -> Result<int, str>:',
      '    act = parse_step(tag, dx, dy)?',
      '    match act:',
      '        Action::Move(p) => return Ok(p.manhattan())',
      '        Action::Stop => return Ok(0)',
      '',
      'fn main():',
      '    for tag, dx, dy in [("move", 3, -4), ("stop", 0, 0), ("bad", 1, 1)]:',
      '        match run_step(tag, dx, dy):',
      '            Ok(d) => print(tag, "->", d)',
      '            Err(e) => print("ошибка:", e)',
    ].join('\n'),
    input: '',
    initialPart1: 'move -> 7\nstop -> 0\nошибка: неизвестная команда: bad\n',
  },
  {
    id: 'core-multifile-import',
    title: 'Core: модули import ./math_util и test',
    category: 'Язык Core',
    blockName: 'modular_app',
    profile: 'core',
    files: {
      './math_util.aoc': [
        'pub const SCALE: int = 10',
        '',
        'pub fn clamp_scaled(x: int, lo: int, hi: int) -> int:',
        '    return clamp(x, lo, hi) * SCALE',
        '',
        'pub fn sum_positive(xs: List<int>) -> int:',
        '    return sum(v for v in xs if v > 0)',
      ].join('\n'),
    },
    description:
      'Многофайловый проект Core: импорт локального модуля ./math_util, явные pub-границы с типами параметров и результата, а также встроенный блок test "...".',
    hint: 'Откройте вкладку ./math_util.aoc над редактором, измените SCALE или добавьте новую pub fn — компилятор перепроверит весь граф модулей.',
    code: [
      'import ./math_util as m',
      'import ./math_util.{sum_positive}',
      '',
      'fn main():',
      '    values = [-3, 2, 5, 12]',
      '    total = sum_positive(values)',
      '    print("Сумма положительных:", total)',
      '    print("Масштабированный clamp:", m::clamp_scaled(total, 0, 10))',
      '',
      'test "math_util helpers":',
      '    assert sum_positive([-5, 3, 4]) == 7',
      '    assert m::clamp_scaled(15, 0, 10) == 100',
    ].join('\n'),
    input: '',
    initialPart1: 'Сумма положительных: 19\nМасштабированный clamp: 100\n',
  },
];

export const PLAYGROUND_PRESETS: PlaygroundPreset[] = [
  ...(rawPresets as PlaygroundPreset[]),
  ...CORE_PRESETS,
];

export function getPreset(id: string): PlaygroundPreset | undefined {
  return PLAYGROUND_PRESETS.find((p) => p.id === id);
}
