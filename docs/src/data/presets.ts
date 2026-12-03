import rawPresets from './presets.json';

export type PresetCategory = 'Тур' | 'Алгоритмы' | 'Примеры AoC';

export interface PlaygroundPreset {
  id: string;
  title: string;
  category: PresetCategory;
  blockName: string;
  description: string;
  hint: string;
  code: string;
  input: string;
  initialPart1?: string;
  initialPart2?: string;
}

export const PLAYGROUND_PRESETS: PlaygroundPreset[] = rawPresets as PlaygroundPreset[];

export function getPreset(id: string): PlaygroundPreset | undefined {
  return PLAYGROUND_PRESETS.find((p) => p.id === id);
}
