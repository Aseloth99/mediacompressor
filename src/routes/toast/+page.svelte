<script lang="ts">
  /**
   * The desktop notice (app-shell's toast.rs): a card at the bottom right while the window is not on screen: what a
   * run saved, an update. It never takes the focus, goes by itself after its time, but not while the pointer is on it.
   * The window follows the card's height (`notice_size`).
   */
  import { onMount } from "svelte";
  import "../../app.css";
  import "../../glass.css";
  import Icon from "#lib/Icon.svelte";
  import { call, onNotice } from "#lib/backend.ts";
  import type { NoticeView } from "#lib/api.ts";
  import { t, type Key } from "#lib/i18n.ts";
  import { notice } from "#lib/notice.ts";
  import { applyLook, detectSystemLang, resolveAccent, resolveDesign, resolveLang, resolveTheme } from "#lib/prefs.ts";

  let view = $state.raw<NoticeView | null>(null);
  let height = $state(0);
  const systemDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? false;

  const lang = $derived(resolveLang(view?.lang ?? "auto", detectSystemLang(navigator.language)));
  const toast = $derived(view?.toast ?? null);
  const ICON = { info: "info", success: "check", warn: "warning", error: "warning" } as const;
  const ACTION: Record<string, { key: Key; icon: string }> = { update: { key: "update", icon: "download" }, folder: { key: "openFolder", icon: "folder" }, show: { key: "showWindow", icon: "panel" } };
  const action = $derived(ACTION[toast?.action ?? ""]);

  let timer: ReturnType<typeof setTimeout> | null = null;
  let hovered = false;
  let armedFor = -1;
  const close = () => call<null>("notice_hide").catch(() => {});
  function arm(ms: number) {
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => (hovered ? arm(1500) : void close()), ms);
  }
  function take(v: NoticeView | null) {
    if (!v) return;
    view = v;
    applyLook(document.documentElement, resolveTheme(v.theme, systemDark), resolveDesign(v.style), resolveAccent(v.accent));
    if (v.toast && v.toast.seq !== armedFor) {
      armedFor = v.toast.seq;
      arm(v.toast.ms || 5000);
    }
  }
  const act = () => toast?.action && call<null>("notice_action", { action: toast.action }).catch(() => {});

  $effect(() => {
    document.documentElement.lang = lang;
  });
  // the window is as tall as the card and the frame around it (10 px on each side)
  $effect(() => {
    if (height) void call("notice_size", { height: Math.ceil(height) + 20 }).catch(() => {});
  });
  onMount(() => {
    call<NoticeView | null>("notice_state").then(take).catch(() => {});
    const off = onNotice(take);
    return () => {
      if (timer !== null) clearTimeout(timer);
      void off.then((f) => f());
    };
  });
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} />

{#if toast}
  <div class="shell toast tone-{toast.kind}" role="status" aria-label={t(lang, "appName")} bind:offsetHeight={height} onmouseenter={() => (hovered = true)} onmouseleave={() => (hovered = false)}>
    <span class="strip" aria-hidden="true"></span>
    <span class="ico"><Icon name={ICON[toast.kind]} size={20} /></span>
    <div class="txt">
      <b>{t(lang, "appName")}</b>
      <p class="msg">{notice(lang, toast.key, toast.arg)}</p>
      {#if action}<button class="btn sm primary one" onclick={act}><Icon name={action.icon} size={14} />{t(lang, action.key)}</button>{/if}
    </div>
    <button class="x" aria-label={t(lang, "close")} onclick={close}><Icon name="x" size={14} /></button>
  </div>
{/if}

<style>
  /* the window itself is transparent: only the card is painted */
  :global(html),
  :global(body) {
    background: transparent !important;
    overflow: hidden;
  }
  .toast {
    /* the tone is for the strip and the icon: `.tone-warn` alone would colour every word */
    color: var(--text);
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 10px;
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 12px 12px 13px 16px;
    background: var(--bg);
    border-radius: 16px;
    box-shadow:
      0 0 0 1px color-mix(in srgb, var(--lo) 45%, transparent),
      0 6px 18px rgba(0, 0, 0, 0.26);
    overflow: hidden;
  }
  :global(:root[data-style="glass"]) .toast {
    background: var(--g-menu);
    box-shadow:
      var(--g-shell-edge),
      0 6px 18px rgba(0, 0, 0, 0.26);
  }
  .strip {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 4px;
    background: var(--accent);
  }
  .tone-success .strip {
    background: var(--ok);
  }
  .tone-warn .strip {
    background: var(--warn);
  }
  .tone-error .strip {
    background: var(--bad);
  }
  .ico {
    display: grid;
    flex: none;
    margin-top: 1px;
    color: var(--accent-text);
  }
  .tone-success .ico {
    color: var(--ok-text);
  }
  .tone-warn .ico {
    color: var(--warn-text);
  }
  .tone-error .ico {
    color: var(--bad-text);
  }
  .txt {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .txt > b {
    font-size: 13px;
  }
  .msg {
    font-size: 12.5px;
    line-height: 1.4;
    margin-top: -4px;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .one {
    align-self: flex-start;
  }
  .x {
    flex: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
  }
  .x:hover {
    background: color-mix(in srgb, var(--text) 9%, transparent);
    color: var(--text);
  }
</style>
