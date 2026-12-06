import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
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

  let mediaQuery: MediaQueryList | null = null;
  const onMediaChange = (event: MediaQueryListEvent) => {
    if (typeof chrome !== 'undefined' && chrome.devtools?.panels?.themeName) {
      hostTheme.value = chrome.devtools.panels.themeName === 'dark' ? 'dark' : 'light';
      return;
    }
    hostTheme.value = event.matches ? 'light' : 'dark';
  };

  onMounted(async () => {
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      mediaQuery = window.matchMedia('(prefers-color-scheme: light)');
      mediaQuery.addEventListener?.('change', onMediaChange);
    }

    try {
      const saved = await vault.get('theme');
      if (saved === 'dark' || saved === 'light' || saved === 'auto') {
        preference.value = saved;
      }
    } catch {
      // Ignore storage read failure
    }
    applyDomTheme(resolvedTheme.value);
  });

  onBeforeUnmount(() => {
    mediaQuery?.removeEventListener?.('change', onMediaChange);
    mediaQuery = null;
  });

  async function toggleTheme(): Promise<void> {
    const host = hostTheme.value;
    const opposite: ResolvedTheme = host === 'dark' ? 'light' : 'dark';
    let next: ThemePreference;
    if (preference.value === 'auto') {
      next = opposite;
    } else if (preference.value === opposite) {
      next = host;
    } else {
      next = 'auto';
    }
    preference.value = next;
    try {
      await vault.set('theme', next);
    } catch {
      // Ignore storage quota errors
    }
  }

  return {
    preference,
    resolvedTheme,
    toggleTheme,
  };
}
