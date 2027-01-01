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
  <span class="room" aria-hidden="true">{label}</span>
  <span class="room" aria-hidden="true">{sure}</span>
  <span>{armed ? sure : label}</span>
</button>

<style>
  .arm {
    position: relative;
    overflow: hidden;
    display: inline-grid;
    place-items: center;
    min-width: 88px;
    min-height: var(--primary-h);
    padding: 0 18px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge-quiet);
    background: var(--well);
    color: var(--text);
    font-weight: 700;
    font-size: 14px;
    white-space: nowrap;
  }
  .arm.compact {
    min-height: var(--target);
    padding: 0 12px;
  }
  .arm:hover {
    border-color: var(--main);
  }
  /* Room for both labels from the start, so nothing moves under the pointer. */
  .arm span { grid-area: 1 / 1; }
  .room { visibility: hidden; }
  .arm.armed {
    border-color: var(--danger);
    color: var(--danger);
    background: var(--danger-well);
  }
  /* Runs out over the time there is to confirm (arm-ms). */
  .arm.armed::after {
    content: '';
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--danger);
    transform-origin: left;
    animation: drain 3000ms linear forwards;
  }
  :global([dir='rtl']) .arm.armed::after { transform-origin: right; }
  @keyframes drain { to { transform: scaleX(0); } }
  /* A guard, not a motion: base.css must not cut it short. */
  @media (prefers-reduced-motion: reduce) {
    .arm.armed::after { animation-duration: 3000ms !important; animation-timing-function: steps(3, end); }
  }
</style>
