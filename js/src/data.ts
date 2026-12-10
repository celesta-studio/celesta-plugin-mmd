// What `<Mmd>`'s props become in the data the plugin reads each frame: the
// parts that are plain functions of the props, the frame, and the frame
// rate. Nothing here uses Celesta's packages, so the tests need no
// checkout; the types are the shapes of Celesta's own.

/** A value of a track at a frame of the enclosing sequence. */
export interface Keyframe {
  frame: number;
  value: number;
  /** The name of an easing, as a keyframe's `easing` is. */
  easing?: string;
}

/** A bone's tracks: turns in degrees, and moves. */
export interface Track {
  pitch?: Keyframe[];
  yaw?: Keyframe[];
  roll?: Keyframe[];
  x?: Keyframe[];
  y?: Keyframe[];
  z?: Keyframe[];
}

/** Celesta's keyframe animation of a number, on the layer's clock. */
export interface Keyframes {
  type: 'keyframes';
  keyframes: { time: { value: number; timescale: number }; value: number; easing?: string }[];
}

/** A motion placed on the sequence's timeline, in frames. */
export interface Motion {
  /** What it plays: motions with the same `src` (`===`) share one asset. */
  src: unknown;
  from?: number;
  loop?: boolean;
  fadeIn?: number;
}

/** A motion as the plugin reads it: its asset's name, and seconds on the layer's clock. */
export interface MotionData {
  /** `motion<i>`, `i` the index of the first motion with the same `src`. */
  clip: string;
  from: number;
  loop?: boolean;
  fadeIn?: number;
}

/** The five vowels of a mouth. */
export type Vowel = 'a' | 'i' | 'u' | 'e' | 'o';

/** A mouth's shape, as a lip-sync track gives it. */
export type Shape = 'closed' | Vowel;

/** What the mouth is given by. */
export interface Mouth {
  mouth?: Shape | Partial<Record<Vowel, number>>;
  lipSync?: { mouthAtSeconds(seconds: number): Shape };
  mouthSmoothing?: number;
  vowelMorphs?: Partial<Record<Vowel, string>>;
}

const VOWEL_MORPHS: Record<Vowel, string> = { a: 'あ', i: 'い', u: 'う', e: 'え', o: 'お' };

const VOWELS: readonly Vowel[] = ['a', 'i', 'u', 'e', 'o'];

const TRACK_AXES = ['pitch', 'yaw', 'roll', 'x', 'y', 'z'] as const;

/** The index of the first motion with the same `src` as motion `index`. */
export function clipIndex(motions: Motion[], index: number): number {
  return motions.findIndex((motion) => motion.src === motions[index].src);
}

/** The motions in seconds, each naming its clip's asset. */
export function motionData(motions: Motion[], fps: number): MotionData[] {
  return motions.map((motion, index) => {
    const from = motion.from ?? 0;
    if (!Number.isFinite(from)) throw new Error(`Mmd motion ${index} from is a finite number of frames`);
    const { fadeIn } = motion;
    if (fadeIn !== undefined && !(Number.isFinite(fadeIn) && fadeIn >= 0)) {
      throw new Error(`Mmd motion ${index} fadeIn is a number of frames, 0 or more`);
    }
    return {
      clip: `motion${clipIndex(motions, index)}`,
      from: from / fps,
      ...(motion.loop ? { loop: true } : {}),
      ...(fadeIn !== undefined ? { fadeIn: fadeIn / fps } : {}),
    };
  });
}

/**
 * The tracks as keyframe animations on the layer's clock, checked as the
 * plugin checks them: the six axes, and at least one keyframe each.
 */
export function trackData(tracks: Record<string, Track>, fps: number): Record<string, Partial<Record<keyof Track, Keyframes>>> {
  const data: Record<string, Partial<Record<keyof Track, Keyframes>>> = {};
  for (const [bone, track] of Object.entries(tracks) as [string, Track | undefined][]) {
    if (track === undefined) continue;
    const axes: Partial<Record<keyof Track, Keyframes>> = {};
    for (const [axis, keyframes] of Object.entries(track) as [string, Keyframe[] | undefined][]) {
      if (!(TRACK_AXES as readonly string[]).includes(axis)) {
        throw new Error(`Mmd tracks: ${bone} has "${axis}"; a track is pitch, yaw, roll, x, y, or z`);
      }
      if (keyframes === undefined) continue;
      if (!keyframes.length) throw new Error(`Mmd tracks: ${bone} ${axis} has no keyframes`);
      if (!keyframes.every((keyframe) => Number.isFinite(keyframe.frame) && Number.isFinite(keyframe.value))) {
        throw new Error(`Mmd tracks: ${bone} ${axis} has a keyframe whose frame or value is not a finite number`);
      }
      axes[axis as keyof Track] = keyframeAnimation(keyframes, fps);
    }
    data[bone] = axes;
  }
  return data;
}

/**
 * `keyframes` on the layer's clock: frames of the sequence. A fractional
 * frame is the nearest frame at any rate.
 */
export function keyframeAnimation(keyframes: Keyframe[], fps: number): Keyframes {
  // Whole frame rates time keyframes exactly; others to the microsecond.
  const timescale = Number.isInteger(fps) ? fps : 1_000_000;
  const scale = Number.isInteger(fps) ? 1 : 1_000_000 / fps;
  return {
    type: 'keyframes',
    keyframes: [...keyframes]
      .sort((a, b) => a.frame - b.frame)
      .map((keyframe) => ({
        time: { value: Math.round(Math.round(keyframe.frame) * scale), timescale },
        value: keyframe.value,
        ...(keyframe.easing ? { easing: keyframe.easing } : {}),
      })),
  };
}

/**
 * With `mouth` or a lip-sync track, all five vowels' morphs: 0, then the
 * chosen weights, so a closed or silent mouth shuts a motion's too.
 * Without either, nothing.
 */
export function mouthMorphs(props: Mouth, frame: number, fps: number): Record<string, number> | undefined {
  const { mouthSmoothing } = props;
  if (mouthSmoothing !== undefined && !(Number.isFinite(mouthSmoothing) && mouthSmoothing >= 0)) {
    throw new Error('Mmd mouthSmoothing is a number of frames, 0 or more');
  }
  if (props.mouth === undefined && !props.lipSync) return undefined;
  const weights = vowelWeights(props, frame, fps);
  const names = { ...VOWEL_MORPHS, ...props.vowelMorphs };
  return Object.fromEntries(VOWELS.map((vowel) => [names[vowel], weights[vowel] ?? 0]));
}

/** The vowel weights of `mouth`, else of the lip-sync track. */
function vowelWeights(props: Mouth, frame: number, fps: number): Partial<Record<Vowel, number>> {
  const { mouth, lipSync } = props;
  if (typeof mouth === 'string') return mouth === 'closed' ? {} : { [mouth]: 1 };
  if (mouth !== undefined) return { ...mouth };
  if (!lipSync) return {};
  // The shapes of this frame and the `smoothing` before it, the nearest
  // weighted most, as `<Vrm>` mixes them.
  const smoothing = Math.max(0, Math.round(props.mouthSmoothing ?? 2));
  const seconds = frame / fps;
  const sums: Partial<Record<Vowel, number>> = {};
  let total = 0;
  for (let back = 0; back <= smoothing; back += 1) {
    const weight = smoothing + 1 - back;
    const shape = lipSync.mouthAtSeconds(Math.max(0, seconds - back / fps));
    if (shape !== 'closed') sums[shape] = (sums[shape] ?? 0) + weight;
    total += weight;
  }
  return Object.fromEntries(Object.entries(sums).map(([vowel, sum]) => [vowel, sum / total]));
}

/** The longest side of a layer's canvas Celesta draws, in pixels. */
const MAX_CANVAS_SIDE = 16384;

/**
 * `[width, height]` a model drawn alone is drawn at: as given, else
 * 1920x1080. A size Celesta does not draw throws here rather than failing
 * every frame.
 */
export function canvasSize(width: number | undefined, height: number | undefined): [number, number] {
  const size: [number, number] = [width ?? 1920, height ?? 1080];
  if (!size.every((side) => Number.isFinite(side) && side >= 1 && side <= MAX_CANVAS_SIDE)) {
    throw new Error(`Mmd width and height are from 1 to ${MAX_CANVAS_SIDE} pixels (got [${size.join(', ')}])`);
  }
  return size;
}

/** `#rgb` or `#rrggbb` as its three values from 0 to 1, as painted. */
export function paintedColor(color: string): [number, number, number] {
  const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color);
  if (!match) throw new Error('Mmd light color is #rgb or #rrggbb');
  const hex = match[1].length === 3 ? [...match[1]].map((digit) => digit + digit).join('') : match[1];
  const channel = (index: number) => parseInt(hex.slice(index * 2, index * 2 + 2), 16) / 255;
  return [channel(0), channel(1), channel(2)];
}
