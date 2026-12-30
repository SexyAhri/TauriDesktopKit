export type Messages = Readonly<Record<string, string>>
export type Resources = Readonly<Record<string, Messages>>
export type Values = Readonly<Record<string, string | number>>

function tag(value: string) {
  try {
    return new Intl.Locale(value.replaceAll("_", "-"))
  } catch {
    return undefined
  }
}

/** Match the requested region before falling back to a supported language.
 * Return the original catalog key so aliases and canonicalization stay usable. */
export function resolveLocale(supported: readonly string[], preferred: readonly string[], fallback: string) {
  const locales = supported.map(key => ({ key, tag: tag(key) }))
  if (!locales.some(item => item.key === fallback && item.tag)) {
    throw new RangeError("A supported fallback locale is required")
  }
  for (const value of preferred) {
    const wanted = tag(value)
    if (!wanted) continue
    const sameLanguage = locales.filter(item => item.tag?.language === wanted.language)
    const found = sameLanguage.find(item => item.tag?.baseName === wanted.baseName)
      ?? sameLanguage.find(item => item.tag?.maximize().script === wanted.maximize().script)
      ?? sameLanguage[0]
    if (found) return found.key
  }
  return fallback
}

/** Text only. Values are never reparsed as markup or as additional slots. */
export function interpolate(message: string, values: Values = {}) {
  return message.replace(/\{(\w+)\}/g, (slot, key: string) =>
    Object.hasOwn(values, key) ? String(values[key]) : slot)
}

export function createTranslator(resources: Resources, fallback: string, preferred: readonly string[]) {
  const key = resolveLocale(Object.keys(resources), preferred, fallback)
  const selected = resources[key]
  const base = resources[fallback]
  const locale = tag(key)!.baseName
  const t = (id: string, values?: Values) => {
    const message = Object.hasOwn(selected, id) ? selected[id]
      : Object.hasOwn(base, id) ? base[id] : id
    return values ? interpolate(message, values) : message
  }
  return {
    locale,
    t,
    number: (value: number, options?: Intl.NumberFormatOptions) =>
      new Intl.NumberFormat(locale, options).format(value),
    date: (value: Date | number, options?: Intl.DateTimeFormatOptions) =>
      new Intl.DateTimeFormat(locale, options).format(value),
  }
}

export type Translator = ReturnType<typeof createTranslator>
