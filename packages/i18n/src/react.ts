import { useMemo, useSyncExternalStore } from "react"
import { createTranslator, type Resources } from "./index"

function subscribe(update: () => void) {
  window.addEventListener("languagechange", update)
  return () => window.removeEventListener("languagechange", update)
}

const systemLanguages = () => navigator.languages?.join(",") || navigator.language || ""
const empty = () => ""
const fixed = () => () => {}

/** Keep catalogs outside render. The host owns persistence and document.lang. */
export function useTranslator(resources: Resources, fallback: string, preference = "system") {
  const auto = preference === "system"
  const languages = useSyncExternalStore(auto ? subscribe : fixed, auto ? systemLanguages : empty, empty)
  return useMemo(() => createTranslator(resources, fallback,
    auto ? languages.split(",") : [preference]), [resources, fallback, auto, languages, preference])
}
