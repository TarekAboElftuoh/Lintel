<script lang="ts">
  /** Mobile-safe QR camera scanner (getUserMedia + lazy jsQR) with clean denial/no-camera fallback. */
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';

  let {
    onCode,
    onFallbackCode,
    acceptRaw = false,
  }: {
    onCode: (code: string) => void;
    onFallbackCode: () => void;
    acceptRaw?: boolean;
  } = $props();

  let videoEl = $state<HTMLVideoElement | null>(null);
  let errorKey = $state<string | null>(null);

  function extractCode(raw: string): string | null {
    if (acceptRaw && (raw.startsWith('L1O:') || raw.startsWith('L1A:'))) return raw.trim();
    const hash = /[#?&]r=(\d{6})\b/.exec(raw);
    if (hash) return hash[1]!;
    const plain = /^\s*(\d{3})[\s-]?(\d{3})\s*$/.exec(raw);
    return plain ? `${plain[1]}${plain[2]}` : null;
  }

  $effect(() => {
    let alive = true;
    let stream: MediaStream | null = null;
    let raf = 0;
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d', { willReadFrequently: true });

    const stop = () => {
      alive = false;
      if (raf) cancelAnimationFrame(raf);
      stream?.getTracks().forEach((t) => t.stop());
      stream = null;
    };

    const start = async () => {
      if (!navigator.mediaDevices?.getUserMedia) {
        errorKey = 'web.qr.unsupported';
        return;
      }
      try {
        stream = await navigator.mediaDevices.getUserMedia({
          video: { facingMode: 'environment' },
          audio: false,
        });
      } catch (err) {
        if (!alive) return;
        const name = (err as { name?: string })?.name ?? '';
        errorKey = name === 'NotAllowedError' || name === 'SecurityError'
          ? 'web.qr.denied'
          : name === 'NotFoundError' || name === 'OverconstrainedError'
            ? 'web.qr.nocam'
            : 'web.qr.unsupported';
        return;
      }
      if (!alive || !videoEl) {
        stop();
        return;
      }
      const { default: jsQR } = await import('jsqr');
      if (!alive || !videoEl) {
        stop();
        return;
      }
      videoEl.srcObject = stream;
      await videoEl.play().catch(() => {});

      const scan = () => {
        if (!alive || !videoEl || !ctx) return;
        if (videoEl.readyState >= 2 && videoEl.videoWidth > 0) {
          canvas.width = videoEl.videoWidth;
          canvas.height = videoEl.videoHeight;
          ctx.drawImage(videoEl, 0, 0, canvas.width, canvas.height);
          const img = ctx.getImageData(0, 0, canvas.width, canvas.height);
          const hit = jsQR(img.data, img.width, img.height, { inversionAttempts: 'dontInvert' });
          const code = hit?.data ? extractCode(hit.data) : null;
          if (code) {
            stop();
            onCode(code);
            return;
          }
        }
        raf = requestAnimationFrame(scan);
      };
      raf = requestAnimationFrame(scan);
    };

    start();
    return stop;
  });
</script>

{#if errorKey}
  <div class="err-box" role="alert">
    <p class="err-msg">{tr(store.lang, errorKey)}</p>
    <button type="button" class="fallback-btn" onclick={onFallbackCode}>
      {tr(store.lang, 'web.qr.usecode')}
    </button>
  </div>
{:else}
  <div class="cam-frame">
    <video bind:this={videoEl} playsinline muted autoplay></video>
  </div>
{/if}

<style>
  .cam-frame {
    width: 208px;
    height: 208px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge-quiet);
    overflow: hidden;
    background: var(--well);
  }
  video {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .err-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 16px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge-quiet);
    background: var(--well);
    text-align: center;
    max-width: 280px;
  }
  .err-msg {
    margin: 0;
    color: var(--text-dim);
    font-size: 13px;
  }
  .fallback-btn {
    min-height: var(--target);
    padding: 0 16px;
    border-radius: var(--radius-control);
    background: var(--main);
    color: var(--on-main);
    font-weight: 700;
    font-size: 13px;
  }
  .fallback-btn:hover {
    background: var(--main-hover);
  }
</style>
