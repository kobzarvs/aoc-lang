import { createApp } from 'vue';
import StudioApp from '@/components/StudioApp.vue';
import { provideHarnessPorts } from '@/di/container';
import '@/styles/tokens.css';

const params = new URLSearchParams(window.location.search);
const initialScenario = params.get('scenario') ?? '2026-day3';

const app = createApp(StudioApp);
const { mockClient } = provideHarnessPorts(app, { initialScenario });

// Expose clean testing hooks for Playwright E2E assertions
(window as unknown as Record<string, unknown>).__AOC_STUDIO_HARNESS__ = {
  selectScenario: (id: string) => mockClient.selectScenario(id),
  setPersonalInput: (text: string | null) => mockClient.setPersonalInputOverride(text),
  getLastHighlightedBlockId: () => mockClient.lastHighlightedBlockId,
  getLastFilledAnswer: () => mockClient.lastFilledAnswer,
  getLastSubmittedAnswer: () => mockClient.lastSubmittedAnswer,
  getLastNavigatedTarget: () => mockClient.lastNavigatedTarget,
};

app.mount('#app');
