//! Optical-fibre shaders: the approved prototype's `light.js`, unchanged in
//! its maths. All positions are physical pixels.

pub const HEADER_ES: &str = "#version 300 es\nprecision highp float;\n";
pub const HEADER_CORE: &str = "#version 330 core\n";

/// 4 bundles x {64, 32, 16} strands x 96 segments (blueprint 2.2.4).
pub const BUNDLES: usize = 4;
pub const SEGMENTS: usize = 96;
pub const QUALITY_STEPS: [i32; 3] = [64, 32, 16];

pub const VERTEX_SRC: &str = r#"
uniform vec2 res, S, axis;      // surface size, shared source, travel direction
uniform vec2 E[4];              // where each bundle ends: a device circle
uniform float ph[4], cut[4], lit[4], hot[4], wave[4], bad[4];
uniform float spread, rot, dpr;
uniform vec3 pull;              // held file: xy, strength
uniform int strands;
uniform float flip;             // -1 mirrors the whole picture for LTR

out float vT, vS, vD, vH, vP, vC, vL, vHot, vW, vV, vB;

float h1(float n) { return fract(sin(n * 127.1 + 3.7) * 43758.5453); }

void main() {
    float t = float(gl_VertexID / 2) / 96.0;
    float s = float(gl_VertexID % 2) * 2.0 - 1.0;
    int g = gl_InstanceID / strands;
    // Fewer strands keep the identity of the full set's first ones.
    float id = float(g * 64 + gl_InstanceID - g * strands);
    float a = h1(id), b = h1(id + 71.0), c = h1(id + 313.0);

    vec2 e = E[g];
    float L = abs(dot(e - S, axis));
    vec2 p1 = S + axis * L * 0.52, p2 = e - axis * L * 0.46;
    float u = 1.0 - t;
    vec2 p = u*u*u*S + 3.0*u*u*t*p1 + 3.0*u*t*t*p2 + t*t*t*e;
    vec2 d = 3.0*u*u*(p1 - S) + 6.0*u*t*(p2 - p1) + 3.0*t*t*(e - p2);
    vec2 n = normalize(vec2(-d.y, d.x) + 1e-5);

    // Strands wind around the bundle axis; sin(th) is their depth.
    float th = a * 6.283 + t * (2.2 + b * 2.6) + rot + float(g) * 1.571;
    float env = 0.012 + pow(u, 1.35) * 0.95 + 0.42 * pow(max(sin(3.1416 * t), 0.0), 1.6);
    float R = spread * env * (0.12 + 0.88 * sqrt(b));
    float z = sin(th);
    p += n * R * cos(th) + axis * z * R * 0.18;

    // A held file gathers the strands around it.
    vec2 to = pull.xy - p;
    float rr = min((150.0 + 130.0 * pull.z) * dpr, spread * 0.8);
    p += to * pull.z * exp(-dot(to, to) / (2.0 * rr * rr))
        * (1.0 - pow(abs(2.0 * t - 1.0), 8.0)) * (0.8 + 0.2 * b);

    float halo = step(0.955, c);
    float w = mix(0.55 + 0.5 * (z * 0.5 + 0.5) + hot[g] * 0.35, 15.0, halo) * dpr;
    p += n * s * (w + 1.0);

    vT = t; vS = s * (w + 1.0) / w; vD = z * 0.5 + 0.5; vH = c;
    vP = ph[g] * (0.55 + b * 0.9) + a * 9.0;
    vC = cut[g]; vL = lit[g]; vHot = hot[g]; vW = halo; vV = wave[g]; vB = bad[g];
    gl_Position = vec4(p / res * 2.0 - 1.0, 0.0, 1.0);
    gl_Position.xy *= vec2(flip, -1.0);
}
"#;

pub const FRAGMENT_SRC: &str = r#"
in float vT, vS, vD, vH, vP, vC, vL, vHot, vW, vV, vB;
out vec4 o;

uniform vec4 calm;              // headline centre and half extents
uniform float fade, rev, gain;  // gain makes up for strands dropped by quality
uniform vec2 res;

void main() {
    float edge = smoothstep(1.0, 0.35, abs(vS));
    float tt = mix(vT, 1.0 - vT, rev);
    float x = fract(tt * (1.1 + vH * 1.7) - vP);
    float run = pow(x, 16.0) * smoothstep(1.0, 0.985, x);
    float base = vL * (0.07 + 0.33 * vD * vD);
    float a = base + run * vL * (0.35 + vHot * 1.25) * (0.35 + 0.65 * vD);

    float d = tt - vV;
    float front = vV < 0.0 ? 0.0
        : smoothstep(0.03, 0.0, d) * exp(min(0.0, d) * 7.0) * step(-1.0, -d + 0.03);
    a += front * (0.25 + 0.6 * vD) * max(vL, 0.35);

    if (vW > 0.5) {
        edge = pow(1.0 - min(1.0, abs(vS)), 2.0);
        a = (base * 0.12 + run * vHot * 0.22) * vL;
    }
    a *= edge * step(vC * 0.5, abs(vT - 0.5) + 0.0001) * smoothstep(0.0, 0.03, 1.0 - vT + 0.02);

    // Strands dim around the words, so text never fights the light.
    vec2 q = vec2(gl_FragCoord.x, res.y - gl_FragCoord.y);
    float far = length(max(abs(q - calm.xy) - calm.zw, 0.0));
    a *= mix(0.05, 1.0, smoothstep(0.0, fade, far)) * gain;

    vec3 stone = vec3(0.42, 0.52, 0.53), mint = vec3(0.498, 1.0, 0.831);
    vec3 c = mix(stone, mint, smoothstep(0.12, 0.55, vL));
    c = mix(c, vec3(0.93, 1.0, 0.98), max(run * vHot * 0.75, front * 0.6));
    c = mix(c, vec3(0.984, 0.443, 0.522), vB);
    o = vec4(c * a, a);
}
"#;
