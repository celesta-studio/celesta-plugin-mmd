// The MMD plugin's components, imported by entries as
// `@celesta-plugin/celesta-studio.mmd`. `<Mmd>` draws a MikuMikuDance model
// (.pmx or .pmd) as one layer: plugin content for plugin
// `celesta-studio.mmd`, which the plugin's process reads, poses, and turns
// into a 3D scene. Inside a `<Scene3D>` it is a member of that space, drawn
// with the space's other members; `<MmdCamera>` is a member with nothing to
// draw, which brings a VMD's camera and light to the space.

import * as React from 'react';

import { PluginLayer, useScene3D } from '@celesta.studio/react';
import type { AssetInput, PluginLayerProps } from '@celesta.studio/react';

/** What a composition sets a bone to by hand, in MMD's own space and units. */
export interface MmdBone {
  /** An offset from the bone's place at rest. */
  translation?: [number, number, number];
  /** A quaternion: x, y, z, w. */
  rotation?: [number, number, number, number];
}

type Common = Omit<PluginLayerProps, 'plugin' | 'assets' | 'time' | 'data' | 'offers'>;

export interface MmdProps extends Common {
  /** The model: a .pmx or .pmd file, with its textures beside it as it came. */
  src: AssetInput;
  /** A pose: a .vpd file. */
  pose?: AssetInput;
  /** A motion: a .vmd file, played from the sequence's start at 30 frames a second. */
  motion?: AssetInput;
  /**
   * A camera's motion, and a light's if the file has one: a .vmd file. The
   * layer is seen through it; inside a `<Scene3D>` the model offers it to
   * the space.
   */
  camera?: AssetInput;
  /** Bones set by hand, by their names in the model, over the pose and the motion. */
  bones?: Record<string, MmdBone>;
  /** Morphs set by hand, by their names in the model, from 0 to 1, over the motion's. */
  morphs?: Record<string, number>;
  /** `false` leaves hair and skirts where their bones are, unsimulated. On by default. */
  physics?: boolean;
}

export function Mmd({ src, pose, motion, camera, bones, morphs, physics, ...common }: MmdProps): React.ReactElement {
  const member = useScene3D() !== null;
  const data = {
    ...(bones !== undefined ? { bones: bones as never } : {}),
    ...(morphs !== undefined ? { morphs } : {}),
    ...(physics === false ? { physics: false } : {}),
  };
  return React.createElement(PluginLayer, {
    ...common,
    plugin: 'celesta-studio.mmd',
    assets: {
      model: src,
      ...(pose !== undefined ? { pose } : {}),
      ...(motion !== undefined ? { motion } : {}),
      ...(camera !== undefined ? { camera } : {}),
    },
    // Plain numbers, booleans, and arrays: JSON as it stands.
    ...(Object.keys(data).length > 0 ? { data: data as never } : {}),
    ...(member && camera !== undefined ? { offers: ['camera', 'lights'] } : {}),
  } as PluginLayerProps);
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
    throw new Error('<MmdCamera> belongs inside a <Scene3D>; a model alone takes `camera` on <Mmd>');
  }
  return React.createElement(PluginLayer, {
    plugin: 'celesta-studio.mmd',
    assets: { camera: src },
    offers: ['camera', 'lights'],
  } as PluginLayerProps);
}
