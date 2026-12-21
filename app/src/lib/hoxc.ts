// hox-commander actions and widgets (capability `hoxc`): the verbs, which fields each takes (as
// `HoxcAction::validate` in masterhub-core), summaries and name suggestions.

import type { HoxcAction, HoxcAgent, HoxcBucket, HoxcName, HoxcVerb, HoxcView, Widget } from './types';

export const HOXC_VERBS: { verb: HoxcVerb; label: string }[] = [
  { verb: 'open', label: 'Open session' },
  { verb: 'read', label: 'Mark read' },
  { verb: 'allow', label: 'Allow prompt' },
  { verb: 'deny', label: 'Deny prompt' },
  { verb: 'send', label: 'Send message' },
  { verb: 'interrupt', label: 'Interrupt' },
  { verb: 'stop', label: 'Stop' },
  { verb: 'resume', label: 'Resume' },
  { verb: 'archive', label: 'Archive' },
  { verb: 'new', label: 'New session' },
  { verb: 'next', label: 'Next page' },
  { verb: 'prev', label: 'Previous page' },
  { verb: 'wake', label: 'Wake machine' },
  { verb: 'switch', label: 'Switch account (limit)' },
  { verb: 'wait', label: 'Wait for limit reset' },
  { verb: 'review', label: 'Show dismissed prompts' },
];

export const HOXC_AGENTS: HoxcAgent[] = ['claude', 'codex', 'opencode'];
export const HOXC_MAX_TEXT = 4000;

export const HOXC_VIEWS: { value: HoxcView; label: string; desc: string }[] = [
  { value: 'active', label: 'Active', desc: 'Live sessions: working, waiting for you, limited or waking' },
  { value: 'attention', label: 'Attention', desc: 'Sessions waiting for a permission, a question or a limit' },
  { value: 'unread', label: 'Unread', desc: 'Live sessions with messages you have not read' },
  { value: 'pinned', label: 'Pinned', desc: 'Sessions pinned in hox-commander' },
  { value: 'recent', label: 'Recent', desc: 'Every session not archived, most recent first' },
];

export const HOXC_BUCKETS: { value: HoxcBucket; label: string }[] = [
  { value: 'five_hour', label: '5 hours' },
  { value: 'seven_day', label: '7 days' },
];

type Need = 'required' | 'optional' | false;
export interface HoxcFields {
  session: boolean;
  text: Need;
  project: Need;
  machine: Need;
  /** `agent` and `model`. */
  agent: boolean;
}

/** Which fields a verb takes. */
export function hoxcFields(verb: HoxcVerb): HoxcFields {
  const session = !['new', 'next', 'prev', 'wake', 'review'].includes(verb);
  const isNew = verb === 'new';
  return {
    session,
    text: verb === 'send' ? 'required' : isNew ? 'optional' : false,
    project: isNew ? 'required' : false,
    machine: verb === 'wake' ? 'required' : isNew ? 'optional' : false,
    agent: isNew,
  };
}

/** A fresh action for `verb`, keeping the fields of `from` it takes. */
export function hoxcInitial(verb: HoxcVerb, from?: HoxcAction): HoxcAction {
  const f = hoxcFields(verb);
  const a: HoxcAction = { do: verb };
  if (f.session && from?.session) a.session = from.session;
  if (f.text && from?.text) a.text = from.text;
  if (f.project && from?.project) a.project = from.project;
  if (f.machine && from?.machine) a.machine = from.machine;
  if (f.agent && from?.agent) a.agent = from.agent;
  if (f.agent && from?.model) a.model = from.model;
  return a;
}

/** Trim the text fields and drop the empty ones (the text keeps its inner spacing). */
export function hoxcClean(a: HoxcAction): HoxcAction {
  const out: HoxcAction = { do: a.do };
  for (const k of ['session', 'project', 'machine', 'model'] as const) {
    const v = a[k]?.trim();
    if (v) out[k] = v;
  }
  if (a.text?.trim()) out.text = a.text;
  if (a.agent) out.agent = a.agent;
  return out;
}

/** Why the service would refuse the action, or `undefined` when it is fine. */
export function hoxcProblem(a: HoxcAction): string | undefined {
  const f = hoxcFields(a.do);
  const set = (v?: string) => !!v?.trim();
  if (a.session !== undefined && !f.session) return 'This action takes no session';
  if (a.session !== undefined && !set(a.session)) return 'The session is empty';
  if (a.text !== undefined && !f.text) return 'This action takes no text';
  if (a.text && [...a.text].length > HOXC_MAX_TEXT) return `The text is longer than ${HOXC_MAX_TEXT} characters`;
  if ((a.project !== undefined || a.agent !== undefined || a.model !== undefined) && a.do !== 'new') return 'Project, agent and model are for New session';
  if (a.machine !== undefined && !f.machine) return 'A machine is for New session and Wake machine';
  if (f.text === 'required' && !set(a.text)) return 'Type the message to send';
  if (f.project === 'required' && !set(a.project)) return 'Name a project';
  if (f.machine === 'required' && !set(a.machine)) return 'Name a machine';
  if (a.agent !== undefined && !HOXC_AGENTS.includes(a.agent)) return `The agent must be one of ${HOXC_AGENTS.join(', ')}`;
  return undefined;
}

export const hoxcLabel = (verb: HoxcVerb): string => HOXC_VERBS.find((v) => v.verb === verb)?.label ?? verb;

function quote(text: string, max = 40): string {
  const t = text.trim().replace(/\s+/g, ' ');
  return `“${t.length > max ? `${t.slice(0, max - 1)}…` : t}”`;
}

/** "hox-commander: allow prompt (first that needs you)", for summaries. */
export function describeHoxc(a: HoxcAction): string {
  const which = a.session === 'attention' ? ' (first that needs you)' : a.session ? ` (session ${a.session})` : '';
  const text = ((): string => {
    switch (a.do) {
      case 'send': return `send ${quote(a.text ?? '')}${which}`;
      case 'new': return `new session in ${a.project ?? '?'}${a.machine ? ` on ${a.machine}` : ''}${a.agent && a.agent !== 'claude' ? ` with ${a.agent}` : ''}`;
      case 'wake': return `wake ${a.machine ?? '?'}`;
      case 'next': return 'next page of sessions';
      case 'prev': return 'previous page of sessions';
      default: return `${hoxcLabel(a.do).toLowerCase()}${which}`;
    }
  })();
  return `hox-commander: ${text}`;
}

/** A word or two under a knob or roller. */
export function shortHoxc(a: HoxcAction): string {
  if (a.do === 'next' || a.do === 'prev') return 'Sessions';
  if (a.do === 'wake') return a.machine ?? 'Wake';
  if (a.do === 'new') return a.project ?? 'New';
  return hoxcLabel(a.do).split(' ')[0];
}

/** Names matching `query` (by name or id), those starting with it first. */
export function searchNames(names: HoxcName[], query: string, limit = 12): string[] {
  const q = query.trim().toLowerCase();
  const hit = names.filter((n) => !q || n.name.toLowerCase().includes(q) || n.id.toLowerCase() === q);
  const starts = (n: HoxcName) => (q && n.name.toLowerCase().startsWith(q) ? 0 : 1);
  return [...new Set(hit.sort((a, b) => starts(a) - starts(b)).map((n) => n.name))].slice(0, limit);
}

type SessionWidget = Extract<Widget, { kind: 'hoxc_session' }>;
type UsageWidget = Extract<Widget, { kind: 'hoxc_usage' }>;

/** Apply `patch` to a `hoxc_session` widget, leaving out defaults and blank filters. */
export function updateHoxcSession(w: SessionWidget, patch: Partial<Omit<SessionWidget, 'kind'>>): SessionWidget {
  const next = { ...w, ...patch };
  for (const k of ['machine', 'project'] as const) {
    const v = next[k]?.trim();
    if (v) next[k] = v;
    else delete next[k];
  }
  if (!next.agent) delete next.agent;
  if (!next.view || next.view === 'active') delete next.view;
  next.slot = Math.min(255, Math.max(0, Math.trunc(next.slot ?? 0)));
  if (!next.slot) delete next.slot;
  if (!next.refresh) delete next.refresh;
  return next;
}

/** Apply `patch` to a `hoxc_usage` widget, leaving out defaults. */
export function updateHoxcUsage(w: UsageWidget, patch: Partial<Omit<UsageWidget, 'kind'>>): UsageWidget {
  const next = { ...w, ...patch };
  const account = next.account?.trim();
  if (account) next.account = account;
  else delete next.account;
  if (!next.bucket || next.bucket === 'five_hour') delete next.bucket;
  if (!next.refresh) delete next.refresh;
  return next;
}
