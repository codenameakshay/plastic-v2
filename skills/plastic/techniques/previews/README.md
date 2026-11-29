# Caption gallery source

From the repository root, build the release CLI. Run this command to render the gallery:

```sh
python3 -B skills/plastic/techniques/previews/render-caption-presets.py
```

Add `--check` to render again and compare the JPEG bytes. Use the same Plastic
build, system fonts, and FFmpeg version for an exact comparison.

The script creates a neutral plate and a fixed four-word transcript. It
generates each caption through `plastic audio captions` and each frame through
`plastic look`. FFmpeg tiles those frames. The swatches show every distinct
preset from the v2 set on the protected speech plate. The labels name the
base treatments; add `-v2` to use them. `behind-subject-v2` and `landmark-v2`
appear separately. This neutral plate has no matte, so Behind Subject shows
only its foreground phrase. The stills also do not show animation timing.
