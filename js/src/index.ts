// The MMD plugin's components, imported by entries as
// `@celesta-plugin/celesta-studio.mmd`. `<Mmd>` draws a MikuMikuDance model
// (.pmx or .pmd) as one layer: plugin content for plugin
// `celesta-studio.mmd`, which the plugin's process reads, poses, and turns
// into a 3D scene. Inside a `<Scene3D>` it is a member of that space, drawn
// with the space's other members; `<MmdCamera>` is a member with nothing to
// draw, which brings a VMD's camera and light to the space.

import * as React from 'react';

import { blinkPhase } from '@celesta.studio/character';
import type { BlinkTiming, LipSyncTrack, MouthShape } from '@celesta.studio/character';
import { PluginLayer, useCurrentFrame, useScene3D, useVideoConfig } from '@celesta.studio/react';
import type { AssetInput, Easing, JsonValue, KeyframeAnimation, PluginLayerProps } from '@celesta.studio/react';

/** What a composition sets a bone to by hand, in MMD's own space and units. */
export interface MmdBone {
  /** An offset from the bone's place at rest. */
  translation?: [number, number, number];
  /** A quaternion: x, y, z, w. */
  rotation?: [number, number, number, number];
}

/** A motion (`.vmd`), placed on the sequence's timeline. */
export interface MmdMotion {
  /** The `.vmd`, played at 30 frames a second. */
  src: AssetInput;
  /** The frame of the enclosing sequence the motion starts on. Default 0. */
  from?: number;
  /** Repeat it; otherwise its last keyframe holds. */
  loop?: boolean;
  /** Frames over which the bones and morphs it has keyframes for blend in from what they were. Default 0. */
  fadeIn?: number;
}

/** A value of a track at a frame of the enclosing sequence. */
export interface MmdKeyframe {
  /** The frame; a fractional one is the nearest frame. */
  frame: number;
  value: number;
  /** How the value eases in from the previous keyframe. Default linear. */
  easing?: Easing;
}

/**
 * Keyframed turns of a bone, in degrees, added after the motions: `yaw`
 * turns it to the model's right, `pitch` lifts it to look up, `roll` tilts
 * its top toward the model's right, as `<Vrm>`'s tracks do. `x`, `y`, and
 * `z` move it, in MikuMikuDance's units and axes (1 is 8 cm; +X is the
 * model's left, +Y up, +Z behind it).
 */
export interface MmdTrack {
  pitch?: MmdKeyframe[];
  yaw?: MmdKeyframe[];
  roll?: MmdKeyframe[];
  x?: MmdKeyframe[];
  y?: MmdKeyframe[];
  z?: MmdKeyframe[];
}

/** A camera placed in the model's space: metres, +Y up, the model facing +Z. */
export interface MmdCameraView {
  position: [number, number, number];
  /** The point it looks at; not `position`. */
  target: [number, number, number];
  /** The vertical field of view in degrees. Default 30. */
  fov?: number;
  /** Default 0.05. */
  near?: number;
  /** Default 500. */
  far?: number;
}

/** A light, as MikuMikuDance has one. */
export interface MmdLight {
  /** Where the light travels, in the model's space: metres, +Y up, the model facing +Z. */
  direction: [number, number, number];
  /** `#rgb` or `#rrggbb`. Default MikuMikuDance's own, `#9a9a9a`. */
  color?: string;
}

/** The five vowels of a mouth. */
export type MmdVowel = 'a' | 'i' | 'u' | 'e' | 'o';

type Common = Omit<PluginLayerProps, 'plugin' | 'assets' | 'time' | 'data' | 'offers'>;

export interface MmdProps extends Common {
  /** The model: a .pmx or .pmd file, with its textures beside it as it came. */
  src: AssetInput;
  /** A pose: a .vpd file. */
  pose?: AssetInput;
  /** One motion, played from the sequence's start. Do not combine with `motions`. */
  motion?: AssetInput;
  /**
   * Motions that play together. Each plays from its `from` on; where they
   * overlap, a later one replaces the bones and morphs it has keyframes for
   * and leaves the rest, so a body, a face, and a lip-sync motion combine.
   * A motion never ends: bones a later one has no keyframes for keep
   * following the earlier one.
   */
  motions?: MmdMotion[];
  /**
   * A camera's motion, and a light's if the file has one: a .vmd file. The
   * layer is seen through it; inside a `<Scene3D>` the model offers it to
   * the space.
   */
  cameraMotion?: AssetInput;
  /**
   * A framing of the model (`'full'`, the default; `'bust'` and `'face'`
   * are around its `頭` bone at rest), or a camera of its own. It wins
   * over a `cameraMotion`'s camera. Inside a `<Scene3D>` the model offers
   * it to the space.
   */
  camera?: 'full' | 'bust' | 'face' | MmdCameraView;
  /**
   * A light in place of MikuMikuDance's own, or of a `cameraMotion`'s.
   * Inside a `<Scene3D>` the model offers it to the space.
   */
  light?: MmdLight;
  /**
   * Keyframed turns and moves of bones, by their names in the model, on
   * top of the motions. The physics follows them: a nod swings the hair.
   * Give the same tracks on every frame, as keyframes over the sequence:
   * the physics starts over from the sequence's start whenever `tracks`
   * or `motions` change, so ones computed from the current frame make
   * every frame simulate from the start. `bones` is for values that
   * change by the frame.
   */
  tracks?: Record<string, MmdTrack>;
  /**
   * Bones set by hand for this frame, by their names in the model, over
   * the pose, the motions, and the tracks. The physics does not see them.
   */
  bones?: Record<string, MmdBone>;
  /** Morphs set by hand, by their names in the model, from 0 to 1. They win over the motions', the mouth, and blinks. */
  morphs?: Record<string, number>;
  /**
   * The mouth: a vowel shape ('a' sets the model's `あ` to 1), or the vowel
   * weights. The vowels it leaves out are 0, a motion's included; without
   * `mouth` and `lipSync`, a motion's vowels play.
   */
  mouth?: MouthShape | Partial<Record<MmdVowel, number>>;
  /** A lip-sync track from `loadLipSync()`, used when `mouth` is not given. */
  lipSync?: LipSyncTrack;
  /**
   * Frames over which a lip-sync track's shapes blend into each other: each
   * frame mixes the shapes of this many frames before it. Default 2; 0 snaps.
   */
  mouthSmoothing?: number;
  /** The model's morph for each vowel. Default `あ`, `い`, `う`, `え`, `お`. */
  vowelMorphs?: Partial<Record<MmdVowel, string>>;
  /**
   * Automatic blinks, seeded as `<CharacterView>` portraits do: `true`, or
   * their timing. Off by default, since a dance's motion usually blinks
   * itself; where a motion shuts the eyes further, the motion shows.
   */
  blink?: BlinkTiming | boolean;
  /** The model's morph that shuts both eyes. Default `まばたき`. */
  blinkMorph?: string;
  /**
   * A model drawn alone shadows itself, as MikuMikuDance's self-shadow
   * does. Inside a `<Scene3D>` the space's `shadows` decides instead.
   */
  selfShadow?: boolean;
  /** `false` leaves hair and skirts where their bones are, unsimulated. On by default. */
  physics?: boolean;
}

/** A motion as the plugin reads it: its asset's name, and seconds on the layer's clock. */
export interface MmdMotionData {
  /** `motion<i>`, `i` the index of the first motion with the same `src`. */
  clip: string;
  from: number;
  loop?: boolean;
  fadeIn?: number;
}

/** What the layer sends the plugin each frame. */
export interface MmdData {
  motions?: MmdMotionData[];
  tracks?: Record<string, Partial<Record<keyof MmdTrack, KeyframeAnimation<number>>>>;
  bones?: Record<string, MmdBone>;
  morphs?: Record<string, number>;
  /** By morph name: all five vowels. */
  mouth?: Record<string, number>;
  blink?: { morph: string; weight: number };
  camera?: MmdProps['camera'];
  /** `color` as the painted values, each from 0 to 1. */
  light?: { direction: [number, number, number]; color?: [number, number, number] };
  selfShadow?: true;
  physics?: false;
}

const VOWEL_MORPHS: Record<MmdVowel, string> = { a: 'あ', i: 'い', u: 'う', e: 'え', o: 'お' };

const VOWELS: readonly MmdVowel[] = ['a', 'i', 'u', 'e', 'o'];

const BLINK = { open: 0, half: 0.5, closed: 1 } as const;

/** The props `<Mmd>` turns into assets and data rather than passing to its layer. */
const OWN_PROPS = [
  'src',
  'pose',
  'motion',
  'motions',
  'cameraMotion',
  'camera',
  'light',
  'tracks',
  'bones',
  'morphs',
  'mouth',
  'lipSync',
  'mouthSmoothing',
  'vowelMorphs',
  'blink',
  'blinkMorph',
  'selfShadow',
  'physics',
] as const;

export function Mmd(props: MmdProps): React.ReactElement {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const member = useScene3D() !== null;
  return React.createElement(PluginLayer, mmdElementProps(props, frame, fps, member));
}

/**
 * The `<PluginLayer>` it renders: the common props, the model as asset
 * `model`, each motion's `.vmd` as asset `motion<i>`, and `mmdData`. As a
 * `member` of a `<Scene3D>` it offers the space a camera and a light only
 * when it was given them: by `camera`, by `light`, or both by
 * `cameraMotion`.
 */
export function mmdElementProps(props: MmdProps, frame: number, fps: number, member = false): PluginLayerProps {
  const rest: Record<string, unknown> = { ...props };
  for (const key of OWN_PROPS) delete rest[key];
  const motions = normalizeMotions(props);
  const clips: Record<string, AssetInput> = {};
  motions.forEach((motion, index) => {
    if (clipIndex(motions, index) === index) clips[`motion${index}`] = motion.src;
  });
  const data = frameData(props, frame, fps, motions);
  // A camera's motion brings a light with it, MikuMikuDance's own when
  // the file has none.
  const moved = props.cameraMotion !== undefined;
  const offers = [
    ...(moved || props.camera !== undefined ? (['camera'] as const) : []),
    ...(moved || props.light !== undefined ? (['lights'] as const) : []),
  ];
  return {
    ...(rest as Omit<PluginLayerProps, 'plugin'>),
    plugin: 'celesta-studio.mmd',
    assets: {
      model: props.src,
      ...(props.pose !== undefined ? { pose: props.pose } : {}),
      ...(props.cameraMotion !== undefined ? { camera: props.cameraMotion } : {}),
      ...clips,
    },
    ...(Object.keys(data).length > 0 ? { data: data as unknown as JsonValue } : {}),
    ...(member && offers.length ? { offers } : {}),
  };
}

/** What the layer sends on `frame` at `fps`: a pure function of them. */
export function mmdData(props: MmdProps, frame: number, fps: number): MmdData {
  return frameData(props, frame, fps, normalizeMotions(props));
}

function normalizeMotions({ motion, motions }: MmdProps): MmdMotion[] {
  if (motion === undefined) return motions ?? [];
  if (motions !== undefined) throw new Error('Mmd accepts either motion or motions, not both');
  return [{ src: motion }];
}

function clipIndex(motions: MmdMotion[], index: number): number {
  return motions.findIndex((motion) => motion.src === motions[index].src);
}

function frameData(props: MmdProps, frame: number, fps: number, motionList: MmdMotion[]): MmdData {
  const { mouthSmoothing } = props;
  if (mouthSmoothing !== undefined && !(Number.isFinite(mouthSmoothing) && mouthSmoothing >= 0)) {
    throw new Error('Mmd mouthSmoothing is a number of frames, 0 or more');
  }
  const motions = motionList.map((motion, index): MmdMotionData => {
    const from = motion.from ?? 0;
    if (!Number.isFinite(from)) throw new Error(`Mmd motion ${index} from is a finite number of frames`);
    const { fadeIn } = motion;
    if (fadeIn !== undefined && !(Number.isFinite(fadeIn) && fadeIn >= 0)) {
      throw new Error(`Mmd motion ${index} fadeIn is a number of frames, 0 or more`);
    }
    return {
      clip: `motion${clipIndex(motionList, index)}`,
      from: from / fps,
      ...(motion.loop ? { loop: true } : {}),
      ...(fadeIn !== undefined ? { fadeIn: fadeIn / fps } : {}),
    };
  });
  const mouth = mouthMorphs(props, frame, fps);
  const blink = props.blink ?? false;
  const tracks = trackData(props.tracks ?? {}, fps);
  return {
    ...(motions.length ? { motions } : {}),
    ...(Object.keys(tracks).length ? { tracks } : {}),
    ...(props.bones !== undefined ? { bones: props.bones } : {}),
    ...(props.morphs !== undefined ? { morphs: props.morphs } : {}),
    ...(mouth !== undefined ? { mouth } : {}),
    ...(blink !== false
      ? {
          blink: {
            morph: props.blinkMorph ?? 'まばたき',
            weight: BLINK[blinkPhase(frame, fps, blink === true ? {} : blink)],
          },
        }
      : {}),
    ...(props.camera !== undefined ? { camera: props.camera } : {}),
    ...(props.light !== undefined
      ? {
          light: {
            direction: props.light.direction,
            ...(props.light.color !== undefined ? { color: paintedColor(props.light.color) } : {}),
          },
        }
      : {}),
    ...(props.selfShadow ? { selfShadow: true } : {}),
    ...(props.physics === false ? { physics: false } : {}),
  };
}

/** `#rgb` or `#rrggbb` as its three values from 0 to 1, as painted. */
function paintedColor(color: string): [number, number, number] {
  const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color);
  if (!match) throw new Error('Mmd light color is #rgb or #rrggbb');
  const hex = match[1].length === 3 ? [...match[1]].map((digit) => digit + digit).join('') : match[1];
  const channel = (index: number) => parseInt(hex.slice(index * 2, index * 2 + 2), 16) / 255;
  return [channel(0), channel(1), channel(2)];
}

const TRACK_AXES = ['pitch', 'yaw', 'roll', 'x', 'y', 'z'] as const;

/**
 * The tracks as keyframe animations on the layer's clock, checked as the
 * plugin checks them: the six axes, and at least one keyframe each.
 */
function trackData(tracks: Record<string, MmdTrack>, fps: number): NonNullable<MmdData['tracks']> {
  const data: NonNullable<MmdData['tracks']> = {};
  for (const [bone, track] of Object.entries(tracks) as [string, MmdTrack | undefined][]) {
    if (track === undefined) continue;
    const axes: Partial<Record<keyof MmdTrack, KeyframeAnimation<number>>> = {};
    for (const [axis, keyframes] of Object.entries(track) as [string, MmdKeyframe[] | undefined][]) {
      if (!(TRACK_AXES as readonly string[]).includes(axis)) {
        throw new Error(`Mmd tracks: ${bone} has "${axis}"; a track is pitch, yaw, roll, x, y, or z`);
      }
      if (keyframes === undefined) continue;
      if (!keyframes.length) throw new Error(`Mmd tracks: ${bone} ${axis} has no keyframes`);
      if (!keyframes.every((keyframe) => Number.isFinite(keyframe.frame) && Number.isFinite(keyframe.value))) {
        throw new Error(`Mmd tracks: ${bone} ${axis} has a keyframe whose frame or value is not a finite number`);
      }
      axes[axis as keyof MmdTrack] = keyframeAnimation(keyframes, fps);
    }
    data[bone] = axes;
  }
  return data;
}

/**
 * `keyframes` on the layer's clock: frames of the sequence. A fractional
 * frame is the nearest frame at any rate.
 */
function keyframeAnimation(keyframes: MmdKeyframe[], fps: number): KeyframeAnimation<number> {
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
function mouthMorphs(props: MmdProps, frame: number, fps: number): Record<string, number> | undefined {
  if (props.mouth === undefined && !props.lipSync) return undefined;
  const weights = vowelWeights(props, frame, fps);
  const names = { ...VOWEL_MORPHS, ...props.vowelMorphs };
  return Object.fromEntries(VOWELS.map((vowel) => [names[vowel], weights[vowel] ?? 0]));
}

/** The vowel weights of `mouth`, else of the lip-sync track. */
function vowelWeights(props: MmdProps, frame: number, fps: number): Partial<Record<MmdVowel, number>> {
  const { mouth, lipSync } = props;
  if (typeof mouth === 'string') return mouth === 'closed' ? {} : { [mouth]: 1 };
  if (mouth !== undefined) return { ...mouth };
  if (!lipSync) return {};
  // The shapes of this frame and the `smoothing` before it, the nearest
  // weighted most, as `<Vrm>` mixes them.
  const smoothing = Math.max(0, Math.round(props.mouthSmoothing ?? 2));
  const seconds = frame / fps;
  const sums: Partial<Record<MmdVowel, number>> = {};
  let total = 0;
  for (let back = 0; back <= smoothing; back += 1) {
    const weight = smoothing + 1 - back;
    const shape = lipSync.mouthAtSeconds(Math.max(0, seconds - back / fps));
    if (shape !== 'closed') sums[shape] = (sums[shape] ?? 0) + weight;
    total += weight;
  }
  return Object.fromEntries(Object.entries(sums).map(([vowel, sum]) => [vowel, sum / total]));
}

export interface MmdCameraProps {
  /** A camera's motion, and a light's if the file has one: a .vmd file. */
  src: AssetInput;
}

/**
 * A VMD's camera and light for a `<Scene3D>`: a member that draws nothing
 * and offers the space its camera and its light (MikuMikuDance's own light
 * when the file has none).
 */
export function MmdCamera({ src }: MmdCameraProps): React.ReactElement {
  if (useScene3D() === null) {
    throw new Error('<MmdCamera> belongs inside a <Scene3D>; a model alone takes `cameraMotion` on <Mmd>');
  }
  return React.createElement(PluginLayer, {
    plugin: 'celesta-studio.mmd',
    assets: { camera: src },
    offers: ['camera', 'lights'],
  } as PluginLayerProps);
}
