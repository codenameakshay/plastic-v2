// Minimal Plastic timeline example for recipes/lock-screen/.
// Adjust aspect, width, height, duration, dropAt, endCardAt, and media IDs to match your project.
// Apply with: plastic source apply <project> work/timeline.tsx

export default (
  <timeline aspect="9:16">
    <track id="lens-fx" kind="video" name="Lens Edge">
      <shader
        id="lens"
        name="Glass edge refraction"
        start={0}
        end={12}
        shaderComposition={{
          template: "./lens-fx.glsl",
          params: {
            pinch: 0.015,
            aberration: 0.002,
            edgeGlow: 0.0,
            grain: 0.012,
          },
          controls: {
            pinch: { label: "Lens pinch", min: -0.5, max: 0.3, step: 0.005, format: "number" },
            aberration: { label: "RGB fringe", min: 0.0, max: 0.02, step: 0.0005, format: "number" },
            edgeGlow: { label: "Edge light bend", min: 0.0, max: 0.4, step: 0.01, format: "number" },
            grain: { label: "Fine grain", min: 0.0, max: 0.08, step: 0.002, format: "number" },
          },
          paramKeyframes: {
            pinch: [
              { time: 0.0, value: 0.012 },
              { time: 2.0, value: 0.012 },
              { time: 2.066666667, value: -0.28, easing: "expo-out" },
              { time: 2.3, value: 0.026 },
              { time: 9.95, value: 0.036 },
              { time: 10.05, value: 0.008 },
              { time: 12.0, value: 0.008 },
            ],
            aberration: [
              { time: 0.0, value: 0.0018 },
              { time: 2.066666667, value: 0.006, easing: "expo-out" },
              { time: 2.3, value: 0.0022 },
              { time: 12.0, value: 0.002 },
            ],
          },
          amount: 1.0,
          region: "all",
        }}
      />
    </track>
    <track id="main" kind="video" name="Lock Screen">
      <code
        id="lock-reel"
        name="Lock screen reel"
        start={0}
        end={12}
        codeComposition={{
          source: "/* Paste edited work/lock-screen.tsx source string here */",
          width: 1080,
          height: 1920,
          assets: {
            // Map every asset key referenced in CONFIG to a project media ID
            p01: "p01",
            p02: "p02",
            av1: "av1",
            icon: "brand-icon",
          },
        }}
      />
    </track>
    <track id="music" kind="audio" name="Music Bed">
      {/* Split audio with a 0.35-0.40 s silence gap right before endCardAt (10.0 s here) */}
      <audio id="bed-main" src="music-bed" start={0} end={9.62} in={0} out={9.62} volume={85} audioFadeOut={{ duration: 0.06 }} />
      <audio id="bed-end" src="end-chord" start={10.0} end={12.0} in={0} out={2.0} volume={88} audioFadeOut={{ duration: 0.6 }} />
    </track>
    <track id="sfx" kind="audio" name="Chimes and Haptics">
      <audio id="sfx-clip" src="sfx-track" start={0} end={12} volume={92} />
    </track>
  </timeline>
);
