import { describe as group, expect, it } from 'vitest';
import { describe } from '../../lib/hub.svelte';
import { shortAction } from '../editor/controls';
import { buildMedia, kindOf, mediaParts } from './actions';

group('media actions', () => {
  it('reads both forms', () => {
    expect(mediaParts({ media: 'next' })).toEqual({ command: 'next' });
    expect(mediaParts({ media: { command: 'prev', player: 'spotify' } })).toEqual({ command: 'prev', player: 'spotify' });
    expect(mediaParts(undefined)).toEqual({ command: 'playpause' });
    expect(kindOf({ media: 'stop' })).toBe('media');
  });
  it('writes the short form without a player, as the service does', () => {
    expect(buildMedia('playpause')).toEqual({ media: 'playpause' });
    expect(buildMedia('playpause', '  ')).toEqual({ media: 'playpause' });
    expect(buildMedia('next', ' spotify ')).toEqual({ media: { command: 'next', player: 'spotify' } });
  });
  it('summarises', () => {
    expect(describe({ media: 'playpause' })).toBe('Play or pause');
    expect(describe({ media: { command: 'next', player: 'spotify' } })).toBe('Next track (spotify)');
    expect(shortAction({ media: 'playpause' })).toBe('Play/pause');
    expect(shortAction({ media: 'prev' })).toBe('Tracks');
    expect(shortAction({ media: { command: 'next', player: 'spotify' } })).toBe('Tracks');
  });
});
