import { computed, onMounted, ref, watch } from 'vue';
import { VAULT_KEY, usePort } from '../di/keys';

export type ThemePreference = 'auto' | 'dark' | 'light';
export type ResolvedTheme = 'dark' | 'light';

function detectHostTheme(): ResolvedTheme {
  if (typeof chrome !== 'undefined' && chrome.devtools?.panels?.themeName) {
    return chrome.devtools.panels.themeName === 'dark' ? 'dark' : 'light';
  }
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  return 'dark';
}

export function useTheme() {
  const vault = usePort(VAULT_KEY);
  const preference = ref<ThemePreference>('auto');
  const hostTheme = ref<ResolvedTheme>(detectHostTheme());

  const resolvedTheme = computed<ResolvedTheme>(() =>
    preference.value === 'auto' ? hostTheme.value : preference.value,
  );

  const applyDomTheme = (theme: ResolvedTheme) => {
    document.documentElement.setAttribute('data-theme', theme);
  };

  watch(resolvedTheme, applyDomTheme, { immediate: true });

  onMounted(async () => {
    const saved = await vault.get('theme');
    if (saved === 'dark' || saved === 'light' || saved === 'auto') {
      preference.value = saved;
    }
    applyDomTheme(resolvedTheme.value);
  });

  async function toggleTheme(): Promise<void> {
    const next: ResolvedTheme = resolvedTheme.value === 'dark' ? 'light' : 'dark';
    preference.value = next;
    await vault.set('theme', next);
  }

  return {
    preference,
    resolvedTheme,
    toggleTheme,
  };
}
