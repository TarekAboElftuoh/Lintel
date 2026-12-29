"use strict";
const CHUNK = 8 * 1024 * 1024;
const byId = (id) => document.getElementById(id);
const TEXT = {
  ar: { other: "English", of: "من", offline: "بدون إنترنت", pc: "الكمبيوتر", wait: "وافق من الكمبيوتر", waitMore: "الطلب ظاهر على شاشة الكمبيوتر دلوقتي.", ready: "ابعت ملفات للكمبيوتر", readyMore: "اختارها من الزرار، أو ارميها هنا.", pick: "اختار ملفات", offered: "ملفات من الكمبيوتر", sending: "رايحة على الكمبيوتر", sent: "وصلت كلها سليمة", denied: "الكمبيوتر رفض", used: "اللينك ده انتهى", fresh: "افتح لينك جديد من الكمبيوتر.", later: "محاولات كتير. استنى شوية وافتح اللينك تاني.", 409: "الكمبيوتر رفض الملف: الاسم موجود، أو فيه إرسال تاني شغال.", 413: "الملف أكبر من الحد المسموح.", 408: "الاتصال بطيء قوي. ابعت الملف تاني.", failed: "الملف موصلش", again: "ابعته تاني من الأول.", lost: "الاتصال وقع" },
  en: { other: "العربية", of: "of", offline: "No internet", pc: "The PC", wait: "Approve this on the PC", waitMore: "The request is on the PC screen now.", ready: "Send files to the PC", readyMore: "Choose them, or drop them here.", pick: "Choose files", offered: "Files from the PC", sending: "Sending to the PC", sent: "Everything arrived intact", denied: "The PC did not approve", used: "This link has expired", fresh: "Open a new link from the PC.", later: "Too many tries. Wait, then open the link again.", 409: "The PC refused it: same name exists, or another upload is running.", 413: "The file is over the size limit.", 408: "Connection too slow. Send the file again.", failed: "The file did not arrive", again: "Send it again from the start.", lost: "Connection lost" },
};
let lang = (navigator.language || "ar").startsWith("ar") ? "ar" : "en";
let shown = ["wait", "wait", ""];
const t = (key) => TEXT[lang][key] ?? key;
const ltr = (text) => "\u2066" + text + "\u2069";
const own = (text) => "\u2068" + text + "\u2069";
const size = (bytes) => {
  const step = bytes >= 1e9 ? [1e9, "GB"] : bytes >= 1e6 ? [1e6, "MB"] : bytes >= 1e3 ? [1e3, "KB"] : [1, "B"];
  return ltr((bytes / step[0]).toFixed(step[0] === 1e9 ? 1 : 0) + " " + step[1]);
};

function say(state, key, detail = "") { shown = [state, key, detail]; document.body.dataset.state = state; if (byId("status").textContent !== t(key)) byId("status").textContent = t(key); byId("detail").textContent = t(detail); light?.set(state); }
function speak() {
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";
  byId("lang").textContent = t("other");
  for (const [id, key] of [["pickLabel", "pick"], ["offline", "offline"], ["pcName", "pc"]]) byId(id).textContent = t(key);
  byId("offered").textContent = t("offered");
  say(...shown);
}
byId("lang").addEventListener("click", () => { lang = lang === "ar" ? "en" : "ar"; speak(); });
// Confirmed bytes only: the rail, the percent and the speed never run ahead.
function progress(part, speed = 0) {
  const percent = Math.floor(part * 100);
  byId("rail").style.setProperty("--p", String(part));
  byId("rail").setAttribute("aria-valuenow", String(percent));
  byId("pct").textContent = percent + "%";
  byId("num").textContent = speed > 0.05 && speed < 1 ? speed.toFixed(1) : String(Math.round(speed));
  if (light) light.speed = speed;
}

// Set before the first words appear; null without WebGL2.
let light = null;

// Take the token out of the address bar before anything else happens.
let token = location.hash.slice(1);
history.replaceState(null, "", "/");

async function waitForApproval() {
  const response = await fetch("/api/status");
  const state = response.ok ? await response.text() : "closed";
  if (state === "pending") return setTimeout(() => waitForApproval().catch(lost), 1500);
  if (state !== "approved") return say("cut", state === "denied" ? "denied" : "used", "fresh");
  say("ready", "ready", "readyMore");
  light?.ripple();
  byId("portal").hidden = false;
  const reply = await fetch("/api/files");
  if (!reply.ok) return say("cut", "used", "fresh");
  const list = await reply.text();
  for (const line of list.split("\n").filter(Boolean)) {
    const [id, bytes, name] = line.split(" ");
    const [item, link, label, note] = ["li", "a", "bdi", "small"].map((tag) => document.createElement(tag));
    link.href = "/api/files/" + id;
    label.textContent = decodeURIComponent(name);
    note.textContent = size(Number(bytes));
    link.append(byId("row").content.cloneNode(true), label, note);
    item.append(link);
    byId("files").append(item);
    byId("offered").hidden = false;
  }
}

async function send(file, stored) {
  let offset = 0;
  do {
    const response = await fetch("/api/upload", {
      method: "PUT",
      headers: {
        "X-Lintel": "1",
        "X-Lintel-Name": encodeURIComponent(file.name),
        "X-Lintel-Offset": String(offset),
        "X-Lintel-Total": String(file.size),
      },
      body: file.slice(offset, offset + CHUNK),
    });
    if (!response.ok) throw response.status;
    offset += CHUNK;
    stored(Math.min(offset, file.size));
  } while (offset < file.size);
}

async function sendAll(files) {
  if (document.body.dataset.state === "busy" || !files.length) return;
  const total = files.reduce((sum, file) => sum + file.size, 0) || 1;
  let done = 0;
  let last = performance.now(), before = 0, speed = 0;
  progress(0);
  for (const file of files) {
    const note = (bytes) => {
      const now = performance.now(), moved = done + bytes - before;
      if (moved > 0) [speed, last, before] = [moved / Math.max(now - last, 1) / 1000, now, done + bytes];
      progress((done + bytes) / total, speed);
      say("busy", "sending", own(file.name) + " " + size(done + bytes) + " " + t("of") + " " + size(total));
    };
    note(0);
    try {
      await send(file, note);
    } catch (code) {
      if (code === 401 || code === 403) byId("portal").hidden = true;
      return say("cut", code === 401 || code === 403 ? "used" : "failed", code === 401 || code === 403 ? "fresh" : TEXT[lang][code] ? code : "again");
    }
    done += file.size;
  }
  say("done", "sent", size(done));
  light?.ripple();
}
byId("pick").addEventListener("change", (event) => {
  const files = [...event.target.files];
  event.target.value = "";
  sendAll(files);
});
addEventListener("dragover", (event) => event.preventDefault());
addEventListener("drop", (event) => {
  event.preventDefault();
  if (byId("portal").hidden) return;
  const plain = [...event.dataTransfer.items].filter((item) => item.webkitGetAsEntry?.()?.isFile);
  sendAll(plain.map((item) => item.getAsFile()).filter(Boolean));
});

const lost = () => say("cut", "lost", "fresh");
async function start() {
  light = fibres(byId("gl"));
  speak();
  if (token) {
    const body = token;
    token = "";
    const response = await fetch("/api/auth", { method: "POST", headers: { "X-Lintel": "1" }, body });
    if (!response.ok) return say("cut", "used", response.status === 429 ? "later" : "fresh");
  }
  say("wait", "wait", "waitMore");
  await waitForApproval();
}
// Fibre light, the approved prototype's shader. One route, so all four bundles
// act together. It moves only while something real does; without WebGL2 the
// page is complete without it.
const F = 64, SEG = 96;
const VS = `#version 300 es
precision highp float;
uniform vec2 res, S, axis; uniform vec2 E[4]; uniform float ph[4], cut[4], lit[4], hot[4];
uniform float spread, rot, dpr; uniform float wave[4], bad[4];
out float vT, vS, vD, vH, vP, vC, vL, vHot, vW, vV, vB;
float h1(float n){return fract(sin(n*127.1+3.7)*43758.5453);}
void main(){
  float t=float(gl_VertexID/2)/${SEG}.; float s=float(gl_VertexID%2)*2.-1.;
  float id=float(gl_InstanceID); int g=gl_InstanceID/${F};
  float a=h1(id), b=h1(id+71.), c=h1(id+313.); vec2 e=E[g]; float L=abs(dot(e-S,axis));
  vec2 p1=S+axis*L*.52, p2=e-axis*L*.46; float u=1.-t;
  vec2 p=u*u*u*S+3.*u*u*t*p1+3.*u*t*t*p2+t*t*t*e;
  vec2 d=3.*u*u*(p1-S)+6.*u*t*(p2-p1)+3.*t*t*(e-p2); vec2 n=normalize(vec2(-d.y,d.x)+1e-5);
  float th=a*6.283+t*(2.2+b*2.6)+rot+float(g)*1.571;
  float env=.012+pow(u,1.35)*.95+.42*pow(sin(3.1416*t),1.6);
  float R=spread*env*(.12+.88*sqrt(b));
  float z=sin(th); p+=n*R*cos(th)+axis*z*R*.18;
  float halo=step(.955,c);
  float w=mix(.55+.5*(z*.5+.5)+hot[g]*.35,15.,halo)*dpr;
  p+=n*s*(w+1.);
  vT=t;vS=s*(w+1.)/w;vD=z*.5+.5;vH=c;vP=ph[g]*(.55+b*.9)+a*9.;vC=cut[g];vL=lit[g];vHot=hot[g];vW=halo;vV=wave[g];vB=bad[g];
  gl_Position=vec4(p/res*2.-1.,0,1); gl_Position.y*=-1.;
}`;
const FS = `#version 300 es
precision highp float;
in float vT,vS,vD,vH,vP,vC,vL,vHot,vW,vV,vB; out vec4 o;
uniform vec4 calm; uniform float fade, rev; uniform vec2 res;
void main(){
  float edge=smoothstep(1.,.35,abs(vS)), tt=mix(vT,1.-vT,rev);
  float x=fract(tt*(1.1+vH*1.7)-vP);
  float run=pow(x,16.)*smoothstep(1.,.985,x);
  float base=vL*(.07+.33*vD*vD), a=base+run*vL*(.35+vHot*1.25)*(.35+.65*vD);
  float d=tt-vV, front=vV<0.?0.:smoothstep(.03,0.,d)*exp(min(0.,d)*7.)*step(-1.,-d+.03);
  a+=front*(.25+.6*vD)*max(vL,.35);
  if(vW>.5){edge=pow(1.-min(1.,abs(vS)),2.);a=(base*.12+run*vHot*.22)*vL;}
  a*=edge*step(vC*.5,abs(vT-.5)+.0001)*smoothstep(0.,.03,1.-vT+.02);
  vec2 q=vec2(gl_FragCoord.x,res.y-gl_FragCoord.y); float far=length(max(abs(q-calm.xy)-calm.zw,0.));
  a*=mix(.05,1.,smoothstep(0.,fade,far));
  vec3 stone=vec3(.42,.52,.53), mint=vec3(.498,1.,.831);
  vec3 c=mix(stone,mint,smoothstep(.12,.55,vL)); c=mix(c,vec3(.93,1.,.98),max(run*vHot*.75,front*.6)); c=mix(c,vec3(.984,.443,.522),vB);
  o=vec4(c*a,a);
}`;
const LEVEL = { wait: 0.24, ready: 0.5, busy: 1, done: 0.85, cut: 1 };
function fibres(canvas) {
  const g = canvas.getContext("webgl2", { alpha: false, antialias: false, powerPreference: "low-power" });
  if (!g) return null;
  const p = g.createProgram();
  for (const [kind, source] of [[g.VERTEX_SHADER, VS], [g.FRAGMENT_SHADER, FS]]) {
    const shader = g.createShader(kind);
    g.shaderSource(shader, source); g.compileShader(shader); g.attachShader(p, shader);
  }
  g.linkProgram(p); if (!g.getProgramParameter(p, g.LINK_STATUS)) return null;
  g.useProgram(p); g.bindVertexArray(g.createVertexArray()); g.enable(g.BLEND); g.blendFunc(g.ONE, g.ONE); g.clearColor(0, 0, 0, 1);
  const at = {}, u = (name) => at[name] ??= g.getUniformLocation(p, name);
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const now = { lit: 0, cut: 0, bad: 0, hot: 0 }, ph = [0.2, 0.6, 1.1, 1.7];
  let state = "wait", wave = -1, frame = 0, last = 0;
  const self = { speed: 0, set(next) { state = next; wake(); }, ripple() { wave = 0; wake(); } };

  function step(dt) {
    const cut = state === "cut" ? 1 : 0, flow = state !== "busy" || still.matches ? 0 : self.speed ? Math.min(1, Math.max(0.12, Math.log10(1 + self.speed) / Math.log10(121))) : 0.12;
    let busy = flow > 0;
    for (const [key, to, rate] of [["lit", LEVEL[state], 5], ["cut", cut * 0.8, 5], ["bad", cut, 7], ["hot", flow && 0.35 + 0.65 * flow, 4]]) {
      const d = to - now[key];
      if (still.matches || Math.abs(d) < 0.004) now[key] = to; else { now[key] += d * (1 - Math.exp(-dt * rate)); busy = true; }
    }
    if (flow) ph.forEach((_, i) => { ph[i] = (ph[i] + dt * (0.18 + 0.75 * flow)) % 4096; });
    if (wave >= 0) { wave += dt * 1.35; if (wave > 1.6 || still.matches || cut) wave = -1; busy = true; }
    return busy;
  }
  function draw() {
    const d = Math.min(devicePixelRatio || 1, 2), box = canvas.getBoundingClientRect(), w = box.width, h = box.height;
    if (canvas.width !== Math.round(w * d) || canvas.height !== Math.round(h * d)) { canvas.width = Math.round(w * d); canvas.height = Math.round(h * d); }
    const place = (node) => { const r = node.getBoundingClientRect(); return { x: r.left - box.left + r.width / 2, y: r.top - box.top + r.height / 2, w: r.width / 2, h: r.height / 2 }; };
    const tall = w <= 640, ltr = document.documentElement.dir === "ltr", m = place(document.querySelector("main")), pc = place(byId("pc").firstElementChild);
    const text = document.createRange(); text.selectNodeContents(byId("say")); const words = place(text);
    const S = tall ? [w / 2, m.y - m.h + m.h * 1.64] : [w * (ltr ? -0.04 : 1.04), pc.y], all = (v) => [v, v, v, v];
    const share = (v, i) => i > 1 ? v * (1 - 0.84 * now.hot) : v; // like spare routes: half the strands carry it
    g.viewport(0, 0, canvas.width, canvas.height); g.clear(g.COLOR_BUFFER_BIT);
    g.uniform2f(u("res"), canvas.width, canvas.height); g.uniform2f(u("S"), S[0] * d, S[1] * d);
    g.uniform2f(u("axis"), tall ? 0 : ltr ? 1 : -1, tall ? -1 : 0);
    g.uniform2fv(u("E"), [-1.5, -0.5, 0.5, 1.5].flatMap((i) => tall ? [(pc.x + i * 3) * d, (pc.y + pc.h) * d] : [pc.x * d, (pc.y + i * 3) * d]));
    for (const [name, value] of [["ph", ph], ["cut", all(now.cut)], ["lit", all(now.lit).map(share)], ["hot", all(now.hot).map(share)], ["wave", all(wave)], ["bad", all(now.bad)]]) g.uniform1fv(u(name), value);
    g.uniform4f(u("calm"), words.x * d, words.y * d, words.w * d, words.h * d);
    for (const [name, value] of [["fade", 110 * d], ["spread", (tall ? w * 0.42 : Math.min(m.h, w * 0.24)) * d], ["rot", 0.4], ["dpr", d], ["rev", 0]]) g.uniform1f(u(name), value);
    g.drawArraysInstanced(g.TRIANGLE_STRIP, 0, SEG * 2 + 2, F * 4);
  }
  function tick(time) {
    frame = 0;
    const busy = step(Math.min(0.05, (time - last) / 1000 || 0.016)); last = time;
    draw(); if (busy) wake();
  }
  function wake() { frame ||= requestAnimationFrame(tick); }
  new ResizeObserver(wake).observe(canvas); new ResizeObserver(wake).observe(byId("say"));
  return self;
}

start().catch(lost);
