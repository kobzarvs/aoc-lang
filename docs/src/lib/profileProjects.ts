import type { ProgramProfile } from './wasmRunner';

interface Project {
  id: string;
  profile?: ProgramProfile;
  code: string;
  input: string;
  files?: Record<string, string>;
}

// Each editor keeps its own last project per profile, including unsaved modules.
export function profileProjects<T extends Project>(presets: T[], initial: T) {
  const drafts = new Map<ProgramProfile, T>();
  let active = initial;

  return {
    select(next: T, code: string, input: string, files: Record<string, string>) {
      if ((active.profile ?? 'aoc') !== (next.profile ?? 'aoc')) {
        drafts.set(active.profile ?? 'aoc', { ...active, code, input, files: { ...files } });
      }
      active = next;
    },
    restore(profile: ProgramProfile) {
      return drafts.get(profile)
        ?? (profile === 'aoc' ? presets.find(p => p.id === 'tour-parse') : undefined)
        ?? presets.find(p => (p.profile ?? 'aoc') === profile);
    },
  };
}
