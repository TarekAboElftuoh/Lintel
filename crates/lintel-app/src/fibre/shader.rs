//! Optical-fibre shaders. Every strand has a loose form and a held one that
//! share its tail; `grip` moves it between them. Positions are physical pixels.
//! `FibreWeave.kt` holds the same formulas for Android. The light itself is in
//! `shader_light.rs`.

pub const HEADER_ES: &str = "#version 300 es\nprecision highp float;\n";
pub const HEADER_CORE: &str = "#version 330 core\n";

/// 4 bundles x {64, 32, 16} strands x 96 segments (blueprint 2.2.4).
pub const BUNDLES: usize = 4;
pub const SEGMENTS: usize = 96;
pub const QUALITY_STEPS: [i32; 3] = [64, 32, 16];

pub const VERTEX_SRC: &str = r#"
uniform vec2 res;               // surface size
uniform vec2 E[4];              // where each bundle ends: a device circle
uniform float ph[4], cut[4], lit[4], hot[4], wave[4];
uniform vec3 ink[4];
uniform float free[4], rush[4], slack[4];  // 1 adrift, 0 held by a device
uniform float leave[4];         // 1 while being let go: then the tip goes first
uniform float dpr;
uniform float tau;              // drift clock; slack is how loosely a held bundle hangs
uniform vec2 stage;             // top and bottom edge
uniform int strands;
uniform float flip;             // -1 mirrors the whole picture for LTR

out float vT, vS, vW, vD, vH, vP, vC, vL, vHot, vV, vF, vRush, vGlass;
out vec3 vInk;

int g;
float id, a, b, c, d, roll, loosely;
float wi, wj, wk;               // the wisp this strand belongs to
vec2 area, home, heading;
float turn;

float h1(float n) { return fract(sin(n * 127.1 + 3.7) * 43758.5453); }
// Whole turns per clock round, so the clock can wrap without a jump.
float beat(float low, float range, float h) { return floor(low + range * h) * tau; }

// Where a strand lives while it is loose. The four wisps of a bundle sit a
// quarter turn apart around the stage, so any bundle reaches a device from all
// sides, and every tip already looks inwards.
void settle() {
    float w = float(g) + 4.0 * mod(id, 4.0);
    wi = h1(w + 901.0); wj = h1(w + 947.0); wk = h1(w + 983.0);
    area = vec2(res.x, stage.y - stage.x);
    float around = 6.2832 * (w + 0.7 * wi) / 16.0 + 0.35, far = 0.56 + 0.4 * wj;
    // Some strands belong to no wisp.
    float stray = step(0.84, d);
    around = mix(around, 6.2832 * h1(id + 19.0), stray);
    far = mix(far, 0.25 + 0.75 * h1(id + 37.0), stray);
    vec2 at = 0.54 * far * vec2(cos(around), sin(around));
    turn = atan(-at.y * area.y, -at.x * area.x) + (wk - 0.5) * 2.2 + stray * (a - 0.5) * 1.2
        + 0.3 * sin(beat(12.0, 10.0, wj) + wk * 6.283);
    at += vec2(0.05, 0.07)
        * vec2(sin(beat(14.0, 12.0, wi) + wj * 6.283), cos(beat(13.0, 14.0, wk) + wi * 6.283));
    home = vec2(0.0, stage.x) + (at + 0.5) * area;
    heading = vec2(cos(turn), sin(turn));
}

vec3 adrift(float t) {
    float L = max(area.x, area.y) * (0.34 + 0.28 * wj), s = t - 0.5;
    float th = a * 6.283 + t * (2.0 + b * 2.2) + roll;
    float R = min(area.x, area.y) * (0.05 + 0.1 * wk) * (0.2 + 0.8 * sqrt(b)) * (0.35 + 0.65 * sin(3.1416 * t));
    float y = L * 0.09 * sin(s * (4.0 + 3.0 * wk) + beat(22.0, 14.0, wi) + wj * 6.283)
        + L * 0.035 * sin(s * 11.0 + beat(34.0, 16.0, wk) + a * 2.5) + R * cos(th);
    float x = s * L * (0.75 + 0.5 * c) + (d - 0.5) * L * 0.35;
    return vec3(home + heading * x + vec2(-heading.y, heading.x) * y, sin(th));
}

// Held by a device: the tail stays where it floats, the tip is in the circle.
// Moving bytes pull the same strand straight and its tail outwards.
vec3 held(float t) {
    vec3 tail = adrift(0.0);
    vec2 e = E[g], F = tail.xy;
    float len = max(length(e - F), 1.0), tight = 1.0 - loosely;
    vec2 dir = (e - F) / len;
    F -= dir * len * 0.3 * tight;
    len *= 1.0 + 0.3 * tight;
    // It comes in at its own angle, so a wisp opens like a fan.
    float bend = ((wi - 0.5) * 1.5 + (a - 0.5) * 0.7) * (0.35 + 0.65 * loosely);
    vec2 into = vec2(dir.x * cos(bend) - dir.y * sin(bend), dir.x * sin(bend) + dir.y * cos(bend));
    vec2 p1 = F + mix(dir, heading, 0.75 * loosely) * len * 0.36, p2 = e - into * len * 0.4;
    float u = 1.0 - t;
    vec2 p = u*u*u*F + 3.0*u*u*t*p1 + 3.0*u*t*t*p2 + t*t*t*e;
    float mid = sin(3.1416 * t);
    float th = a * 6.283 + t * (2.2 + b * 2.6) + roll;
    float R = min(area.x, area.y) * (0.03 + 0.07 * wk) * (0.2 + 0.8 * sqrt(b)) * mid * u * (0.55 + 0.45 * loosely);
    float sway = loosely * len * mid * (0.05 * sin(beat(38.0, 9.0, wj) + wi * 6.283 + t * 2.4)
        + 0.016 * sin(beat(58.0, 30.0, b) + t * 6.0 + a * 9.0));
    return vec3(p + vec2(-dir.y, dir.x) * (R * cos(th) + sway), mix(tail.z, sin(th), t));
}

// Caught one after another, each by its tip; the rest is drawn in after it.
// A device that goes lets go of the tips first.
float grip(float t) {
    float late = 0.55 * h1(wi * 61.0 + d) + 0.35 * a;
    // Letting go starts everywhere at once: nothing points at an empty place.
    late = mix(late, 0.62 + 0.31 * late, leave[g]);
    float k = clamp((1.0 - free[g]) * 2.6 - late - 0.7 * mix(1.0 - t, t, leave[g]), 0.0, 1.0);
    k = k * k * k * (k * (k * 6.0 - 15.0) + 10.0);
    return k * (1.0 - loosely * 0.3 * (1.0 - t) * (1.0 - t));
}

vec3 strand(float t) { return mix(adrift(t), held(t), grip(t)); }

void main() {
    float t = float(gl_VertexID / 2) / 96.0;
    float s = float(gl_VertexID % 2) * 2.0 - 1.0;
    g = gl_InstanceID / strands;
    // Fewer strands keep the identity of the full set's first ones.
    id = float(g * 64 + gl_InstanceID - g * strands);
    a = h1(id); b = h1(id + 71.0); c = h1(id + 313.0); d = h1(id + 517.0);
    settle();
    // Strands of a wisp turn around its axis, half of the wisps the other way.
    roll = beat(14.0, 18.0, d) * (wk > 0.5 ? 1.0 : -1.0);
    loosely = slack[g];

    vec3 at = strand(t);
    vec2 v = t < 0.5 ? strand(t + 0.01).xy - at.xy : at.xy - strand(t - 0.01).xy;
    vec2 n = normalize(vec2(-v.y, v.x) + 1e-5);
    float z = at.z;

    // One in eight is a glass fibre: a sheath around its core. All of them
    // taper towards both ends.
    vGlass = step(0.875, fract(c * 7.31));
    float w = (0.42 + 0.34 * (z * 0.5 + 0.5) + hot[g] * 0.14 + vGlass * 1.5) * dpr
        * (0.6 + 0.4 * sin(3.1416 * t));
    float reach = w + 0.8 + 0.6 * dpr;
    vec2 p = at.xy + n * s * reach;

    // One that floats right beside its device would curl into a hook: it goes dark.
    float room = smoothstep(0.08, 0.22, length(E[g] - adrift(0.0).xy) / max(area.x, area.y)), held_by = grip(t);
    vT = t; vS = s * reach; vW = w; vD = z * 0.5 + 0.5; vH = c;
    vP = ph[g] * (0.55 + b * 0.9) + a * 9.0;
    vC = cut[g]; vL = lit[g] * mix(1.0, room, held_by); vHot = hot[g]; vV = wave[g]; vInk = ink[g];
    vF = 1.0 - held_by; vRush = rush[g];
    gl_Position = vec4(p / res * 2.0 - 1.0, 0.0, 1.0);
    gl_Position.xy *= vec2(flip, -1.0);
}
"#;
