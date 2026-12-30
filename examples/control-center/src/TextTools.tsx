import { feedback as localize, useMessages } from "./language"
import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { ClipboardPaste, Copy, FileText, FolderOpen, Keyboard, Save } from "lucide-react"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import {
  Button, Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue, Switch,
} from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"
import "./text.css"

type Document = { text: string; name: string }
type Saved = { name: string; warning: string | null }
type Shortcut = { choices: string[]; selected: string | null }
type Props = { active: boolean; installing: boolean; onDirty: (dirty: boolean) => void }
type Feedback = { message: string; error?: boolean }

const limit = 1024 * 1024
const editorText = (value: string) => value.replace(/\r\n?/g, "\n")

// textarea 一律返回 LF。未改动的文件保留全部原换行，编辑后沿用第一种。
function outputText(value: string, original?: string) {
  if (!original || !original.includes("\r")) return value
  if (value === editorText(original)) return original
  const ending = original.match(/\r\n?|\n/)?.[0] ?? "\n"
  return value.replaceAll("\n", ending)
}

export function TextTools({ active, installing, onDirty }: Props) {
  const { t, locale } = useMessages()
  const [text, setText] = useState("")
  const [file, setFile] = useState<Document>()
  const [incoming, setIncoming] = useState<Document>()
  const [busy, setBusy] = useState(false)
  const [notify, setNotify] = useState(false)
  const [shortcut, setShortcut] = useState<Shortcut>()
  const [feedback, setFeedback] = useState<Feedback>()
  const [dropError, setDropError] = useState("")
  const editor = useRef<HTMLTextAreaElement>(null)
  const output = useMemo(() => outputText(text, file?.text), [text, file])
  const bytes = useMemo(() => new TextEncoder().encode(output).byteLength, [output])
  const tooLarge = bytes > limit
  const dirty = file?.name ? output !== file.text : !!text
  const locked = busy || installing || !!incoming
  const feedbackText = tooLarge ? "超过 1 MiB，请缩短文本。" : feedback?.message

  useEffect(() => { onDirty(dirty) }, [dirty, onDirty])

  async function run(action: () => Promise<void>) {
    setFeedback(undefined)
    setBusy(true)
    try {
      await action()
    } catch (error) {
      setFeedback({ message: describe(error), error: true })
    } finally {
      setBusy(false)
    }
  }

  async function readShortcut() {
    setShortcut(await invoke<Shortcut>("text_shortcut"))
  }

  useEffect(() => {
    if (active && !shortcut) void run(readShortcut)
  }, [active, shortcut])

  async function changeShortcut(next: string) {
    if (!shortcut) return
    const key = next === "off" ? null : next
    await invoke("set_text_shortcut", { key })
    setShortcut({ ...shortcut, selected: key })
    setFeedback({ message: key ? "本次运行有效" : "已关闭快捷键" })
  }

  function replace(doc: Document) {
    setIncoming(undefined)
    setFile(doc)
    setText(editorText(doc.text))
    requestAnimationFrame(() => {
      editor.current?.focus()
      editor.current?.setSelectionRange(0, 0)
    })
  }

  async function receive(source: "open" | "paste" | "drop", id?: number) {
    let next: Document | null
    if (source === "paste") {
      const content = await invoke<string>("paste_text")
      if (!content) {
        setFeedback({ message: "剪贴板中没有文本。" })
        return
      }
      next = { text: content, name: "" }
    } else {
      next = source === "open"
        ? await invoke<Document | null>("open_text")
        : await invoke<Document>("take_text_drop", { id })
    }
    if (!next) return
    const same = text === editorText(next.text)
    if (same && source === "paste") return
    if ((text || dirty) && !same) setIncoming(next)
    else replace(next)
  }

  const onDrop = useEffectEvent((id: number) => {
    if (active && !locked) void run(() => receive("drop", id))
  })

  useEffect(() => {
    if (!active || locked) return
    let stopped = false
    setDropError("")
    const subscription = listen<number>("text-drop", event => {
      if (!stopped) onDrop(event.payload)
    }, { target: "main" })
    void subscription.then(() => {
      if (!stopped) return invoke("set_text_drop_enabled", { enabled: true })
    }).catch(() => {
      if (!stopped) setDropError("拖放不可用，请使用打开。")
    })
    return () => {
      stopped = true
      void invoke("set_text_drop_enabled", { enabled: false }).catch(() => {})
      void subscription.then(stop => stop()).catch(() => {})
    }
  }, [active, locked])

  async function copy() {
    await invoke("copy_text", { text: output })
    setFeedback({ message: "已复制全文" })
  }

  async function save() {
    const saved = await invoke<Saved | null>("save_text", { text: output, notify, english: locale === "en-US" })
    if (!saved) return
    setFile({ text: output, name: saved.name })
    setFeedback({ message: saved.warning ?? "已保存", error: !!saved.warning })
  }

  return (
    <section className="text-tools" aria-label={t("文本暂存")} inert={installing} aria-busy={busy}>
      <div className="text-workspace">
        <div className="text-toolbar">
          <div className="text-shortcut">
            <label htmlFor="text-shortcut"><Keyboard aria-hidden />{t("唤起主窗")}</label>
            {shortcut || busy ? (
              <Select value={shortcut?.selected ?? "off"} disabled={locked || !shortcut}
                onValueChange={next => void run(() => changeShortcut(next))}>
                <SelectTrigger id="text-shortcut" size="sm" aria-label={t("唤起主窗快捷键")} title={t("全局快捷键，仅本次运行有效")}>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    <SelectLabel>{t("仅本次运行有效")}</SelectLabel>
                    <SelectItem value="off">{t("停用")}</SelectItem>
                    {shortcut?.choices.map(key => <SelectItem key={key} value={key}>{key}</SelectItem>)}
                  </SelectGroup>
                </SelectContent>
              </Select>
            ) : <Button variant="outline" size="sm" onClick={() => void run(readShortcut)}>{t("重新读取")}</Button>}
          </div>
          <div className="text-actions" role="group" aria-label={t("文本操作")}>
            <Button id="text-open" variant="ghost" size="sm" disabled={locked} onClick={() => void run(() => receive("open"))}>
              <FolderOpen />{t("打开")}
            </Button>
            <Button id="text-paste" variant="ghost" size="sm" disabled={locked} onClick={() => void run(() => receive("paste"))}>
              <ClipboardPaste />{t("粘贴")}
            </Button>
            <Button id="text-copy" variant="ghost" size="sm" disabled={locked || tooLarge || !text}
              title={t("复制全文")} onClick={() => void run(copy)}><Copy />{t("复制")}</Button>
          </div>
        </div>
        {dropError && <p role="alert" className="problem">{t(dropError)}</p>}
        {incoming && (
          <div className="text-replace" role="group" aria-label={t("替换文本")}
            onKeyDown={event => { if (event.key === "Escape") setIncoming(undefined) }}>
            <span role="alert">{t("替换当前文本？")}</span>
            <Button id="text-keep" autoFocus size="sm" variant="outline" onClick={() => setIncoming(undefined)}>{t("保留")}</Button>
            <Button id="text-replace" size="sm" onClick={() => replace(incoming)}>{t("替换")}</Button>
          </div>
        )}
        <div className="text-paper">
          <textarea id="scratch-text" ref={editor} aria-label={t("文本内容")} aria-describedby="text-info"
            readOnly={locked} value={text} spellCheck={false} autoComplete="off"
            placeholder={dropError ? t("输入文本，或打开 TXT、MD 文件") : t("输入文本，或拖入 TXT、MD 文件")}
            onChange={event => {
              setText(event.target.value)
              setFeedback(undefined)
            }} />
          <div id="text-info">
            <FileText aria-hidden />
            <span className="text-name" title={file?.name}>{file?.name || t("未命名")}</span>
            {dirty && <span className="text-unsaved">{t("未另存，退出时清空")}</span>}
            <span className="text-size">{bytes < 1024 ? bytes + " B" : (bytes / 1024).toFixed(1) + " KiB"}</span>
          </div>
        </div>
      </div>
      <ActionBar statusId="text-feedback" error={tooLarge || feedback?.error} status={localize(t, feedbackText)}
        leading={
          <label className="text-notify" htmlFor="text-notify">
            <Switch id="text-notify" checked={notify} disabled={locked} onCheckedChange={setNotify} />{t("保存后通知")}
          </label>
        }>
        <Button id="text-save" size="sm" disabled={locked || tooLarge || !text} onClick={() => void run(save)}>
          <Save />{t("另存为")}
        </Button>
      </ActionBar>
    </section>
  )
}
