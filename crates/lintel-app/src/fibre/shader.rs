//! Optical-fibre shaders: the approved prototype's `light.js`, plus the loose
//! form of each strand. All positions are physical pixels.

pub const HEADER_ES: &str = "#version 300 es\nprecision highp float;\n";
pub const HEADER_CORE: &str = "#version 330 core\n";

/// 4 bundles x {64, 32, 16} strands x 96 segments (blueprint 2.2.4).
pub const BUNDLES: usize = 4;
pub const SEGMENTS: usize = 96;
pub const QUALITY_STEPS: [i32; 3] = [64, 32, 16];

pub const VERTEX_SRC: &str = r#"
uniform vec2 res, S;            // surface size, shared source
uniform vec2 E[4];              // where each bundle ends: a device circle
uniform float ph[4], cut[4], lit[4], hot[4], wave[4], bad[4];
uniform float free[4];          // 1 adrift, 0 held by a device
uniform float leave[4];         // 1 while being let go: then the tip goes first
uniform float spread, rot, dpr;
uniform float tau, slack;       // drift clock, and how loosely a held bundle hangs
uniform vec2 stage;             // top and bottom edge
uniform vec3 pull;              // held file: xy, strength
uniform int strands;
uniform float flip;             // -1 mirrors the whole picture for LTR

out float vT, vS, vD, vH, vP, vC, vL, vHot, vW, vV, vB, vF;

const vec2 axis = vec2(-1.0, 0.0);
int g;
float id, a, b, c, d;

float h1(float n) { return fract(sin(n * 127.1 + 3.7) * 43758.5453); }
// Whole turns per clock round, so the clock can wrap without a jump.
float beat(float low, float range, float h) { return floor(low + range * h) * tau; }

// A strand of a bundle that a device holds: tight there, loose behind it.
vec3 held(float t) {
    vec2 e = E[g];
    float L = abs(dot(e - S, axis));
    vec2 p1 = S + axis * L * 0.52, p2 = e - axis * L * 0.46;
    float u = 1.0 - t;
    vec2 p = u*u*u*S + 3.0*u*u*t*p1 + 3.0*u*t*t*p2 + t*t*t*e;
    vec2 v = 3.0*u*u*(p1 - S) + 6.0*u*t*(p2 - p1) + 3.0*t*t*(e - p2);
    vec2 n = normalize(vec2(-v.y, v.x) + 1e-5);
    float mid = max(sin(3.1416 * t), 0.0);

    // Strands wind around the bundle axis; sin(th) is their depth.
    float th = a * 6.283 + t * (2.2 + b * 2.6) + rot + float(g) * 1.571
        + slack * 0.55 * sin(beat(44.0, 34.0, d) + a * 6.283);
    float env = 0.012 + pow(u, 1.35) * 0.95 + 0.42 * pow(mid, 1.6);
    float R = spread * env * (0.12 + 0.88 * sqrt(b));
    float z = sin(th);
    float bow = 0.15 * sin(beat(38.0, 0.0, 0.0) + float(g) * 1.7 + t * 2.4)
        + 0.05 * sin(beat(58.0, 30.0, b) + t * 6.0 + a * 9.0);
    return vec3(p + n * (R * cos(th) + slack * spread * bow * mid) + axis * z * R * 0.18, z);
}

// The same strand adrift: loose wisps, spread evenly over the stage.
vec3 adrift(float t) {
    float w = float(g * 4) + mod(id, 4.0);
    float i = h1(w + 901.0), j = h1(w + 947.0), k = h1(w + 983.0);
    vec2 area = vec2(res.x, stage.y - stage.x);
    vec2 at = fract(vec2(0.5) + (w + 1.0) * vec2(0.7548777, 0.5698403));
    float turn = (i - 0.5) * 1.5 + 0.3 * sin(beat(12.0, 10.0, j) + k * 6.283);
    // Some strands belong to no wisp.
    float stray = step(0.84, d);
    at = mix(at, vec2(h1(id + 19.0), h1(id + 37.0)), stray);
    turn += stray * (a - 0.5) * 1.6;
    at += vec2(0.06, 0.09)
        * vec2(sin(beat(14.0, 12.0, i) + j * 6.283), cos(beat(13.0, 14.0, k) + i * 6.283));

    float L = area.x * (0.36 + 0.3 * j), s = t - 0.5;
    float th = a * 6.283 + t * (2.0 + b * 2.2) + 0.8 * sin(beat(16.0, 14.0, a) + b * 6.283);
    float R = area.y * (0.05 + 0.1 * k) * (0.2 + 0.8 * sqrt(b)) * (0.35 + 0.65 * sin(3.1416 * t));
    float y = L * 0.09 * sin(s * (4.0 + 3.0 * k) + beat(22.0, 14.0, i) + j * 6.283)
        + L * 0.035 * sin(s * 11.0 + beat(34.0, 16.0, k) + a * 2.5) + R * cos(th);
    float x = s * L * (0.75 + 0.5 * c) + (d - 0.5) * L * 0.35;
    vec2 q = vec2(0.0, stage.x) + at * area;
    float cs = cos(turn), sn = sin(turn);
    return vec3(q + vec2(x * cs - y * sn, x * sn + y * cs), sin(th));
}

// Caught one after another, each by its tip; the rest is reeled in after it.
// A device that goes lets go of the tips first.
float grip(float t) {
    float k = smoothstep(0.0, 1.0, (1.0 - free[g]) * 1.85 - a * 0.4 - mix(1.0 - t, t, leave[g]) * 0.45);
    return k * (1.0 - slack * 0.2 * (1.0 - t) * (1.0 - t));
}

vec3 strand(float t) {
    vec3 p = mix(adrift(t), held(t), grip(t));
    // A held file gathers the strands around it.
    vec2 to = pull.xy - p.xy;
    float rr = min((150.0 + 130.0 * pull.z) * dpr, spread * 0.8);
    p.xy += to * pull.z * exp(-dot(to, to) / (2.0 * rr * rr))
        * (1.0 - pow(abs(2.0 * t - 1.0), 8.0)) * (0.8 + 0.2 * b);
    return p;
}

void main() {
    float t = float(gl_VertexID / 2) / 96.0;
    float s = float(gl_VertexID % 2) * 2.0 - 1.0;
    g = gl_InstanceID / strands;
    // Fewer strands keep the identity of the full set's first ones.
    id = float(g * 64 + gl_InstanceID - g * strands);
    a = h1(id); b = h1(id + 71.0); c = h1(id + 313.0); d = h1(id + 517.0);

    vec3 at = strand(t);
    vec2 v = t < 0.5 ? strand(t + 0.01).xy - at.xy : at.xy - strand(t - 0.01).xy;
    vec2 n = normalize(vec2(-v.y, v.x) + 1e-5);
    float z = at.z;

    float halo = step(0.955, c);
    float w = mix(0.55 + 0.5 * (z * 0.5 + 0.5) + hot[g] * 0.35, 15.0, halo) * dpr;
    vec2 p = at.xy + n * s * (w + 1.0);

    vT = t; vS = s * (w + 1.0) / w; vD = z * 0.5 + 0.5; vH = c;
    vP = ph[g] * (0.55 + b * 0.9) + a * 9.0;
    vC = cut[g]; vL = lit[g]; vHot = hot[g]; vW = halo; vV = wave[g]; vB = bad[g];
    vF = 1.0 - grip(t);
    gl_Position = vec4(p / res * 2.0 - 1.0, 0.0, 1.0);
    gl_Position.xy *= vec2(flip, -1.0);
}
"#;

pub const FRAGMENT_SRC: &str = r#"
in float vT, vS, vD, vH, vP, vC, vL, vHot, vW, vV, vB, vF;
out vec4 o;

uniform vec4 calm;              // headline centre and half extents
uniform vec4 tag[3];            // the same for each device name on the stage
uniform float dpr;
uniform float fade, rev, gain;  // gain makes up for strands dropped by quality
uniform vec2 res, stage;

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
    // Loose ends fade out instead of being cut off.
    a *= mix(1.0, smoothstep(0.0, 0.16, vT) * smoothstep(0.0, 0.16, 1.0 - vT), min(1.0, vF * 4.0));

    // Strands dim around the words, so text never fights the light.
    vec2 q = vec2(gl_FragCoord.x, res.y - gl_FragCoord.y);
    float far = length(max(abs(q - calm.xy) - calm.zw, 0.0));
    a *= mix(0.05, 1.0, smoothstep(0.0, fade, far)) * gain;
    for (int i = 0; i < 3; i++) {
        if (tag[i].z <= 0.0) continue;
        far = length(max(abs(q - tag[i].xy) - tag[i].zw, 0.0));
        a *= mix(0.05, 1.0, smoothstep(0.0, 36.0 * dpr, far));
    }
    // Bars above and below the stage hold text: the light ends there.
    float out_by = max(stage.x - q.y, q.y - stage.y);
    a *= mix(1.0, 0.1, smoothstep(-fade * 0.25, fade * 0.35, out_by));

    vec3 stone = vec3(0.42, 0.52, 0.53), mint = vec3(0.498, 1.0, 0.831);
    vec3 c = mix(stone, mint, smoothstep(0.12, 0.55, vL));
    c = mix(c, vec3(0.93, 1.0, 0.98), max(run * vHot * 0.75, front * 0.6));
    c = mix(c, vec3(0.984, 0.443, 0.522), vB);
    o = vec4(c * a, a);
}
"#;
