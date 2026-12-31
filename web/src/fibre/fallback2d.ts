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

  const f = u.free[0] ?? 1;
  const mix = (a: number, b: number) => Math.round(Math.min(1, a * (1 - f) + b * f) * 255);
  const r = mix(u.ink[0] ?? 0.5, u.loose[0] ?? 0.42);
  const g = mix(u.ink[1] ?? 1.0, u.loose[1] ?? 0.52);
  const b = mix(u.ink[2] ?? 0.83, u.loose[2] ?? 0.53);
  const slack = u.slack[0] ?? 1;
  const flow = u.flow[0] ?? 0;
  const cut = u.cut[0] ?? 0;
  ctx.lineWidth = Math.max(1, (1.2 + flow * 0.6) * dpr);

  const count = 22;
  for (let i = 0; i < count; i++) {
    const t = i / (count - 1);
    const y0 = h * (0.14 + t * 0.64);
    const amp = (14 + (i % 5) * 14) * slack * dpr;
    const phase = u.tau * 0.45 + u.phase[0]! * 0.4 + i * 0.65;
    const alpha = (0.12 + (i % 4) * 0.045 + flow * 0.14) * (u.lit[0] ?? 1);
    ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${Math.min(0.85, alpha).toFixed(3)})`;
    if (cut > 0.02) {
      const gap = w * cut * 0.45;
      ctx.beginPath();
      ctx.moveTo(0, y0);
      ctx.quadraticCurveTo(w * 0.25, y0 + Math.sin(phase) * amp, Math.max(0, w * 0.5 - gap), y0);
      ctx.moveTo(Math.min(w, w * 0.5 + gap), y0);
      ctx.quadraticCurveTo(w * 0.75, y0 - Math.cos(phase * 0.8) * amp, w, y0);
      ctx.stroke();
    } else {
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
}
