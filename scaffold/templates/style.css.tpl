@import "tailwindcss" source(none);
@import "tw-animate-css";
@import "shadcn/tailwind.css";
@import "@tauri-desktop-kit/theme/tailwind.css";
@import "@tauri-desktop-kit/react-ui/styles.css";
@import "@tauri-desktop-kit/react-shell/styles.css";
@import "./brand.css";

@source "./";
@source "../node_modules/@tauri-desktop-kit/react-ui/src";
@source "../node_modules/@tauri-desktop-kit/react-shell/src";

@theme inline {
  --font-sans: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", sans-serif;
}

:root { --side: clamp(14px, 4vw, 28px); }

@layer base {
  * { @apply border-border; scrollbar-width: thin; scrollbar-color: var(--input) transparent; }
  body { @apply font-sans text-foreground; overflow: hidden; font-size: 13px; user-select: none; }
  .lucide { stroke-width: 1.65; }
  button:enabled { cursor: pointer; }
}

.tools {
  display: flex;
  align-items: center;
  flex: none;
  gap: 6px;
  padding: 12px var(--side);
  border-bottom: 1px solid var(--border);
  background: color-mix(in srgb, var(--accent) 20%, var(--background));
}
.tools > label { display: inline-flex; align-items: center; gap: 8px; font-weight: 500; }
.tools > label svg { width: 17px; height: 17px; color: var(--brand); }
.tools .kit-segments { margin-left: auto; width: 244px; grid-template-columns: 1.3fr 1fr 1fr; }
.tools .kit-segments label { min-height: 26px; }
#language { min-width: 0; width: 46px; gap: 2px; padding-inline: 6px; }
#reload { color: var(--muted-foreground); }
#reload svg { width: 14px; height: 14px; }

#note {
  min-height: 0;
  flex: 1;
  resize: none;
  padding: 18px var(--side);
  outline: none;
  font-size: 15px;
  line-height: 1.85;
  caret-color: var(--primary);
  user-select: text;
}
#note:focus-visible { box-shadow: inset 2px 0 var(--ring); }
#note::placeholder { color: var(--muted-foreground); }
#note::selection { color: var(--primary-foreground); background: var(--primary); }

.kit-action-bar button { font-size: 13px; }
.kit-action-bar button svg { width: 15px; height: 15px; }
.auxiliary { display: flex; gap: 4px; color: var(--muted-foreground); margin-left: -6px; }
.auxiliary button[aria-pressed="true"] { color: var(--primary); background: var(--accent); }
#save, #retry { min-width: 78px; }

@media (max-width: 472px) {
  .tools { padding-block: 8px; gap: 3px; }
  .tools .kit-segments { width: 160px; }
  .tools .kit-segments svg { display: none; }
  .auxiliary button { padding-inline: 6px; }
  #note { padding-block: 12px; }
}
@media (max-width: 365px) {
  .tools > label svg, .auxiliary button svg { display: none; }
  .tools .kit-segments { width: 150px; }
}

@media (prefers-reduced-motion: reduce) {
  *, ::before, ::after { transition-duration: 0s !important; animation-duration: 0s !important; }
}

.clock {
  display: flex;
  height: 100dvh;
  align-items: center;
  justify-content: center;
  gap: 12px;
  border-radius: 16px;
  background: var(--brand);
  color: var(--primary-foreground);
  font-variant-numeric: tabular-nums;
  font-size: 11px;
  line-height: 1.6;
}
.clock strong { font-weight: 500; font-size: 28px; letter-spacing: -.03em; }
