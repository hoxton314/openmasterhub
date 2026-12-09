import { describe, expect, it } from 'vitest';
import { describeObs, obsInitial, obsOp, obsState, OBS_OPS, shortObs } from './obs';

describe('describeObs', () => {
  it('summarises each operation', () => {
    expect(describeObs({ scene: 'Live' })).toBe('OBS: scene “Live”');
    expect(describeObs({ scenes: 'prev' })).toBe('OBS: previous scene');
    expect(describeObs({ record: 'toggle' })).toBe('OBS: toggle recording');
    expect(describeObs({ record: 'pause' })).toBe('OBS: pause or resume recording');
    expect(describeObs({ stream: 'start' })).toBe('OBS: start stream');
    expect(describeObs({ replay: 'save' })).toBe('OBS: save replay');
    expect(describeObs({ replay: 'stop' })).toBe('OBS: stop replay buffer');
    expect(describeObs({ virtualcam: 'toggle' })).toBe('OBS: toggle virtual camera');
    expect(describeObs({ hotkey: 'OBSBasic.Screenshot' })).toBe('OBS: hotkey OBSBasic.Screenshot');
  });
  it('names inputs and states', () => {
    expect(describeObs({ mute: { input: 'Mic/Aux' } })).toBe('OBS: mute Mic/Aux: toggle');
    expect(describeObs({ mute: { input: 'Mic/Aux', state: 'off' } })).toBe('OBS: unmute Mic/Aux');
    expect(describeObs({ volume: { input: 'Mic/Aux', level: '+2' } })).toBe('OBS: Mic/Aux volume +2%');
    expect(describeObs({ volume: { input: 'Mic/Aux', level: '40' } })).toBe('OBS: Mic/Aux volume: set to 40%');
    expect(describeObs({ volume: { input: 'Mic/Aux', level: '{value}' } })).toBe('OBS: Mic/Aux volume: follow the fader');
    expect(describeObs({ source: { name: 'Webcam' } })).toBe('OBS: show/hide “Webcam”');
    expect(describeObs({ source: { name: 'Webcam', scene: 'Live', state: 'off' } })).toBe('OBS: hide “Webcam” in “Live”');
  });
});

describe('obs helpers', () => {
  it('round-trips every operation', () => {
    for (const { op } of OBS_OPS) expect(obsOp(obsInitial(op))).toBe(op);
  });
  it('fills names and the volume default', () => {
    expect(obsInitial('scene', { scene: 'BRB' })).toEqual({ scene: 'BRB' });
    expect(obsInitial('volume', { input: 'Mic/Aux' }, '{value}')).toEqual({ volume: { input: 'Mic/Aux', level: '{value}' } });
  });
  it('leaves the toggle state out', () => {
    expect(obsState('toggle')).toEqual({});
    expect(obsState('on')).toEqual({ state: 'on' });
  });
  it('gives short names', () => {
    expect(shortObs({ scenes: 'next' })).toBe('Scenes');
    expect(shortObs({ volume: { input: 'Desktop Audio', level: '{value}' } })).toBe('Desktop Audio');
  });
});
