<script lang="ts">
  /** Two-step destructive confirmation button (3000ms arm, 400ms settle). */
  let {
    label,
    sure,
    onConfirm,
    compact = false,
  }: { label: string; sure: string; onConfirm: () => void; compact?: boolean } = $props();

  let armed = $state(false);
  let ready = $state(false);
  let armTimer = 0;
  let settleTimer = 0;

  function clearTimers() {
    window.clearTimeout(armTimer);
    window.clearTimeout(settleTimer);
  }

  function click() {
    if (!armed) {
      armed = true;
      ready = false;
      clearTimers();
      settleTimer = window.setTimeout(() => (ready = true), 400);
      armTimer = window.setTimeout(() => {
        armed = false;
        ready = false;
      }, 3000);
      return;
    }
    if (!ready) return;
    clearTimers();
    armed = false;
    ready = false;
    onConfirm();
  }
</script>

<button type="button" class="arm" class:armed class:compact onclick={click}>
  {armed ? sure : label}
</button>

<style>
  .arm {
    min-height: var(--primary-h);
    padding: 0 16px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge-quiet);
    background: var(--canvas);
    color: var(--text-dim);
    font-weight: 600;
    font-size: 13px;
    white-space: nowrap;
    transition: border-color var(--press-ms) var(--ease), color var(--press-ms) var(--ease),
      transform var(--press-ms) var(--ease);
  }
  .arm.compact {
    min-height: var(--target);
    padding: 0 12px;
  }
  .arm:hover {
    border-color: var(--edge);
    color: var(--text);
  }
  .arm:active {
    transform: scale(0.97);
  }
  .arm.armed {
    border-color: var(--danger);
    color: var(--danger);
    background: #1a080c;
  }
</style>
