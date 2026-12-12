# Art-style prototypes

Branch `art-styles`. One full-screen pass (`crates/rl_game/src/art_style.rs` and
`art_style.wgsl`) re-draws the finished frame. Nothing in the scene, the
materials or the sim changes; without `--style` the game is untouched.

```
ridgeline-game --style watercolour            # polished | diorama | watercolour | engraving | pixel | ligne | photo | industrial
ridgeline-game --screenshot s.png --no-hud --style engraving --auto --advance 700 --cam-dist 300 --cam-pitch 0.55 --focus 5
```

The default stays the low-poly look; styles are optional. In game, pick one in the
book of orders (Esc) under **Art style** (low poly, polished, diorama, watercolour, engraving, pixel,
ligne, photo). `--no-hud` hides the parchment panels for side-by-side shots. Screenshots are in
the project files under `ridgeline-bevy/art-styles/`, made on llvmpipe (software
Vulkan) at 1600x900.

## How the painterly look works (option 3)

The pass runs after tonemapping and reads two textures: the colour image and
the depth prepass the camera already has for the water. From depth it can tell
where a silhouette is, how far away a pixel is, whether it is sky, and where it
is in the world. Then, per pixel:

1. **Hand tremor.** Read the image a few pixels off, by a slow noise, so every
   edge wavers as if drawn by hand.
2. **Abstraction.** A Kuwahara filter (four quadrants around the pixel, keep
   the mean of the flattest) turns shaded slopes into flat washes but keeps
   edges sharp. Small things (figures, guns, found from depth) skip it and are
   painted brighter and more saturated, so they stay readable.
3. **Glazes.** The value is cut into three or four layers with thresholds that
   meander by noise, as watercolour is built up in transparent glazes.
4. **Edge darkening.** Where one glaze meets another, pigment pools: the edge
   gets a little more density.
5. **Pigment density.** Turbulence (slow noise anchored to the land, so it
   does not swim when the camera moves) and granulation (fine noise, stronger
   in dark paint) vary the amount of pigment, using
   `c' = c * (1 - (1 - c) * d)` (Bousseau et al. 2006): white stays white.
6. **Paper.** Everything is multiplied by a parchment texture (fibres, tooth
   and a soft emboss) in the HUD's colour. Highlights are bare paper; the
   painting fades out to paper at the screen edge.
7. **Pen.** A thin sepia line on depth silhouettes, except on single figures,
   where lines would swallow them.

The engraving is the same frame work with different marks: pale, slightly
off-register hand colouring, then three families of hatching whose lines
swell with darkness (as a burin cut does), ink contours, and an engraved sky
of fine horizontal rules. Side colours (blue and red coats, blocks, flags)
keep full colour, like the hand-tinted coats in period prints.

Two tricks matter for this game in particular:

- **Shadows.** The cast shadows of 600 packed men merge into one dark blot at
  battle scale. Ground pixels much darker than their surroundings are lifted
  to a cool glaze of the local ground colour.
- **Small objects.** A pixel is "small" when most of 8 directions a few
  pixels out land on something farther away. That keeps ink lines and washes
  off the figures and keeps formation outlines.

## The photo style

`--style photo` keeps the same low-poly models and makes the frame look
photographed:
- grass desaturated and yellowed
- dry and lush patches, plus fine grass detail anchored to the land (it fades
  with distance the way a texture's mip chain would)
- contact shadows and blue-grey aerial haze
- lens effects: chromatic aberration at the corners, vignette and film grain
- highlight roll-off, with side colours (blocks, coats) kept as they are

This reads as a photo of a model rather than a real field. Real
photorealism would need different assets: scanned or detailed models, PBR
ground textures, grass and foliage, and volumetric smoke. That's the cost the
earlier advice against PBR was about.

## The industrial style

`--style industrial` (Esc menu: Industrial) is a gritty, earthy top-down look
in the spirit of factory-building games, and it suits a steep camera best:
- grass turns dusty olive and brown, with worn dirt patches
- pebbles, scrub and grit anchored to the land, each pebble with a tiny hard shadow
- darks crushed so cast shadows read as solid shapes
- a crisp dark outline on every object, and a slight sharpen, like pre-rendered sprites
- a brown dust haze in the distance
- side colours punched up, so the armies read on the dirt

## Readability at battle scale

See `readability_crops.jpg` (1:1 pixels at 300 m and 110 m).

- Today, at 300 m, the sides do not read by colour in the figure band: both
  wear pale coats here and only the flags differ. Blocks (800 m) read well.
  This holds in every style; a style can't fix it without knowing the side.
- Polished keeps today's legibility and adds contact shadows and outlines.
- Diorama's strong tilt-shift blurs the nearest ranks: pretty, worse to play.
- Watercolour reads formations as shapes; single figures become texture at
  300 m. With the shadow and small-object fixes the ranks stay distinct.
- Engraving gives the clearest formation shapes (dark masses on light paper),
  but the figures inside them are lost, and screen-space hatching will
  shimmer when the camera moves.
- Pixel art is the least readable here: at 300 m a figure is one pixel, so
  formations turn to noise. It suits a fixed-zoom game, not one from 12 m to
  30 km.

## Cost

- Pass cost by texture reads per pixel: pixel ~10, polished ~40, engraving
  ~110, watercolour ~150. Estimated 1 to 2 ms at 1080p on a mid-range GPU;
  not measured, since this machine only has llvmpipe.
- On llvmpipe the watercolour frame was faster than today's (1036 vs 1168 ms
  mean over 15 frames), because it replaces depth of field, bloom and MSAA.
- Engineering: the pass is about 600 lines. Shipping it needs: a quality
  pass on smoke (the low-poly smoke puffs show as hexagons under paint), a
  side-colour mask (an extra target written by the figure material, so paint
  can tint each side), world-anchored hatching on the ground to stop
  shimmer, and the time-of-day and weather looks re-checked under paint.

## Known limits of the prototype

- Smoke is drawn as-is; painterly smoke wants soft sprites.
- Screen-space hatching and paper grain "shower-door" when panning; the
  land-anchored noise does not.
- `ligne` is the weakest: without per-material flat colours it looks like
  today with outlines.
- Styles tuned for 1600x900; marks scale with width.
