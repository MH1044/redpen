// Writes the app icons (app/src-tauri/icons/): Redpen's mark, a white pen nib on a red rounded
// square, as PNG at 32, 128 and 256 pixels and as a classic Windows ICO holding 16, 32 and 48
// pixel images. Tauri needs an .ico on Windows and a .png elsewhere at build time; the tray reuses
// the embedded icon (Tauri embeds the ICO's largest image, and Windows shrinks it for the tray).
// Uses only Node's standard library, so a fresh clone can regenerate the files:
//
//   node scripts/make-icons.mjs [output directory]
//
// The mark is drawn from the geometry below, so every size is rendered, not scaled: below
// 64 pixels the nib's slit is left out, below 32 the gap before its collar, and below 24 its
// breather hole, so the small sizes stay a clean shape.

import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { deflateSync } from 'node:zlib'

const outDir = process.argv[2] ?? join('app', 'src-tauri', 'icons')

const RED = [214, 40, 40]
const WHITE = [255, 255, 255]

// The tile, in fractions of the image: a rounded square inset on every side.
const TILE_INSET = 0.03
const TILE_RADIUS = 0.22
// The nib, in fractions of its length unit NIB (itself a fraction of the image). Along its axis
// u runs from the tip (0) to the back; v runs across it. The body widens from the tip to its
// full half-width at BODY_CURVE, ends at BODY_END, and a separate collar follows after a gap.
const NIB = 0.8
const HALF_WIDTH = 0.25
const BODY_CURVE = 0.6
const BODY_END = 0.72
const COLLAR_GAP = 0.06
const COLLAR = 0.14
const HOLE_AT = 0.5
const HOLE_RADIUS = 0.065
const SLIT_WIDTH = 0.03

/** Which details a size can carry and still read cleanly. */
function details(size) {
  return { slit: size >= 64, gap: size >= 32, hole: size >= 24 }
}

/** What covers the point (x, y) of the unit image: 0 nothing, 1 the red tile, 2 the white nib. */
function cover(x, y, d) {
  const edge = 0.5 - TILE_INSET - TILE_RADIUS
  const qx = Math.abs(x - 0.5) - edge
  const qy = Math.abs(y - 0.5) - edge
  const outside =
    Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - TILE_RADIUS
  if (outside > 0) return 0
  // The axis runs from the tip, lower left, to the back, upper right; the nib is centred.
  const s = Math.SQRT1_2
  const length = BODY_END + (d.gap ? COLLAR_GAP : 0) + COLLAR
  const tipX = 0.5 - s * NIB * (length / 2)
  const tipY = 0.5 + s * NIB * (length / 2)
  const u = ((x - tipX) * s - (y - tipY) * s) / NIB
  const v = Math.abs((x - tipX) * s + (y - tipY) * s) / NIB
  if (u >= 0 && u <= BODY_END) {
    const t = Math.min(u / BODY_CURVE, 1)
    if (v > HALF_WIDTH * (1 - (1 - t) * (1 - t))) return 1
    if (d.hole && (u - HOLE_AT) ** 2 + v * v <= HOLE_RADIUS ** 2) return 1
    if (d.slit && u <= HOLE_AT && v <= SLIT_WIDTH / 2) return 1
    return 2
  }
  const collar = BODY_END + (d.gap ? COLLAR_GAP : 0)
  return u >= collar && u <= collar + COLLAR && v <= HALF_WIDTH ? 2 : 1
}

/** RGBA pixels of the mark, anti-aliased by sampling each pixel on a grid. */
function mark(size) {
  const rgba = new Uint8Array(size * size * 4)
  const grid = size <= 64 ? 16 : 6
  const d = details(size)
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let tile = 0
      let nib = 0
      for (let j = 0; j < grid; j++) {
        for (let i = 0; i < grid; i++) {
          const what = cover((x + (i + 0.5) / grid) / size, (y + (j + 0.5) / grid) / size, d)
          if (what > 0) tile++
          if (what === 2) nib++
        }
      }
      if (tile === 0) continue
      const white = nib / tile
      const i = (y * size + x) * 4
      for (let c = 0; c < 3; c++) rgba[i + c] = Math.round(RED[c] * (1 - white) + WHITE[c] * white)
      rgba[i + 3] = Math.round((tile / (grid * grid)) * 255)
    }
  }
  return rgba
}

const CRC_TABLE = new Uint32Array(256).map((_, n) => {
  let c = n
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
  return c >>> 0
})

function crc32(bytes) {
  let c = 0xffffffff
  for (const b of bytes) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}

function u32be(n) {
  const b = Buffer.alloc(4)
  b.writeUInt32BE(n >>> 0)
  return b
}

function chunk(type, data) {
  const typeBytes = Buffer.from(type, 'ascii')
  const crc = crc32(Buffer.concat([typeBytes, data]))
  return Buffer.concat([u32be(data.length), typeBytes, data, u32be(crc)])
}

/** A PNG (8-bit RGBA, no interlace) from RGBA pixels. */
function png(size, rgba) {
  const raw = Buffer.alloc((size * 4 + 1) * size)
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0 // filter type None
    Buffer.from(rgba.buffer, y * size * 4, size * 4).copy(raw, y * (size * 4 + 1) + 1)
  }
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(size, 0)
  ihdr.writeUInt32BE(size, 4)
  ihdr[8] = 8 // bit depth
  ihdr[9] = 6 // colour type RGBA
  ihdr[10] = 0
  ihdr[11] = 0
  ihdr[12] = 0
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

/** A classic ICO: 32-bit BGRA images with an AND mask, bottom-up rows. */
function ico(sizes) {
  const images = sizes.map((size) => {
    const rgba = mark(size)
    const maskRow = Math.ceil(size / 32) * 4
    const header = Buffer.alloc(40)
    header.writeUInt32LE(40, 0)
    header.writeInt32LE(size, 4)
    header.writeInt32LE(size * 2, 8) // XOR and AND masks stacked
    header.writeUInt16LE(1, 12)
    header.writeUInt16LE(32, 14)
    header.writeUInt32LE(0, 16)
    header.writeUInt32LE(size * size * 4 + maskRow * size, 20)
    const xor = Buffer.alloc(size * size * 4)
    const and = Buffer.alloc(maskRow * size)
    for (let y = 0; y < size; y++) {
      const srcRow = size - 1 - y // bottom-up
      for (let x = 0; x < size; x++) {
        const s = (srcRow * size + x) * 4
        const d = (y * size + x) * 4
        xor[d] = rgba[s + 2]
        xor[d + 1] = rgba[s + 1]
        xor[d + 2] = rgba[s]
        xor[d + 3] = rgba[s + 3]
        if (rgba[s + 3] === 0) and[y * maskRow + (x >> 3)] |= 0x80 >> (x & 7)
      }
    }
    return { size, data: Buffer.concat([header, xor, and]) }
  })
  const dir = Buffer.alloc(6)
  dir.writeUInt16LE(0, 0)
  dir.writeUInt16LE(1, 2)
  dir.writeUInt16LE(images.length, 4)
  let offset = 6 + 16 * images.length
  const entries = images.map(({ size, data }) => {
    const e = Buffer.alloc(16)
    e[0] = size === 256 ? 0 : size
    e[1] = size === 256 ? 0 : size
    e[2] = 0
    e[3] = 0
    e.writeUInt16LE(1, 4)
    e.writeUInt16LE(32, 6)
    e.writeUInt32LE(data.length, 8)
    e.writeUInt32LE(offset, 12)
    offset += data.length
    return e
  })
  return Buffer.concat([dir, ...entries, ...images.map((i) => i.data)])
}

mkdirSync(outDir, { recursive: true })
writeFileSync(join(outDir, '32x32.png'), png(32, mark(32)))
writeFileSync(join(outDir, '128x128.png'), png(128, mark(128)))
writeFileSync(join(outDir, 'icon.png'), png(256, mark(256)))
writeFileSync(join(outDir, 'icon.ico'), ico([16, 32, 48]))
console.log(`icons written to ${outDir}`)
