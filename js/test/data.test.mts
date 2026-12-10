import { describe, expect, it } from 'vitest';

import { canvasSize, keyframeAnimation, motionData, mouthMorphs, paintedColor, trackData } from '../src/data.ts';
import type { Shape } from '../src/data.ts';

describe('motionData', () => {
  it('places motions in seconds and names each by the first with its src', () => {
    const dance = { path: 'dance.vmd' };
    const motions = [{ src: dance }, { src: 'wave.vmd', from: 45, loop: true, fadeIn: 15 }, { src: dance, from: 90 }];
    expect(motionData(motions, 30)).toEqual([
      { clip: 'motion0', from: 0 },
      { clip: 'motion1', from: 1.5, loop: true, fadeIn: 0.5 },
      { clip: 'motion0', from: 3 },
    ]);
  });

  it('gives the same seconds as a frame over the frame rate, so a motion starts on its frame', () => {
    for (const [from, fps] of [
      [7, 30],
      [1001, 29.97],
      [13, 60],
    ]) {
      expect(motionData([{ src: 'a', from }], fps)[0].from).toBe(from / fps);
    }
  });

  it('refuses a from or a fadeIn that is not a number of frames', () => {
    expect(() => motionData([{ src: 'a', from: Number.NaN }], 30)).toThrow('motion 0 from');
    expect(() => motionData([{ src: 'a' }, { src: 'b', fadeIn: -1 }], 30)).toThrow('motion 1 fadeIn');
    expect(() => motionData([{ src: 'a', fadeIn: Number.POSITIVE_INFINITY }], 30)).toThrow('fadeIn');
  });
});

describe('trackData', () => {
  it('times keyframes on the frame at a whole frame rate, in frame order', () => {
    const track = { yaw: [{ frame: 30, value: 90, easing: 'ease-in-out' }, { frame: 0, value: 0 }] };
    expect(trackData({ 頭: track }, 30)).toEqual({
      頭: {
        yaw: {
          type: 'keyframes',
          keyframes: [
            { time: { value: 0, timescale: 30 }, value: 0 },
            { time: { value: 30, timescale: 30 }, value: 90, easing: 'ease-in-out' },
          ],
        },
      },
    });
  });

  it('times keyframes to the microsecond at other frame rates, on the nearest frame', () => {
    const { keyframes } = keyframeAnimation([{ frame: 29.6, value: 1 }], 29.97);
    expect(keyframes[0].time).toEqual({ value: Math.round((30 * 1_000_000) / 29.97), timescale: 1_000_000 });
  });

  it('is the same data on every frame, so the physics does not start over', () => {
    const tracks = { 頭: { pitch: [{ frame: 0, value: 0 }, { frame: 20, value: -25 }] } };
    expect(JSON.stringify(trackData(tracks, 30))).toBe(JSON.stringify(trackData(tracks, 30)));
  });

  it('refuses an axis that is not one, no keyframes, and values that are not numbers', () => {
    expect(() => trackData({ 頭: { spin: [{ frame: 0, value: 1 }] } as never }, 30)).toThrow('頭 has "spin"');
    expect(() => trackData({ 頭: { yaw: [] } }, 30)).toThrow('頭 yaw has no keyframes');
    expect(() => trackData({ 頭: { yaw: [{ frame: 0, value: Number.NaN }] } }, 30)).toThrow('not a finite number');
  });
});

describe('mouthMorphs', () => {
  it('says nothing without a mouth or a lip-sync track', () => {
    expect(mouthMorphs({}, 0, 30)).toBeUndefined();
  });

  it('sets all five vowels, so the ones left out shut a motion’s', () => {
    expect(mouthMorphs({ mouth: 'a' }, 0, 30)).toEqual({ あ: 1, い: 0, う: 0, え: 0, お: 0 });
    expect(mouthMorphs({ mouth: 'closed' }, 0, 30)).toEqual({ あ: 0, い: 0, う: 0, え: 0, お: 0 });
    expect(mouthMorphs({ mouth: { a: 0.6, o: 0.3 } }, 0, 30)).toEqual({ あ: 0.6, い: 0, う: 0, え: 0, お: 0.3 });
  });

  it('names the model’s own morphs', () => {
    expect(mouthMorphs({ mouth: 'i', vowelMorphs: { i: 'mouth_i' } }, 0, 30)).toEqual({ あ: 0, mouth_i: 1, う: 0, え: 0, お: 0 });
  });

  it('mixes a lip-sync track’s shapes over the frames before, the nearest weighted most', () => {
    // 'a' up to the frame before this one, then 'o'.
    const lipSync = { mouthAtSeconds: (seconds: number): Shape => (seconds < 10 / 30 - 1e-9 ? 'a' : 'o') };
    expect(mouthMorphs({ lipSync, mouthSmoothing: 0 }, 10, 30)).toEqual({ あ: 0, い: 0, う: 0, え: 0, お: 1 });
    const mixed = mouthMorphs({ lipSync, mouthSmoothing: 2 }, 10, 30);
    expect(mixed?.お).toBeCloseTo(3 / 6);
    expect(mixed?.あ).toBeCloseTo(3 / 6);
    // A mouth given by hand wins over the track.
    expect(mouthMorphs({ lipSync, mouth: 'u' }, 10, 30)?.う).toBe(1);
  });

  it('refuses a smoothing that is not a number of frames', () => {
    expect(() => mouthMorphs({ mouth: 'a', mouthSmoothing: -1 }, 0, 30)).toThrow('mouthSmoothing');
  });
});

describe('canvasSize', () => {
  it('is 1920x1080 unless the composition says', () => {
    expect(canvasSize(undefined, undefined)).toEqual([1920, 1080]);
    expect(canvasSize(1080, 1920)).toEqual([1080, 1920]);
    expect(canvasSize(960, undefined)).toEqual([960, 1080]);
  });

  it('refuses a side Celesta does not draw', () => {
    expect(() => canvasSize(0, 540)).toThrow('from 1 to 16384');
    expect(() => canvasSize(960, 20000)).toThrow('from 1 to 16384');
    expect(() => canvasSize(Number.NaN, 540)).toThrow('from 1 to 16384');
  });
});

describe('paintedColor', () => {
  it('reads #rgb and #rrggbb as the values painted, not as linear light', () => {
    expect(paintedColor('#9a9a9a')).toEqual([154 / 255, 154 / 255, 154 / 255]);
    expect(paintedColor('#F00')).toEqual([1, 0, 0]);
    expect(() => paintedColor('red')).toThrow('#rgb or #rrggbb');
  });
});
