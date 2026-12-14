import { render } from 'svelte/server';
import { afterEach, expect, it } from 'vitest';
import { hub } from '../../lib/hub.svelte';
import LedsStatus from './LedsStatus.svelte';

const originalConfig = hub.config;
const originalCapabilities = hub.capabilities;
afterEach(() => {
  hub.config = originalConfig;
  hub.capabilities = originalCapabilities;
});

it('gates Base LED session alerts and keeps them opt-in independently of Claude status', () => {
  const label = 'Agent session attention on the Base LED';
  hub.config = { backlight: 80, status: { enabled: true } };
  hub.capabilities = [];
  expect(render(LedsStatus).body).not.toContain(label);
  hub.capabilities = ['session_sources_v1'];
  expect(render(LedsStatus).body).toContain(`aria-checked="false" aria-label="${label}"`);
  hub.config.status = { enabled: false, source_attention: true };
  expect(render(LedsStatus).body).toContain(`aria-checked="true" aria-label="${label}"`);
});
