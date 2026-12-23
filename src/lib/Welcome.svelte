<script lang="ts">
  /** Shown once: how it works, what is new, and two switches worth knowing. */
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Switch from "./Switch.svelte";
  import { store } from "./store.svelte";
  import { tr } from "./tr";
  import type { Key } from "./i18n";

  let menu = $state(store.app?.shellMenu ?? true);
  let busy = $state(false);
  const POINTS: { icon: string; title: Key; text: Key }[] = [
    { icon: "plus", title: "wAdd", text: "wAddText" },
    { icon: "gauge", title: "wSmart", text: "wSmartText" },
    { icon: "compare", title: "wCompare", text: "wCompareText" },
    { icon: "bolt", title: "wFast", text: "wFastText" },
  ];
  async function start() {
    if (busy) return;
    busy = true;
    if (menu !== store.app?.shellMenu) await store.cmd("set_shell_menu", { enabled: menu });
    await store.set({ welcomed: true });
    busy = false;
  }
</script>

<Dialog title={tr("welcomeTitle")} icon="logo" size="wide" backdropCloses={false}>
  <ul>
    {#each POINTS as p (p.title)}
      <li><span class="ico"><Icon name={p.icon} size={18} /></span><span><b>{tr(p.title)}</b><small>{tr(p.text)}</small></span></li>
    {/each}
  </ul>
  <Switch checked={menu} label={tr("shellMenu")} hint={tr("shellMenuHint")} onchange={(v) => (menu = v)} />
  {#snippet actions()}
    <button class="btn primary big" disabled={busy} onclick={start}>{tr("welcomeStart")}</button>
  {/snippet}
</Dialog>

<style>
  ul {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 13px;
    margin-bottom: 4px;
  }
  li {
    display: flex;
    gap: 13px;
    align-items: center;
  }
  .ico {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 13px;
    display: grid;
    place-items: center;
    color: var(--accent-text);
    box-shadow: var(--raised-sm);
  }
  li > span:last-child {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  b {
    font-weight: 650;
  }
  small {
    font-size: 12px;
    line-height: 1.4;
    color: var(--muted);
  }
</style>
