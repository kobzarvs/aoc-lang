import { createApp } from 'vue';
import StudioApp from '@/components/StudioApp.vue';
import { provideProductionPorts } from '@/di/container';
import '@/styles/tokens.css';

const app = createApp(StudioApp);
provideProductionPorts(app);
app.mount('#app');
