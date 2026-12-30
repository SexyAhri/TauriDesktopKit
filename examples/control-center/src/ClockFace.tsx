import { useEffect, useState } from "react"
import { Messages, useMessages } from "./language"
import { useWindowAppearance } from "./useWindowAppearance"
import { Vista } from "./Vista"
import "./clock.css"

export function ClockFace({ seconds = false }: { seconds?: boolean }) {
  const { date } = useMessages()
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    let timer: number
    const period = seconds ? 1000 : 60000
    function tick() {
      const date = new Date()
      setNow(date)
      timer = window.setTimeout(tick, period - date.getTime() % period)
    }
    tick()
    return () => clearTimeout(timer)
  }, [seconds])

  return (
    <span className="overlay-face">
      <span className="overlay-landscape"><Vista /></span>
      <time dateTime={now.toISOString()}>
        <span className="overlay-time">
          {date(now, { hourCycle: "h23", hour: "2-digit", minute: "2-digit" })}
          {seconds && <small>:{String(now.getSeconds()).padStart(2, "0")}</small>}
        </span>
        <span className="overlay-day">{date(now, { month: "short", day: "numeric" })}<span>{date(now, { weekday: "short" })}</span></span>
      </time>
    </span>
  )
}

export function ClockWindow() {
  const { messages } = useWindowAppearance("clock")
  const [seconds, setSeconds] = useState(false)
  return (
    <Messages.Provider value={messages}>
      <button type="button" id="clock-face" aria-pressed={seconds} title={messages.t("单击切换秒数")}
        onClick={() => setSeconds(previous => !previous)}>
        <ClockFace seconds={seconds} />
      </button>
    </Messages.Provider>
  )
}
