import { createContext, useContext, useEffect, useLayoutEffect } from "react"
import { invoke } from "@tauri-apps/api/core"
import { describe } from "./errors"
import { createTranslator, type Translator } from "@tauri-desktop-kit/i18n"
import { useTranslator } from "@tauri-desktop-kit/i18n/react"
import { english } from "./messages"

export type Language = "system" | "zh-CN" | "en-US"
const resources = { "zh-CN": {}, "en-US": english }
const fallback = "zh-CN"
export const Messages = createContext(createTranslator(resources, fallback, []))
export const useMessages = () => useContext(Messages)

export function useLanguage(language: Language) {
  const messages = useTranslator(resources, fallback, language)
  useLayoutEffect(() => { document.documentElement.lang = messages.locale }, [messages.locale])
  return messages
}

export function useTrayLanguage(language: Language | undefined, onError: (message: string) => void) {
  const { locale } = useTranslator(resources, fallback, language)
  useEffect(() => {
    if (language) void invoke("set_tray_language", { english: locale === "en-US" })
      .catch(reason => onError(describe(reason)))
  }, [language, locale, onError])
}

export function feedback(t: Translator["t"], message?: string | null) {
  if (!message) return ""
  const command = message.match(/^(.*)（([\w.-]+)）$/)
  return command ? t(command[1]) + " (" + command[2] + ")" : t(message)
}
