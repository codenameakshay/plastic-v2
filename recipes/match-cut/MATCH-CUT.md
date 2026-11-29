# Match-Cut SFX Edit

Supply at least four action clips in `media`. Pass the local soundtrack
media id in `soundtrack`. Pass a JSON map from the sound names in
`structure.json` to local media ids in `effects`.

1. Read `inputs.json` and `structure.json`. Inspect the source clips.
2. Assign each slot a clip, a contact time, a framing point, and a sound.
3. Keep consecutive shots from different clips. Match motion direction and
   action across each cut.
4. For action slots, put contact 0.10 seconds after the cut. In the last
   slot, put contact at 17.6 seconds. Respect the source trim bounds.
5. Use spoken audio only in the cold open and the breather. Subtitle those
   lines. Keep the soundtrack, accent effects, and sub hits on separate
   tracks. Apply the film look last.
6. Check the head, the soundtrack drop, the breather, and the finish.
   Confirm that the frame goes black from 17.7 to 18.4 seconds.

The supplied shader and caption component are local starting points.
Use Plastic's project media and code interfaces when you place them.
The recipe does not ship the soundtrack, effects, or a prior user's clips.
