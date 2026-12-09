// The MMD plugin's component, imported by entries as
// `@celesta-plugin/celesta-studio.mmd`. `<Mmd>` draws a MikuMikuDance model
// (.pmx) as one layer: plugin content for plugin `celesta-studio.mmd`, which
// the plugin's process reads and turns into a 3D scene.
//
// So far the model stands at rest, seen whole from the front.

import * as React from 'react';

import { PluginLayer } from '@celesta.studio/react';
import type { AssetInput, CommonProps } from '@celesta.studio/react';

export interface MmdProps extends CommonProps {
  /** The model: a .pmx file, with its textures beside it as it came. */
  src: AssetInput;
}

export function Mmd({ src, ...common }: MmdProps): React.ReactElement {
  return React.createElement(PluginLayer, {
    ...common,
    plugin: 'celesta-studio.mmd',
    assets: { model: src },
  });
}
