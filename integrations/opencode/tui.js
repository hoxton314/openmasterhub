import { Plugin } from '@opencode/plugin/tui';
import { createEffect, createRoot } from 'solid-js';
import { start } from './bridge.js';

export default Plugin.define({
  id: 'openmasterhub-opencode',
  setup(context) {
    return createRoot(dispose => {
      const source = start(context);
      createEffect(() => source.observe(context.ui.router.current()));
      return () => {
        dispose();
        source.stop();
      };
    });
  },
});
