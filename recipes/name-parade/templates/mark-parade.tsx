// size: 1920x1080 or 1080x1920
// Name Parade: deterministic corporate wordmark engine (34 Google Font styles, 18 badge/frame constructions, 13 hand-tuned hero marks, 7 custom-join letterings, seeded worn-print and tape-tear treatments, and Swiss catalog index cards).
// Edit CONFIG only. Works for any brand name from 3 to 14 letters (1 or 2 words) at 16:9 and 9:16.

export default function Graphic({ time, frame, width, height, fps }) {
  const CONFIG = {
    name: 'Plastic',
    smallprint: [
      'The {NAME} Company',
      'CORPORATION',
      'INC.',
      'laboratories',
      'ELECTRONICS',
      'Works',
      'Est. 2026',
      'INSTRUMENTS',
      'SOUND',
      'PRECISION TOOLS',
      'PICTURE GOODS, INC.',
      'CERAMICS',
      'MOLDING PRODS., INC.',
      'WORKSHOPS, INC.',
      'SYSTEMS',
      'OPTICS',
    ],
    colours: {
      black: '#000000',
      white: '#F5F5F5',
      accent: '#F81420',
      magenta: '#FF00B8',
      green: '#14F44E',
      yellow: '#F8E800',
      cyan: '#00E8F8',
      blue: '#1424FF',
      orange: '#FF6400',
      violet: '#8808FF',
    },
    seed: 101,
    catalogNumbers: [112, 118, 124, 203, 131, 145, 157, 162, 176, 184],
    runMode: 'industrial', // 'opening' | 'industrial' | 'outline' | 'italic' | 'blitz' | 'custom'
    fps: 24,
    duration: 3.333333333,
    cuts: null, // optional custom array of { frames, kind, heroId, joinId, fontIdx, badgeIdx, bg, fg, accent2, treatment, catalogNum, subIdx, pos, sizeScale }
  };

  const C = CONFIG;
  const rate = fps || C.fps || 24;
  const f = typeof frame === 'number' ? frame : Math.round(time * rate);
  const unit = Math.min(width, height);
  const isPortrait = height > width;
  const safeW = width * (isPortrait ? 0.90 : 0.90);
  const targetFullW = width * (isPortrait ? 0.86 : 0.87);
  const safeH = height * (isPortrait ? 0.68 : 0.84);

  // Palette helpers (derive all secondary tints cleanly from CONFIG.colours)
  const pal = C.colours || {};
  const BK = pal.black || '#000000';
  const WH = pal.white || '#F5F5F5';
  const ACC = pal.accent || '#F81420';
  const MAG = pal.magenta || '#FF00B8';
  const GRN = pal.green || '#14F44E';
  const YEL = pal.yellow || '#F8E800';
  const CYN = pal.cyan || '#00E8F8';
  const BLU = pal.blue || '#1424FF';
  const ORG = pal.orange || '#FF6400';
  const VIO = pal.violet || '#8808FF';

  const ACC_LIGHT = `color-mix(in srgb, ${ACC} 72%, ${WH})`;

  // Deterministic PRNG
  const hash = (n) => {
    let x = (Math.imul(n ^ (C.seed * 2654435761), 0x45d9f3b) >>> 0);
    x = Math.imul(x ^ (x >>> 16), 0x45d9f3b) >>> 0;
    return ((x ^ (x >>> 16)) >>> 0) / 4294967296;
  };

  // Brand name helpers (handles 3..14 letters, 1 or 2 words)
  const rawName = String(C.name || 'Plastic').trim() || 'Plastic';
  const words = rawName.split(/\s+/).filter(Boolean);
  const wordCount = words.length;
  const initials = wordCount >= 2
    ? (words[0][0] + words[1][0]).toUpperCase()
    : rawName.slice(0, 2).toUpperCase();
  const initial1 = rawName[0].toUpperCase();
  const splitIdx = wordCount >= 2
    ? words[0].length
    : Math.max(2, Math.ceil(rawName.length * 0.5));
  const partA = wordCount >= 2 ? words[0] : rawName.slice(0, splitIdx);
  const partB = wordCount >= 2 ? words.slice(1).join(' ') : rawName.slice(splitIdx);
  const hyphenName = wordCount >= 2
    ? `${words[0]}-${words.slice(1).join('')}`
    : (rawName.length >= 6 ? `${partA}-${partB}` : rawName);

  const subList = (C.smallprint && C.smallprint.length > 0)
    ? C.smallprint
    : ['Laboratories', 'Corporation', 'Works', 'Est. 2026'];
  const getSub = (idx) => {
    const s = subList[Math.abs(idx) % subList.length];
    return String(s).replace(/\{NAME\}/gi, rawName);
  };

  // 34 Open Google Font lettering styles across decades & categories (calibrated average glyph advance ratios)
  const FONTS = [
    { fam: 'Anton', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.015, cr: 0.51, cat: 'condensed' },
    { fam: 'Bebas Neue', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.04, cr: 0.48, cat: 'condensed' },
    { fam: 'Archivo Black', wt: 400, st: 'normal', tr: 'uppercase', ls: -0.02, cr: 0.79, cat: 'heavy' },
    { fam: 'Syne', wt: 800, st: 'normal', tr: 'uppercase', ls: -0.015, cr: 0.84, cat: 'extended' },
    { fam: 'Space Grotesk', wt: 700, st: 'normal', tr: 'lowercase', ls: -0.035, cr: 0.62, cat: 'grotesk' },
    { fam: 'Inter Tight', wt: 800, st: 'normal', tr: 'none', ls: -0.025, cr: 0.58, cat: 'grotesk' },
    { fam: 'Montserrat', wt: 900, st: 'normal', tr: 'uppercase', ls: 0.03, cr: 0.78, cat: 'geometric' },
    { fam: 'Montserrat', wt: 900, st: 'italic', tr: 'lowercase', ls: -0.025, cr: 0.66, cat: 'italic' },
    { fam: 'Rubik', wt: 900, st: 'normal', tr: 'lowercase', ls: -0.025, cr: 0.65, cat: 'rounded' },
    { fam: 'Barlow Condensed', wt: 900, st: 'italic', tr: 'uppercase', ls: 0.01, cr: 0.50, cat: 'italic' },
    { fam: 'Barlow Condensed', wt: 700, st: 'normal', tr: 'uppercase', ls: 0.03, cr: 0.49, cat: 'condensed' },
    { fam: 'Orbitron', wt: 900, st: 'normal', tr: 'uppercase', ls: 0.04, cr: 0.84, cat: 'tech' },
    { fam: 'Audiowide', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.02, cr: 0.80, cat: 'tech' },
    { fam: 'Alfa Slab One', wt: 400, st: 'normal', tr: 'none', ls: 0.01, cr: 0.78, cat: 'slab' },
    { fam: 'Roboto Slab', wt: 900, st: 'normal', tr: 'uppercase', ls: 0.02, cr: 0.74, cat: 'slab' },
    { fam: 'Bodoni Moda', wt: 900, st: 'normal', tr: 'uppercase', ls: 0.03, cr: 0.74, cat: 'serif' },
    { fam: 'Bodoni Moda', wt: 900, st: 'italic', tr: 'none', ls: -0.01, cr: 0.60, cat: 'italic' },
    { fam: 'Playfair Display', wt: 900, st: 'normal', tr: 'none', ls: -0.02, cr: 0.68, cat: 'serif' },
    { fam: 'Playfair Display', wt: 900, st: 'italic', tr: 'none', ls: 0.00, cr: 0.62, cat: 'italic' },
    { fam: 'Old Standard TT', wt: 700, st: 'normal', tr: 'uppercase', ls: 0.06, cr: 0.76, cat: 'serif' },
    { fam: 'Fraunces', wt: 900, st: 'normal', tr: 'none', ls: -0.025, cr: 0.70, cat: 'serif' },
    { fam: 'Fraunces', wt: 900, st: 'italic', tr: 'none', ls: -0.02, cr: 0.66, cat: 'italic' },
    { fam: 'Rammetto One', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.01, cr: 0.90, cat: 'heavy' },
    { fam: 'Limelight', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.04, cr: 0.80, cat: 'deco' },
    { fam: 'Black Ops One', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.02, cr: 0.76, cat: 'stencil' },
    { fam: 'Bungee Inline', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.03, cr: 0.80, cat: 'outline' },
    { fam: 'Bungee Shade', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.02, cr: 0.82, cat: 'outline' },
    { fam: 'Monoton', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.04, cr: 0.88, cat: 'outline' },
    { fam: 'Silkscreen', wt: 700, st: 'normal', tr: 'uppercase', ls: 0.01, cr: 0.82, cat: 'pixel' },
    { fam: 'JetBrains Mono', wt: 700, st: 'normal', tr: 'uppercase', ls: 0.04, cr: 0.68, cat: 'mono' },
    { fam: 'Pacifico', wt: 400, st: 'normal', tr: 'none', ls: 0.00, cr: 0.60, cat: 'italic' },
    { fam: 'Michroma', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.06, cr: 0.90, cat: 'tech' },
    { fam: 'UnifrakturMaguntia', wt: 400, st: 'normal', tr: 'none', ls: 0.01, cr: 0.60, cat: 'blackletter' },
    { fam: 'Bungee', wt: 400, st: 'normal', tr: 'uppercase', ls: 0.02, cr: 0.78, cat: 'heavy' },
  ];

  const applyCase = (str, tr) => {
    if (tr === 'uppercase') return str.toUpperCase();
    if (tr === 'lowercase') return str.toLowerCase();
    return str;
  };

  // Character-width-aware effective length so narrow letters (I, L, T, i, l) don't under-size marks, and wide names (14 letters) stay inside safe margins
  const weightedLen = (textStr, tr) => {
    const s = applyCase(String(textStr || rawName), tr);
    let total = 0;
    for (let i = 0; i < s.length; i++) {
      const ch = s[i];
      if (ch === ' ') total += 0.36;
      else if ('il1|!.,:;\''.includes(ch)) total += 0.44;
      else if ('IJ'.includes(ch)) total += 0.56;
      else if ('fjrtsLT'.includes(ch)) total += 0.78;
      else if ('mwMW'.includes(ch)) total += 1.30;
      else total += 0.98;
    }
    return Math.max(2.3, total);
  };

  // Auto-fit font size to fill ~88% of frame width cleanly for 3-letter and 14-letter names without clipping vertically
  const fitFontSize = (textStr, fontSpec, targetW, maxH) => {
    const wLen = weightedLen(textStr, fontSpec.tr);
    const cr = isPortrait && fontSpec.fam === 'Michroma' ? 1.08 : fontSpec.cr;
    const effRatio = cr + Math.max(0, fontSpec.ls);
    const byW = targetW / (wLen * effRatio);
    return Math.round(Math.max(26, Math.min(maxH, byW)));
  };

  // Clamp secondary smallprint/sublines to their available column width without altering default fits
  const fitSubFs = (str, desiredFs, maxWidth, charEm) => {
    const est = Math.max(1, String(str || '').length) * charEm;
    return Math.max(12, Math.min(desiredFs, Math.floor(maxWidth / est)));
  };

  // For very short names (<= 4 chars) when vertical cap limits height, gently open tracking so the mark still commands ~75-86% width
  const shortBonusLs = (textStr, baseLs, fontSpec, targetW, maxH) => {
    const s = String(textStr || rawName);
    if (s.length > 5 || fontSpec.fam === 'Pacifico' || fontSpec.fam === 'UnifrakturMaguntia') return baseLs;
    const wLen = weightedLen(s, fontSpec.tr);
    const estW = maxH * wLen * (fontSpec.cr + Math.max(0, baseLs));
    if (estW >= targetW * 0.86) return baseLs;
    const needed = ((targetW * 0.86) / (maxH * Math.max(2, s.length - 0.5))) - fontSpec.cr;
    return Math.min(baseLs + 0.14, Math.max(baseLs, needed));
  };

  // Build default cut schedule for each runMode (WCAG 2.3.1 safe: no full-screen bright/red flashes > 3 Hz)
  const buildSchedule = () => {
    if (Array.isArray(C.cuts) && C.cuts.length > 0) return C.cuts;

    if (C.runMode === 'opening') {
      // 80 frames (3.333s @ 24fps):
      // 0..48f (0.000..2.000s): 6 one-frame white marks on black spaced every 8-9 frames in varied sizes & places!
      // 48..80f (2.000..3.333s): screaming flat colour slams in with swaps & worn-print / tape-tear treatments.
      return [
        { frames: 1, kind: 'join', joinId: 4, bg: BK, fg: WH, accent2: WH, pos: 'top-left', sizeScale: 0.62, treatment: 'print' },
        { frames: 7, kind: 'black' },
        { frames: 1, kind: 'hero', heroId: 0, bg: BK, fg: WH, accent2: WH, pos: 'top-center', sizeScale: 0.58, treatment: 'print' },
        { frames: 8, kind: 'black' },
        { frames: 1, kind: 'gen', fontIdx: 7, badgeIdx: 17, bg: BK, fg: WH, accent2: WH, pos: 'center', sizeScale: 0.74, treatment: 'none', subIdx: 3 },
        { frames: 7, kind: 'black' },
        { frames: 1, kind: 'gen', fontIdx: 0, badgeIdx: 8, bg: BK, fg: WH, accent2: WH, pos: 'mid-right', sizeScale: 0.68, treatment: 'print', subIdx: 4 },
        { frames: 8, kind: 'black' },
        { frames: 1, kind: 'hero', heroId: 12, bg: BK, fg: WH, accent2: WH, pos: 'bottom-left', sizeScale: 0.64, treatment: 'none' },
        { frames: 7, kind: 'black' },
        { frames: 1, kind: 'join', joinId: 2, bg: BK, fg: WH, accent2: WH, pos: 'center', sizeScale: 0.90, treatment: 'print' },
        { frames: 5, kind: 'black' },
        // 2.000s (f=48): color slams in!
        { frames: 6, kind: 'hero', heroId: 1, bg: BK, fg: YEL, accent2: YEL, treatment: 'none' },
        { frames: 6, kind: 'hero', heroId: 1, bg: YEL, fg: BK, accent2: BK, treatment: 'print' },
        { frames: 7, kind: 'hero', heroId: 2, bg: WH, fg: ACC, accent2: ACC, treatment: 'none' },
        { frames: 6, kind: 'hero', heroId: 2, bg: ACC, fg: WH, accent2: WH, treatment: 'tape' },
        { frames: 7, kind: 'hero', heroId: 3, bg: ACC, fg: WH, accent2: WH, treatment: 'print' },
      ];
    }

    if (C.runMode === 'industrial') {
      // 80 frames (3.333s @ 24fps): 16 corporate & custom-join marks @ 5f each, ~55% print/tape damaged
      return [
        { frames: 5, kind: 'hero', heroId: 6, bg: ACC, fg: BK, accent2: BK, subIdx: 3, treatment: 'print' },
        { frames: 5, kind: 'hero', heroId: 6, bg: BK, fg: ACC, accent2: ACC, subIdx: 3, treatment: 'none' },
        { frames: 5, kind: 'hero', heroId: 4, bg: WH, fg: BK, accent2: BK, subIdx: 1, treatment: 'print' },
        { frames: 5, kind: 'hero', heroId: 5, bg: WH, fg: ACC, accent2: ACC, subIdx: 2, treatment: 'none' },
        { frames: 5, kind: 'join', joinId: 0, bg: WH, fg: BK, accent2: ACC, subIdx: 6, treatment: 'print' }, // swap-shape
        { frames: 5, kind: 'join', joinId: 1, bg: BK, fg: WH, accent2: CYN, subIdx: 0, treatment: 'tape' },  // shared-crossbar
        { frames: 5, kind: 'gen', fontIdx: 6, badgeIdx: 8, bg: BK, fg: MAG, accent2: MAG, subIdx: 4, treatment: 'none' },
        { frames: 5, kind: 'join', joinId: 3, bg: BK, fg: ACC, accent2: WH, subIdx: 5, treatment: 'print' }, // reversed-block
        { frames: 5, kind: 'hero', heroId: 3, bg: ACC, fg: WH, accent2: WH, subIdx: 0, treatment: 'none' },
        { frames: 5, kind: 'join', joinId: 2, bg: ACC, fg: CYN, accent2: WH, subIdx: 2, treatment: 'tape' }, // cut-through
        { frames: 5, kind: 'gen', fontIdx: 17, badgeIdx: 15, bg: WH, fg: ACC, accent2: ACC, subIdx: 1, treatment: 'print' },
        { frames: 5, kind: 'join', joinId: 5, bg: WH, fg: BK, accent2: ACC, subIdx: 2, treatment: 'none' },  // step-scale
        { frames: 5, kind: 'gen', fontIdx: 0, badgeIdx: 9, bg: YEL, fg: BLU, accent2: BLU, subIdx: 7, treatment: 'none' },
        { frames: 5, kind: 'join', joinId: 4, bg: YEL, fg: BK, accent2: ACC, subIdx: 1, treatment: 'print' }, // stacked-halves
        { frames: 5, kind: 'hero', heroId: 9, bg: BK, fg: GRN, accent2: GRN, subIdx: 15, treatment: 'tape' },
        { frames: 5, kind: 'join', joinId: 6, bg: BK, fg: MAG, accent2: WH, subIdx: 5, treatment: 'none' },  // boxed-tiles
      ];
    }

    if (C.runMode === 'outline') {
      // 80 frames (3.333s @ 24fps): first 8 all-outline/wireframe/inline, next 8 all-italic/speed/script + custom joins
      return [
        // Outline / Inline / Wireframe run (40f)
        { frames: 5, kind: 'gen', fontIdx: 27, badgeIdx: 16, bg: BK, fg: CYN, accent2: MAG, outline: true, subIdx: 7, treatment: 'tape' },
        { frames: 5, kind: 'gen', fontIdx: 0, badgeIdx: 16, bg: GRN, fg: BK, accent2: BK, outline: true, subIdx: 1, treatment: 'print' },
        { frames: 5, kind: 'gen', fontIdx: 25, badgeIdx: 16, bg: GRN, fg: BK, accent2: BK, outline: false, subIdx: 2, treatment: 'none' },
        { frames: 5, kind: 'join', joinId: 1, bg: BK, fg: YEL, accent2: CYN, outline: true, subIdx: 8, treatment: 'none' }, // shared-crossbar outline
        { frames: 5, kind: 'hero', heroId: 7, bg: BK, fg: ACC, accent2: ACC, subIdx: 8, treatment: 'print' },
        { frames: 5, kind: 'hero', heroId: 8, bg: CYN, fg: BK, accent2: ACC, subIdx: 3, treatment: 'tape' },
        { frames: 5, kind: 'gen', fontIdx: 11, badgeIdx: 10, bg: VIO, fg: GRN, accent2: GRN, outline: true, subIdx: 14, treatment: 'print' },
        { frames: 5, kind: 'gen', fontIdx: 31, badgeIdx: 16, bg: BK, fg: WH, accent2: CYN, outline: true, subIdx: 15, treatment: 'none' },
        // Italic / Speed / Script run (40f)
        { frames: 5, kind: 'gen', fontIdx: 9, badgeIdx: 3, bg: BLU, fg: YEL, accent2: YEL, subIdx: 2, treatment: 'none' },
        { frames: 5, kind: 'gen', fontIdx: 30, badgeIdx: 17, bg: BLU, fg: YEL, accent2: YEL, subIdx: 5, treatment: 'print' },
        { frames: 5, kind: 'join', joinId: 2, bg: BK, fg: WH, accent2: ACC, subIdx: 0, treatment: 'tape' }, // cut-through
        { frames: 5, kind: 'gen', fontIdx: 16, badgeIdx: 14, bg: BK, fg: MAG, accent2: MAG, subIdx: 11, treatment: 'none' },
        { frames: 5, kind: 'gen', fontIdx: 21, badgeIdx: 7, bg: WH, fg: BK, accent2: BK, subIdx: 6, treatment: 'print' },
        { frames: 5, kind: 'gen', fontIdx: 18, badgeIdx: 2, bg: MAG, fg: BK, accent2: BK, subIdx: 10, treatment: 'none' },
        { frames: 5, kind: 'join', joinId: 5, bg: MAG, fg: BK, accent2: WH, subIdx: 2, treatment: 'tape' }, // step-scale
        { frames: 5, kind: 'hero', heroId: 5, bg: BK, fg: YEL, accent2: YEL, subIdx: 2, treatment: 'print' },
      ];
    }

    if (C.runMode === 'blitz') {
      // 100 frames (4.167s @ 24fps): rapid 2f-3f neon-on-BLACK blitz punctuated by 6f Swiss catalog index cards
      // STRICT PHOTOSENSITIVITY SAFETY: ALL 2f-3f cuts sit on pure #000000 black ground (0 full-screen bright flashes > 3 Hz)
      const list = [];
      const neonFg = [GRN, MAG, CYN, YEL, ACC, ORG, WH, VIO, GRN, CYN, MAG, YEL];
      const catNums = (C.catalogNumbers && C.catalogNumbers.length > 0)
        ? C.catalogNumbers
        : [112, 118, 124, 203, 131, 145, 157, 162, 176, 184];
      let used = 0;
      let idx = 0;
      while (used < 100) {
        if (idx > 0 && idx % 7 === 0 && used <= 94) {
          const cardPal = [
            { bg: BK, fg: MAG },
            { bg: YEL, fg: BLU },
            { bg: BK, fg: WH },
            { bg: WH, fg: ACC },
            { bg: BK, fg: CYN },
            { bg: GRN, fg: BK },
          ][Math.floor(idx / 7) % 6];
          list.push({
            frames: 6,
            kind: 'catalog',
            bg: cardPal.bg,
            fg: cardPal.fg,
            catalogNum: catNums[(idx + C.seed) % catNums.length],
            subIdx: idx + 10,
            treatment: idx % 14 === 0 ? 'print' : 'none',
          });
          used += 6;
          idx++;
          continue;
        }
        const durF = (idx % 3 === 0) ? 3 : 2;
        const clamped = Math.min(durF, 100 - used);
        const fIdx = Math.floor(hash(idx * 17 + 3) * FONTS.length);
        const bIdx = Math.floor(hash(idx * 31 + 11) * 18);
        const fg = neonFg[(idx + Math.floor(hash(idx * 7) * 4)) % neonFg.length];
        const fg2 = neonFg[(idx + 3) % neonFg.length];
        const kindRoll = idx % 6;
        const kind = kindRoll === 2 ? 'hero' : (kindRoll === 4 ? 'join' : 'gen');
        const trRoll = hash(idx * 29 + 9);
        const treatment = trRoll > 0.66 ? 'tape' : (trRoll > 0.38 ? 'print' : 'none');
        list.push({
          frames: clamped,
          kind,
          heroId: (idx * 3) % 12,
          joinId: idx % 7,
          fontIdx: fIdx,
          badgeIdx: bIdx,
          bg: BK, // Always dark ground during 2f-3f blitz for WCAG 2.3.1 safety!
          fg,
          accent2: fg2,
          outline: hash(idx * 19 + 5) > 0.72,
          treatment,
          subIdx: idx,
        });
        used += clamped;
        idx++;
      }
      return list;
    }

    // Fallback 'italic' or default mixed run
    const out = [];
    const totalF = Math.max(10, Math.round((C.duration || 3.333) * rate));
    let used = 0;
    let i = 0;
    const fgs = [WH, ACC, YEL, GRN, CYN, MAG, ORG];
    while (used < totalF) {
      const df = Math.min(5, totalF - used);
      const trRoll = hash(i * 37 + 5);
      out.push({
        frames: df,
        kind: i % 4 === 1 ? 'join' : 'gen',
        joinId: i % 7,
        fontIdx: (i * 5 + C.seed) % FONTS.length,
        badgeIdx: (i * 3 + C.seed) % 18,
        bg: BK,
        fg: fgs[i % fgs.length],
        accent2: fgs[(i + 2) % fgs.length],
        treatment: trRoll > 0.68 ? 'tape' : (trRoll > 0.42 ? 'print' : 'none'),
        subIdx: i,
      });
      used += df;
      i++;
    }
    return out;
  };

  const schedule = buildSchedule();
  let acc = 0;
  let active = schedule[schedule.length - 1];
  let localFrame = 0;
  let cutIndex = 0;
  for (let i = 0; i < schedule.length; i++) {
    const item = schedule[i];
    if (f >= acc && f < acc + item.frames) {
      active = item;
      localFrame = f - acc;
      cutIndex = i;
      break;
    }
    acc += item.frames;
  }

  // Subtle alive micro-settle on multi-frame cut landings (no jitter on 1-frame opening flashes)
  const punchU = active.frames <= 1 ? 1 : Math.min(1, localFrame / Math.max(1, Math.min(3, active.frames)));
  const microScale = 1 + (1 - Math.pow(punchU, 0.5)) * 0.016;
  const sizeScale = active.sizeScale || 1.0;
  const availW = targetFullW * sizeScale;
  const availH = safeH * Math.min(1, sizeScale + 0.12);

  // Resolve treatment ('print' | 'tape' | 'none'), maintaining backwards compatibility with `rough: true`
  const treatment = active.treatment || (active.rough ? 'print' : 'none');
  const roughFilterId = `rough-ink-${cutIndex}`;
  const grainFilterId = `paper-grain-${cutIndex}`;

  // Reusable geometric SVG emblems (pure original geometry + brand initials)
  const renderEmblem = (type, size, fg, bg) => {
    const mid = 50;
    if (type === 'sunrise') {
      return (
        <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <path d="M6,54 A44,44 0 0 1 94,54 Z" fill={fg} />
          <rect x="6" y="62" width="88" height="10" fill={fg} />
          <rect x="20" y="78" width="60" height="8" fill={fg} />
          <rect x="34" y="91" width="32" height="5" fill={fg} />
        </svg>
      );
    }
    if (type === 'sheets') {
      return (
        <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <polygon points="50,4 96,27 50,50 4,27" fill={fg} />
          <polygon points="4,42 50,65 96,42 96,54 50,77 4,54" fill={fg} />
          <polygon points="4,63 50,86 96,63 96,74 50,97 4,74" fill={fg} />
        </svg>
      );
    }
    if (type === 'diamond-mono') {
      return (
        <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <rect x="17" y="17" width="66" height="66" rx="9" fill={fg} transform="rotate(45 50 50)" />
          <text
            x="50"
            y="67"
            fill={bg}
            style={{
              fontFamily: 'Archivo Black, sans-serif',
              fontSize: 48,
              fontWeight: 900,
              textAnchor: 'middle',
            }}
          >
            {initial1}
          </text>
        </svg>
      );
    }
    if (type === 'aperture') {
      const blades = [0, 60, 120, 180, 240, 300];
      return (
        <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <circle cx="50" cy="50" r="46" fill={fg} />
          {blades.map((deg) => (
            <line
              key={deg}
              x1="50"
              y1="50"
              x2="96"
              y2="34"
              stroke={bg}
              transform={`rotate(${deg} 50 50)`}
              style={{ strokeWidth: 6.5 }}
            />
          ))}
          <circle cx="50" cy="50" r="17" fill={bg} />
          <circle cx="50" cy="50" r="8" fill={fg} />
        </svg>
      );
    }
    if (type === 'ribbon-mono') {
      return (
        <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <polygon points="8,3 92,3 92,97 50,78 8,97" fill={fg} />
          <text
            x="50"
            y="62"
            fill={bg}
            style={{
              fontFamily: 'Space Grotesk, sans-serif',
              fontSize: 62,
              fontWeight: 700,
              textAnchor: 'middle',
            }}
          >
            {initial1}
          </text>
        </svg>
      );
    }
    if (type === 'triad') {
      return (
        <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <polygon points="50,8 68,42 32,42" fill={fg} />
          <polygon points="28,50 46,84 10,84" fill={fg} />
          <polygon points="72,50 90,84 54,84" fill={fg} />
        </svg>
      );
    }
    if (type === 'ripple') {
      return (
        <svg width={size * 1.4} height={size * 0.65} viewBox="0 0 140 65" style={{ display: 'block', flexShrink: 0 }}>
          <path
            d="M14,33 C32,3 50,3 70,33 S108,63 126,33"
            fill="none"
            stroke={fg}
            style={{ strokeWidth: 9, strokeLinecap: 'round' }}
          />
          <circle cx="14" cy="33" r="10" fill={fg} />
          <circle cx="126" cy="33" r="10" fill={fg} />
        </svg>
      );
    }
    if (type === 'rising-bars') {
      return (
        <svg width={size * 0.78} height={size} viewBox="0 0 78 100" style={{ display: 'block', flexShrink: 0 }}>
          <polygon points="10,62 26,62 20,96 4,96" fill={fg} />
          <polygon points="34,34 50,34 39,96 23,96" fill={fg} />
          <polygon points="58,4 74,4 58,96 42,96" fill={fg} />
        </svg>
      );
    }
    return (
      <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
        <polygon points="20,6 80,6 94,20 94,80 80,94 20,94 6,80 6,20" fill={fg} />
        <circle cx={mid} cy={mid} r="31" fill={bg} />
        <circle cx={mid} cy={mid} r="20" fill={fg} />
        <circle cx={mid} cy={mid} r="9" fill={bg} />
      </svg>
    );
  };

  // ============================================================================
  // 7 HAND-MADE CUSTOM-JOIN LETTERING IDEAS (work cleanly for ANY 3..14 name)
  // ============================================================================
  const renderCustomJoin = (joinId, fg, bg, acc2, isOutline) => {
    const j = Math.abs(joinId) % 7;
    const upper = rawName.toUpperCase();
    const chars = upper.split('');
    const sub = getSub(active.subIdx != null ? active.subIdx : joinId);

    // Join 0: One letter swapped for a bold geometric shape (matched to exact cap-height & baseline)
    if (j === 0) {
      const fSpec = FONTS[2]; // Archivo Black
      const maxH = Math.min(availH * 0.62, unit * (isPortrait ? 0.34 : 0.48));
      const fs = fitFontSize(upper, fSpec, availW, maxH);
      const ls = shortBonusLs(upper, -0.02, fSpec, availW, maxH);
      // Choose best letter to swap: prefer O, A, V, I, S, else center letter
      const prefs = ['O', 'A', 'V', 'I', 'S', 'D'];
      let swapIdx = -1;
      for (let p = 0; p < prefs.length && swapIdx < 0; p++) {
        swapIdx = chars.indexOf(prefs[p]);
      }
      if (swapIdx < 0) swapIdx = Math.floor(chars.length * 0.45);
      const swappedCh = chars[swapIdx];
      const capH = Math.round(fs * 0.74);
      const shapeColor = acc2 && acc2 !== bg ? acc2 : fg;

      const renderSwappedShape = () => {
        if (swappedCh === 'O' || swappedCh === 'D') {
          return (
            <svg width={capH} height={capH} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
              <circle cx="50" cy="50" r="46" fill={shapeColor} />
              <circle cx="50" cy="50" r="24" fill={bg} />
              <circle cx="50" cy="50" r="10" fill={fg} />
            </svg>
          );
        }
        if (swappedCh === 'A' || swappedCh === 'V') {
          const pts = swappedCh === 'V' ? '6,6 94,6 50,94' : '50,6 94,94 6,94';
          return (
            <svg width={capH} height={capH} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
              <polygon points={pts} fill={shapeColor} />
              <circle cx="50" cy={swappedCh === 'V' ? '36' : '64'} r="13" fill={bg} />
            </svg>
          );
        }
        if (swappedCh === 'I') {
          return (
            <svg width={Math.round(capH * 0.52)} height={capH} viewBox="0 0 52 100" style={{ display: 'block', flexShrink: 0 }}>
              <rect x="8" y="4" width="36" height="22" rx="11" fill={shapeColor} />
              <rect x="8" y="34" width="36" height="62" fill={shapeColor} />
            </svg>
          );
        }
        return (
          <svg width={capH} height={capH} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
            <polygon points="50,4 96,50 50,96 4,50" fill={shapeColor} />
            <rect x="34" y="34" width="32" height="32" fill={bg} />
          </svg>
        );
      };

      const leftStr = upper.slice(0, swapIdx);
      const rightStr = upper.slice(swapIdx + 1);
      const textStyle = {
        fontFamily: 'Archivo Black, sans-serif',
        fontSize: fs,
        color: fg,
        letterSpacing: `${ls}em`,
        lineHeight: 0.78,
        whiteSpace: 'nowrap',
      };
      return (
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: Math.max(4, Math.round(fs * 0.03)) }}>
            {leftStr ? <span style={textStyle}>{leftStr}</span> : null}
            {renderSwappedShape()}
            {rightStr ? <span style={textStyle}>{rightStr}</span> : null}
          </div>
          <div style={{
            fontFamily: 'Space Grotesk, sans-serif',
            fontWeight: 700,
            fontSize: fitSubFs(sub, Math.max(20, Math.round(unit * 0.028)), availW * 0.96, 1.02),
            color: fg,
            letterSpacing: '0.34em',
            textTransform: 'uppercase',
            marginTop: Math.round(unit * 0.022),
            whiteSpace: 'nowrap',
          }}>{sub}</div>
        </div>
      );
    }

    // Join 1: Shared continuous horizontal crossbar rail linking every letter through the optical midline
    if (j === 1) {
      const fSpec = FONTS[0]; // Anton
      const maxH = Math.min(availH * 0.72, unit * (isPortrait ? 0.42 : 0.60));
      const fs = fitFontSize(upper, fSpec, availW, maxH);
      const ls = shortBonusLs(upper, 0.03, fSpec, availW, maxH);
      const barH = Math.max(10, Math.round(fs * 0.105));
      const keyline = Math.max(3, Math.round(fs * 0.022));
      const barColor = acc2 && acc2 !== bg ? acc2 : fg;
      const strokeW = Math.max(4, Math.round(fs * 0.024));
      return (
        <div style={{ position: 'relative', display: 'inline-flex', alignItems: 'center', justifyContent: 'center' }}>
          <div style={{
            fontFamily: 'Anton, sans-serif',
            fontSize: fs,
            color: isOutline ? 'transparent' : fg,
            WebkitTextStroke: isOutline ? `${strokeW}px ${fg}` : undefined,
            letterSpacing: `${ls}em`,
            lineHeight: 0.88,
            whiteSpace: 'nowrap',
          }}>
            {upper}
          </div>
          {/* Shared continuous horizontal crossbar with clean background keyline cutouts */}
          <div style={{
            position: 'absolute',
            left: -Math.round(unit * 0.015),
            right: -Math.round(unit * 0.015),
            top: '50%',
            height: barH,
            transform: 'translateY(-50%)',
            background: barColor,
            borderTop: `${keyline}px solid ${bg}`,
            borderBottom: `${keyline}px solid ${bg}`,
          }} />
        </div>
      );
    }

    // Join 2: Clean horizontal razor cut slicing straight through all letters with subtle top shear
    if (j === 2) {
      const fSpec = FONTS[2]; // Archivo Black
      const maxH = Math.min(availH * 0.68, unit * (isPortrait ? 0.36 : 0.52));
      const fs = fitFontSize(upper, fSpec, availW * 0.98, maxH);
      const ls = shortBonusLs(upper, -0.02, fSpec, availW * 0.98, maxH);
      const shear = Math.round(fs * 0.055);
      const shared = {
        fontFamily: 'Archivo Black, sans-serif',
        fontSize: fs,
        color: fg,
        letterSpacing: `${ls}em`,
        lineHeight: 0.88,
        whiteSpace: 'nowrap',
      };
      return (
        <div style={{ position: 'relative', display: 'inline-block' }}>
          {/* Sizing spacer */}
          <div style={{ ...shared, visibility: 'hidden' }}>{upper}</div>
          {/* Upper half sheared subtly right */}
          <div style={{
            ...shared,
            position: 'absolute',
            inset: 0,
            clipPath: 'inset(0 0 53% 0)',
            transform: `translateX(${shear}px)`,
          }}>
            {upper}
          </div>
          {/* Lower half anchored cleanly, leaving a razor-sharp 6% cut through every letter */}
          <div style={{
            ...shared,
            position: 'absolute',
            inset: 0,
            clipPath: 'inset(54% 0 0 0)',
          }}>
            {upper}
          </div>
        </div>
      );
    }

    // Join 3: One letter reversed out of a bold solid architectural block
    if (j === 3) {
      const fSpec = FONTS[6]; // Montserrat 900
      const maxH = Math.min(availH * 0.60, unit * (isPortrait ? 0.34 : 0.46));
      const fs = fitFontSize(upper, fSpec, availW * 0.92, maxH);
      const ls = shortBonusLs(upper, 0.03, fSpec, availW * 0.92, maxH);
      // Reverse the first letter (or middle letter for longer names on odd seeds)
      const revIdx = (chars.length >= 6 && (cutIndex % 2 === 1)) ? Math.floor(chars.length / 2) : 0;
      const before = upper.slice(0, revIdx);
      const revCh = upper[revIdx];
      const after = upper.slice(revIdx + 1);
      const blockCol = acc2 && acc2 !== bg ? acc2 : fg;
      const textStyle = {
        fontFamily: 'Montserrat, sans-serif',
        fontWeight: 900,
        fontSize: fs,
        color: fg,
        letterSpacing: `${ls}em`,
        lineHeight: 0.88,
        whiteSpace: 'nowrap',
      };
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: Math.max(6, Math.round(fs * 0.04)) }}>
          {before ? <span style={textStyle}>{before}</span> : null}
          <div style={{
            background: blockCol,
            color: bg,
            padding: `${Math.round(fs * 0.06)}px ${Math.round(fs * 0.14)}px`,
            fontFamily: 'Montserrat, sans-serif',
            fontWeight: 900,
            fontSize: fs,
            lineHeight: 0.88,
            display: 'inline-flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}>
            {revCh}
          </div>
          {after ? <span style={textStyle}>{after}</span> : null}
        </div>
      );
    }

    // Join 4: Stacked halves of the word locked into a width-matched architectural monolith + vertical pillar emblem
    if (j === 4) {
      const topWord = partA.toUpperCase();
      const botWord = (partB || getSub(5)).toUpperCase();
      const fSpec = FONTS[6]; // Montserrat 900 wide geometric italic
      const pillarH = Math.min(availH * 0.70, unit * (isPortrait ? 0.36 : 0.54));
      const pillarW = Math.round(pillarH * 0.72);
      const gapPx = Math.round(unit * 0.034);
      const textAreaW = Math.max(200, availW - pillarW - gapPx);
      const maxRowH = Math.round(pillarH * 0.52);
      const fsA = fitFontSize(topWord, fSpec, textAreaW, maxRowH);
      const fsB = fitFontSize(botWord, fSpec, textAreaW, maxRowH);
      // Clamp ratio between halves so 3-letter names ("AR" / "C") stay well-proportioned
      const clampedFsB = Math.min(Math.round(fsA * 1.25), Math.max(Math.round(fsA * 0.82), fsB));
      const clampedFsA = Math.min(Math.round(clampedFsB * 1.25), fsA);
      const sharedRow = {
        fontFamily: 'Montserrat, sans-serif',
        fontWeight: 900,
        fontStyle: 'italic',
        color: fg,
        lineHeight: 0.88,
        letterSpacing: '0.02em',
        whiteSpace: 'nowrap',
      };
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('rising-bars', pillarH, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-start', gap: Math.round(unit * 0.012) }}>
            <div style={{ ...sharedRow, fontSize: clampedFsA }}>{topWord}</div>
            <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(unit * 0.02) }}>
              <div style={{ ...sharedRow, fontSize: clampedFsB }}>{botWord}</div>
              {botWord.length <= 2 ? (
                <div style={{
                  height: Math.round(clampedFsB * 0.20),
                  width: Math.round(textAreaW * 0.35),
                  background: acc2 && acc2 !== bg ? acc2 : fg,
                }} />
              ) : null}
            </div>
          </div>
        </div>
      );
    }

    // Join 5: Letters stepping up progressively in size along a shared baseline + tapered wedge underline
    if (j === 5) {
      const n = Math.max(2, chars.length);
      const fSpec = FONTS[2]; // Archivo Black
      // Compute normalized total weighted width across stepped scales (0.62 -> 1.28)
      let scaledWeight = 0;
      const scales = chars.map((ch, idx) => {
        const u = n > 1 ? idx / (n - 1) : 1;
        const sc = 0.62 + 0.66 * u;
        const cw = ch === ' ' ? 0.36 : ('IJ'.includes(ch) ? 0.58 : ('MW'.includes(ch) ? 1.28 : 0.96));
        scaledWeight += cw * sc;
        return sc;
      });
      const maxBaseH = Math.min(availH * 0.50, unit * (isPortrait ? 0.28 : 0.38));
      const baseFs = Math.round(Math.max(26, Math.min(maxBaseH, availW / (scaledWeight * (fSpec.cr + 0.02)))));
      const ruleH = Math.max(10, Math.round(baseFs * 0.14));
      return (
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch' }}>
          <div style={{ display: 'flex', alignItems: 'baseline', justifyContent: 'center' }}>
            {chars.map((ch, idx) => (
              <span key={idx} style={{
                fontFamily: 'Archivo Black, sans-serif',
                fontSize: Math.round(baseFs * scales[idx]),
                color: (idx === chars.length - 1 && acc2 && acc2 !== bg) ? acc2 : fg,
                lineHeight: 0.84,
                letterSpacing: '-0.02em',
                whiteSpace: 'pre',
              }}>
                {ch}
              </span>
            ))}
          </div>
          {/* Ascending wedge rule echoing the stepped letter crescendo */}
          <div style={{
            width: '100%',
            height: ruleH,
            marginTop: Math.round(unit * 0.014),
            background: fg,
            clipPath: 'polygon(0% 72%, 100% 0%, 100% 100%, 0% 100%)',
          }} />
        </div>
      );
    }

    // Join 6: Individual solid boxed letter tiles spanning ~88% of frame width
    const visibleChars = chars.filter((ch) => ch !== ' ');
    const count = Math.max(2, visibleChars.length);
    const tileGap = Math.max(6, Math.round(availW * 0.008));
    const maxTileH = Math.min(availH * 0.54, unit * (isPortrait ? 0.28 : 0.40));
    const tileW = Math.round(Math.min(maxTileH * 0.92, (availW - tileGap * (count - 1)) / count));
    const tileH = Math.round(Math.min(maxTileH, tileW * 1.18));
    const tileFs = Math.round(tileH * 0.72);
    return (
      <div style={{ display: 'flex', alignItems: 'center', gap: tileGap }}>
        {visibleChars.map((ch, idx) => (
          <div key={idx} style={{
            width: tileW,
            height: tileH,
            background: fg,
            color: bg,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            fontFamily: 'Space Grotesk, sans-serif',
            fontWeight: 700,
            fontSize: tileFs,
            lineHeight: 1.0,
          }}>
            {ch}
          </div>
        ))}
      </div>
    );
  };

  // ============================================================================
  // HAND-TUNED HERO MARKS (0..12) — calibrated to ~88% frame width
  // ============================================================================
  const renderHero = (heroId, fg, bg, acc2) => {
    // Hero 0: Opening monochrome archival plaque
    if (heroId === 0) {
      const boxW = Math.min(availW, unit * (isPortrait ? 0.88 : 1.02));
      const fs = fitFontSize(rawName, FONTS[11], boxW * 0.88, Math.min(availH * 0.30, unit * 0.14));
      const subStr0 = getSub(13).split(',')[0];
      const subFs = fitSubFs(subStr0, Math.max(20, Math.round(fs * 0.56)), boxW * 0.90, 0.96);
      return (
        <div style={{
          background: fg,
          color: bg,
          padding: `${Math.round(unit * 0.026)}px ${Math.round(unit * 0.044)}px`,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: Math.round(unit * 0.010),
          width: boxW,
          boxSizing: 'border-box',
        }}>
          {renderEmblem('ripple', Math.round(unit * 0.13), bg, fg)}
          <div style={{
            fontFamily: 'Space Grotesk, sans-serif',
            fontWeight: 700,
            fontSize: fs,
            letterSpacing: '0.16em',
            textTransform: 'uppercase',
            lineHeight: 1.0,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
          <div style={{
            fontFamily: 'Space Grotesk, sans-serif',
            fontWeight: 500,
            fontSize: subFs,
            letterSpacing: '0.26em',
            textTransform: 'uppercase',
            lineHeight: 1.05,
            whiteSpace: 'nowrap',
          }}>
            {getSub(13).split(',')[0]}
          </div>
        </div>
      );
    }

    // Hero 1: Venetian horizontal scanline heavy wordmark
    if (heroId === 1) {
      const maxH = Math.min(availH * 0.68, unit * (isPortrait ? 0.36 : 0.54));
      const fs = fitFontSize(rawName, FONTS[2], availW, maxH);
      const ls = shortBonusLs(rawName, -0.02, FONTS[2], availW, maxH);
      const stripeH = Math.max(6, Math.round(fs * 0.048));
      return (
        <div style={{ position: 'relative', display: 'inline-block' }}>
          <div style={{
            fontFamily: 'Archivo Black, sans-serif',
            fontWeight: 400,
            fontSize: fs,
            color: fg,
            textTransform: 'uppercase',
            letterSpacing: `${ls}em`,
            lineHeight: 0.90,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
          <div style={{
            position: 'absolute',
            inset: 0,
            backgroundImage: `repeating-linear-gradient(180deg, transparent 0px, transparent ${stripeH}px, ${bg} ${stripeH}px, ${bg} ${stripeH * 1.75}px)`,
            pointerEvents: 'none',
          }} />
        </div>
      );
    }

    // Hero 2: Double-outline ultra-tall condensed wordmark
    if (heroId === 2) {
      const maxH = Math.min(availH * 0.78, unit * (isPortrait ? 0.44 : 0.66));
      const fs = fitFontSize(rawName, FONTS[0], availW, maxH);
      const ls = shortBonusLs(rawName, 0.02, FONTS[0], availW, maxH);
      const sw = Math.max(5, Math.round(fs * 0.023));
      return (
        <div style={{ position: 'relative', display: 'inline-block' }}>
          <div style={{
            fontFamily: 'Anton, sans-serif',
            fontWeight: 400,
            fontSize: fs,
            color: 'transparent',
            WebkitTextStroke: `${sw}px ${fg}`,
            textTransform: 'uppercase',
            letterSpacing: `${ls}em`,
            lineHeight: 0.90,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
        </div>
      );
    }

    // Hero 3: Sunrise badge + heavy grotesque + small italic company line
    if (heroId === 3) {
      const badgeSz = Math.round(unit * (isPortrait ? 0.22 : 0.35));
      const gapPx = Math.round(unit * 0.032);
      const textMaxW = availW - badgeSz - gapPx;
      const maxH = Math.min(availH * 0.56, unit * (isPortrait ? 0.32 : 0.44));
      const fs = fitFontSize(rawName, FONTS[2], textMaxW, maxH);
      const ls = shortBonusLs(rawName, -0.025, FONTS[2], textMaxW, maxH);
      const subFs = fitSubFs(getSub(0), Math.max(22, Math.round(fs * 0.165)), textMaxW, 0.62);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('sunrise', badgeSz, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-start' }}>
            <div style={{
              fontFamily: 'Archivo Black, sans-serif',
              fontSize: fs,
              color: fg,
              textTransform: 'uppercase',
              letterSpacing: `${ls}em`,
              lineHeight: 0.88,
              whiteSpace: 'nowrap',
            }}>
              {rawName}
            </div>
            <div style={{
              fontFamily: 'Montserrat, sans-serif',
              fontWeight: 700,
              fontStyle: 'italic',
              fontSize: subFs,
              color: fg,
              letterSpacing: '0.02em',
              marginTop: Math.round(unit * 0.010),
              alignSelf: 'flex-end',
              whiteSpace: 'nowrap',
            }}>
              {getSub(0)}
            </div>
          </div>
        </div>
      );
    }

    // Hero 4: Stacked sheets + double-compartment corporate box
    if (heroId === 4) {
      const boxW = availW;
      const embSz = Math.round(unit * (isPortrait ? 0.22 : 0.34));
      const gapPx = Math.round(unit * 0.020);
      const rightW = boxW - embSz - gapPx;
      const fs = fitFontSize(hyphenName, FONTS[6], rightW * 0.90, unit * (isPortrait ? 0.20 : 0.25));
      const subFs = fitSubFs(getSub(1), Math.max(22, Math.round(fs * 0.32)), Math.max(120, rightW - Math.round(unit * 0.065)), 1.18);
      const borderW = Math.max(6, Math.round(unit * 0.0085));
      return (
        <div style={{ display: 'flex', alignItems: 'stretch', gap: gapPx, width: boxW, justifyContent: 'center' }}>
          {renderEmblem('sheets', embSz, fg, bg)}
          <div style={{
            flex: 1,
            display: 'flex',
            flexDirection: 'column',
            border: `${borderW}px solid ${fg}`,
            justifyContent: 'space-between',
          }}>
            <div style={{
              background: fg,
              color: bg,
              padding: `${Math.round(unit * 0.014)}px ${Math.round(unit * 0.028)}px`,
              fontFamily: 'Montserrat, sans-serif',
              fontWeight: 900,
              fontSize: fs,
              textTransform: 'uppercase',
              letterSpacing: '0.06em',
              textAlign: 'center',
              lineHeight: 1.0,
              whiteSpace: 'nowrap',
            }}>
              {hyphenName}
            </div>
            <div style={{
              background: bg,
              color: fg,
              padding: `${Math.round(unit * 0.014)}px ${Math.round(unit * 0.024)}px`,
              fontFamily: 'Montserrat, sans-serif',
              fontWeight: 900,
              fontSize: subFs,
              textTransform: 'uppercase',
              letterSpacing: '0.42em',
              textAlign: 'center',
              lineHeight: 1.0,
              whiteSpace: 'nowrap',
            }}>
              {getSub(1)}
            </div>
          </div>
        </div>
      );
    }

    // Hero 5: Aero wedge speed-bar italic lockup
    if (heroId === 5) {
      const wedgeW = availW;
      const maxH = Math.min(availH * 0.42, unit * (isPortrait ? 0.28 : 0.34));
      const fs = Math.min(
        fitFontSize(rawName, FONTS[7], wedgeW * 0.90, maxH),
        fitFontSize(rawName, { ...FONTS[7], tr: 'uppercase', cr: 0.77, ls: 0.03 }, width * 0.96, maxH)
      );
      const barH = Math.max(36, Math.round(fs * 0.30));
      const subFs5 = fitSubFs(getSub(2), Math.max(18, Math.round(barH * 0.62)), wedgeW * 0.84, 0.95);
      return (
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', width: wedgeW }}>
          <div style={{
            width: '96%',
            height: barH,
            background: fg,
            clipPath: 'polygon(4% 0%, 96% 0%, 100% 100%, 0% 100%)',
            borderRadius: `${barH}px ${barH}px 0 0`,
          }} />
          <div style={{
            fontFamily: 'Montserrat, sans-serif',
            fontWeight: 900,
            fontStyle: 'italic',
            fontSize: fs,
            color: fg,
            textTransform: 'uppercase',
            letterSpacing: '0.03em',
            lineHeight: 1.02,
            margin: `${Math.round(unit * 0.010)}px 0`,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
          <div style={{
            width: '96%',
            height: barH,
            background: fg,
            clipPath: 'polygon(0% 0%, 100% 0%, 92% 100%, 2% 100%)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}>
            <span style={{
              fontFamily: 'Montserrat, sans-serif',
              fontWeight: 900,
              fontStyle: 'italic',
              fontSize: subFs5,
              color: bg,
              letterSpacing: '0.20em',
            }}>
              {getSub(2)}
            </span>
          </div>
        </div>
      );
    }

    // Hero 6: Diamond monogram + lowercase geometric sans + ultra-wide tracked small print
    if (heroId === 6) {
      const badgeSz = Math.round(unit * (isPortrait ? 0.24 : 0.37));
      const gapPx = Math.round(unit * 0.036);
      const textMaxW = availW - badgeSz - gapPx;
      const maxH = Math.min(availH * 0.56, unit * (isPortrait ? 0.32 : 0.44));
      const fs = fitFontSize(rawName, FONTS[5], textMaxW, maxH);
      const subFs = fitSubFs(getSub(3), Math.max(22, Math.round(fs * 0.175)), textMaxW, 1.12);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('diamond-mono', badgeSz, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch' }}>
            <div style={{
              fontFamily: 'Inter Tight, sans-serif',
              fontWeight: 800,
              fontSize: fs,
              color: fg,
              textTransform: 'lowercase',
              letterSpacing: '-0.04em',
              lineHeight: 0.92,
              whiteSpace: 'nowrap',
            }}>
              {rawName}
            </div>
            <div style={{
              fontFamily: 'Space Grotesk, sans-serif',
              fontWeight: 700,
              fontSize: subFs,
              color: fg,
              textTransform: 'lowercase',
              letterSpacing: '0.46em',
              marginTop: Math.round(fs * 0.12),
              paddingLeft: Math.round(fs * 0.04),
              whiteSpace: 'nowrap',
            }}>
              {getSub(3).toLowerCase()}
            </div>
          </div>
        </div>
      );
    }

    // Hero 7: Concentric Hi-Fi Stadium rings
    if (heroId === 7) {
      const label = `${rawName.toUpperCase()} ${getSub(8).split(' ')[0].toUpperCase()}`;
      const fs = fitFontSize(label, FONTS[10], availW * 0.82, unit * (isPortrait ? 0.24 : 0.28));
      const padX = Math.round(unit * 0.075);
      const padY = Math.round(unit * 0.036);
      const ringW = Math.max(5, Math.round(unit * 0.0075));
      const ringGap = Math.max(6, Math.round(unit * 0.010));
      return (
        <div style={{ border: `${ringW}px solid ${fg}`, borderRadius: 999, padding: ringGap, display: 'inline-flex' }}>
          <div style={{ border: `${ringW}px solid ${fg}`, borderRadius: 999, padding: ringGap, display: 'inline-flex' }}>
            <div style={{ border: `${ringW}px solid ${fg}`, borderRadius: 999, padding: ringGap, display: 'inline-flex' }}>
              <div style={{
                background: fg,
                color: bg,
                borderRadius: 999,
                padding: `${padY}px ${padX}px`,
                fontFamily: 'Barlow Condensed, sans-serif',
                fontWeight: 800,
                fontSize: fs,
                letterSpacing: '0.04em',
                lineHeight: 0.94,
                whiteSpace: 'nowrap',
              }}>
                {label}
              </div>
            </div>
          </div>
        </div>
      );
    }

    // Hero 8: Blueprint registration box + script italic + micro spec
    if (heroId === 8) {
      const boxW = availW * 0.98;
      const boxH = Math.round(unit * (isPortrait ? 0.30 : 0.42));
      const fs = fitFontSize(rawName, FONTS[30], boxW * 0.68, boxH * 0.78);
      const lineW = Math.max(4, Math.round(unit * 0.005));
      const dotR = Math.round(unit * 0.040);
      return (
        <div style={{
          position: 'relative',
          width: boxW,
          height: boxH,
          border: `${lineW}px solid ${fg}`,
          boxShadow: `6px 6px 0 ${acc2}`,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: 'center',
        }}>
          <div style={{ position: 'absolute', left: '14%', top: 0, bottom: 0, width: lineW, background: fg }} />
          <div style={{ position: 'absolute', right: '14%', top: 0, bottom: 0, width: lineW, background: fg }} />
          <div style={{
            position: 'absolute', left: '7%', top: '50%', width: dotR, height: dotR,
            borderRadius: '50%', border: `${lineW}px solid ${fg}`, transform: 'translate(-50%, -50%)',
          }} />
          <div style={{
            position: 'absolute', right: '7%', top: '50%', width: dotR, height: dotR,
            borderRadius: '50%', border: `${lineW}px solid ${fg}`, transform: 'translate(50%, -50%)',
          }} />
          <div style={{
            fontFamily: 'Pacifico, cursive',
            fontSize: fs,
            color: fg,
            lineHeight: 1.0,
            textShadow: `6px 6px 0 ${acc2}`,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
          <div style={{
            fontFamily: 'JetBrains Mono, monospace',
            fontWeight: 700,
            fontSize: fitSubFs(getSub(3), Math.max(22, Math.round(unit * 0.032)), boxW * 0.68, 1.04),
            color: fg,
            letterSpacing: '0.32em',
            marginTop: Math.round(unit * 0.024),
            textTransform: 'uppercase',
            whiteSpace: 'nowrap',
          }}>
            {getSub(3)}
          </div>
        </div>
      );
    }

    // Hero 9: Aperture Optics disc + geometric heavy wordmark
    if (heroId === 9) {
      const badgeSz = Math.round(unit * (isPortrait ? 0.22 : 0.36));
      const gapPx = Math.round(unit * 0.036);
      const textMaxW = availW - badgeSz - gapPx;
      const maxH = Math.min(availH * 0.50, unit * (isPortrait ? 0.30 : 0.40));
      const fs = fitFontSize(rawName, FONTS[6], textMaxW, maxH);
      const ls = shortBonusLs(rawName, 0.03, FONTS[6], textMaxW, maxH);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('aperture', badgeSz, fg, bg)}
          <div style={{
            fontFamily: 'Montserrat, sans-serif',
            fontWeight: 900,
            fontSize: fs,
            color: fg,
            textTransform: 'uppercase',
            letterSpacing: `${ls}em`,
            lineHeight: 0.94,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
        </div>
      );
    }

    // Hero 10: Sprocket Filmstrip rail
    if (heroId === 10) {
      const fs = fitFontSize(rawName, FONTS[33], availW * 0.90, unit * (isPortrait ? 0.30 : 0.36));
      const sprockets = Array.from({ length: 20 }, (_, i) => i);
      const holeW = Math.round(unit * 0.026);
      const holeH = Math.round(unit * 0.022);
      return (
        <div style={{
          background: fg,
          color: bg,
          width: availW,
          padding: `${Math.round(unit * 0.020)}px ${Math.round(unit * 0.040)}px`,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: Math.round(unit * 0.016),
          boxSizing: 'border-box',
        }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%' }}>
            {sprockets.map((k) => <div key={k} style={{ width: holeW, height: holeH, background: bg, borderRadius: 2 }} />)}
          </div>
          <div style={{
            fontFamily: 'Bungee, sans-serif',
            fontSize: fs,
            color: bg,
            letterSpacing: '0.04em',
            lineHeight: 0.94,
            whiteSpace: 'nowrap',
          }}>
            {rawName.toUpperCase()}
          </div>
          <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%' }}>
            {sprockets.map((k) => <div key={k} style={{ width: holeW, height: holeH, background: bg, borderRadius: 2 }} />)}
          </div>
        </div>
      );
    }

    // Hero 11: Ribbon monogram + tall grotesque + wide small print
    if (heroId === 11) {
      const badgeSz = Math.round(unit * (isPortrait ? 0.22 : 0.34));
      const gapPx = Math.round(unit * 0.032);
      const fs = fitFontSize(rawName, FONTS[10], availW - badgeSz - gapPx, unit * (isPortrait ? 0.34 : 0.48));
      const subFs = fitSubFs(getSub(3), Math.max(22, Math.round(fs * 0.165)), availW - badgeSz - gapPx, 1.12);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('ribbon-mono', badgeSz, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-start' }}>
            <div style={{
              fontFamily: 'Barlow Condensed, sans-serif',
              fontWeight: 700,
              fontSize: fs,
              color: fg,
              textTransform: 'lowercase',
              letterSpacing: '-0.01em',
              lineHeight: 0.92,
              whiteSpace: 'nowrap',
            }}>
              {rawName}
            </div>
            <div style={{
              fontFamily: 'Space Grotesk, sans-serif',
              fontWeight: 500,
              fontSize: subFs,
              color: fg,
              textTransform: 'lowercase',
              letterSpacing: '0.50em',
              marginTop: Math.round(fs * 0.12),
              whiteSpace: 'nowrap',
            }}>
              {getSub(3).toLowerCase()}
            </div>
          </div>
        </div>
      );
    }

    // Hero 12: Crisp stark heavy wordmark pop
    const maxH12 = Math.min(availH * 0.72, unit * (isPortrait ? 0.38 : 0.56));
    const fs12 = fitFontSize(rawName, FONTS[0], availW, maxH12);
    const ls12 = shortBonusLs(rawName, 0.015, FONTS[0], availW, maxH12);
    return (
      <div style={{
        fontFamily: 'Anton, sans-serif',
        fontSize: fs12,
        color: fg,
        textTransform: 'uppercase',
        letterSpacing: `${ls12}em`,
        lineHeight: 0.90,
        whiteSpace: 'nowrap',
      }}>
        {rawName}
      </div>
    );
  };

  // ============================================================================
  // PROCEDURAL ENGINE: 34 Google Fonts x 18 badge/frame constructions (~88% width)
  // ============================================================================
  const renderGenerated = (fontIdx, badgeIdx, fg, bg, acc2, isOutline) => {
    const fSpec = FONTS[Math.abs(fontIdx) % FONTS.length];
    const b = Math.abs(badgeIdx) % 18;
    const displayText = applyCase(rawName, fSpec.tr);
    const sub = getSub(active.subIdx != null ? active.subIdx : (fontIdx + badgeIdx));
    const maxW = availW;

    const baseTextStyle = (fs, targetW, maxH) => {
      const ls = shortBonusLs(displayText, fSpec.ls, fSpec, targetW || maxW, maxH || fs);
      return {
        fontFamily: `"${fSpec.fam}", sans-serif`,
        fontWeight: fSpec.wt,
        fontStyle: fSpec.st,
        fontSize: fs,
        letterSpacing: `${ls}em`,
        lineHeight: 0.92,
        whiteSpace: 'nowrap',
        color: isOutline ? 'transparent' : fg,
        WebkitTextStroke: isOutline ? `${Math.max(4, Math.round(fs * 0.024))}px ${fg}` : undefined,
      };
    };

    // 0: Sunrise badge + lockup
    if (b === 0) {
      const sz = Math.round(unit * (isPortrait ? 0.21 : 0.34));
      const gapPx = Math.round(unit * 0.032);
      const tw = maxW - sz - gapPx;
      const mh = Math.min(availH * 0.56, unit * (isPortrait ? 0.30 : 0.44));
      const fs = fitFontSize(displayText, fSpec, tw, mh);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('sunrise', sz, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            <div style={baseTextStyle(fs, tw, mh)}>{displayText}</div>
            <div style={{
              fontFamily: 'Space Grotesk, sans-serif', fontWeight: 700, fontSize: fitSubFs(sub, Math.max(18, Math.round(fs * 0.16)), tw, 0.80),
              color: fg, letterSpacing: '0.14em', marginTop: 8, textTransform: 'uppercase',
            }}>{sub}</div>
          </div>
        </div>
      );
    }

    // 1: Framed corporate box with bottom rule & smallprint
    if (b === 1) {
      const mh = Math.min(availH * 0.52, unit * (isPortrait ? 0.30 : 0.42));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.90, mh);
      const bw = Math.max(6, Math.round(unit * 0.009));
      return (
        <div style={{
          border: `${bw}px solid ${fg}`,
          minWidth: Math.round(maxW * 0.92),
          maxWidth: maxW,
          padding: `${Math.round(unit * 0.026)}px ${Math.round(unit * 0.044)}px`,
          display: 'flex', flexDirection: 'column', alignItems: 'center', boxSizing: 'border-box',
        }}>
          <div style={baseTextStyle(fs, maxW * 0.90, mh)}>{displayText}</div>
          <div style={{ width: '100%', height: Math.max(3, bw - 2), background: fg, margin: `${Math.round(unit * 0.016)}px 0` }} />
          <div style={{
            fontFamily: 'JetBrains Mono, monospace', fontWeight: 700, fontSize: fitSubFs(sub, Math.max(18, Math.round(unit * 0.028)), maxW * 0.88, 0.96),
            color: fg, letterSpacing: '0.28em', textTransform: 'uppercase',
          }}>{sub}</div>
        </div>
      );
    }

    // 2: Heavy Swiss double-rule horizontal bars
    if (b === 2) {
      const mh = Math.min(availH * 0.52, unit * (isPortrait ? 0.30 : 0.44));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.96, mh);
      const barH = Math.max(22, Math.round(unit * 0.036));
      return (
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch', minWidth: Math.round(maxW * 0.94), maxWidth: maxW }}>
          <div style={{ height: barH, background: fg, marginBottom: Math.round(unit * 0.018) }} />
          <div style={{ ...baseTextStyle(fs, maxW * 0.96, mh), textAlign: 'center' }}>{displayText}</div>
          <div style={{ height: barH, background: fg, marginTop: Math.round(unit * 0.018) }} />
          <div style={{
            fontFamily: 'Inter Tight, sans-serif', fontWeight: 700, fontSize: fitSubFs(sub, Math.max(22, Math.round(unit * 0.038)), maxW * 0.94, 0.64),
            color: fg, letterSpacing: '0.04em', marginTop: Math.round(unit * 0.016),
          }}>{sub}</div>
        </div>
      );
    }

    // 3: Speed bars left + slanted italic wordmark
    if (b === 3) {
      const barsW = Math.round(unit * 0.16);
      const gapPx = Math.round(unit * 0.026);
      const tw = maxW - barsW - gapPx;
      const mh = Math.min(availH * 0.60, unit * (isPortrait ? 0.34 : 0.48));
      const fs = fitFontSize(displayText, fSpec, tw, mh);
      const bars = [1.0, 0.78, 0.56, 0.34];
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: Math.round(unit * 0.012), alignItems: 'flex-end' }}>
            {bars.map((w, idx) => (
              <div key={idx} style={{
                width: Math.round(barsW * w),
                height: Math.max(7, Math.round(unit * 0.015)),
                background: fg,
                transform: 'skewX(-16deg)',
              }} />
            ))}
          </div>
          <div style={{ ...baseTextStyle(fs, tw, mh), transform: 'skewX(-8deg)' }}>{displayText}</div>
        </div>
      );
    }

    // 4: Circle monogram + lowercase wordmark
    if (b === 4) {
      const sz = Math.round(unit * (isPortrait ? 0.22 : 0.35));
      const gapPx = Math.round(unit * 0.032);
      const tw = maxW - sz - gapPx;
      const mh = Math.min(availH * 0.58, unit * (isPortrait ? 0.32 : 0.46));
      const fs = fitFontSize(displayText, fSpec, tw, mh);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('diamond-mono', sz, fg, bg)}
          <div style={baseTextStyle(fs, tw, mh)}>{displayText}</div>
        </div>
      );
    }

    // 5: Aperture disc + wordmark
    if (b === 5) {
      const sz = Math.round(unit * (isPortrait ? 0.22 : 0.35));
      const gapPx = Math.round(unit * 0.032);
      const tw = maxW - sz - gapPx;
      const mh = Math.min(availH * 0.56, unit * (isPortrait ? 0.32 : 0.44));
      const fs = fitFontSize(displayText, fSpec, tw, mh);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('aperture', sz, fg, bg)}
          <div style={baseTextStyle(fs, tw, mh)}>{displayText}</div>
        </div>
      );
    }

    // 6: Square notched monogram + wordmark + tracked subline
    if (b === 6) {
      const sz = Math.round(unit * (isPortrait ? 0.22 : 0.35));
      const gapPx = Math.round(unit * 0.032);
      const tw = maxW - sz - gapPx;
      const mh = Math.min(availH * 0.54, unit * (isPortrait ? 0.32 : 0.44));
      const fs = fitFontSize(displayText, fSpec, tw, mh);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('ribbon-mono', sz, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            <div style={baseTextStyle(fs, tw, mh)}>{displayText}</div>
            <div style={{
              fontFamily: 'Space Grotesk, sans-serif', fontWeight: 500, fontSize: fitSubFs(sub, Math.max(20, Math.round(fs * 0.17)), tw, 1.02),
              color: fg, letterSpacing: '0.38em', marginTop: Math.round(fs * 0.12),
            }}>{sub.toLowerCase()}</div>
          </div>
        </div>
      );
    }

    // 7: Oval stamp badge
    if (b === 7) {
      const mh = Math.min(availH * 0.48, unit * (isPortrait ? 0.28 : 0.38));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.78, mh);
      const bw = Math.max(6, Math.round(unit * 0.009));
      return (
        <div style={{
          border: `${bw}px solid ${fg}`,
          borderRadius: '50% / 44%',
          padding: Math.round(unit * 0.016),
          minWidth: Math.round(maxW * 0.90),
          display: 'flex', justifyContent: 'center', boxSizing: 'border-box',
        }}>
          <div style={{
            background: fg,
            color: bg,
            borderRadius: '50% / 44%',
            width: '100%',
            padding: `${Math.round(unit * 0.048)}px ${Math.round(unit * 0.085)}px`,
            fontFamily: `"${fSpec.fam}", sans-serif`,
            fontWeight: fSpec.wt,
            fontStyle: fSpec.st,
            fontSize: fs,
            letterSpacing: `${fSpec.ls}em`,
            textAlign: 'center',
            lineHeight: 0.94,
            whiteSpace: 'nowrap',
            boxSizing: 'border-box',
          }}>
            {displayText}
          </div>
        </div>
      );
    }

    // 8: Triad prism mark + two-line stacked electronics lockup
    if (b === 8) {
      const sz = Math.round(unit * (isPortrait ? 0.22 : 0.35));
      const gapPx = Math.round(unit * 0.032);
      const tw = maxW - sz - gapPx;
      const fs = fitFontSize(displayText, fSpec, tw, unit * (isPortrait ? 0.24 : 0.28));
      const subText8 = getSub(4);
      const subFs = fitFontSize(subText8, FONTS[2], tw, Math.max(24, Math.round(fs * 0.72)));
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('triad', sz, fg, bg)}
          <div style={{ display: 'flex', flexDirection: 'column', gap: Math.round(unit * 0.008) }}>
            <div style={baseTextStyle(fs, tw, fs)}>{displayText}</div>
            <div style={{
              fontFamily: 'Archivo Black, sans-serif', fontSize: subFs,
              color: fg, textTransform: 'uppercase', letterSpacing: '0.03em', lineHeight: 0.94, whiteSpace: 'nowrap',
            }}>{subText8}</div>
          </div>
        </div>
      );
    }

    // 9: Tall bracket initial ( P ) + bold tracked wordmark
    if (b === 9) {
      const mh = Math.min(availH * 0.56, unit * (isPortrait ? 0.30 : 0.44));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.76, mh);
      const initFs = Math.round(fs * 1.12);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(unit * 0.030) }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(unit * 0.008) }}>
            <div style={{ width: Math.round(unit * 0.028), height: initFs * 0.90, borderLeft: `${Math.max(8, Math.round(unit * 0.013))}px solid ${fg}`, borderRadius: '50% 0 0 50%' }} />
            <div style={{ fontFamily: 'Anton, sans-serif', fontSize: initFs, color: fg, lineHeight: 0.85 }}>{initial1}</div>
            <div style={{ width: Math.round(unit * 0.028), height: initFs * 0.90, borderRight: `${Math.max(8, Math.round(unit * 0.013))}px solid ${fg}`, borderRadius: '0 50% 50% 0' }} />
          </div>
          <div style={baseTextStyle(fs, maxW * 0.76, mh)}>{displayText}</div>
        </div>
      );
    }

    // 10: Inverted solid badge plaque
    if (b === 10) {
      const mh = Math.min(availH * 0.58, unit * (isPortrait ? 0.32 : 0.46));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.90, mh);
      return (
        <div style={{
          background: fg,
          color: bg,
          minWidth: Math.round(maxW * 0.92),
          maxWidth: maxW,
          padding: `${Math.round(unit * 0.024)}px ${Math.round(unit * 0.045)}px`,
          fontFamily: `"${fSpec.fam}", sans-serif`,
          fontWeight: fSpec.wt,
          fontStyle: fSpec.st,
          fontSize: fs,
          letterSpacing: `${fSpec.ls}em`,
          textAlign: 'center',
          lineHeight: 0.94,
          whiteSpace: 'nowrap',
          boxSizing: 'border-box',
        }}>
          {displayText}
        </div>
      );
    }

    // 11: Split plaque (solid box + framed pill tag)
    if (b === 11) {
      const mh = Math.min(availH * 0.44, unit * (isPortrait ? 0.24 : 0.32));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.62, mh);
      const tagStr11 = getSub(5);
      const tagFs = fitSubFs(tagStr11, Math.max(22, Math.round(fs * 0.42)), maxW * 0.30, 0.78);
      const bw = Math.max(4, Math.round(unit * 0.006));
      return (
        <div style={{
          border: `${bw}px solid ${fg}`,
          minWidth: Math.round(maxW * 0.90),
          maxWidth: maxW,
          padding: Math.round(unit * 0.016),
          display: 'inline-flex', alignItems: 'center', justifyContent: 'space-between', gap: Math.round(unit * 0.024), boxSizing: 'border-box',
        }}>
          <div style={{
            flex: 1,
            background: fg, color: bg,
            padding: `${Math.round(unit * 0.016)}px ${Math.round(unit * 0.034)}px`,
            fontFamily: `"${fSpec.fam}", sans-serif`, fontWeight: fSpec.wt, fontSize: fs, textAlign: 'center', lineHeight: 0.94, whiteSpace: 'nowrap',
          }}>{displayText}</div>
          <div style={{
            border: `${bw}px solid ${fg}`, borderRadius: 999,
            padding: `${Math.round(unit * 0.016)}px ${Math.round(unit * 0.036)}px`,
            fontFamily: 'Space Grotesk, sans-serif', fontWeight: 700, fontSize: tagFs,
            color: fg, letterSpacing: '0.10em', textTransform: 'uppercase', whiteSpace: 'nowrap',
          }}>{getSub(5)}</div>
        </div>
      );
    }

    // 12: Octagon target mark + clean tracked sans
    if (b === 12) {
      const sz = Math.round(unit * (isPortrait ? 0.22 : 0.35));
      const gapPx = Math.round(unit * 0.034);
      const tw = maxW - sz - gapPx;
      const mh = Math.min(availH * 0.56, unit * (isPortrait ? 0.30 : 0.42));
      const fs = fitFontSize(displayText, fSpec, tw, mh);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: gapPx }}>
          {renderEmblem('target', sz, fg, bg)}
          <div style={baseTextStyle(fs, tw, mh)}>{displayText}</div>
        </div>
      );
    }

    // 13: Perforated sprocket rail header/footer
    if (b === 13) {
      const mh = Math.min(availH * 0.56, unit * (isPortrait ? 0.30 : 0.44));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.94, mh);
      const dots = Array.from({ length: 18 }, (_, k) => k);
      return (
        <div style={{
          width: Math.round(maxW * 0.96),
          borderTop: `${Math.round(unit * 0.010)}px solid ${fg}`,
          borderBottom: `${Math.round(unit * 0.010)}px solid ${fg}`,
          padding: `${Math.round(unit * 0.022)}px 0`,
          display: 'flex', flexDirection: 'column', alignItems: 'center', gap: Math.round(unit * 0.016),
        }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%' }}>
            {dots.map((k) => <div key={k} style={{ width: Math.round(unit * 0.022), height: Math.round(unit * 0.016), background: fg }} />)}
          </div>
          <div style={baseTextStyle(fs, maxW * 0.94, mh)}>{displayText}</div>
          <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%' }}>
            {dots.map((k) => <div key={k} style={{ width: Math.round(unit * 0.022), height: Math.round(unit * 0.016), background: fg }} />)}
          </div>
        </div>
      );
    }

    // 14: Diagonal slash split inside hairline frame (Italic / Bold)
    if (b === 14) {
      const sideW14 = isPortrait ? Math.max(120, (maxW - unit * 0.18) * 0.45) : maxW * 0.44;
      const fsA = fitFontSize(partA, FONTS[18], sideW14, unit * (isPortrait ? 0.26 : 0.34));
      const fsB = fitFontSize(partB || rawName, isPortrait ? { ...FONTS[6], ls: 0.08 } : FONTS[6], sideW14, unit * (isPortrait ? 0.22 : 0.28));
      const bw = Math.max(4, Math.round(unit * 0.0055));
      return (
        <div style={{
          border: `${bw}px solid ${fg}`,
          minWidth: Math.round(maxW * 0.90),
          maxWidth: maxW,
          padding: `${Math.round(unit * 0.028)}px ${Math.round(unit * 0.044)}px`,
          display: 'flex', alignItems: 'center', justifyContent: 'center', gap: Math.round(unit * 0.030), boxSizing: 'border-box',
        }}>
          <span style={{
            fontFamily: 'Playfair Display, serif', fontWeight: 900, fontStyle: 'italic',
            fontSize: fsA, color: fg, lineHeight: 0.94, whiteSpace: 'nowrap',
          }}>{partA}</span>
          <div style={{ width: bw, height: Math.round(fsA * 1.12), background: fg, transform: 'rotate(24deg)' }} />
          <span style={{
            fontFamily: 'Montserrat, sans-serif', fontWeight: 900,
            fontSize: fsB, color: fg, textTransform: 'uppercase', letterSpacing: '0.08em', lineHeight: 0.94, whiteSpace: 'nowrap',
          }}>{partB || getSub(5)}</span>
        </div>
      );
    }

    // 15: Two-tier corporate stacked + diagonal striped corner triangle
    if (b === 15) {
      const triSz = Math.round(unit * (isPortrait ? 0.20 : 0.30));
      const gapPx = Math.round(unit * 0.026);
      const tw = (maxW - triSz - gapPx) * 0.94;
      const fs = fitFontSize(displayText, fSpec, tw, unit * (isPortrait ? 0.22 : 0.28));
      const corpText = getSub(1).toUpperCase();
      const corpSpec = { fam: 'Playfair Display', wt: 900, st: 'normal', tr: 'uppercase', ls: 0.04, cr: 0.84 };
      const corpFs = fitFontSize(corpText, corpSpec, tw, Math.max(26, Math.round(fs * 0.66)));
      return (
        <div style={{ display: 'flex', alignItems: 'flex-end', gap: gapPx }}>
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-end' }}>
            <div style={baseTextStyle(fs, tw, fs)}>{displayText}</div>
            <div style={{
              fontFamily: 'Playfair Display, serif', fontWeight: 900, fontSize: corpFs,
              color: fg, textTransform: 'uppercase', letterSpacing: '0.04em', lineHeight: 0.98, whiteSpace: 'nowrap',
            }}>{corpText}</div>
          </div>
          <svg width={triSz} height={triSz} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
            <polygon points="100,10 100,100 10,100" fill={fg} />
            <line x1="28" y1="100" x2="100" y2="28" stroke={bg} style={{ strokeWidth: 7 }} />
            <line x1="54" y1="100" x2="100" y2="54" stroke={bg} style={{ strokeWidth: 7 }} />
            <line x1="78" y1="100" x2="100" y2="78" stroke={bg} style={{ strokeWidth: 7 }} />
          </svg>
        </div>
      );
    }

    // 16: Full-width stark typography + corner ® mark (monumental 88-92% width!)
    if (b === 16) {
      const mh = Math.min(availH * 0.74, unit * (isPortrait ? 0.42 : 0.60));
      const fs = fitFontSize(displayText, fSpec, maxW * 0.96, mh);
      return (
        <div style={{ display: 'inline-flex', alignItems: 'flex-start', gap: Math.round(unit * 0.008) }}>
          <div style={baseTextStyle(fs, maxW * 0.96, mh)}>{displayText}</div>
          <span style={{
            fontFamily: 'Space Grotesk, sans-serif', fontWeight: 700,
            fontSize: Math.max(20, Math.round(fs * 0.14)), color: fg, marginTop: Math.round(fs * 0.06),
          }}>®</span>
        </div>
      );
    }

    // 17: Heavy architectural underline bar + tucked italic subline
    const mh17 = Math.min(availH * 0.58, unit * (isPortrait ? 0.34 : 0.46));
    const fs17 = fitFontSize(displayText, fSpec, maxW * 0.96, mh17);
    const barH17 = Math.max(16, Math.round(fs17 * 0.13));
    const shortSub17 = sub.length > 18 ? `${getSub(3)}, inc.` : sub;
    return (
      <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch' }}>
        <div style={baseTextStyle(fs17, maxW * 0.96, mh17)}>{displayText}</div>
        <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(unit * 0.024), marginTop: Math.round(unit * 0.014) }}>
          <div style={{ flex: 1, minWidth: '38%', height: barH17, background: fg }} />
          <div style={{
            fontFamily: 'Montserrat, sans-serif', fontWeight: 900, fontStyle: 'italic',
            fontSize: fitSubFs(shortSub17, Math.max(20, Math.round(fs17 * 0.165)), maxW * 0.56, 0.66), color: fg, whiteSpace: 'nowrap',
          }}>{shortSub17}</div>
        </div>
      </div>
    );
  };

  // Render Swiss Catalog Index Card
  const renderCatalogCard = (fg, bg) => {
    const escName = rawName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const subClean = getSub(active.subIdx || 11).replace(new RegExp(escName, 'ig'), '').trim();
    const label = subClean ? `${rawName} ${subClean}` : rawName;
    const numStr = String(active.catalogNum || 112);
    const baseFs = Math.round(unit * (isPortrait ? 0.062 : 0.058));
    const padX = Math.round(width * 0.045);
    const availCatW = width - padX * 2 - Math.round(baseFs * 1.2);
    const estCatChars = label.length + numStr.length + 2;
    const fs = Math.max(20, Math.min(baseFs, Math.floor(availCatW / Math.max(1, estCatChars * 0.48))));
    return (
      <div style={{
        position: 'relative',
        width: '100%',
        height: '100%',
        background: bg,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        padding: `0 ${padX}px`,
        boxSizing: 'border-box',
        overflow: 'hidden',
      }}>
        <div style={{
          fontFamily: 'Barlow Condensed, sans-serif',
          fontWeight: 700,
          fontSize: fs,
          color: fg,
          letterSpacing: '0.01em',
          whiteSpace: 'nowrap',
        }}>
          {label}
        </div>
        <div style={{
          fontFamily: 'Barlow Condensed, sans-serif',
          fontWeight: 700,
          fontSize: fs,
          color: fg,
          letterSpacing: '0.03em',
        }}>
          {numStr}
        </div>
        {treatment === 'print' ? (
          <div style={{
            position: 'absolute',
            inset: 0,
            pointerEvents: 'none',
            opacity: bg === BK ? 0.14 : 0.16,
            mixBlendMode: bg === BK ? 'screen' : 'overlay',
            filter: `url(#${grainFilterId})`,
            background: '#808080',
          }} />
        ) : null}
      </div>
    );
  };

  // Pure black breath frame
  if (active.kind === 'black') {
    return <div style={{ width, height, background: BK }} />;
  }

  // Swiss catalog index card
  if (active.kind === 'catalog') {
    return (
      <div style={{ position: 'relative', width, height, background: active.bg || BK, overflow: 'hidden' }}>
        <svg width="0" height="0" style={{ position: 'absolute' }}>
          <defs>
            <filter id={grainFilterId}>
              <feTurbulence type="fractalNoise" baseFrequency="0.72" numOctaves="2" seed={(cutIndex * 13 + C.seed) % 97} />
              <feColorMatrix type="saturate" values="0" />
            </filter>
          </defs>
        </svg>
        {renderCatalogCard(active.fg || WH, active.bg || BK)}
      </div>
    );
  }

  // Alignment position override (used in opening one-frame flashes)
  let justifyContent = 'center';
  let alignItems = 'center';
  let padTop = 0;
  let padBottom = 0;
  let padLeft = 0;
  let padRight = 0;
  const pos = active.pos || 'center';
  if (pos === 'top' || pos === 'top-center') {
    alignItems = 'flex-start';
    padTop = Math.round(height * 0.10);
  } else if (pos === 'top-left') {
    alignItems = 'flex-start';
    justifyContent = 'flex-start';
    padTop = Math.round(height * 0.09);
    padLeft = Math.round(width * 0.06);
  } else if (pos === 'mid-right') {
    justifyContent = 'flex-end';
    padRight = Math.round(width * 0.06);
  } else if (pos === 'bottom-left') {
    alignItems = 'flex-end';
    justifyContent = 'flex-start';
    padBottom = Math.round(height * 0.11);
    padLeft = Math.round(width * 0.06);
  } else if (pos === 'left') {
    justifyContent = 'flex-start';
    padLeft = Math.round(width * 0.08);
  }

  const fg = active.fg || WH;
  const bg = active.bg || BK;
  const acc2 = active.accent2 || ACC_LIGHT;

  // Render the active mark with optional color override (used for print misregistration and tape RGB split)
  const renderMark = (fgOverride, accOverride) => {
    const useFg = fgOverride || fg;
    const useAcc = accOverride || acc2;
    if (active.kind === 'hero') return renderHero(active.heroId || 0, useFg, bg, useAcc);
    if (active.kind === 'join') return renderCustomJoin(active.joinId || 0, useFg, bg, useAcc, Boolean(active.outline));
    return renderGenerated(active.fontIdx || 0, active.badgeIdx || 0, useFg, bg, useAcc, Boolean(active.outline));
  };

  // Stage wrapper (positions mark identically across layers)
  const renderStage = (fgOverride, accOverride, extraStyle) => (
    <div style={{
      position: 'absolute',
      inset: 0,
      display: 'flex',
      alignItems,
      justifyContent,
      paddingTop: padTop,
      paddingBottom: padBottom,
      paddingLeft: padLeft,
      paddingRight: padRight,
      boxSizing: 'border-box',
      ...(extraStyle || {}),
    }}>
      <div style={{
        transform: `scale(${microScale.toFixed(4)})`,
        transformOrigin: 'center center',
        maxWidth: safeW,
        maxHeight: safeH,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}>
        {renderMark(fgOverride, accOverride)}
      </div>
    </div>
  );

  // Seeded ink specks & paper dropout pinholes for worn-print treatment
  const printSpecks = treatment === 'print'
    ? Array.from({ length: 120 }, (_, k) => {
        const s = cutIndex * 353 + k * 31 + 17;
        const cx = hash(s) * width;
        const cy = hash(s + 1) * height;
        const rx = 1.4 + hash(s + 2) * 5.0;
        const ry = 0.9 + hash(s + 3) * 2.8;
        const rot = Math.round(hash(s + 4) * 180);
        const isDropout = hash(s + 5) > 0.42;
        return { cx, cy, rx, ry, rot, fill: isDropout ? bg : fg, op: 0.48 + hash(s + 6) * 0.48 };
      })
    : [];

  // Seeded horizontal bands for tape-tear treatment (shifted sideways with live frame jitter & color split)
  const tapeBands = treatment === 'tape'
    ? [
        { top: 0, bot: 26, shift: (hash(cutIndex * 43 + 1) - 0.5) * 28 },
        { top: 26, bot: 34, shift: (hash(cutIndex * 43 + 2) > 0.5 ? 1 : -1) * (62 + hash(cutIndex * 43 + 3) * 88) },
        { top: 34, bot: 51, shift: (hash(cutIndex * 43 + 4) - 0.5) * 24 },
        { top: 51, bot: 59, shift: (hash(cutIndex * 43 + 5) > 0.5 ? -1 : 1) * (76 + hash(cutIndex * 43 + 6) * 98) },
        { top: 59, bot: 74, shift: (hash(cutIndex * 43 + 7) - 0.5) * 26 },
        { top: 74, bot: 81, shift: (hash(cutIndex * 43 + 8) > 0.5 ? 1 : -1) * (48 + hash(cutIndex * 43 + 9) * 76) },
        { top: 81, bot: 100, shift: (hash(cutIndex * 43 + 10) - 0.5) * 20 },
      ]
    : [];

  // Offset print misregistration parameters
  const misX = (hash(cutIndex * 19 + 1) > 0.5 ? 1 : -1) * Math.round(unit * 0.0055);
  const misY = (hash(cutIndex * 19 + 2) > 0.5 ? 1 : -1) * Math.round(unit * 0.0032);
  const misColor = bg === BK ? CYN : (fg === ACC ? CYN : ACC);
  const splitPx = Math.round(unit * 0.013);
  const jitterSign = (localFrame % 2 === 0 ? 1 : -1);

  return (
    <div style={{ position: 'relative', width, height, background: bg, overflow: 'hidden' }}>
      {/* SVG filters for ragged ink displacement and authentic paper/film grain */}
      <svg width="0" height="0" style={{ position: 'absolute' }}>
        <defs>
          <filter id={roughFilterId} x="-12%" y="-12%" width="124%" height="124%">
            <feTurbulence type="fractalNoise" baseFrequency="0.036 0.048" numOctaves="3" seed={(cutIndex + C.seed) % 97} result="noise" />
            <feDisplacementMap in="SourceGraphic" in2="noise" scale="6.2" xChannelSelector="R" yChannelSelector="G" />
          </filter>
          <filter id={grainFilterId}>
            <feTurbulence type="fractalNoise" baseFrequency="0.72" numOctaves="2" seed={(cutIndex * 13 + C.seed) % 97} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
        </defs>
      </svg>

      {/* TREATMENT A: WORN PRINT (ragged ink edges + slight plate misregistration + specks/dropouts + paper grain) */}
      {treatment === 'print' ? (
        <>
          <div style={{ position: 'absolute', inset: 0, filter: `url(#${roughFilterId})` }}>
            {renderStage(misColor, misColor, { transform: `translate(${misX}px, ${misY}px)`, opacity: bg === BK && fg === WH ? 0.24 : 0.42 })}
            {renderStage(null, null, null)}
          </div>
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}
          >
            {printSpecks.map((sp, i) => (
              <ellipse
                key={i}
                cx={sp.cx.toFixed(1)}
                cy={sp.cy.toFixed(1)}
                rx={sp.rx.toFixed(1)}
                ry={sp.ry.toFixed(1)}
                fill={sp.fill}
                opacity={sp.op.toFixed(2)}
                transform={`rotate(${sp.rot} ${sp.cx.toFixed(1)} ${sp.cy.toFixed(1)})`}
              />
            ))}
          </svg>
          <div style={{
            position: 'absolute',
            inset: 0,
            pointerEvents: 'none',
            opacity: bg === BK ? 0.14 : 0.19,
            mixBlendMode: bg === BK ? 'screen' : 'overlay',
            filter: `url(#${grainFilterId})`,
            background: '#808080',
          }} />
        </>
      ) : null}

      {/* TREATMENT B: TAPE TEAR (shifted horizontal bands + cyan/red color split + tracking noise bars + scanlines) */}
      {treatment === 'tape' ? (
        <>
          {tapeBands.map((b, bi) => {
            const bandShift = b.shift + jitterSign * (bi % 2 === 1 ? 12 : -4);
            const clip = `inset(${b.top}% 0 ${100 - b.bot}% 0)`;
            const useScreen = bg === BK;
            return (
              <div key={bi} style={{ position: 'absolute', inset: 0, clipPath: clip }}>
                {renderStage(CYN, CYN, {
                  transform: `translateX(${(bandShift - splitPx).toFixed(1)}px)`,
                  opacity: useScreen ? 0.78 : 0.62,
                  mixBlendMode: useScreen ? 'screen' : 'normal',
                })}
                {renderStage(ACC, ACC, {
                  transform: `translateX(${(bandShift + splitPx).toFixed(1)}px)`,
                  opacity: useScreen ? 0.78 : 0.62,
                  mixBlendMode: useScreen ? 'screen' : 'normal',
                })}
                {renderStage(null, null, { transform: `translateX(${bandShift.toFixed(1)}px)` })}
              </div>
            );
          })}
          {/* Crisp horizontal tape dropout streaks on tear seams */}
          {[26, 51, 74].map((pct, si) => (
            <div key={si} style={{
              position: 'absolute',
              left: `${Math.round(hash(cutIndex * 23 + si) * 18)}%`,
              width: `${52 + Math.round(hash(cutIndex * 23 + si + 5) * 44)}%`,
              top: `${pct}%`,
              height: Math.max(3, Math.round(unit * 0.004)),
              background: si % 2 === 0 ? CYN : WH,
              opacity: 0.58,
              pointerEvents: 'none',
            }} />
          ))}
          <div style={{
            position: 'absolute',
            inset: 0,
            pointerEvents: 'none',
            backgroundImage: 'repeating-linear-gradient(180deg, rgba(0,0,0,0.18) 0px, rgba(0,0,0,0.18) 2px, transparent 2px, transparent 5px)',
          }} />
        </>
      ) : null}

      {/* CLEAN RENDER (no damage) */}
      {treatment === 'none' ? renderStage(null, null, null) : null}
    </div>
  );
}
