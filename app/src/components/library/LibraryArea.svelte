<!-- The Library area (S22): filters on the left; integrations and templates in the middle; an
  integration's plan, the Claude Code page and the live surface as sub-views. Templates sync from
  the repository (`sync.svelte.ts`); a community template shows its details before it is added. -->
<script lang="ts">
  import { ExternalLink, Library as LibraryIcon, Upload } from 'lucide-svelte';
  import { onMount } from 'svelte';
  import { invoke } from '../../lib/backend';
  import { games } from '../../lib/games.svelte';
  import { currentProfile, edit, hub, profileMut, undo } from '../../lib/hub.svelte';
  import { integrationEntries, refreshIntegrations, type IntegrationEntry } from '../../lib/integrations.svelte';
  import { applyControls, commandsOf, instantiate, isCommunity, LIBRARY_URL, listTemplates, moduleWarning, needsLabels, previewOf, uniqueName, type Author, type Template } from '../../lib/templates';
  import { library, syncLibrary } from '../../lib/templates/sync.svelte';
  import type { ModuleKind, Profile } from '../../lib/types';
  import { ui } from '../../lib/ui.svelte';
  import { insertProfile } from '../profiles/profileOps';
  import { openPath } from '../settings/actions';
  import { createFromTemplate } from '../setups/ops';
  import Layout from '../shell/Layout.svelte';
  import Breadcrumb, { type Crumb } from '../ui/Breadcrumb.svelte';
  import Button from '../ui/Button.svelte';
  import TemplatePreview from '../profiles/TemplatePreview.svelte';
  import EmptyState from '../ui/EmptyState.svelte';
  import ClaudeCodePage from './ClaudeCodePage.svelte';
  import ControlTemplateRow from './ControlTemplateRow.svelte';
  import Filters, { anyFilter, emptyFilters, type Kind, type LibraryFilters } from './Filters.svelte';
  import IntegrationPlan from './IntegrationPlan.svelte';
  import IntegrationRow from './IntegrationRow.svelte';
  import LibraryCard from './LibraryCard.svelte';
  import LiveSurfacePage from './LiveSurfacePage.svelte';
  import SyncStatus from './SyncStatus.svelte';
  import TemplateDetails from './TemplateDetails.svelte';

  // `library.rev` changes when a sync brought other templates.
  const templates = $derived<Template[]>((library.rev, (['profile', 'setup', 'control'] as const).flatMap((k) => listTemplates(k))));

  interface Item {
    kind: Kind;
    key: string;
    name: string;
    about: string;
    category: string;
    needs: ModuleKind[];
    installed: boolean;
    author?: Author;
    integration?: IntegrationEntry;
    template?: Template;
  }

  const MODULE_LABEL: Record<string, string> = { keypad: 'Keypad', dial: 'Dial', fader: 'Faders', knob: 'Knobs', roller: 'Rollers', base: 'Base' };
  const KIND_LABEL: Record<Kind, string> = { integration: 'Integrations', profile: 'Profile templates', setup: 'Setup templates', control: 'Control templates' };
  const KINDS: Kind[] = ['integration', 'profile', 'setup', 'control'];

  let filters = $state<LibraryFilters>(emptyFilters());

  onMount(() => {
    refreshIntegrations();
    void syncLibrary();
  });

  const names = $derived(new Set([...(hub.config.profile ?? []).map((p) => p.name), ...(hub.config.setup ?? []).map((s) => s.name)]));
  const items = $derived<Item[]>([
    ...integrationEntries().map((e) => ({ kind: 'integration' as const, key: `i-${e.id}`, name: e.title, about: e.subtitle, category: e.category, needs: e.needs, installed: e.installed, author: e.author, integration: e })),
    ...templates.map((t) => ({ kind: t.kind, key: `t-${t.id}`, name: t.name, about: t.about ?? '', category: t.category ?? 'Other', needs: t.needs ?? [], installed: t.kind !== 'control' && names.has(t.name), author: t.author, template: t })),
  ]);

  function matches(it: Item, f: LibraryFilters, skip?: keyof LibraryFilters) {
    if (skip !== 'kinds' && f.kinds.length && !f.kinds.includes(it.kind)) return false;
    if (skip !== 'needs' && f.needs.length && !f.needs.some((n) => it.needs.includes(n))) return false;
    if (skip !== 'categories' && f.categories.length && !f.categories.includes(it.category)) return false;
    if (skip !== 'states' && f.states.length && !f.states.includes(it.installed ? 'installed' : 'available')) return false;
    if (skip !== 'sources' && f.sources.length && !f.sources.includes(isCommunity(it.author) ? 'community' : 'official')) return false;
    const q = f.query.trim().toLowerCase();
    if (q && ![it.name, it.about, it.category, KIND_LABEL[it.kind], it.author?.name ?? '', it.author?.github ?? '', it.author?.handle?.name ?? '', ...(it.template?.tags ?? [])].some((t) => t.toLowerCase().includes(q))) return false;
    return true;
  }
  const shown = $derived(items.filter((i) => matches(i, filters)));
  // Counts ignore the group's own selection, so you see what adding one more option gives.
  const count = (skip: keyof LibraryFilters, test: (i: Item) => boolean) => items.filter((i) => matches(i, filters, skip) && test(i)).length;

  const kindOptions = $derived(KINDS.map((k) => ({ value: k, label: KIND_LABEL[k], count: count('kinds', (i) => i.kind === k) })));
  const needOptions = $derived((['keypad', 'dial', 'fader', 'knob'] as ModuleKind[]).map((m) => ({ value: m, label: MODULE_LABEL[m], count: count('needs', (i) => i.needs.includes(m)) })));
  const categoryOptions = $derived([...new Set(items.map((i) => i.category))].sort().map((c) => ({ value: c, label: c, count: count('categories', (i) => i.category === c) })));
  const sourceOptions = $derived([
    { value: 'official', label: 'OpenMasterHUB', count: count('sources', (i) => !isCommunity(i.author)) },
    { value: 'community', label: 'Community', count: count('sources', (i) => isCommunity(i.author)) },
  ]);
  const stateOptions = $derived([
    { value: 'installed', label: 'Installed', count: count('states', (i) => i.installed) },
    { value: 'available', label: 'Available', count: count('states', (i) => !i.installed) },
  ]);

  const route = $derived(ui.route);
  const game = $derived(route?.view === 'integration' ? games.list.find((g) => g.game === route.id) : undefined);

  function open(e: IntegrationEntry) {
    if (e.type === 'claude') ui.open({ view: 'claude-code' });
    else if (e.type === 'live') ui.open({ view: 'live-surface' });
    else ui.open({ view: 'integration', id: e.id });
  }

  /** The template whose details are open. */
  let details = $state<Template | undefined>();
  /** A control template applies at once, unless someone else's commands should be read first. */
  const useControl = (t: Template) => (isCommunity(t.author) && commandsOf(t).length ? (details = t) : use(t));

  /** "Installed · in Work": the setup that holds the profile made from this template. */
  function installedLine(it: Item): string | undefined {
    if (!it.installed) return undefined;
    const setup = it.kind === 'profile' ? (hub.config.setup ?? []).find((s) => s.profiles?.includes(it.name) || s.fallback === it.name) : undefined;
    return setup ? `Installed · in ${setup.name}` : 'Installed';
  }
  const hasCommunityTemplates = $derived(templates.some((t) => isCommunity(t.author)));

  /** Profile templates open the new-profile flow on that template; setups and controls are added right away, with Undo. */
  function use(t: Template) {
    details = undefined;
    if (t.kind === 'profile') return ui.openNewProfile({ template: t.id });
    if (t.kind === 'setup') {
      const name = createFromTemplate(t);
      if (!name) return;
      ui.go('setups', { view: 'setup-detail', setup: name });
      return ui.toast({ text: `Added the setup ${name}`, kind: 'success', action: { label: 'Undo', run: () => undo() } });
    }
    const target = currentProfile()?.name;
    if (!target) return ui.toast({ text: 'There is no profile to apply this to yet. Create one first.', kind: 'warning' });
    edit((c) => {
      const p = profileMut(c);
      applyControls(p, instantiate(t, c).controls ?? {});
    }, { label: `apply ${t.name}` });
    ui.go('editor');
    ui.toast({ text: `Applied ${t.name} to ${target}`, kind: 'success', action: { label: 'Undo', run: () => undo() } });
  }

  /** Adds the profiles of a chosen `.toml` file to the config (outside every setup), with Undo. */
  async function importToml() {
    try {
      const found = await invoke<Profile[] | null>('import_toml');
      if (!found) return;
      if (!found.length) return ui.toast({ text: 'No profiles in that file.', kind: 'warning' });
      edit(
        (c) => {
          for (const p of found) {
            const made = JSON.parse(JSON.stringify(p)) as Profile;
            made.name = uniqueName((c.profile ?? []).map((x) => x.name), p.name);
            insertProfile(c, made, []);
          }
        },
        { label: `Import ${found.length === 1 ? found[0].name : `${found.length} profiles`}` },
      );
      ui.toast({ text: found.length === 1 ? `Imported the profile ${found[0].name}` : `Imported ${found.length} profiles`, kind: 'success', action: { label: 'Undo', run: () => undo() } });
    } catch (e) {
      ui.toast({ text: `Could not import: ${e}`, kind: 'danger' });
    }
  }

  const crumbs = $derived.by<Crumb[]>(() => {
    const root: Crumb = { label: 'Library', icon: LibraryIcon, onclick: () => ui.go('library', null) };
    if (!route) return [root];
    if (route.view === 'integration') return [root, { label: 'Integrations', onclick: () => ui.go('library', null) }, { label: game?.title ?? String(route.id) }];
    return [root, { label: 'Integrations', onclick: () => ui.go('library', null) }, { label: route.view === 'claude-code' ? 'Claude Code' : 'Live surface' }];
  });

  const sections = $derived(
    (['integration', 'profile', 'setup', 'control'] as Kind[])
      .map((k) => ({ kind: k, items: shown.filter((i) => i.kind === k) }))
      .filter((s) => s.items.length),
  );
</script>

<Layout>
  {#snippet sidebar()}
    <Filters {filters} kinds={kindOptions} needs={needOptions} categories={categoryOptions} sources={sourceOptions} states={stateOptions} onchange={(f) => (filters = f)} />
  {/snippet}
  {#snippet topbar()}
    <Breadcrumb items={crumbs} />
  {/snippet}
  {#snippet main()}
    {#if route?.view === 'integration'}
      {#if game}<IntegrationPlan {game} />{:else}<EmptyState title="Integration not found" body="This game mode is not offered by the installed masterhub-games." actionLabel="Back to the library" onaction={() => ui.go('library', null)} />{/if}
    {:else if route?.view === 'claude-code'}
      <ClaudeCodePage />
    {:else if route?.view === 'live-surface'}
      <LiveSurfacePage />
    {:else}
      <div class="page">
        <header>
          <div class="intro">
            <h1>Library</h1>
            <p>Templates and integrations from the project and its community. Every entry is reviewed before it ships.</p>
            <button type="button" class="link" onclick={() => openPath(`${LIBRARY_URL}/README.md`)}>Submit yours by pull request <ExternalLink size={12} /></button>
          </div>
          <SyncStatus />
        </header>
        {#each sections as s (s.kind)}
          <section aria-label={KIND_LABEL[s.kind]}>
            <div class="head">
              <h2>{KIND_LABEL[s.kind]}</h2>
              <span class="count">{s.items.length}</span>
              {#if s.kind === 'integration'}<span class="note">Come with app updates · approved one by one</span>{/if}
              <span class="spacer"></span>
              {#if s.kind === 'profile'}<Button variant="ghost" size="sm" icon={Upload} onclick={importToml}>Import .toml</Button>{/if}
            </div>
            {#if s.kind === 'integration'}
              <div class="cards">
                {#each s.items as it (it.key)}<IntegrationRow entry={it.integration!} onopen={() => open(it.integration!)} />{/each}
              </div>
            {:else if s.kind === 'control'}
              <div class="list">
                {#each s.items as it (it.key)}
                  <ControlTemplateRow title={it.name} module={it.needs[0]} label={it.needs.map((n) => MODULE_LABEL[n] ?? n).join(', ') || it.about} author={it.author} onuse={() => useControl(it.template!)} />
                {/each}
              </div>
            {:else}
              <div class="grid">
                {#each s.items as it (it.key)}
                  <LibraryCard
                    title={it.name}
                    description={it.about}
                    modules={needsLabels(it.template!)}
                    installed={installedLine(it)}
                    commands={commandsOf(it.template!).length}
                    warning={moduleWarning(it.template!, hub.modules)}
                    author={it.author}
                    onopen={() => (details = it.template)}
                  >
                    {#snippet preview()}<TemplatePreview profile={previewOf(it.template!)} unit={18} />{/snippet}
                  </LibraryCard>
                {/each}
              </div>
            {/if}
          </section>
        {/each}
        {#if !sections.length}
          <EmptyState title="Nothing matches" body="No integration or template fits these filters." actionLabel={anyFilter(filters) ? 'Clear filters' : undefined} onaction={() => (filters = emptyFilters())} />
        {:else if !hasCommunityTemplates && !anyFilter(filters)}
          <aside class="dayone">
            <div>
              <b>Community templates show up here</b>
              <p>Anyone can submit one by pull request. The maintainer reviews it, and it ships with your next sync, credited to its author.</p>
            </div>
            <Button size="sm" iconRight={ExternalLink} onclick={() => openPath(`${LIBRARY_URL}/README.md`)}>How to submit</Button>
          </aside>
        {/if}
      </div>
    {/if}
    {#if details}<TemplateDetails template={details} onuse={() => use(details!)} onclose={() => (details = undefined)} />{/if}
  {/snippet}
</Layout>

<style>
  .page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 24px;
    padding: 24px;
    container-type: inline-size;
  }
  h1,
  h2,
  p {
    margin: 0;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px 24px;
  }
  .intro {
    flex: 1 1 360px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  h1 {
    font-size: 22px;
    font-weight: 600;
    line-height: 1.25;
    color: var(--color-text-1);
  }
  .intro p {
    max-width: 560px;
    color: var(--color-text-2);
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0;
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    color: var(--color-accent);
    background: none;
    border: 0;
    border-radius: var(--radius-sm, 4px);
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .link:focus-visible {
    outline: var(--focus-width) solid var(--focus-color);
    outline-offset: var(--focus-offset);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-height: 28px;
  }
  .head :global(button) {
    align-self: center;
  }
  h2 {
    font-size: 15px;
    font-weight: 600;
    color: var(--color-text-1);
  }
  .count {
    font-family: var(--type-mono-family);
    font-size: 12px;
    color: var(--color-text-3);
  }
  .note {
    margin-left: 4px;
    font-size: 12px;
    color: var(--color-text-3);
  }
  .spacer {
    flex: 1;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 12px;
  }
  /* Cards share their six rows through subgrid; the 12 px between card rows is on the card. */
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    column-gap: 12px;
    row-gap: 8px;
    margin-bottom: -4px;
  }
  .list {
    overflow: hidden;
    background: var(--color-surface);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
  }
  .dayone {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px 24px;
    padding: 14px 16px;
    border: 1px dashed var(--color-border-2);
    border-radius: var(--radius-card);
  }
  .dayone b {
    font-weight: 600;
    color: var(--color-text-1);
  }
  .dayone p {
    max-width: 560px;
    font-size: 12px;
    color: var(--color-text-2);
  }
  @container (max-width: 560px) {
    .note {
      display: none;
    }
  }
</style>
