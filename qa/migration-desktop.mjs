import assert from "node:assert/strict"
import { launch, until } from "./windows.mjs"

export async function verify(exe, identifier, work, profile, stage) {
  const qa = await launch(exe, identifier, work, profile)
  try {
    const { main } = qa
    const note = main.locator("#note:enabled")
    const saved = "v1.1.0 · 旧版便签"
    const updated = saved + " · 2.0"
    await note.waitFor()
    if (stage === "original") {
      assert.equal(await note.inputValue(), "")
      await note.fill(saved)
      await main.locator("#theme-dark").click()
      await main.locator("#save").click()
      await main.locator("#reload:enabled").waitFor()
      await main.locator("#save:disabled").waitFor()
    } else {
      assert.equal(await note.inputValue(), stage === "restored" ? updated : saved)
    }
    assert.equal(await main.locator("html").getAttribute("data-theme"), "dark")
    if (stage === "template") {
      await note.fill(updated)
      await main.locator("#language").click()
      await main.getByRole("option", { name: "English", exact: true }).click()
      await note.press("Control+s")
      await main.getByText("Saved", { exact: true }).waitFor()
      await main.locator("#toggle-clock").click()
      const clock = await qa.find("clock")
      await clock.locator(".clock[lang=en-US]").waitFor()
      await main.locator("#toggle-clock:enabled").click()
      await until("clock destruction", () => clock.isClosed())
      await note.fill("Unsaved")
      await main.locator("#quit").click()
      const dialog = main.getByRole("alertdialog")
      await dialog.waitFor()
      await main.keyboard.press("Escape")
      await dialog.waitFor({ state: "hidden" })
      assert.equal(await note.inputValue(), "Unsaved")
      await main.locator("#quit").click()
      await dialog.locator("[data-confirm]").click()
    } else {
      assert.equal(await main.locator("#language").count(), 0)
      await main.locator("#quit").click()
    }
    await qa.exited()
    assert.deepEqual(qa.issues, [])
    console.log("WebView2", stage, "passed")
  } finally {
    await qa.dispose()
  }
}
