"use strict";
const CHUNK = 8 * 1024 * 1024;
const byId = (id) => document.getElementById(id);
const TEXT = {
  ar: { other: "English", of: "من", pc: "الكمبيوتر", wait: "دوس «اسمح» على الكمبيوتر", waitMore: "الطلب ظاهر على شاشة الكمبيوتر دلوقتي.", ready: "ابعت ملفات للكمبيوتر", readyMore: "اختارها من الزرار، أو ارميها هنا. اللي الكمبيوتر يعرضه بيظهر تحت لوحده.", pick: "اختار ملفات", offered: "ملفات من الكمبيوتر", sending: "رايحة على الكمبيوتر", sent: "وصلت كلها سليمة", denied: "الكمبيوتر رفض", used: "الاتصال ده انتهى", fresh: "افتح «متصفح» في Lintel على الكمبيوتر تاني.", later: "محاولات كتير. استنى شوية وافتح اللينك تاني.", 409: "فيه إرسال تاني شغال.", 413: "الملف أكبر من الحد المسموح.", 408: "الاتصال بطيء قوي. ابعت الملف تاني.", failed: "الملف موصلش", again: "ابعته تاني من الأول.", lost: "الاتصال وقع", code: "اكتب الرقم اللي على الكمبيوتر", codeMore: "6 أرقام تحت الكود المربع في Lintel.", wrong: "الرقم مش مظبوط", wrongMore: "بصّ على شاشة الكمبيوتر واكتبه تاني.", gone: "الكمبيوتر قفل الصفحة" },
  en: { other: "العربية", of: "of", pc: "The PC", wait: "Press Allow on the PC", waitMore: "The request is on the PC screen now.", ready: "Send files to the PC", readyMore: "Choose them, or drop them here. What the PC offers shows up below by itself.", pick: "Choose files", offered: "Files from the PC", sending: "Sending to the PC", sent: "Everything arrived intact", denied: "The PC did not approve", used: "This connection has ended", fresh: "Open Browser in Lintel on the PC again.", later: "Too many tries. Wait, then open the link again.", 409: "Another upload is running.", 413: "The file is over the size limit.", 408: "Connection too slow. Send the file again.", failed: "The file did not arrive", again: "Send it again from the start.", lost: "Connection lost", code: "Enter the number on the PC", codeMore: "6 digits, under the square code in Lintel.", wrong: "That number is not right", wrongMore: "Look at the PC and enter it again.", gone: "The PC closed the page" },
};
let lang = "en";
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
  byId("code").setAttribute("aria-label", t("code"));
  for (const [id, key] of [["pickLabel", "pick"], ["pcName", "pc"]]) byId(id).textContent = t(key);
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

let turn = "";
async function waitForApproval() {
  const response = await fetch("/api/status");
  const state = response.ok ? await response.text() : "closed";
  if (state === "pending") return setTimeout(() => waitForApproval().catch(lost), 1000);
  if (state !== "approved") return say("cut", state === "denied" ? "denied" : "used", "fresh");
  say("ready", "ready", "readyMore");
  light?.ripple();
  byId("portal").hidden = false;
  await look(response);
}

// The PC may offer other files at any time, or close the page.
async function look(known) {
  const response = known ?? await fetch("/api/status");
  const over = !response.ok || !known && await response.text() !== "approved";
  if (over && document.body.dataset.state !== "busy") { byId("portal").hidden = true; return say("cut", "used", "fresh"); }
  const now = response.headers.get("X-Lintel-Offers");
  if (now && now !== turn) { await list(); turn = now; }
  setTimeout(() => look().catch(gone), 2500);
}
// One missed answer is a phone that slept; the second is a page that is closed.
let missed = 0;
function gone() {
  if (document.body.dataset.state === "busy") return setTimeout(() => look().catch(gone), 2500);
  if (++missed < 3) return setTimeout(() => look().then(() => { missed = 0; }).catch(gone), 1500);
  byId("portal").hidden = true;
  say("cut", "gone", "fresh");
}

async function list() {
  const reply = await fetch("/api/files");
  if (!reply.ok) return;
  const rows = (await reply.text()).split("\n").filter(Boolean).map((line) => {
    const [id, bytes, name] = line.split(" ");
    const [item, link, label, note] = ["li", "a", "bdi", "small"].map((tag) => document.createElement(tag));
    link.href = "/api/files/" + id;
    label.textContent = decodeURIComponent(name);
    note.textContent = size(Number(bytes));
    link.append(byId("row").content.cloneNode(true), label, note);
    item.append(link);
    return item;
  });
  byId("files").replaceChildren(...rows);
  byId("offered").hidden = !rows.length;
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
const auth = (body) => fetch("/api/auth", { method: "POST", headers: { "X-Lintel": "1" }, body });

// Without the link from the square code: six digits, sent as soon as they are there.
byId("code").addEventListener("input", async (event) => {
  const box = event.target, digits = box.value.replace(/[\u0660-\u0669]/g, (d) => d.charCodeAt(0) - 0x660).replace(/\D/g, "").slice(0, 6);
  box.value = digits;
  if (digits.length < 6) return;
  box.disabled = true;
  const response = await auth(digits).catch(() => null);
  box.disabled = false;
  if (response?.ok) { byId("typed").hidden = true; say("wait", "wait", "waitMore"); return waitForApproval().catch(lost); }
  box.value = "";
  box.focus();
  if (!response) return lost();
  say("wait", "wrong", response.status === 429 ? "later" : "wrongMore");
});

async function start() {
  light = fibres(byId("gl"));
  speak();
  if (token) {
    const body = token;
    token = "";
    const response = await auth(body);
    if (!response.ok) return say("cut", "used", response.status === 429 ? "later" : "fresh");
  } else if (!(await fetch("/api/status")).ok) {
    say("wait", "code", "codeMore");
    byId("typed").hidden = false;
    return byId("code").focus();
  }
  say("wait", "wait", "waitMore");
  await waitForApproval();
}
start().catch(lost);
