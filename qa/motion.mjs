import assert from "node:assert/strict"
import { until } from "./windows.mjs"

export async function checkMotion(qa) {
  const { main } = qa
  const rail = main.locator(".kit-sidebar")
  const nav = main.locator("#kit-nav")
  const toggle = main.locator("#toggle-sidebar")
  const click = id => main.locator("#" + id).click()
  const watch = await main.evaluateHandle(() => {
    const events = []
    const record = event => events.push([event.animationName, event.elapsedTime])
    document.addEventListener("animationend", record, true)
    return { events, stop: () => document.removeEventListener("animationend", record, true) }
  })
  const finished = async (name, minimum = .08) => {
    const duration = await until(name + " to finish", () => watch.evaluate(({events}, name) => {
      const index = events.findIndex(([animation]) => animation === name)
      return index < 0 ? null : { seconds: events.splice(index, 1)[0][1] }
    }, name))
    assert(duration.seconds >= minimum, name + " must have a perceptible duration")
  }
  const width = () => rail.evaluate(el => el.getBoundingClientRect().width)
  const settled = expected => until("sidebar width " + expected, async () => Math.abs(await width() - expected) < .5)
  const traceCollapse = async reverse => main.evaluate(async reverse => {
    const rail = document.querySelector(".kit-sidebar")
    const nav = document.querySelector("#kit-nav")
    const toggle = document.querySelector("#toggle-sidebar")
    const width = () => rail.getBoundingClientRect().width
    const opened = width()
    toggle.click()
    const widths = []
    const edgeGaps = []
    for (let frame = 0; frame < 5; frame++) {
      await new Promise(resolve => requestAnimationFrame(resolve))
      widths.push(width())
      edgeGaps.push(Math.abs(nav.getBoundingClientRect().right - rail.getBoundingClientRect().right))
    }
    const inert = nav.inert
    if (reverse) toggle.click()
    return { opened, widths, edgeGaps, inert }
  }, reverse)

  try {
    await main.emulateMedia({ reducedMotion: "no-preference" })
    const expected = await width()
    assert(expected >= 64)
    const animated = await traceCollapse(false)
    assert(animated.inert)
    assert(animated.widths.some(value => value > 0 && value < animated.opened))
    assert(animated.edgeGaps.every(gap => gap < 2), "Sidebar should slide with the content area")
    await nav.waitFor({ state: "hidden" })
    await settled(0)
    await toggle.press("Tab")
    assert(await nav.evaluate(nav => !nav.contains(document.activeElement)))
    await toggle.click()
    await settled(expected)
    assert.equal(await nav.evaluate(nav => nav.inert), false)

    const reversed = await traceCollapse(true)
    assert(reversed.widths.some(value => value > 0 && value < reversed.opened))
    await settled(expected)
    assert.equal(await toggle.getAttribute("aria-expanded"), "true")
    assert.equal(await nav.evaluate(nav => nav.inert), false)

    await watch.evaluate(value => { value.events.length = 0 })
    await click("nav-text")
    const editor = main.locator("#scratch-text")
    await editor.fill("这段草稿在确认框关闭后仍然保留。")
    await finished("kit-panel-enter")
    assert.equal(await main.getByRole("tabpanel").count(), 1)

    await editor.focus()
    qa.closeMain()
    const dialog = main.getByRole("alertdialog")
    await dialog.waitFor()
    await finished("kit-dialog-enter")
    assert.equal(await dialog.locator("button:focus:not([data-confirm])").count(), 1)
    await main.keyboard.press("Escape")
    await finished("kit-dialog-exit")
    await dialog.waitFor({ state: "hidden" })
    await main.locator("#scratch-text:focus").waitFor()
    assert.equal(await editor.inputValue(), "这段草稿在确认框关闭后仍然保留。")
    await editor.fill("")
    await click("nav-general")
    await main.locator("#options:enabled").waitFor()

    const instantaneous = async () => {
      const reduced = await traceCollapse(false)
      assert(reduced.inert)
      assert(reduced.widths.every(value => value === 0))
      await toggle.click()
      await settled(expected)
      const duration = await main.locator("#panel-general").evaluate(el => parseFloat(getComputedStyle(el).animationDuration))
      assert(duration > 0 && duration < .001, "Reduced motion should still let the animation finish")
    }
    await click("reduce-motion")
    await main.locator("html[data-reduce-motion]").waitFor()
    await instantaneous()
    await click("reduce-motion")
    await main.locator("html:not([data-reduce-motion])").waitFor()
    await main.emulateMedia({ reducedMotion: "reduce" })
    await instantaneous()
    await main.emulateMedia({ reducedMotion: "no-preference" })

    qa.resizeMain(372, 475)
    await main.locator("#kit-nav[aria-orientation=horizontal]").waitFor()
    assert(await toggle.isHidden())
    await watch.evaluate(value => { value.events.length = 0 })
    await click("nav-text")
    await editor.waitFor()
    await finished("kit-panel-enter")
    assert(await main.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1))
    await click("nav-general")
    qa.resizeMain(736, 559)
    await main.locator("#kit-nav[aria-orientation=vertical]").waitFor()
    await settled(expected)
    console.log("Animated sidebar widths and reversal, wide and narrow panels, dialog focus and both reduced-motion modes passed")
  } finally {
    await main.emulateMedia({ reducedMotion: null })
    await watch.evaluate(value => value.stop())
    await watch.dispose()
  }
}
