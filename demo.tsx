// The MMD plugin's demo: a model at rest, in full view.
//
// It needs a model at ./assets/model.pmx, with its textures beside it
// (`assets/` is not committed). Build the plugin with a Celesta checkout's
// build script, then export a frame:
//
//   node /path/to/celesta/scripts/plugins/build.mts . --out dist
//   celesta export --react demo.tsx still.png --frame 0 --plugin-dir dist
import { Composition, Rect } from '@celesta.studio/react';
import { Mmd } from '@celesta-plugin/celesta-studio.mmd';

export default function Root() {
  return (
    <Composition width={1920} height={1080} fps={30} durationInFrames={90}>
      <Rect width={1920} height={1080} fill="#3a4a5e" />
      <Mmd src="./assets/model.pmx" />
    </Composition>
  );
}
