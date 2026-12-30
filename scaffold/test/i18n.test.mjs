import assert from "node:assert/strict"
import test from "node:test"
import { createTranslator, interpolate, resolveLocale } from "../../packages/i18n/src/index.ts"

test("locale selection handles regional preferences, scripts and invalid tags", () => {
  const locales = ["zh-CN", "zh-TW", "en-US", "en-GB"]
  assert.equal(resolveLocale(locales, ["invalid@", "zh_HK"], "en-US"), "zh-TW")
  assert.equal(resolveLocale(locales, ["en-gb-u-nu-latn"], "zh-CN"), "en-GB")
  assert.equal(resolveLocale(locales, ["de", "en-AU"], "zh-CN"), "en-US")
  assert.equal(resolveLocale(locales, ["fr"], "zh-CN"), "zh-CN")
  assert.throws(() => resolveLocale(locales, ["en-US"], "fr"), RangeError)
})

test("messages fall back by key and interpolation treats values as text", () => {
  const catalog = {
    "zh-CN": { save: "保存", result: "已保存 {file}", cancel: "取消" },
    "en-US": { save: "Save", result: "Saved {file}" },
  }
  const en = createTranslator(catalog, "zh-CN", ["en"])
  assert.equal(en.t("result", {file: "<a>{count}</a>", count: 42}), "Saved <a>{count}</a>")
  assert.equal(en.t("cancel"), "取消")
  assert.equal(en.t("missing"), "missing")
  assert.equal(en.t("constructor"), "constructor")
  assert.equal(interpolate("{x}-{x}-{missing}-{toString}", { x: 0 }), "0-0-{missing}-{toString}")
  assert.equal(en.number(3150), "3,150")
  assert.equal(en.date(0, { year: "numeric", timeZone: "UTC" }), "1970")
})
