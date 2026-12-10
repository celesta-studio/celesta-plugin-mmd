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

import { canvasSize, clipIndex, motionData, mouthMorphs, paintedColor, trackData } from './data.ts';
import type { MotionData } from './data.ts';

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
  /**
   * The layer's width in pixels, from 1 to 16384. Default 1920. Inside a
   * `<Scene3D>` the space sets the canvas, and this throws.
   */
  width?: number;
  /** The layer's height in pixels, from 1 to 16384. Default 1080. */
  height?: number;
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
export type MmdMotionData = MotionData;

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
  /** The layer's size in pixels. Left out inside a `<Scene3D>`, whose canvas the model is drawn on. */
  canvas?: [number, number];
  physics?: false;
}

const BLINK = { open: 0, half: 0.5, closed: 1 } as const;

/** The props `<Mmd>` turns into assets and data rather than passing to its layer. */
const OWN_PROPS = [
  'src',
  'width',
  'height',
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
  if (member && (props.width !== undefined || props.height !== undefined)) {
    throw new Error('Mmd width and height do not apply inside <Scene3D>: the space sets the canvas');
  }
  const data: MmdData = {
    ...frameData(props, frame, fps, motions),
    // A member is drawn on its space's canvas, which the plugin is told.
    ...(member ? {} : { canvas: canvasSize(props.width, props.height) }),
  };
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

function frameData(props: MmdProps, frame: number, fps: number, motionList: MmdMotion[]): MmdData {
  const motions = motionData(motionList, fps);
  const mouth = mouthMorphs(props, frame, fps);
  const blink = props.blink ?? false;
  // The same shape as Celesta's keyframe animations, with its easings' names.
  const tracks = trackData(props.tracks ?? {}, fps) as NonNullable<MmdData['tracks']>;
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
