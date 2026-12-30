// 生成 OpenStark 系列产品标识 SVG（node 原型/v2/brand/generate.js）
// 设计：圆角方块叠层 —— 外层产品色渐变底板 + 偏移的深色前景块（右下露出产品色边）+ 白色代号
// 代号：几何粗体字形按统一字高归一化，紧凑字距，系列内字号一致。
const fs = require('fs');
const path = require('path');
const dir = __dirname;

// 自绘几何无衬线粗体字形（原始坐标系，64 高附近）；bbox 为路径实际范围，用于统一字高
const G = {
  O: { d: 'M29 5C13 5 3.5 16 3.5 32C3.5 48 13 59 29 59C45 59 54.5 48 54.5 32C54.5 16 45 5 29 5ZM29 17C37.5 17 42 23.5 42 32C42 40.5 37.5 47 29 47C20.5 47 16 40.5 16 32C16 23.5 20.5 17 29 17Z', bbox: [3.5, 5, 54.5, 59] },
  S: { d: 'M27 4C13 4 4.5 11.5 4.5 22.5C4.5 32.5 10.5 37.5 21.5 40.5L29.5 42.5C35.5 44.5 38 46.5 38 49.5C38 53 34 55 28 55C20.5 55 16 52 12 48.5L2.5 56.5C8.5 62 17 64.5 27.5 64.5C42 64.5 51.5 57 51.5 46C51.5 36 45.5 31 34 28L26 26C20.5 25 17.5 23 17.5 20.5C17.5 17.5 20.5 14.5 27 14.5C33.5 14.5 37.5 16.5 41.5 20.5L49.5 11.5C43.5 6.5 35.5 4 27 4Z', bbox: [2.5, 4, 51.5, 64.5], weight: 5 },
  B: { d: 'M7.5 6H29C41.5 6 49.5 11.5 49.5 20.5C49.5 26.5 45 30.5 38.5 32C47 33 52.5 38 52.5 45C52.5 54.5 44 60.5 30 60.5H7.5V6ZM21 16.5V27H29C35 27 37.5 24.5 37.5 21.5C37.5 18.5 35 16.5 29 16.5H21ZM21 36.5V50H31C37 50 39.5 47 39.5 43.5C39.5 39.5 37 36.5 31 36.5H21Z', bbox: [7.5, 6, 52.5, 60.5] },
  C: { d: 'M29 5C43 5 51.5 10 56 19L45.5 26C41.5 20 37 17 30 17C20.5 17 15 23 15 32C15 41 20.5 47 30 47C37 47 41.5 44 45.5 38L56 45C51.5 54 43 59 29 59C12.5 59 3 48 3 32C3 16 12.5 5 29 5Z', bbox: [3, 5, 56, 59], weight: 1.5 }
};
const CAP = 52;        // 归一化后的字高（字形空间）
const TRACK = 4;       // 字距（字形空间，约占字高 7.7%）
// 各字形的归一化宽度（相对字高的倍数），平衡 O 宽 S/B 窄的视觉重量差
const WIDTH = { O: 0.92, S: 0.86, B: 0.86, C: 0.94 };

function hexToRgb(hex) {
  const h = hex.replace('#', '');
  return [0, 2, 4].map(i => parseInt(h.slice(i, i + 2), 16));
}
function mix(hex, target, t) {
  const a = hexToRgb(hex), b = hexToRgb(target);
  return '#' + a.map((v, i) => Math.round(v + (b[i] - v) * t).toString(16).padStart(2, '0')).join('');
}

// 计算代号布局：返回每个字形 {ch, sx, sy, x, y, w}
function layout(letters, innerBox) {
  // innerBox: { x, y, w, h } 前景块内的可用区域
  const glyphs = letters.split('').map(ch => {
    const [bx0, by0, bx1, by1] = G[ch].bbox;
    const wgt = G[ch].weight || 0, half = wgt / 2;
    const x0 = bx0 - half, y0 = by0 - half, x1 = bx1 + half, y1 = by1 + half;
    // 字高统一为 CAP，字宽按 WIDTH 表归一化（平衡视觉重量）
    const sx = (WIDTH[ch] * CAP) / (x1 - x0);
    const sy = CAP / (y1 - y0);
    return { ch, x0, y0, w: (x1 - x0) * sx, h: CAP, sx, sy };
  });
  let total = glyphs.reduce((sum, g) => sum + g.w, 0) + TRACK * (glyphs.length - 1);
  const F = Math.min(innerBox.w / total, innerBox.h / CAP);
  let x = innerBox.x + (innerBox.w - total * F) / 2;
  const top = innerBox.y + (innerBox.h - CAP * F) / 2;
  const out = glyphs.map(g => {
    const pos = { ch: g.ch, sx: g.sx * F, sy: g.sy * F, tx: x - g.x0 * g.sx * F, ty: top - g.y0 * g.sy * F, weight: G[g.ch].weight || 0 };
    x += (g.w + TRACK) * F;
    return pos;
  });
  return { glyphs: out, width: total * F };
}

function logo(letters, opts) {
  const { color, mono = false, id } = opts;
  // 画布 256：外层底板占满；前景深色块向左上偏移，右下露出产品色边（叠层感）
  const rx = 60;                     // 外层圆角
  const fx = 24, fy = 20, fw = 190, fh = 186, fr = 38;   // 前景块左上偏移，露出更多产品色底板
  const pad = 14;
  const Lay = layout(letters, { x: fx + pad, y: fy + pad, w: fw - pad * 2, h: fh - pad * 2 });

  const top = mix(color, '#ffffff', 0.22);
  const mid = mix(color, '#ffffff', 0.04);
  const bottom = mix(color, '#000000', 0.18);
  const glow = mix(color, '#ffffff', 0.55);

  let defs = '', tile = '', body = '';
  if (mono) {
    body = '<g fill="currentColor">' + Lay.glyphs.map(g =>
      `<g transform="translate(${g.tx.toFixed(2)} ${g.ty.toFixed(2)}) scale(${g.sx.toFixed(4)} ${g.sy.toFixed(4)})"><path d="${G[g.ch].d}"${g.weight ? ` stroke="currentColor" stroke-width="${g.weight}" stroke-linejoin="round"` : ''}/></g>`).join('') + '</g>';
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">${body}</svg>\n`;
  }

  defs = `<defs>
    <linearGradient id="outer-${id}" x1="0.1" y1="0" x2="0.9" y2="1">
      <stop offset="0" stop-color="${top}"/><stop offset="0.5" stop-color="${mid}"/><stop offset="1" stop-color="${bottom}"/>
    </linearGradient>
    <radialGradient id="glow-${id}" cx="0.82" cy="0.12" r="0.75">
      <stop offset="0" stop-color="${glow}" stop-opacity="0.55"/><stop offset="0.55" stop-color="${glow}" stop-opacity="0.1"/><stop offset="1" stop-color="${glow}" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="front-${id}" x1="0" y1="0" x2="0.3" y2="1">
      <stop offset="0" stop-color="#32353d"/><stop offset="0.55" stop-color="#23252b"/><stop offset="1" stop-color="#191a1f"/>
    </linearGradient>
    <linearGradient id="rim-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.34"/><stop offset="0.5" stop-color="#ffffff" stop-opacity="0.06"/><stop offset="1" stop-color="#ffffff" stop-opacity="0.02"/>
    </linearGradient>
    <clipPath id="clip-${id}"><rect width="256" height="256" rx="${rx}"/></clipPath>
  </defs>`;

  tile = `<g clip-path="url(#clip-${id})">` +
    `<rect width="256" height="256" fill="url(#outer-${id})"/>` +
    `<rect width="256" height="256" fill="url(#glow-${id})"/>` +
    // 前景深色块：左上偏移，右下露出产品色边
    `<rect x="${fx}" y="${fy}" width="${fw}" height="${fh}" rx="${fr}" fill="url(#front-${id})"/>` +
    `<rect x="${fx + 1.5}" y="${fy + 1.5}" width="${fw - 3}" height="${fh - 3}" rx="${fr - 1.5}" fill="none" stroke="url(#rim-${id})" stroke-width="2"/>` +
    `</g>` +
    // 外层内描边
    `<rect x="3" y="3" width="250" height="250" rx="${rx - 3}" fill="none" stroke="#ffffff" stroke-opacity="0.22" stroke-width="2"/>`;

  body = '<g fill="#ffffff">' + Lay.glyphs.map(g =>
    `<g transform="translate(${g.tx.toFixed(2)} ${g.ty.toFixed(2)}) scale(${g.sx.toFixed(4)} ${g.sy.toFixed(4)})"><path d="${G[g.ch].d}"${g.weight ? ` stroke="#ffffff" stroke-width="${g.weight}" stroke-linejoin="round"` : ''}/></g>`).join('') + '</g>';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">${defs}${tile}${body}</svg>\n`;
}

const products = [
  { code: 'os', letters: 'OS', color: '#002FA7' },
  { code: 'osb', letters: 'OSB', color: '#0B6E4F' },
  { code: 'osc', letters: 'OSC', color: '#7A3E9D' }
];

for (const p of products) {
  fs.writeFileSync(path.join(dir, `app-${p.code}.svg`), logo(p.letters, { color: p.color, id: p.code }));
  fs.writeFileSync(path.join(dir, `app-${p.code}-mono.svg`), logo(p.letters, { color: p.color, mono: true, id: 'mono-' + p.code }));
  fs.writeFileSync(path.join(dir, `app-${p.code}-small.svg`), logo('OS', { color: p.color, id: p.code + '-s' }));
}
console.log('generated');
