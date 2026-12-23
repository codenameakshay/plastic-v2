// size: 1920x1080 or 1080x1920
// Centered mark: phone profile mockup of an invented neutral network where the mark IS the profile avatar at exact center.
// Variants: workgrid (light professional profile), threadboard (dark community thread on accent), pulse (dark social profile with banner photo).
// Assets (optional): banner = night/sky stock photo for pulse variant.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  variant: 'workgrid', // 'workgrid' | 'threadboard' | 'pulse'
  bg: '#e4e9f1',
  accent: '#0F52C7',
  brandName: 'Plastic',
  handle: '@plastic',
  domain: 'plastic',
  networkName: 'WorkGrid', // invented neutral network name
  bannerTitle: '', // optional override for threadboard header; defaults to headline
  headline: 'Native video editing for humans and agents.',
  bio: 'Cut, grade, caption and export 60 fps projects from one plain folder.',
  postTitle: 'Shipped a 42-minute 60fps cut in 13 minutes on one laptop',
  postBody: 'No Electron, no cloud upload. Every project stays a local folder your coding agent can inspect and edit frame by frame.',
  ctaLabel: 'Follow',
  joinLabel: 'Join',
  aboutHeading: 'About',
  followingCount: '42',
  followersCount: '18.4K',
  followingLabel: 'Following',
  followersLabel: 'Followers',
  statusTime: '9:41',
  statusNet: '5G',
  markFill: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  font: 'Plus Jakarta Sans',
  duration: 0.36,
};

const C = CONFIG;
const A = { position: 'absolute' };
const hexToRgb = (hex) => {
  const h = String(hex || '#000000').replace('#', '');
  const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(f, 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mixHex = (hexA, hexB, weightA) => {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const w = Math.max(0, Math.min(1, weightA));
  const c = (a, b) => Math.round(a * w + b * (1 - w)).toString(16).padStart(2, '0');
  return `#${c(r1, r2)}${c(g1, g2)}${c(b1, b2)}`;
};
const accentTint = mixHex(C.accent, '#ffffff', 0.14);
const accentBright = mixHex(C.accent, '#ffffff', 0.56);
const accentDark = mixHex(C.accent, '#000000', 0.34);
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const dur = Math.max(0.05, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const easeOut = 1 - Math.pow(1 - u, 3);
const banner = assets && assets.banner;
const isPortrait = height > width;

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

// Position phone so the profile avatar sits at EXACT (cx, cy) AND the phone fits cleanly inside both 16:9 and 9:16 frames.
const avatarFracX = isPortrait ? 0.5 : 0.19;
const edgeMargin = Math.round(width * 0.05);
const maxSafeW = Math.floor((cx - edgeMargin) / Math.max(avatarFracX, 1 - avatarFracX));
const desiredW = isPortrait ? Math.round(width * 0.84) : Math.round(unit * 0.72);
const phoneW = Math.min(desiredW, maxSafeW);
const phoneH = isPortrait ? Math.round(Math.min(height * 0.80, unit * 1.38)) : Math.round(unit * 1.12);
const avatarR = Math.round(markSize * 0.68);
const avatarLocalX = Math.round(phoneW * avatarFracX);
const avatarLocalY = Math.round(phoneH * (isPortrait ? 0.41 : 0.43));
const phoneLeft = Math.round(cx - avatarLocalX);
const phoneTop = Math.round(cy - avatarLocalY);
const isLight = C.variant === 'workgrid';
const screenBg = isLight ? '#ffffff' : '#0f1218';
const fgMain = isLight ? '#0f172a' : '#f8fafc';
const fgMuted = isLight ? '#475569' : '#94a3b8';
const ringBg = C.variant === 'threadboard' ? '#ffffff' : (isLight ? '#ffffff' : '#0f1218');
const avatarBg = '#0f172a';
const showDomainSep = C.domain && C.domain.toLowerCase() !== C.brandName.toLowerCase() && C.domain.toLowerCase() !== C.handle.replace(/^@/, '').toLowerCase();
const subHandle = showDomainSep ? `${C.handle} · ${C.domain}` : C.handle;

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {/* Phone shell — boxSizing: border-box keeps outer width exact and pinned relative to avatar center */}
    <div style={{
      ...A,
      boxSizing: 'border-box',
      left: phoneLeft,
      top: phoneTop,
      width: phoneW,
      height: phoneH,
      borderRadius: Math.round(unit * 0.085),
      background: '#0b0e14',
      padding: Math.round(unit * 0.016),
      boxShadow: '0 32px 90px rgba(0,0,0,0.34)',
      border: '2px solid rgba(255,255,255,0.14)',
    }}>
      <div style={{
        position: 'relative', width: '100%', height: '100%',
        borderRadius: Math.round(unit * 0.072),
        background: screenBg,
        overflow: 'hidden',
      }}>
        {/* Top status bar & dynamic island */}
        <div style={{ ...A, left: 0, right: 0, top: 0, height: Math.round(unit * 0.065), zIndex: 4, display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: `0 ${Math.round(unit * 0.04)}px` }}>
          <span style={{ fontSize: Math.round(unit * 0.019), fontWeight: 700, color: C.variant === 'pulse' ? '#ffffff' : fgMain }}>{C.statusTime}</span>
          <div style={{ width: Math.round(phoneW * 0.28), height: Math.round(unit * 0.032), borderRadius: 99, background: '#05070b' }} />
          <span style={{ fontSize: Math.round(unit * 0.017), fontWeight: 700, color: C.variant === 'pulse' ? '#ffffff' : fgMain }}>{C.statusNet}</span>
        </div>

        {/* Network header + banner */}
        {C.variant === 'workgrid' ? (
          <div style={{ ...A, left: 0, right: 0, top: Math.round(unit * 0.065) }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: `${Math.round(unit * 0.015)}px ${Math.round(unit * 0.035)}px`, borderBottom: '1px solid #e2e8f0' }}>
              <span style={{ fontSize: Math.round(unit * 0.025), fontWeight: 800, color: C.accent }}>{C.networkName}</span>
              <span style={{ padding: '6px 14px', borderRadius: 99, background: C.accent, color: '#ffffff', fontSize: Math.round(unit * 0.016), fontWeight: 600 }}>{C.ctaLabel}</span>
            </div>
            <div style={{
              height: Math.round(phoneH * 0.25),
              background: `linear-gradient(125deg, #f8fafc 0%, ${accentTint} 68%, ${C.accent} 100%)`,
              display: 'flex', alignItems: 'center', justifyContent: 'center', padding: '0 28px',
            }}>
              <div style={{ color: '#0f172a', fontSize: Math.round(unit * 0.03), fontWeight: 800, lineHeight: 1.15, textAlign: 'center', transform: `translateY(${(1 - easeOut) * 8}px)` }}>
                {C.headline}
              </div>
            </div>
          </div>
        ) : null}

        {C.variant === 'threadboard' ? (
          <div style={{ ...A, left: 0, right: 0, top: Math.round(unit * 0.065) }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: `${Math.round(unit * 0.015)}px ${Math.round(unit * 0.035)}px`, borderBottom: '1px solid rgba(255,255,255,0.08)' }}>
              <span style={{ fontSize: Math.round(unit * 0.024), fontWeight: 800, color: accentBright }}>{C.networkName}</span>
              <span style={{ padding: '5px 14px', borderRadius: 99, background: C.accent, color: '#ffffff', fontSize: Math.round(unit * 0.016), fontWeight: 600 }}>{C.joinLabel}</span>
            </div>
            <div style={{
              height: Math.round(phoneH * 0.24),
              background: 'linear-gradient(180deg, #161b26 0%, #0f1218 100%)',
              display: 'flex', flexDirection: 'column', justifyContent: 'center',
              alignItems: isPortrait ? 'center' : 'flex-start',
              textAlign: isPortrait ? 'center' : 'left',
              paddingLeft: isPortrait ? 28 : Math.round(phoneW * 0.36), paddingRight: 28,
            }}>
              <div style={{ color: '#f8fafc', fontSize: Math.round(unit * 0.026), fontWeight: 700, lineHeight: 1.2 }}>{C.bannerTitle || C.headline}</div>
              <div style={{ color: accentBright, fontSize: Math.round(unit * 0.021), fontWeight: 600, marginTop: 4 }}>{C.domain}</div>
            </div>
          </div>
        ) : null}

        {C.variant === 'pulse' ? (
          <div style={{ ...A, left: 0, right: 0, top: 0, height: Math.round(avatarLocalY - Math.round(unit * 0.016)), overflow: 'hidden', background: accentDark }}>
            {banner ? (
              <div style={{ ...A, inset: 0, transform: `scale(${1.04 + u * 0.05})` }}>
                <img src={banner.url} style={{ ...A, inset: 0, width: '100%', height: '100%', objectFit: 'cover', filter: 'grayscale(1) contrast(1.28) brightness(0.85)' }} />
                <div style={{ ...A, inset: 0, background: C.accent, mixBlendMode: 'color', opacity: 0.9 }} />
              </div>
            ) : null}
          </div>
        ) : null}

        {/* Profile / Post content below the avatar (clear spacing below avatar circle) */}
        <div style={{
          ...A,
          left: Math.round(unit * 0.042),
          right: Math.round(unit * 0.042),
          top: Math.round(avatarLocalY + avatarR * 1.12),
          transform: `translateY(${(1 - easeOut) * 14}px)`,
        }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
            <div style={{ minWidth: 0, flex: 1 }}>
              <div style={{ color: fgMain, fontSize: Math.round(unit * 0.036), fontWeight: 800, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{C.brandName}</div>
              <div style={{ color: fgMuted, fontSize: Math.round(unit * 0.019), fontWeight: 500, marginTop: 2, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{subHandle}</div>
            </div>
            <div style={{
              flexShrink: 0,
              padding: `${Math.round(unit * 0.01)}px ${Math.round(unit * 0.028)}px`,
              borderRadius: 99,
              background: isLight ? C.accent : '#ffffff',
              color: isLight ? '#ffffff' : '#0f172a',
              fontSize: Math.round(unit * 0.019),
              fontWeight: 700,
            }}>{C.ctaLabel}</div>
          </div>

          <div style={{ color: fgMain, fontSize: Math.round(unit * 0.023), fontWeight: 700, marginTop: Math.round(unit * 0.024), lineHeight: 1.3 }}>
            {C.variant === 'threadboard' ? C.postTitle : (C.variant === 'workgrid' ? C.aboutHeading : C.headline)}
          </div>
          <div style={{ color: fgMuted, fontSize: Math.round(unit * 0.018), fontWeight: 400, marginTop: Math.round(unit * 0.012), lineHeight: 1.45 }}>
            {C.variant === 'threadboard' ? C.postBody : C.bio}
          </div>
          <div style={{ display: 'flex', gap: Math.round(unit * 0.028), marginTop: Math.round(unit * 0.026), color: fgMuted, fontSize: Math.round(unit * 0.017), fontWeight: 600 }}>
            <span><strong style={{ color: fgMain }}>{C.followingCount}</strong> {C.followingLabel}</span>
            <span><strong style={{ color: fgMain }}>{C.followersCount}</strong> {C.followersLabel}</span>
          </div>
        </div>
      </div>
    </div>

    {/* Avatar circle + exact pixel-centered mark (border-box keeps mark at exact cx, cy despite 5px border) */}
    <div style={{
      ...A,
      boxSizing: 'border-box',
      left: cx - avatarR,
      top: cy - avatarR,
      width: avatarR * 2,
      height: avatarR * 2,
      borderRadius: '50%',
      background: avatarBg,
      border: `5px solid ${ringBg}`,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
