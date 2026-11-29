export default (
  <timeline aspect="16:9">
    <track id="layout" kind="layout" name="Layout">
      <adjustment id="split" name="Split" start={2} end={4} adjustmentKind="layout" layoutPresetId="split-horizontal" layoutSlots={[{slotIndex: 0, trackId: 'display'}, {slotIndex: 1, trackId: 'cam'}]} />
      <adjustment id="pip" name="Picture in picture" start={4} end={6} adjustmentKind="layout" layoutPresetId="pip-bottom-right" layoutSlots={[{slotIndex: 0, trackId: 'display'}, {slotIndex: 1, trackId: 'cam'}]} />
      <adjustment id="zoom" name="Zoom" start={4.2} end={6} adjustmentKind="zoom" zoomScale={1.4} zoomCenterX={0.5} zoomCenterY={0.5} zoomEaseDuration={0.8} />
    </track>
    <track id="cam" kind="video" name="Camera">
      <clip id="camera-shot" src="camera" start={0} end={6} />
    </track>
    <track id="display" kind="video" name="Screen">
      <clip id="screen-shot" src="screen" start={2} end={6} in={2} />
    </track>
  </timeline>
);
