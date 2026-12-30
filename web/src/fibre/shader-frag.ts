/** Mirrors crates/lintel-app/src/fibre/shader_light.rs (1:1 GLSL ES 3.00). */
export const FRAGMENT_SRC = `#version 300 es
precision highp float;

in float vT, vS, vW, vD, vH, vP, vC, vL, vHot, vV, vF, vRush, vGlass;
in vec3 vInk;
out vec4 o;

uniform vec4 calm;
uniform vec4 tag[3];
uniform float dpr, fade, rev, gain;
uniform vec2 res, stage;
uniform vec3 loose;

float cover(float w, float at) { return 1.0 - smoothstep(w - 0.7, w + 0.7, at); }

void main() {
  float tt = mix(vT, 1.0 - vT, rev), near = vD * vD;
  float glint = near * near * near;
  glint *= glint;
  float base = vL * (0.06 + 0.34 * near + 0.26 * glint) * (1.0 - 0.3 * min(1.0, vHot * 3.0));

  float x = fract(tt * (1.1 + vH * 1.7) - vP);
  float carries = 1.0 - smoothstep(-0.12, 0.0, fract(vH * 3.77) - mix(0.36, 1.12, vRush));
  float tail = mix(0.17, 0.78, vRush), head = mix(0.07, 0.018, vRush);
  float q = clamp((x - 1.0 + tail) / (tail - head), 0.0, 1.0);
  float run = q * q * (1.0 - smoothstep(1.0 - head, 1.0, x)) * carries * min(1.0, vHot * 3.0);

  float y = fract(tt * (4.0 + vH * 3.0) - vP * 2.0);
  float grain = max(0.0, (y - 0.86) / 0.14) * (1.0 - smoothstep(0.96, 1.0, y)) * vRush * near;
  float a = base + vL * (run * mix(1.05, 0.85, vRush) + grain * 0.4) * (0.3 + 0.7 * vD);

  float d = tt - vV;
  float front = vV < 0.0 ? 0.0
    : (1.0 - smoothstep(0.0, 0.03, d)) * exp(min(0.0, d) * 7.0);
  a += front * (0.25 + 0.6 * vD) * max(vL, 0.35);

  float end = abs(vT - 0.5) - vC * 0.5 * (0.88 + 0.26 * fract(vH * 5.13));
  if (vC > 0.001) {
    float leak = smoothstep(0.0, 0.012, end) * (1.0 - smoothstep(0.012, 0.03, end));
    a = a * smoothstep(0.0, 0.05 * min(1.0, vC * 3.0), end) + leak * vL * 0.3 * vD * min(1.0, vC * 3.0);
  }

  float at = abs(vS), swell = 0.6 * dpr * run, core = min(0.55 * dpr, vW) + swell;
  float sheath = cover(vW, at) * (0.16 + 0.2 * smoothstep(0.5 * vW, 0.9 * vW, at));
  float line = max(cover(mix(vW + swell, core, vGlass), at), sheath * vGlass);

  a *= mix(1.0, 0.3 + 0.7 * smoothstep(0.0, 0.16, 1.0 - vT), 1.0 - vF);
  a *= mix(1.0, smoothstep(0.0, 0.16, vT) * smoothstep(0.0, 0.16, 1.0 - vT), min(1.0, vF * 4.0));

  vec2 p = vec2(gl_FragCoord.x, res.y - gl_FragCoord.y);
  float far = length(max(abs(p - calm.xy) - calm.zw, 0.0));
  a *= mix(0.05, 1.0, smoothstep(0.0, fade, far)) * gain * line;
  for (int i = 0; i < 3; i++) {
    if (tag[i].z <= 0.0) continue;
    far = length(max(abs(p - tag[i].xy) - tag[i].zw, 0.0));
    a *= mix(0.05, 1.0, smoothstep(0.0, 36.0 * dpr, far));
  }
  float out_by = max(stage.x - p.y, p.y - stage.y);
  a *= mix(1.0, 0.1, smoothstep(-fade * 0.25, fade * 0.35, out_by));

  vec3 c = mix(vInk, loose, vF);
  float white = max(max(run * run * mix(0.75, 0.95, vRush), front * 0.5), max(glint * 0.22, grain * 0.7));
  o = vec4(mix(c, vec3(1.0), white) * a, a);
}
`;
