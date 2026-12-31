/** Lightweight 2D Canvas fallback when WebGL2 is unavailable or shader compilation fails. */
import type { FibreUniforms } from './uniforms';

export function drawFallback2d(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  u: FibreUniforms,
  dpr: number,
): void {
  ctx.fillStyle = '#000000';
  ctx.fillRect(0, 0, w, h);

  const r = Math.round(Math.min(1, u.ink[0] ?? 0.5) * 255);
  const g = Math.round(Math.min(1, u.ink[1] ?? 1.0) * 255);
  const b = Math.round(Math.min(1, u.ink[2] ?? 0.83) * 255);
  ctx.lineWidth = Math.max(1, 1.2 * dpr);

  const count = 22;
  for (let i = 0; i < count; i++) {
    const t = i / (count - 1);
    const y0 = h * (0.14 + t * 0.64);
    const amp = (18 + (i % 5) * 16) * dpr;
    const phase = u.tau * 0.45 + i * 0.65;
    ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${(0.12 + (i % 4) * 0.045).toFixed(3)})`;
    ctx.beginPath();
    ctx.moveTo(0, y0);
    ctx.bezierCurveTo(
      w * 0.33, y0 + Math.sin(phase) * amp,
      w * 0.66, y0 - Math.cos(phase * 0.8) * amp,
      w, y0 + Math.sin(phase * 0.6) * amp * 0.5,
    );
    ctx.stroke();
  }
}
