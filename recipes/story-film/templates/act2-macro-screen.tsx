// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 2 Macro Filmed Screen (reused for both Feature Bloat & Highlighter Brief):
// Tight macro camera pressed close to a curved monitor so 5-7 large lines fill the frame edge-to-edge
// and bleed off both sides, with barrel-curve line bending (curved slices + perspective tilt), fine RGB
// subpixel moire, curved interference ripples, shallow DOF vignette, and yellow highlighter sweeps (multiply blend).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    mode: 'bloat', // 'bloat' (3 tight invented legacy NLE panels) or 'brief' (macro brief + 3 yellow highlighter sweeps + blinking idle playhead)
    screenBg: '#d4d2d6',
    ink: '#18181b',
    highlighter: '#f2df4b',
    // Mode 'bloat' cut times and panel copy:
    bloatPanels: [
      { at: 0.00, kind: 'codec' },   // "It learned to cut in 4K."
      { at: 2.15, kind: 'tracks' },  // "To stack a hundred tracks."
      { at: 4.05, kind: 'menus' },   // "To pack every menu with another button."
    ],
    bloatCodecVersion: 'v9.4 ▾',
    bloatCodecRows: [
      { tag: 'SEQUENCE', main: 'Timeline Base · 60.00 fps Drop-Frame', focus: false },
      { tag: 'PIXEL FORMAT', main: '10-bit 4:2:2 YUV Rec.2020 HDR Pipeline', focus: false },
      { tag: 'PROXY QUEUE', main: '47 clips transcoding · 18.4 GB scratch', focus: false },
      { tag: 'MASTERING', main: 'Cut in 4K DCI · 3840 × 2160 · 60 fps', focus: true },
      { tag: 'BITRATE', main: '240 Mbps VBR 2-Pass · Hardware Fallback', focus: false },
      { tag: 'COLOR SPACE', main: 'ACEScct -> Rec.709 Matrix Output LUT', focus: false },
      { tag: 'AUDIO BUS', main: '48 kHz · 24-bit · 16 Submix Stems', focus: false },
      { tag: 'RENDER CACHE', main: '/Volumes/Scratch/RenderCache_09 (94%)', focus: false },
    ],
    bloatTrackLabels: ['V100', 'V99', 'V98', 'V97', 'V96', 'A01', 'A02', 'A03'],
    bloatTrackFlags: 'M S',
    bloatHeroClip: '100 TRACKS · FINAL_LOCKED_v14.mov',
    bloatClipPrefix: 'CAM',
    bloatMenuRows: [
      { name: 'Chromatic Balance · Lift / Gamma / Gain', badge: 'RGB', on: false },
      { name: 'Optical Flow Warp · Bezier Velocity', badge: 'KEY', on: true },
      { name: 'Pack Every Menu · +142 Controls', badge: 'NEW', on: true, hero: true },
      { name: 'Corner Pin 4-Point · Lens Distortion K1', badge: 'FX', on: false },
      { name: 'Parametric EQ 8-Band · Sidechain Duck', badge: 'AUD', on: true },
      { name: 'Submix Send Aux 4 · True Peak Limiter', badge: 'MIX', on: false },
      { name: 'Secondary Qualifier · Skin Tone Lock', badge: 'LUT', on: true },
      { name: 'Halation Pass · 35mm Film Grain Matrix', badge: 'FX', on: false },
    ],
    bloatMenuMoreLabel: 'More ▾',
    // Mode 'brief' lines (5-7 huge lines fill the frame and bleed off both sides; highlighted phrase sits centered):
    briefHeader: 'Launch Cut — Raw Project Brief',
    briefMeta: '~/Movies/launch-film-raw/   ·   Due 6:00 PM',
    briefLines: [
      { text: 'Raw footage from three cameras sits untouched in the media bin —', hl: null },
      { text: '42 minutes of unedited clips, retakes, and B-roll ready to cut.', hl: [0.45, 1.30] },
      { text: 'Every pause, false start, and dead-air gap still has to go:', hl: null },
      { text: 'trim every cut, sync word-timed captions, tighten the pacing.', hl: [1.45, 2.20] },
      { text: 'Reference grade stills and mix notes sit right beside the timeline:', hl: null },
      { text: 'match every note, colour look, and -14 LUFS loudness target.', hl: [2.32, 3.07] },
    ],
    emptyBoxHeader: 'UNTITLED_SEQUENCE · 00:00:00:00 · WAITING FOR INPUT',
    emptyBoxTools: ['Blade (B)', 'Ripple (R)', 'Keyframes', 'Grade', 'Mix'],
    emptyBoxButton: 'Export',
    panToPlayheadAt: 3.30,
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  // Use full vertical scale so 5-7 huge rows fill 100% of the height at BOTH 1920x1080 and 1080x1920!
  const vs = isTall ? height / 1180 : s;

  // Organic handheld macro micro-sway
  const handX = Math.sin(time * 1.15) * 16 * s;
  const handY = Math.cos(time * 0.85) * 10 * s;
  const zoom = 1.04 + 0.05 * clamp(time / 6.5);

  // Active panel in 'bloat' mode
  let panelKind = 'codec';
  let panelAge = time;
  if (C.mode === 'bloat') {
    for (let i = 0; i < C.bloatPanels.length; i++) {
      if (time >= C.bloatPanels[i].at) {
        panelKind = C.bloatPanels[i].kind;
        panelAge = time - C.bloatPanels[i].at;
      }
    }
  }

  // Smooth downward pan in 'brief' mode so each highlighted phrase stays near vertical center, then lands on idle playhead box
  const readTrack = C.mode === 'brief' ? easeInOut(time / 3.10) * 185 * s : 0;
  const panU = C.mode === 'brief' ? easeInOut((time - C.panToPlayheadAt) / 1.30) : 0;
  const scrollY = C.mode === 'brief' ? -(readTrack + panU * 620 * s) : -panelAge * 44 * s;

  const rotY = C.mode === 'brief' ? -5.5 + panU * 2.5 : (panelKind === 'tracks' ? 5.5 : panelKind === 'menus' ? -6.5 : -4.5);
  const rotX = C.mode === 'brief' ? 3.0 - panU * 1.5 : 3.5;
  const cursorBlink = Math.floor(time * 2.2) % 2 === 0;

  // Render the tight, full-bleed screen UI (bleeds off both sides; 5-7 huge rows fill the 1080p frame!)
  const renderScreenBody = () => {
    if (C.mode === 'bloat' && panelKind === 'codec') {
      const rows = C.bloatCodecRows;
      return (
        <div style={{
          ...A,
          left: -width * 0.06,
          top: -height * (isTall ? 0.04 : 0.14) + scrollY,
          width: width * (isTall ? 1.85 : 1.32),
          display: 'flex',
          flexDirection: 'column',
          gap: `${18 * vs}px`,
        }}>
          {rows.map((r, idx) => (
            <div key={idx} style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: `${26 * vs}px ${44 * vs}px`,
              background: r.focus ? 'rgba(255,255,255,0.88)' : 'rgba(255,255,255,0.48)',
              borderBottom: `${2 * vs}px solid #9ca3af`,
              borderLeft: r.focus ? `${10 * vs}px solid #2563eb` : `${10 * vs}px solid transparent`,
              boxShadow: r.focus ? `0 ${8 * vs}px ${26 * vs}px rgba(0,0,0,0.08)` : 'none',
            }}>
              <div style={{ display: 'flex', alignItems: 'baseline', gap: `${32 * vs}px`, whiteSpace: 'nowrap' }}>
                <span style={{
                  fontSize: Math.round(24 * vs),
                  fontWeight: 700,
                  color: r.focus ? '#2563eb' : '#52525b',
                  fontFamily: 'JetBrains Mono, Inter, sans-serif',
                  width: 230 * vs,
                  display: 'inline-block',
                }}>{r.tag}</span>
                <span style={{
                  fontSize: Math.round(56 * vs),
                  fontWeight: r.focus ? 800 : 600,
                  letterSpacing: '-0.025em',
                  color: r.focus ? '#09090b' : '#27272a',
                }}>{r.main}</span>
              </div>
              <span style={{
                fontSize: Math.round(26 * vs),
                fontFamily: 'JetBrains Mono, Inter, sans-serif',
                color: '#52525b',
                whiteSpace: 'nowrap',
              }}>{C.bloatCodecVersion}</span>
            </div>
          ))}
        </div>
      );
    }

    if (C.mode === 'bloat' && panelKind === 'tracks') {
      const colors = ['#2563eb', '#059669', '#d97706', '#7c3aed', '#db2777', '#0891b2', '#4f46e5'];
      const trackLabels = C.bloatTrackLabels;
      return (
        <div style={{
          ...A,
          left: -width * 0.05,
          top: -height * 0.04 + scrollY,
          width: width * (isTall ? 1.95 : 1.38),
          display: 'flex',
          flexDirection: 'column',
          gap: `${14 * vs}px`,
        }}>
          {trackLabels.map((lbl, r) => {
            const isHero = r === 2;
            return (
              <div key={r} style={{ display: 'flex', alignItems: 'center', gap: `${14 * vs}px`, height: 146 * vs }}>
                <div style={{
                  width: 220 * vs,
                  height: '100%',
                  background: isHero ? '#e4e4e7' : '#c4c2c7',
                  border: `${2 * vs}px solid #8a8890`,
                  borderRadius: 8 * vs,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  padding: `0 ${22 * vs}px`,
                  fontSize: Math.round(36 * vs),
                  fontWeight: 800,
                  fontFamily: 'JetBrains Mono, Inter, sans-serif',
                  color: isHero ? '#09090b' : '#3f3f46',
                }}>
                  <span>{lbl}</span>
                  <span style={{ fontSize: 22 * vs, opacity: 0.65 }}>{C.bloatTrackFlags}</span>
                </div>
                <div style={{
                  flex: 1,
                  height: '100%',
                  background: '#c9c7cc',
                  borderRadius: 8 * vs,
                  display: 'flex',
                  gap: `${10 * vs}px`,
                  padding: `${8 * vs}px`,
                  overflow: 'hidden',
                }}>
                  {[0, 1, 2, 3].map((c) => {
                    const wPct = isHero && c === 1 ? 42 : 20 + ((r * 11 + c * 17) % 18);
                    const clipTitle = isHero && c === 1
                      ? C.bloatHeroClip
                      : `${C.bloatClipPrefix}_${r + 1}_TAKE_${c + 3}.mov`;
                    return (
                      <div key={c} style={{
                        width: `${wPct}%`,
                        height: '100%',
                        borderRadius: 10 * vs,
                        background: colors[(r + c) % colors.length],
                        opacity: isHero && c === 1 ? 0.98 : 0.84,
                        color: '#ffffff',
                        fontSize: Math.round((isHero && c === 1 ? 42 : 30) * vs),
                        fontWeight: isHero && c === 1 ? 800 : 600,
                        display: 'flex',
                        alignItems: 'center',
                        padding: `0 ${26 * vs}px`,
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        boxShadow: isHero && c === 1 ? `inset 0 0 0 ${4 * vs}px rgba(255,255,255,0.65)` : 'none',
                      }}>
                        {clipTitle}
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      );
    }

    if (C.mode === 'bloat' && panelKind === 'menus') {
      const menuRows = C.bloatMenuRows;
      return (
        <div style={{
          ...A,
          left: -width * 0.06,
          top: -height * 0.04 + scrollY,
          width: width * (isTall ? 1.85 : 1.34),
          display: 'flex',
          flexDirection: 'column',
          gap: `${14 * vs}px`,
        }}>
          {menuRows.map((m, idx) => (
            <div key={idx} style={{
              display: 'flex',
              alignItems: 'center',
              gap: `${34 * vs}px`,
              padding: `${26 * vs}px ${48 * vs}px`,
              background: m.hero ? 'rgba(255,255,255,0.92)' : 'rgba(255,255,255,0.52)',
              borderBottom: `${2 * vs}px solid rgba(0,0,0,0.14)`,
              borderLeft: m.hero ? `${10 * vs}px solid #2563eb` : `${10 * vs}px solid transparent`,
            }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: `${24 * vs}px`, whiteSpace: 'nowrap', width: 1220 * vs }}>
                <span style={{
                  padding: `${8 * vs}px ${16 * vs}px`,
                  borderRadius: 8 * vs,
                  background: m.hero ? '#2563eb' : '#a1a1aa',
                  color: '#ffffff',
                  fontSize: Math.round(24 * vs),
                  fontWeight: 700,
                  fontFamily: 'JetBrains Mono, Inter, sans-serif',
                }}>{m.badge}</span>
                <span style={{
                  fontSize: Math.round(50 * vs),
                  fontWeight: m.hero ? 800 : 600,
                  letterSpacing: '-0.025em',
                  color: m.hero ? '#09090b' : '#27272a',
                }}>{m.name}</span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: `${18 * vs}px`, flexShrink: 0 }}>
                <div style={{
                  width: 96 * vs,
                  height: 44 * vs,
                  borderRadius: 22 * vs,
                  background: m.on ? '#2563eb' : '#9ca3af',
                  position: 'relative',
                }}>
                  <div style={{
                    ...A,
                    top: 6 * vs,
                    left: m.on ? 58 * vs : 6 * vs,
                    width: 32 * vs,
                    height: 32 * vs,
                    borderRadius: '50%',
                    background: '#ffffff',
                  }} />
                </div>
                <span style={{
                  padding: `${8 * vs}px ${18 * vs}px`,
                  borderRadius: 8 * vs,
                  border: `${2 * vs}px solid #a1a1aa`,
                  fontSize: Math.round(24 * vs),
                  fontWeight: 600,
                  color: '#3f3f46',
                  whiteSpace: 'nowrap',
                }}>{C.bloatMenuMoreLabel}</span>
              </div>
            </div>
          ))}
        </div>
      );
    }

    // Mode 'brief': Huge 5-7 line editorial brief bleeding off the sides, yellow highlighter sweeps centered, then giant idle playhead box
    return (
      <div style={{
        ...A,
        left: width * 0.05,
        top: height * (isTall ? 0.14 : 0.08) + scrollY,
        width: width * (isTall ? 2.10 : 1.38),
      }}>
        <div style={{
          fontSize: Math.round(28 * vs),
          fontWeight: 600,
          color: '#52525b',
          marginBottom: 24 * vs,
          letterSpacing: '-0.01em',
          whiteSpace: 'nowrap',
        }}>
          {C.briefHeader}   ·   {C.briefMeta}
        </div>

        {/* 6 huge lines filling the frame height and bleeding right off the sides */}
        <div style={{
          fontSize: Math.round(60 * vs),
          lineHeight: 1.48,
          fontWeight: 500,
          letterSpacing: '-0.02em',
          color: '#18181b',
          display: 'flex',
          flexDirection: 'column',
          gap: `${22 * vs}px`,
        }}>
          {C.briefLines.map((line, li) => {
            const hlU = line.hl ? easeOut((time - line.hl[0]) / (line.hl[1] - line.hl[0])) : 0;
            return (
              <div key={li} style={{ position: 'relative', display: 'inline-block', width: 'fit-content', whiteSpace: 'nowrap' }}>
                {line.hl && hlU > 0 ? (
                  <div style={{
                    ...A,
                    left: -14 * vs,
                    top: 4 * vs,
                    height: '88%',
                    width: `calc(${hlU * 100}% + ${28 * vs}px)`,
                    background: C.highlighter,
                    mixBlendMode: 'multiply',
                    borderRadius: 6 * vs,
                  }} />
                ) : null}
                <span style={{ position: 'relative' }}>{line.text}</span>
              </div>
            );
          })}
        </div>

        {/* Giant macro empty timeline / compose box with blinking playhead cursor */}
        <div style={{
          marginTop: 96 * vs,
          width: width * (isTall ? 1.45 : 1.18),
          background: '#e9e7ea',
          border: `${3 * vs}px solid #9ca3af`,
          borderRadius: 20 * vs,
          padding: `${42 * vs}px ${48 * vs}px`,
        }}>
          <div style={{
            fontSize: Math.round(24 * vs),
            color: '#52525b',
            marginBottom: 28 * vs,
            fontFamily: 'JetBrains Mono, Inter, sans-serif',
            fontWeight: 600,
          }}>
            {C.emptyBoxHeader}
          </div>
          <div style={{
            height: 290 * vs,
            background: '#dfdde0',
            borderRadius: 12 * vs,
            border: `${2.5 * vs}px dashed #9ca3af`,
            display: 'flex',
            alignItems: 'flex-start',
            padding: `${44 * vs}px ${52 * vs}px`,
          }}>
            <div style={{
              width: 7 * vs,
              height: 128 * vs,
              background: '#18181b',
              opacity: cursorBlink ? 1 : 0.08,
              borderRadius: 3 * vs,
            }} />
          </div>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginTop: 30 * vs }}>
            <div style={{ display: 'flex', gap: `${34 * vs}px`, fontSize: Math.round(30 * vs), fontWeight: 500, color: '#52525b' }}>
              {C.emptyBoxTools.map((tool, ti) => <span key={ti}>{tool}</span>)}
            </div>
            <div style={{
              background: '#2563eb',
              color: '#ffffff',
              fontSize: Math.round(28 * vs),
              fontWeight: 600,
              padding: `${14 * vs}px ${36 * vs}px`,
              borderRadius: 10 * vs,
              opacity: 0.48,
            }}>{C.emptyBoxButton}</div>
          </div>
        </div>
      </div>
    );
  };

  // C1-continuous curved-screen barrel warp: 28 vertical strips with exact analytical tangent slope (zero stair-stepping!)
  const SLICE_COUNT = 28;
  const surfaceW = width * 1.24;
  const curveAmp = 44 * s;
  const bodyEl = renderScreenBody();

  return (
    <div style={{ ...A, inset: 0, width, height, background: C.screenBg, overflow: 'hidden' }}>
      {/* Tilted macro lens perspective container filling 100% edge-to-edge */}
      <div style={{
        ...A,
        inset: -120 * s,
        perspective: `${1250 * s}px`,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}>
        <div style={{
          width: surfaceW,
          height: height * 1.24,
          background: C.screenBg,
          transform: `translate(${handX}px, ${handY}px) scale(${zoom}) rotateY(${rotY}deg) rotateX(${rotX}deg)`,
          position: 'relative',
          overflow: 'hidden',
          color: C.ink,
          fontFamily: 'Inter, sans-serif',
        }}>
          {/* Barrel-curved vertical strips joined smoothly along y(x) = A * (2x/W - 1)^2 with exact tangent skewY */}
          {Array.from({ length: SLICE_COUNT }).map((_, i) => {
            const u0 = i / SLICE_COUNT;
            const u1 = (i + 1) / SLICE_COUNT;
            const mid = (u0 + u1) * 0.5;
            const d = (mid - 0.5) * 2; // -1 at left -> 0 at center -> +1 at right
            const bendY = d * d * curveAmp;
            // Exact derivative dy/dx = 4 * curveAmp * d / surfaceW so adjacent slices join seamlessly (<0.1px!)
            const skewYDeg = (Math.atan((4 * curveAmp * d) / surfaceW) * 180) / Math.PI;
            const leftPct = Math.max(0, u0 * 100 - 0.12);
            const rightPct = Math.max(0, (1 - u1) * 100 - 0.12);
            return (
              <div
                key={i}
                style={{
                  ...A,
                  inset: 0,
                  clipPath: `inset(0% ${rightPct.toFixed(3)}% 0% ${leftPct.toFixed(3)}%)`,
                }}
              >
                <div style={{
                  ...A,
                  inset: 0,
                  transform: `translateY(${bendY.toFixed(2)}px) skewY(${skewYDeg.toFixed(3)}deg)`,
                  transformOrigin: `${(mid * 100).toFixed(3)}% 50%`,
                }}>
                  <div style={{ ...A, left: width * 0.12, top: height * 0.12, width, height }}>
                    {bodyEl}
                  </div>
                </div>
              </div>
            );
          })}

          {/* Subtle curved LCD moire interference arcs (offset so it reads like real filmed optics, never a bullseye) */}
          <div style={{
            ...A,
            inset: 0,
            pointerEvents: 'none',
            backgroundImage: 'repeating-radial-gradient(ellipse 140% 95% at 18% 82%, rgba(0,0,0,0) 0px, rgba(0,0,0,0.022) 18px, rgba(255,255,255,0.015) 36px, rgba(0,0,0,0) 54px)',
            mixBlendMode: 'multiply',
          }} />

          {/* Fine RGB subpixel moire grid */}
          <div style={{
            ...A,
            inset: 0,
            pointerEvents: 'none',
            backgroundImage: 'repeating-linear-gradient(90deg, rgba(255,40,40,0.07) 0px, rgba(255,40,40,0.07) 1px, rgba(40,255,40,0.07) 1px, rgba(40,255,40,0.07) 2px, rgba(40,80,255,0.07) 2px, rgba(40,80,255,0.07) 3px), repeating-linear-gradient(0deg, rgba(0,0,0,0.08) 0px, rgba(0,0,0,0.08) 1px, transparent 1px, transparent 3px)',
            mixBlendMode: 'multiply',
          }} />
        </div>
      </div>

      {/* Shallow depth-of-field edge vignette (center stays razor-sharp for the readable phrase) */}
      <div style={{
        ...A,
        inset: 0,
        pointerEvents: 'none',
        boxShadow: `inset 0 0 ${130 * s}px rgba(0,0,0,0.52)`,
        background: 'radial-gradient(ellipse 72% 66% at 50% 48%, rgba(255,255,255,0.05) 0%, transparent 56%, rgba(10,8,14,0.52) 100%)',
      }} />
    </div>
  );
}
