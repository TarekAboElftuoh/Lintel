/** WebGL2 instanced Fibre Web renderer with adaptive FPS (120/90/60/30 + 0 hidden) & 2D fallback. */
import { BUNDLES, buildVertexSource, SEGMENTS_DESKTOP, SEGMENTS_MOBILE } from './shader-vert';
import { FRAGMENT_SRC } from './shader-frag';
import { AdaptiveQuality } from './quality';
import { FibreLight, type FibreSceneInput } from './state';
import { drawFallback2d } from './fallback2d';

export class FibreRenderer {
  private readonly canvas: HTMLCanvasElement;
  private readonly gl: WebGL2RenderingContext | null;
  private readonly ctx2d: CanvasRenderingContext2D | null = null;
  private program: WebGLProgram | null = null;
  private vao: WebGLVertexArrayObject | null = null;
  private readonly locs = new Map<string, WebGLUniformLocation | null>();
  private readonly light = new FibreLight();
  private readonly quality: AdaptiveQuality;
  private readonly segments: number;
  private readonly getScene: () => FibreSceneInput;
  private readonly onRail?: (rail: number) => void;
  private readonly mq: MediaQueryList;
  private rafId = 0;
  private lastDrawMs = 0;
  private hidden = false;
  private contextLost = false;
  private destroyed = false;
  private hzSamples: number[] = [];
  private lastRafMs = 0;

  constructor(
    canvas: HTMLCanvasElement,
    getScene: () => FibreSceneInput,
    onRail?: (rail: number) => void,
  ) {
    this.canvas = canvas;
    this.getScene = getScene;
    this.onRail = onRail;
    const mobile = window.innerWidth <= 760 || /Android|iPhone|iPad/i.test(navigator.userAgent);
    this.segments = mobile ? SEGMENTS_MOBILE : SEGMENTS_DESKTOP;
    this.quality = new AdaptiveQuality(mobile);

    this.gl = canvas.getContext('webgl2', {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      powerPreference: 'low-power',
    });

    if (this.gl) {
      this.initGl(this.gl);
    } else {
      this.ctx2d = canvas.getContext('2d', { alpha: false });
    }

    this.mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    this.light.setReducedMotion(this.mq.matches);
    this.mq.addEventListener('change', this.onMotionChange);

    canvas.addEventListener('webglcontextlost', this.onContextLost);
    canvas.addEventListener('webglcontextrestored', this.onContextRestored);
    document.addEventListener('visibilitychange', this.onVisibility);
    window.addEventListener('pagehide', this.onPageHide);
    window.addEventListener('resize', this.onResize);
    this.pollBattery();
    this.onResize();
    this.wake();
  }

  private initGl(gl: WebGL2RenderingContext): void {
    this.locs.clear();
    const prog = this.compile(gl, buildVertexSource(this.segments), FRAGMENT_SRC);
    if (!prog) { this.program = null; this.vao = null; return; }
    this.program = prog;
    this.vao = gl.createVertexArray();
    gl.useProgram(prog);
    gl.bindVertexArray(this.vao);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE);
    gl.clearColor(0, 0, 0, 1);
  }

  private onMotionChange = (e: MediaQueryListEvent): void => {
    this.light.setReducedMotion(e.matches);
    this.wake();
  };

  private onContextLost = (e: Event): void => {
    e.preventDefault();
    this.contextLost = true;
    this.stopLoop();
  };

  private onContextRestored = (): void => {
    this.contextLost = false;
    if (this.gl) this.initGl(this.gl);
    this.wake();
  };

  private onPageHide = (): void => {
    this.hidden = true;
    this.stopLoop();
  };

  private stopLoop(): void {
    if (this.rafId) cancelAnimationFrame(this.rafId);
    this.rafId = 0;
    this.light.rest();
    this.quality.rest();
  }

  private pollBattery(): void {
    const nav = navigator as Navigator & { getBattery?: () => Promise<{ charging: boolean; addEventListener: (e: string, cb: () => void) => void }> };
    nav.getBattery?.().then((b) => {
      const sync = () => this.quality.updateDisplay(this.estimatedHz(), !b.charging);
      sync();
      b.addEventListener('chargingchange', sync);
    }).catch(() => {});
  }

  private estimatedHz(): number {
    if (this.hzSamples.length < 5) return 60;
    const sorted = [...this.hzSamples].sort((a, b) => a - b);
    const medianMs = sorted[Math.floor(sorted.length / 2)]!;
    return Math.round(1000 / Math.max(2, medianMs));
  }

  private compile(gl: WebGL2RenderingContext, vsSrc: string, fsSrc: string): WebGLProgram | null {
    const vs = gl.createShader(gl.VERTEX_SHADER), fs = gl.createShader(gl.FRAGMENT_SHADER), prog = gl.createProgram();
    if (!vs || !fs || !prog) return null;
    gl.shaderSource(vs, vsSrc); gl.compileShader(vs);
    gl.shaderSource(fs, fsSrc); gl.compileShader(fs);
    if (!gl.getShaderParameter(vs, gl.COMPILE_STATUS) || !gl.getShaderParameter(fs, gl.COMPILE_STATUS)) return null;
    gl.attachShader(prog, vs); gl.attachShader(prog, fs); gl.linkProgram(prog);
    return gl.getProgramParameter(prog, gl.LINK_STATUS) ? prog : null;
  }

  private loc(name: string): WebGLUniformLocation | null {
    if (!this.gl || !this.program) return null;
    let found = this.locs.get(name);
    if (found === undefined) {
      found = this.gl.getUniformLocation(this.program, name);
      this.locs.set(name, found);
    }
    return found;
  }

  private onVisibility = (): void => {
    this.hidden = document.hidden;
    if (this.hidden) this.stopLoop();
    else this.wake();
  };

  private onResize = (): void => {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.floor(this.canvas.clientWidth * dpr));
    const h = Math.max(1, Math.floor(this.canvas.clientHeight * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    this.wake();
  };

  wake(): void {
    if (this.destroyed || this.hidden || this.contextLost || this.rafId) return;
    this.rafId = requestAnimationFrame(this.tick);
  }

  private tick = (nowMs: number): void => {
    this.rafId = 0;
    if (this.destroyed || this.hidden || this.contextLost) return;

    if (this.lastRafMs > 0 && this.hzSamples.length < 24) {
      const d = nowMs - this.lastRafMs;
      if (d > 2 && d < 50) {
        this.hzSamples.push(d);
        if (this.hzSamples.length === 12) this.quality.updateDisplay(this.estimatedHz(), false);
      }
    }
    this.lastRafMs = nowMs;

    const minStep = this.quality.minStepMs();
    if (this.lastDrawMs > 0 && nowMs - this.lastDrawMs < minStep * 0.85) {
      this.rafId = requestAnimationFrame(this.tick);
      return;
    }

    const startWork = performance.now();
    const gapMs = this.lastDrawMs > 0 ? nowMs - this.lastDrawMs : minStep;
    this.lastDrawMs = nowMs;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const scene = this.getScene();
    const scaled = this.scaleScene(scene, dpr);
    const keepGoing = this.light.step(scaled, nowMs, this.canvas.height);
    this.onRail?.(this.light.u.rail);
    this.draw(dpr);
    this.quality.note(nowMs, performance.now() - startWork, gapMs);

    if (keepGoing) {
      this.rafId = requestAnimationFrame(this.tick);
    }
  };

  private scaleScene(scene: FibreSceneInput, dpr: number): FibreSceneInput {
    return {
      ...scene,
      stageTop: scene.stageTop * dpr,
      stageHeight: scene.stageHeight * dpr,
      nodes: scene.nodes.map((n) => ({ ...n, x: n.x * dpr, y: n.y * dpr, nameWidth: n.nameWidth * dpr })),
      calm: { x: scene.calm.x * dpr, y: scene.calm.y * dpr, w: scene.calm.w * dpr, h: scene.calm.h * dpr },
    };
  }

  private draw(dpr: number): void {
    const gl = this.gl;
    if (!gl || !this.program) {
      if (this.ctx2d) drawFallback2d(this.ctx2d, this.canvas.width, this.canvas.height, this.light.u, dpr);
      return;
    }
    const u = this.light.u;
    const strands = this.quality.strands();
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.useProgram(this.program);
    gl.bindVertexArray(this.vao);

    gl.uniform2f(this.loc('res'), this.canvas.width, this.canvas.height);
    gl.uniform2fv(this.loc('E'), u.ends);
    gl.uniform1fv(this.loc('ph'), u.phase);
    gl.uniform1fv(this.loc('cut'), u.cut);
    gl.uniform1fv(this.loc('lit'), u.lit);
    gl.uniform1fv(this.loc('hot'), u.hot);
    gl.uniform1fv(this.loc('wave'), u.wave);
    gl.uniform3fv(this.loc('ink'), u.ink);
    gl.uniform1fv(this.loc('free'), u.free);
    gl.uniform1fv(this.loc('rush'), u.rush);
    gl.uniform1fv(this.loc('slack'), u.slack);
    gl.uniform1fv(this.loc('leave'), u.leave);
    gl.uniform1f(this.loc('dpr'), dpr);
    gl.uniform1f(this.loc('tau'), u.tau);
    gl.uniform1f(this.loc('flip'), u.flip);
    gl.uniform2fv(this.loc('stage'), u.stage);
    gl.uniform1i(this.loc('strands'), strands);
    gl.uniform4fv(this.loc('calm'), u.calm);
    gl.uniform4fv(this.loc('tag'), u.tag);
    gl.uniform1f(this.loc('fade'), 80 * dpr);
    gl.uniform1f(this.loc('rev'), u.rev);
    gl.uniform1f(this.loc('gain'), this.quality.gain());
    gl.uniform3fv(this.loc('loose'), u.loose);

    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, (this.segments + 1) * 2, strands * BUNDLES);
  }

  destroy(): void {
    this.destroyed = true;
    this.stopLoop();
    this.mq.removeEventListener('change', this.onMotionChange);
    this.canvas.removeEventListener('webglcontextlost', this.onContextLost);
    this.canvas.removeEventListener('webglcontextrestored', this.onContextRestored);
    document.removeEventListener('visibilitychange', this.onVisibility);
    window.removeEventListener('pagehide', this.onPageHide);
    window.removeEventListener('resize', this.onResize);
  }
}
