<script lang="ts">
  import { ICONS, type IconName } from './icons';

  let { name, size = 20, color = 'currentColor' }: { name: IconName; size?: number; color?: string } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke={color}
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  style="flex: none;"
>
  <path d={ICONS[name]} />
</svg>
