// Draws the pictures the installer shows (src-tauri/installer/art), one set per
// Windows display scale. They are committed: run this only after changing them.
// Needs Playwright with Chromium and the app's node_modules.
//
//   node scripts/installer-art.mjs
import { createRequire } from 'node:module'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'

const require = createRequire(import.meta.url)
const { chromium } = require('playwright')
const data = (path, type) => `data:${type};base64,${readFileSync(path).toString('base64')}`
const fonts = 'node_modules/@fontsource-variable/manrope/files/'
const font = readdirSync(fonts).find((f) => f === 'manrope-latin-wght-normal.woff2')
const icon = data('src-tauri/icons/source/icon.svg', 'image/svg+xml')

const css = `@font-face{font-family:M;src:url(${data(fonts + font, 'font/woff2')});font-weight:200 800}
*{margin:0;padding:0;box-sizing:border-box}body{background:#000;font-family:M}
#a{overflow:hidden;background:#000;text-align:center}`
const button = (label) => [
  188,
  42,
  `<div style="background:#e8e6e3;color:#0b0b0c;border-radius:99px;font-weight:700;font-size:14px;line-height:42px">${label}</div>`,
]
const toggle = (on) => [
  30,
  17,
  `<div style="width:30px;height:17px;border-radius:9px;position:relative;background:${on ? '#e8e6e3' : '#2e2e33'}"><i style="position:absolute;top:2px;left:${on ? 15 : 2}px;width:13px;height:13px;border-radius:50%;background:${on ? '#0b0b0c' : '#a3a19e'}"></i></div>`,
]
const pictures = {
  hero: [
    220,
    142,
    `<img src="${icon}" style="display:block;width:92px;margin:0 auto"><div style="margin-top:10px;color:#e8e6e3;font-weight:800;font-size:28px;line-height:40px">Murmur</div>`,
  ],
  install: button('Install'),
  update: button('Update'),
  reinstall: button('Reinstall'),
  open: button('Open Murmur'),
  'switch-on': toggle(true),
  'switch-off': toggle(false),
}

// A 24-bit Windows bitmap, which is what NSIS can load, from RGBA pixels.
function bmp(width, height, rgba) {
  const stride = Math.ceil((width * 3) / 4) * 4
  const out = Buffer.alloc(54 + stride * height)
  out.write('BM')
  out.writeUInt32LE(out.length, 2)
  out.writeUInt32LE(54, 10)
  out.writeUInt32LE(40, 14)
  out.writeInt32LE(width, 18)
  out.writeInt32LE(height, 22)
  out.writeUInt16LE(1, 26)
  out.writeUInt16LE(24, 28)
  out.writeUInt32LE(stride * height, 34)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const from = (y * width + x) * 4
      const to = 54 + (height - 1 - y) * stride + x * 3
      out[to] = rgba[from + 2]
      out[to + 1] = rgba[from + 1]
      out[to + 2] = rgba[from]
    }
  }
  return out
}

const browser = await chromium.launch()
for (const scale of [100, 125, 150, 175, 200]) {
  const page = await browser.newPage({ deviceScaleFactor: scale / 100 })
  for (const [name, [w, h, html]] of Object.entries(pictures)) {
    await page.setContent(
      `<style>${css}</style><div id=a style="width:${w}px;height:${h}px">${html}</div>`,
    )
    await page.evaluate(() => document.fonts.ready)
    const png = await page.screenshot({
      clip: { x: 0, y: 0, width: w, height: h },
    })
    // Chromium decodes its own screenshot into pixels.
    const { width, height, rgba } = await page.evaluate(async (src) => {
      const img = new Image()
      img.src = src
      await img.decode()
      const c = document.createElement('canvas')
      c.width = img.width
      c.height = img.height
      const ctx = c.getContext('2d')
      ctx.drawImage(img, 0, 0)
      const bytes = ctx.getImageData(0, 0, c.width, c.height).data
      return { width: c.width, height: c.height, rgba: Array.from(bytes) }
    }, 'data:image/png;base64,' + png.toString('base64'))
    writeFileSync(`src-tauri/installer/art/${name}-${scale}.bmp`, bmp(width, height, rgba))
  }
  await page.close()
}
await browser.close()
