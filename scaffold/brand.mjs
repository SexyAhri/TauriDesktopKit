import { crc32, deflateSync } from 'node:zlib'

// Each shape describes both the editable SVG and its coverage in the Windows icon.
function box(fill, x, y, width, height, radius) {
  return {
    fill,
    svg: `<rect x="${x}" y="${y}" width="${width}" height="${height}" rx="${radius}" fill="${fill}"/>`,
    covers(px, py) {
      const dx = Math.max(x + radius - px, 0, px - x - width + radius)
      const dy = Math.max(y + radius - py, 0, py - y - height + radius)
      return dx * dx + dy * dy <= radius * radius
    },
  }
}

function polygon(fill, ...points) {
  return {
    fill,
    svg: `<polygon points="${points.join(' ')}" fill="${fill}"/>`,
    covers(x, y) {
      let inside = false
      let [a, b] = points.at(-1)
      for (const [c, d] of points) {
        if ((b > y) !== (d > y) && x < a + (c - a) * (y - b) / (d - b)) inside = !inside
        a = c
        b = d
      }
      return inside
    },
  }
}

const paper = '#fff8e6'
const tile = box('url(#ink)', 4, 4, 120, 120, 29)
const themes = {
  desktop: {
    ink: ['#37766a', '#103c3e'],
    primary: ['#205e55', '#9adaca'],
    accent: ['#e0f1eb', '#203935'],
    shapes: [
      polygon(paper, [32, 24], [96, 24], [96, 72], [64, 104], [32, 104]),
      polygon('#f4bd6c', [96, 82], [96, 104], [74, 104]),
      box('#286257', 44, 43, 40, 8, 4),
      box('#286257', 44, 59, 28, 8, 4),
    ],
  },
  tray: {
    ink: ['#397cb0', '#112e57'],
    primary: ['#225a8b', '#a3d2ff'],
    accent: ['#e2f0fd', '#1f344b'],
    shapes: [
      box('#ffc371', 78, 27, 20, 20, 10),
      polygon(paper, [64, 20], [64, 78], [26, 78]),
      polygon('#9ae2ee', [72, 47], [98, 78], [72, 78]),
      polygon(paper, [22, 86], [106, 86], [89, 102], [39, 102]),
    ],
  },
  widget: {
    ink: ['#bc713d', '#643526'],
    primary: ['#8c4822', '#ffc18f'],
    accent: ['#faebdc', '#422e24'],
    shapes: [
      box(paper, 23, 23, 82, 82, 41),
      box('#743a27', 59, 35, 10, 34, 5),
      box('#743a27', 59, 59, 29, 10, 5),
      box('#d7873b', 56, 56, 16, 16, 8),
    ],
  },
}

function rgb(hex) {
  return hex.slice(1).match(/../g).map(byte => parseInt(byte, 16))
}

function raster({ ink, shapes }, size) {
  const [top, bottom] = ink.map(rgb)
  const layers = shapes.toReversed().map(shape => ({ ...shape, color: rgb(shape.fill) }))
  const samples = size <= 48 ? 4 : 2
  const stride = 1 + size * 4 // PNG filter byte followed by unpremultiplied RGBA.
  const bytes = Buffer.alloc(stride * size)
  for (let y = 0; y < size; y++) {
    const t = Math.max(0, Math.min(1, ((y + 0.5) * 128 / size - 4) / 120))
    const background = top.map((value, i) => value + t * (bottom[i] - value))
    for (let x = 0; x < size; x++) {
      const sums = [0, 0, 0]
      let covered = 0
      for (let j = 0; j < samples; j++) {
        for (let i = 0; i < samples; i++) {
          const px = (x + (i + 0.5) / samples) * 128 / size
          const py = (y + (j + 0.5) / samples) * 128 / size
          if (!tile.covers(px, py)) continue
          const color = layers.find(layer => layer.covers(px, py))?.color ?? background
          for (let k = 0; k < 3; k++) sums[k] += color[k]
          covered++
        }
      }
      if (!covered) continue
      const offset = y * stride + 1 + x * 4
      for (let k = 0; k < 3; k++) bytes[offset + k] = Math.round(sums[k] / covered)
      bytes[offset + 3] = Math.round(255 * covered / (samples * samples))
    }
  }
  return bytes
}

function chunk(name, data = Buffer.alloc(0)) {
  const block = Buffer.alloc(12 + data.length)
  block.writeUInt32BE(data.length)
  block.write(name, 4)
  data.copy(block, 8)
  block.writeUInt32BE(crc32(block.subarray(4, -4)), block.length - 4)
  return block
}

function png(theme, size) {
  const header = Buffer.alloc(13)
  header.writeUInt32BE(size)
  header.writeUInt32BE(size, 4)
  header.set([8, 6], 8) // Eight bits per channel, RGBA.
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raster(theme, size))),
    chunk('IEND'),
  ])
}

function windowsIcon(theme) {
  const sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
  const directory = Buffer.alloc(6 + sizes.length * 16)
  directory.writeUInt16LE(1, 2)
  directory.writeUInt16LE(sizes.length, 4)
  let offset = directory.length
  const images = sizes.map((size, i) => {
    const image = png(theme, size)
    const entry = 6 + i * 16
    directory[entry] = directory[entry + 1] = size === 256 ? 0 : size
    directory.writeUInt16LE(1, entry + 4)
    directory.writeUInt16LE(32, entry + 6)
    directory.writeUInt32LE(image.length, entry + 8)
    directory.writeUInt32LE(offset, entry + 12)
    offset += image.length
    return image
  })
  return Buffer.concat([directory, ...images])
}

export function brand(template) {
  if (!Object.hasOwn(themes, template)) throw new Error(`未知模板 ${template}`)
  const theme = themes[template]
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">
  <defs>
    <linearGradient id="ink" x1="0" y1="0" x2="0" y2="1">
      <stop stop-color="${theme.ink[0]}"/>
      <stop offset="1" stop-color="${theme.ink[1]}"/>
    </linearGradient>
  </defs>
  ${[tile, ...theme.shapes].map(shape => shape.svg).join('\n  ')}
</svg>
`
  const css = `:root {
  --primary: light-dark(${theme.primary.join(', ')});
  --primary-foreground: light-dark(#ffffff, ${theme.ink[1]});
  --accent: light-dark(${theme.accent.join(', ')});
  --ring: var(--primary);
  --brand: var(--primary);
}
`
  return { svg, ico: windowsIcon(theme), css }
}
