<script lang="ts">
  /** The longest side of a picture: a list, or a number of the user's own ("Özel…"). */
  import Select from "./Select.svelte";
  import { CUSTOM, edgeChoices } from "./choices";
  import { store } from "./store.svelte";
  import { tr } from "./tr";

  let { edge, film, label, onchange }: { edge: number | null; film: boolean; label: string; onchange: (edge: number | null) => void } = $props();
  let own = $state<string | null>(null);
  const px = $derived(Number(own));
  const ok = $derived(own !== null && /^\d+$/.test(own) && px >= 16 && px <= 20_000);
  function save() {
    if (ok) onchange(px);
    own = null;
  }
</script>

{#if own === null}
  <Select value={edge} choices={edgeChoices(edge, film, store.lang)} {label} onchange={(v) => (v === CUSTOM ? (own = String(edge ?? "")) : onchange(v))} />
{:else}
  <!-- svelte-ignore a11y_autofocus -->
  <div class="own">
    <input
      class={["field", { bad: !!own && !ok }]}
      bind:value={own}
      inputmode="numeric"
      maxlength="5"
      autofocus
      aria-label={label}
      onblur={save}
      onkeydown={(e) => {
        if (e.key === "Enter") save();
        if (e.key === "Escape") {
          e.stopPropagation();
          own = null;
        }
      }}
    />
    <span>{tr("longestSide")}</span>
  </div>
{/if}

<style>
  .own {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .own .field {
    width: 84px;
    text-align: center;
    height: 34px;
  }
  span {
    font-size: 11.5px;
    color: var(--muted);
  }
</style>
