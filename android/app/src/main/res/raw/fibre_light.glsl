#version 300 es
// The light of Windows (`fibre/shader_light.rs`): keep the two alike. Only the
// quiet zones differ, which are those of `StrandTables.kt`.
precision highp float;
precision highp int;
in float vT, vS, vW, vD, vH, vP, vC, vL, vHot, vV, vF, vRush, vGlass;
in vec3 vInk;
out vec4 o;

uniform vec2 res;
uniform vec4 U[28];             // see `fibre_vertex.glsl`
#define stage U[0].xy
#define dpr U[0].z
#define rev U[1].x
#define gain U[1].z             // makes up for strands dropped by quality
#define loose U[19].rgb
#define zone(i) U[20 + (i)]     // edges of the words, the speed and each device name
#define margin(i) U[25 + (i) / 4][(i) % 4]  // how far around each one strands dim

// Coverage of a line of half width w, one pixel soft.
float cover(float w, float at) { return 1.0 - smoothstep(w - 0.7, w + 0.7, at); }

void main() {
    float tt = mix(vT, 1.0 - vT, rev), near = vD * vD;
    // Glass catches light where it turns towards you.
    float glint = near * near * near;
    glint *= glint;
    float base = vL * (0.06 + 0.34 * near + 0.26 * glint) * (1.0 - 0.3 * min(1.0, vHot * 3.0));

    // Packets. Slow: short soft beads on some strands. Fast: long streaks on
    // nearly all of them, as long as they are quick, so they never strobe.
    float x = fract(tt * (1.1 + vH * 1.7) - vP);
    float carries = 1.0 - smoothstep(-0.12, 0.0, fract(vH * 3.77) - mix(0.36, 1.12, vRush));
    float tail = mix(0.17, 0.78, vRush), head = mix(0.07, 0.018, vRush);
    float q = clamp((x - 1.0 + tail) / (tail - head), 0.0, 1.0);
    float run = q * q * (1.0 - smoothstep(1.0 - head, 1.0, x)) * carries * min(1.0, vHot * 3.0);
    // The finest grain only shows in a rush.
    float y = fract(tt * (4.0 + vH * 3.0) - vP * 2.0);
    float grain = max(0.0, (y - 0.86) / 0.14) * (1.0 - smoothstep(0.96, 1.0, y)) * vRush * near;
    float a = base + vL * (run * mix(1.05, 0.85, vRush) + grain * 0.4) * (0.3 + 0.7 * vD);

    float d = tt - vV;
    float front = vV < 0.0 ? 0.0
        : (1.0 - smoothstep(0.0, 0.03, d)) * exp(min(0.0, d) * 7.0);
    a += front * (0.25 + 0.6 * vD) * max(vL, 0.35);

    // A cut leaves uneven, fading ends, and light leaks out of them.
    // The fade shrinks with the gap, so a healing strand closes without a jump.
    float end = abs(vT - 0.5) - vC * 0.5 * (0.88 + 0.26 * fract(vH * 5.13));
    if (vC > 0.001) {
        float leak = smoothstep(0.0, 0.012, end) * (1.0 - smoothstep(0.012, 0.03, end));
        a = a * smoothstep(0.0, 0.05 * min(1.0, vC * 3.0), end) + leak * vL * 0.3 * vD * min(1.0, vC * 3.0);
    }
    // A sheath is faint glass, a little brighter at its rim. The line itself
    // swells where a packet passes.
    float at = abs(vS), swell = 0.6 * dpr * run, core = min(0.55 * dpr, vW) + swell;
    float sheath = cover(vW, at) * (0.16 + 0.2 * smoothstep(0.5 * vW, 0.9 * vW, at));
    float line = max(cover(mix(vW + swell, core, vGlass), at), sheath * vGlass);

    // Hundreds of strands meet in the circle: each gives way to the others.
    a *= mix(1.0, 0.3 + 0.7 * smoothstep(0.0, 0.16, 1.0 - vT), 1.0 - vF);
    // Loose ends fade out instead of being cut off.
    a *= mix(1.0, smoothstep(0.0, 0.16, vT) * smoothstep(0.0, 0.16, 1.0 - vT), min(1.0, vF * 4.0));

    // Strands dim around the words, so text never fights the light.
    vec2 p = vec2(gl_FragCoord.x, res.y - gl_FragCoord.y);
    a *= gain * line;
    for (int i = 0; i < 5; i++) {
        if (zone(i).z <= zone(i).x) continue;
        float far = length(max(max(zone(i).xy - p, p - zone(i).zw), 0.0));
        a *= mix(0.05, 1.0, smoothstep(0.0, margin(i), far));
    }
    // Bars above and below the stage hold text: the light ends there.
    float out_by = max(stage.x - p.y, p.y - stage.y);
    a *= mix(1.0, 0.1, smoothstep(-28.0 * dpr, 38.0 * dpr, out_by));

    // Colour comes with the grip and stays: only the heart of a packet, a
    // front and a glint run towards white.
    vec3 c = mix(vInk, loose, vF);
    float white = max(max(run * run * mix(0.75, 0.95, vRush), front * 0.5), max(glint * 0.22, grain * 0.7));
    o = vec4(mix(c, vec3(1.0), white) * a, a);
}
