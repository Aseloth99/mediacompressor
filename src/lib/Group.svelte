<script lang="ts">
  /** A part of the settings column that opens and closes; closed, it says in a few words how it is set. */
  import type { Snippet } from "svelte";
  import { slide } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { openGroups, toggleGroup } from "./groups.svelte";

  let { id, icon, title, sum, children }: { id: string; icon: string; title: string; sum: string; children: Snippet } = $props();
  const open = $derived(openGroups.has(id));
</script>

<section class={["group", { open }]}>
  <button class="head" aria-expanded={open} onclick={() => toggleGroup(id)}>
    <span class="ico"><Icon name={icon} size={15} /></span>
    <b>{title}</b>
    {#if !open}<span class="sum">{sum}</span>{/if}
    <span class="chev"><Icon name="down" size={14} /></span>
  </button>
  {#if open}
    <div class="body" transition:slide={{ duration: 170 }}>{@render children()}</div>
  {/if}
</section>

<style>
  .group {
    border-top: 1px solid color-mix(in srgb, var(--text) 9%, transparent);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    height: 42px;
    padding: 0 2px;
    background: transparent;
    text-align: left;
    border-radius: 8px;
  }
  .ico {
    display: grid;
    color: var(--accent-text);
    flex: none;
  }
  b {
    font-weight: 650;
    font-size: 13px;
    flex: none;
  }
  .sum {
    flex: 1;
    min-width: 0;
    text-align: right;
    font-size: 11.5px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chev {
    margin-left: auto;
    display: grid;
    color: var(--muted);
    transition: rotate 0.17s;
    flex: none;
  }
  .sum + .chev {
    margin-left: 0;
  }
  .open .chev {
    rotate: 180deg;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 2px 4px 16px;
    margin: 0 -2px;
  }
</style>
