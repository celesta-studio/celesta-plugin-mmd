// The MMD plugin's component, imported by entries as
// `@celesta-plugin/celesta-studio.mmd`. `<Mmd>` draws a MikuMikuDance model
// (.pmx) as one layer: plugin content for plugin `celesta-studio.mmd`, which
// the plugin's process reads, poses, and turns into a 3D scene.

import * as React from 'react';

import { PluginLayer } from '@celesta.studio/react';
import type { AssetInput, CommonProps } from '@celesta.studio/react';

/** What a composition sets a bone to by hand, in MMD's own space and units. */
export interface MmdBone {
  /** An offset from the bone's place at rest. */
  translation?: [number, number, number];
  /** A quaternion: x, y, z, w. */
  rotation?: [number, number, number, number];
}

export interface MmdProps extends CommonProps {
  /** The model: a .pmx or .pmd file, with its textures beside it as it came. */
  src: AssetInput;
  /** A pose: a .vpd file. */
  pose?: AssetInput;
  /** A motion: a .vmd file, played from the sequence's start at 30 frames a second. */
  motion?: AssetInput;
  /** Bones set by hand, by their names in the model, over the pose and the motion. */
  bones?: Record<string, MmdBone>;
  /** Morphs set by hand, by their names in the model, from 0 to 1, over the motion's. */
  morphs?: Record<string, number>;
  /** `false` leaves hair and skirts where their bones are, unsimulated. On by default. */
  physics?: boolean;
}

export function Mmd({ src, pose, motion, bones, morphs, physics, ...common }: MmdProps): React.ReactElement {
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
    },
    // Plain numbers, booleans, and arrays: JSON as it stands.
    ...(Object.keys(data).length > 0 ? { data: data as never } : {}),
  });
}
