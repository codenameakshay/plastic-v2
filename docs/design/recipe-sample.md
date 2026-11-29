# Recipe sample footage

`crates/plastic-preview/assets/recipes/still-life.mp4` is an original
procedural scene made for Plastic. It uses no photos, media, textures, fonts
or other assets from the user, the reference editor or a third party. The generator and
its output are distributed under Plastic's repository license. Blender and
FFmpeg are authoring tools only; the app ships the small encoded clip.

The grades use the same supplied source and their individual settings from
`recipes/preview-grades.json`. This makes changes to the warm clay,
cool background, stone highlights and dark tray directly comparable.

Regenerate with Blender 5.1 and FFmpeg:

```sh
scratch=$(mktemp -d .local/recipe-sample.XXXXXXXX)
blender -b -t 4 -P docs/design/render-recipe-sample.py -- "$PWD/$scratch/still.png"
ffmpeg -nostdin -n -i "$scratch/still.png" \
  -vf "zoompan=z='1.01+on*0.00092':x='(iw-iw/zoom)*0.59':y='(ih-ih/zoom)*0.44':d=120:s=640x360:fps=24,format=yuv420p" \
  -an -c:v libx264 -preset medium -crf 20 -threads 2 -movflags +faststart "$scratch/still-life.mp4"
```

The bundled encode is 640×360, 24 fps, 120 frames and silent.
