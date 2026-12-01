<!-- A template before it is added (Lib-Dialog): preview, who made it, what it needs and every
  command its controls would run, each with the control that runs it. -->
<script lang="ts">
  import { CircleCheck, Copy, ExternalLink } from 'lucide-svelte';
  import { hub } from '../../lib/hub.svelte';
  import { commandList, LIBRARY_URL, moduleWarning, needsLabels, previewOf, type Template } from '../../lib/templates';
  import { ui } from '../../lib/ui.svelte';
  import TemplatePreview from '../profiles/TemplatePreview.svelte';
  import { openPath } from '../settings/actions';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import Chip from '../ui/Chip.svelte';
  import Dialog from '../ui/Dialog.svelte';
  import Byline from './Byline.svelte';

  let { template, onuse, onclose }: { template: Template; onuse: () => void; onclose: () => void } = $props();

  const KIND = { profile: 'Profile template', setup: 'Setup template', control: 'Control template' };
  const commands = $derived(commandList(template));
  const warning = $derived(moduleWarning(template, hub.modules));
  const preview = $derived(previewOf(template));

  async function copyAll() {
    try {
      await navigator.clipboard.writeText(commands.map((c) => c.cmd).join('\n'));
      ui.toast({ text: `Copied ${commands.length} command${commands.length === 1 ? '' : 's'}`, kind: 'success' });
    } catch {
      ui.toast({ text: 'Could not copy. Select the text instead.', kind: 'warning' });
    }
  }
</script>

<Dialog title={template.name} subtitle={KIND[template.kind]} width={680} {onclose}>
  <div class="details">
    <div class="top">
      {#if preview}<div class="well" aria-hidden="true"><TemplatePreview profile={preview} unit={20} /></div>{/if}
      <div class="about">
        {#if template.about}<p>{template.about}</p>{/if}
        <Byline author={template.author} max={220}>
          {#if template.version}<Chip variant="outline" icon={null}>v{template.version}</Chip>{/if}
        </Byline>
        {#if needsLabels(template).length}
          <div class="chips">{#each needsLabels(template) as m}<Chip icon={null}>{m}</Chip>{/each}</div>
        {/if}
      </div>
    </div>
    {#if warning}<Banner kind="warning">{warning}</Banner>{/if}
    {#if commands.length}
      <section>
        <div class="head">
          <h3>Commands it runs</h3>
          <span class="count">{commands.length}</span>
          <span class="spacer"></span>
          <Button variant="ghost" size="sm" icon={Copy} onclick={copyAll}>Copy all</Button>
        </div>
        <p class="info">Read these before you add it. They run on this computer, as you, when you press the key. Nothing runs when you add the template.</p>
        <ul>
          {#each commands as c}
            <li><span class="where">{c.where}</span><code>{c.cmd}</code></li>
          {/each}
        </ul>
      </section>
    {:else}
      <p class="none"><CircleCheck size={15} /><span><b>It runs no commands.</b> Keys send shortcuts and control volume only.</span></p>
    {/if}
  </div>
  {#snippet footer()}
    <span class="source"><Button variant="ghost" size="sm" iconRight={ExternalLink} onclick={() => openPath(`${LIBRARY_URL}/templates/${template.id}.json`)}>View source on GitHub</Button></span>
    <Button onclick={onclose}>Cancel</Button>
    <Button variant="primary" onclick={onuse}>Use template</Button>
  {/snippet}
</Dialog>

<style>
  .details {
    display: grid;
    gap: 18px;
    min-width: 0;
  }
  .top {
    display: flex;
    gap: 16px;
    min-width: 0;
  }
  .well {
    display: grid;
    place-items: center;
    flex: none;
    width: 200px;
    height: 128px;
    overflow: hidden;
    background: var(--color-canvas);
    border-radius: var(--radius-well, 8px);
  }
  .about {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  p,
  h3,
  ul {
    margin: 0;
  }
  .about p {
    color: var(--color-text-1);
    line-height: 1.5;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  section {
    display: grid;
    gap: 8px;
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
  }
  h3 {
    font-size: 13px;
    font-weight: 600;
    color: var(--color-text-1);
  }
  .count {
    font-family: var(--type-mono-family);
    font-size: 12px;
    color: var(--color-text-3);
  }
  .spacer {
    flex: 1;
  }
  .info {
    padding: 8px 12px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--color-text-1);
    background: var(--color-accent-soft);
    border-radius: var(--radius-well, 8px);
  }
  ul {
    padding: 0;
    list-style: none;
    max-height: 236px;
    overflow-y: auto;
    background: var(--color-sunken);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-well, 8px);
  }
  li {
    display: grid;
    grid-template-columns: 112px 1fr;
    gap: 12px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--color-border);
  }
  li:last-child {
    border-bottom: 0;
  }
  .where {
    padding-top: 2px;
    font-size: 11.5px;
    color: var(--color-text-3);
  }
  code {
    min-width: 0;
    font-family: var(--type-mono-family);
    font-size: 12px;
    line-height: 1.55;
    white-space: pre-wrap;
    word-break: break-all;
    color: var(--color-text-1);
    user-select: text;
  }
  .none {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    font-size: 12.5px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-well, 8px);
  }
  .none :global(svg) {
    flex: none;
    color: var(--color-success);
  }
  .none b {
    font-weight: 600;
    color: var(--color-text-1);
  }
  .source {
    margin-right: auto;
  }
  @media (max-width: 620px) {
    .top {
      flex-direction: column;
    }
    .well {
      width: 100%;
    }
  }
</style>
