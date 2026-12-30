import { useId } from "react"

// 在手绘山势间加两层细小起伏。只生成一次，切换主题时保持轮廓不变。
function ridge(heights: number[], phase: number) {
  let path = "M0 219"
  for (let x = 0; x < 560; x += 2) {
    const t = x / 20
    const i = Math.floor(t)
    const y = heights[i] + (heights[i + 1] - heights[i]) * (t - i)
    const crags = 2.7 * Math.sin(t * 9 + phase) + 1.6 * Math.sin(t * 23)
    path += `L${x} ${Math.round(y + crags)}`
  }
  return path + "H560V219Z"
}

const far = ridge([108, 92, 100, 122, 119, 136, 126, 142, 137, 117, 126, 98, 92, 67, 87,
  97, 82, 107, 124, 112, 125, 102, 93, 122, 117, 97, 88, 111, 108], 4)
const near = ridge([123, 113, 94, 106, 133, 146, 142, 157, 173, 165, 153, 154, 138, 116, 119,
  134, 128, 147, 157, 145, 167, 163, 143, 148, 146, 137, 124, 142, 122], 1)

// 每棵松树以树干底端为原点，树冠错落，岸线向湖心逐渐减低。
function pines(width: number, height: number, step: number) {
  let path = ""
  for (let x = 0; x < width; x += step) {
    const taper = 1 - x / width
    const y = Math.round(-height * taper * (0.3 + 0.06 * Math.sin(x / 12)))
    const h = Math.round(4 + height * taper * (0.74 + 0.33 * Math.sin(x * 17)))
    const w = Math.max(1, Math.round(h / 6))
    path += `M${x} ${y - h}l${w * 0.6} ${h * 0.43}l${-w * 0.3} -1L${x + w} ${y - h * 0.2}
      l${-w * 0.4} -1L${x + w} ${y}H${x - w}l${w * 0.5} ${-h * 0.22}l${-w * 0.5} 1
      L${x - w * 0.3} ${y - h * 0.62}l${-w * 0.3} 1Z`
  }
  return path + `M0 0V${-height * 0.38}L${width} 0Z`
}

const headland = pines(174, 47, 3)
const bank = pines(124, 100, 7)

export function Vista() {
  const id = useId()
  const paint = (name: string) => `url(#${id}-${name})`
  const glow = "light-dark(#fff1c5, #c4eafa)"
  const mist = "light-dark(#f8eed9, #7ea0ac)"
  const ink = "light-dark(#184749, #081f2d)"

  return (
    <svg viewBox="0 0 560 328" width="100%" height="100%" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <linearGradient id={id + "-sky"} x2="0" y2="1">
          <stop stopColor="light-dark(#e4dbc5, #112739)" />
          <stop offset="1" stopColor={mist} />
        </linearGradient>
        <radialGradient id={id + "-halo"}>
          <stop stopColor={glow} stopOpacity=".82" />
          <stop offset="1" stopColor={glow} stopOpacity="0" />
        </radialGradient>
        <linearGradient id={id + "-wash"} x2="0" y2="1">
          <stop stopColor={ink} />
          <stop offset="1" stopColor={mist} />
        </linearGradient>
        <linearGradient id={id + "-lake"} x2="0" y2="1">
          <stop stopColor="light-dark(#deebdc, #668895)" />
          <stop offset="1" stopColor="light-dark(#629289, #183c4e)" />
        </linearGradient>
        <path id={id + "-cape"} d={headland} />
        <path id={id + "-bank"} d={bank} />
      </defs>
      <rect width="560" height="220" fill={paint("sky")} />
      <circle cx="159" cy="77" r="138" fill={paint("halo")} opacity=".64" />
      <circle cx="159" cy="77" r="31" fill="light-dark(#dfa451, #dceffa)" />
      <path d="M81 89Q154 83 220 91L119 92ZM0 74Q65 67 107 74Z" fill={mist} opacity=".54" />
      <path d="M59 49q7-1 11 4 3-7 11-8-6 3-10 11-4-4-12-7M88 41q4-1 8 2 3-4 8-4-5 2-8 7Z" fill={ink} opacity=".74" />
      <path d={far} fill={paint("wash")} opacity=".39" />
      <path d={near} fill={paint("wash")} opacity=".77" />
      <path d="M0 181Q63 160 124 184T307 180Q455 135 560 164V219H0Z" fill={mist} opacity=".42" />
      <path d="M0 149L41 165 62 162 106 183 132 189 186 211 214 218H0Z" fill={paint("wash")} opacity=".84" />
      <rect y="218" width="560" height="110" fill={paint("lake")} />
      <g fill={ink}>
        <use href={"#" + id + "-cape"} transform="translate(0 224)" opacity=".82" />
        <use href={"#" + id + "-cape"} transform="translate(0 224) scale(1 -.44)" opacity=".2" />
        <use href={"#" + id + "-cape"} transform="translate(560 239) scale(-1.6 1.15)" opacity=".72" />
        <use href={"#" + id + "-bank"} transform="translate(0 278)" />
        <use href={"#" + id + "-bank"} transform="translate(0 278) scale(1 -.56)" opacity=".42" />
      </g>
      <ellipse cx="160" cy="248" rx="86" ry="67" fill={paint("halo")} opacity=".55" />
      <path d="M145 222h28m-33 4h23m-8 5h25m-46 7h36m-14 5h14m-24 8h34m-49 8h23m5 0h9m-20 10h26m-40 14h17m8 13h29"
        stroke={glow} strokeWidth="2.4" strokeLinecap="round" opacity=".86" />
      <path d="M54 231h61m80 6h89m-53 9h28M92 264h40m70 4h84M0 282h114m-66 11h42m138 4h76M85 310h47m288-60h140"
        stroke={mist} strokeWidth="1.6" opacity=".54" />
    </svg>
  )
}
