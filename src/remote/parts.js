"use strict"
// What both pages are built from: signs, buttons, the words beside them and
// how the page fits a phone. Text of a chat only ever becomes a text node.

const $ = (id) => document.getElementById(id)

/** Drawn on a 24 unit grid with one line width, as in desktop/src/glyphs.rs. */
const SIGNS = {
  mark: "M3.4 15A9.1 9.1 0 0 1 17.8 5A1.6 1.6 0 0 1 15.8 7.5A5.9 5.9 0 0 0 6.2 13.1A4.7 4.7 0 0 0 3.4 15Z M20.6 9A9.1 9.1 0 0 1 6.2 19A1.6 1.6 0 0 1 8.2 16.5A5.9 5.9 0 0 0 17.8 10.9A4.7 4.7 0 0 0 20.6 9Z",
  codex: "M12 2.5L20.5 7.2V16.8L12 21.5L3.5 16.8V7.2Z M8.6 9.4L11.4 12L8.6 14.6 M13 14.8H15.8",
  spark: "M12 3V21 M4.2 7.5L19.8 16.5 M4.2 16.5L19.8 7.5",
  arc: "M3.5 19.5C8 19.5 8.6 5 12 5C15.4 5 16 19.5 20.5 19.5",
  frame: "M5 3.5H19V20.5H5Z M9.2 8.2H14.8V15.8H9.2Z",
  goggles:
    "M7.5 7H16.5Q20.5 7 20.5 11V14.5Q17 18.5 12 18.5Q7 18.5 3.5 14.5V11Q3.5 7 7.5 7Z M9.2 11.2V13.8 M14.8 11.2V13.8",
  up: "M12 20V4 M5 11L12 4L19 11",
  down: "M6 9L12 15L18 9",
  less: "M6 15L12 9L18 15",
  next: "M9 6L15 12L9 18",
  back: "M15 6L9 12L15 18",
  close: "M6 6L18 18 M18 6L6 18",
  plus: "M12 5V19 M5 12H19",
  camera: "M4.5 7.5H7.5L9 5H15L16.5 7.5H19.5Q21 7.5 21 9V18Q21 19.5 19.5 19.5H4.5Q3 19.5 3 18V9Q3 7.5 4.5 7.5Z M12 9.8A3.4 3.4 0 1 0 12 16.6A3.4 3.4 0 1 0 12 9.8",
  check: "M4 12L9 17L20 6",
  square: "M6 4.5H18Q19.5 4.5 19.5 6V18Q19.5 19.5 18 19.5H6Q4.5 19.5 4.5 18V6Q4.5 4.5 6 4.5Z",
  stop: "M8 8H16V16H8Z",
  refresh: "M20 10A8 8 0 1 0 20 15 M20 4V10H14",
  search: "M17 10.5A6.5 6.5 0 1 0 4 10.5A6.5 6.5 0 1 0 17 10.5M15 15L21 21",
  copy: "M8 8H20V21H8Z M4 16H3V3H15V4",
  more: "M4 12h.7M11.65 12h.7M19 12h.7",
  pin: "M14 3L21 10L16 11L13 17L7 11L13 8Z M10 14L3 21",
  archive: "M3 4.5H21V9H3Z M5 9V19.5H19V9 M10 13H14",
  restore: "M3 4.5H21V9H3Z M5 9V19.5H19V9 M12 17V12.2 M9.5 14.5L12 12L14.5 14.5",
  chat: "M5 4H19Q21 4 21 6V16Q21 18 19 18H9L3 21V6Q3 4 5 4Z",
  eye: "M2.5 12Q7 5.5 12 5.5Q17 5.5 21.5 12Q17 18.5 12 18.5Q7 18.5 2.5 12Z M12 9.3A2.7 2.7 0 1 0 12 14.7A2.7 2.7 0 1 0 12 9.3",
  file: "M14 3H7Q5 3 5 5V19Q5 21 7 21H17Q19 21 19 19V8Z M14 3V8H19",
  rename: "M4 20L5 15.5L16.2 4.3L19.7 7.8L8.5 19Z M13.7 6.8L17.2 10.3",
  shell: "M4 7L9 12L4 17 M12 17H20",
  globe: "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M3 12H21 M12 3Q16 7 16 12Q16 17 12 21Q8 17 8 12Q8 7 12 3",
  image:
    "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4Z M8.5 8A1.5 1.5 0 1 0 8.5 11A1.5 1.5 0 1 0 8.5 8 M4 18L10 13L13.5 16L17 12L21 16",
  ask: "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M9.6 9.6A2.4 2.4 0 1 1 12.6 11.9Q12 12.2 12 13.4 M12 16.6v.1",
  gear:
    "M12 8.2A3.8 3.8 0 1 0 12 15.8A3.8 3.8 0 1 0 12 8.2 M12 3V5.6 M12 18.4V21 M4.2 7.5L6.5 8.8 M17.5 15.2L19.8 16.5 M4.2 16.5L6.5 15.2 M17.5 8.8L19.8 7.5",
  bars: "M4 19V13 M10 19V5 M16 19V9 M22 19V3",
  shield: "M12 3L19.5 6V11.5Q19.5 17.5 12 21Q4.5 17.5 4.5 11.5V6Z",
  warn: "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M12 7V13M12 16v.2",
  info: "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M12 11V16.5 M12 7.6v.1",
}
/** What the computer calls a connection: its short name, colour and mark. */
const ASSISTANTS = {
  "Codex · ChatGPT": ["Codex", "codex", "codex"],
  "Claude Code": ["Claude", "claude", "spark"],
  "OpenAI API": ["OpenAI API", "codex", "codex"],
  "Anthropic API": ["Anthropic API", "claude", "spark"],
  "Google Antigravity": ["Antigravity", "antigravity", "arc"],
  "OpenCode": ["OpenCode", "opencode", "frame"],
  "GitHub Copilot CLI": ["Copilot", "copilot", "goggles"],
}
function assistant(label = "") {
  const known = Object.hasOwn(ASSISTANTS, label)
  const [name, tone, mark] = known ? ASSISTANTS[label] : [label || "Asistan", "muted", "chat"]
  return { name, tone, mark }
}

/** The longest answer of the computer is much shorter. */
const MOST_BYTES = 16 * 1024 * 1024
const asJson = async (blob) => JSON.parse(await blob.text())
/**
 * Asks the computer. What comes back has data only when it said yes. Gives up
 * when nothing comes for a while, not when a slow network takes its time.
 */
async function request(path, options, patience, read = asJson) {
  const stop = new AbortController()
  let timer
  const wait = () => {
    clearTimeout(timer)
    timer = setTimeout(() => stop.abort(), patience)
  }
  wait()
  try {
    const reply = await fetch(path, { ...options, cache: "no-store", redirect: "error", signal: stop.signal })
    if (!reply.ok) return { status: reply.status }
    const reader = reply.body.getReader()
    const parts = []
    let size = 0
    for (let part = await reader.read(); !part.done; part = await reader.read()) {
      wait()
      parts.push(part.value)
      size += part.value.length
      if (size > MOST_BYTES) throw new RangeError("Longer than any answer")
    }
    const type = reply.headers.get("Content-Type") ?? ""
    return { status: reply.status, data: await read(new Blob(parts, { type })) }
  } finally {
    clearTimeout(timer)
    // What is still on its way is not wanted any more.
    stop.abort()
  }
}

/** An element with its classes and what is in it. Strings stay strings. */
function make(tag, kind = "", ...inside) {
  const node = document.createElement(tag)
  if (kind) node.className = kind
  node.append(...inside)
  return node
}
function sign(name, tone = "") {
  const space = "http://www.w3.org/2000/svg"
  const picture = document.createElementNS(space, "svg")
  const line = document.createElementNS(space, "path")
  const solid = name === "stop" || name === "mark" ? " solid" : ""
  line.setAttribute("d", SIGNS[name])
  picture.setAttribute("viewBox", "0 0 24 24")
  picture.setAttribute("class", `sign${solid} ${tone}`.trim())
  picture.setAttribute("aria-hidden", "true")
  picture.append(line)
  return picture
}
/** The words of a button that shows only a sign, for eyes and for ears. */
function titled(button, words) {
  button.title = words
  button.setAttribute("aria-label", words)
  return button
}
function tool(name, words, act) {
  const button = titled(make("button", "tool", sign(name)), words)
  button.type = "button"
  button.onclick = act
  return button
}
/** A button that cannot be used now still says why, and keeps the focus. */
function allow(button, words, reason = "") {
  button.setAttribute("aria-disabled", String(!!reason))
  titled(button, reason ? `${words}. ${reason}` : words)
}
const allowed = (button) => button.getAttribute("aria-disabled") !== "true"

/** A chat in the list: who works in it, its name and where it is. */
function chatRow({ id, title, project, connection, at, busy }, current, act) {
  const { mark, tone, name } = assistant(connection)
  const where = make("small", "", [busy && "Çalışıyor", project, name, at && ago(at)].filter(Boolean).join(", "))
  const words = make("span", "", make("b", "", title || "Yeni sohbet"), where)
  const button = make("button", "", sign(mark, tone), words, sign("next", "muted"))
  button.type = "button"
  button.dataset.chat = id
  button.setAttribute("aria-current", String(current))
  button.onclick = act
  return make("li", "", button)
}
/** "şimdi", "5dk önce" or, after a day, the date. */
function ago(at) {
  const minutes = Math.floor((Date.now() / 1000 - at) / 60)
  if (minutes < 1) return "şimdi"
  if (minutes < 60) return `${minutes}dk önce`
  if (minutes < 1440) return `${Math.floor(minutes / 60)}sa önce`
  return new Date(at * 1000).toLocaleDateString("tr", { day: "numeric", month: "long" })
}
/** Draws a list of chats anew. The focus stays on its chat or goes to `home`. */
function refill(list, rows, home) {
  const active = document.activeElement
  const chat = list.contains(active) && active.dataset.chat
  list.replaceChildren(...rows)
  if (!chat) return
  const same = [...list.querySelectorAll("button")].find((button) => button.dataset.chat === chat)
  const spot = same ?? home
  spot.focus({ preventScroll: true })
}

/** Copies a text. The sign turns into a tick for a moment. */
function copier(words, text) {
  let later
  const button = tool("copy", words, async () => {
    try {
      await navigator.clipboard.writeText(text())
    } catch {
      problem("Kopyalanamadı. Metne basılı tut, seçip elle kopyala.")
      return
    }
    tell("Kopyalandı")
    button.replaceChildren(sign("check", "good"))
    clearTimeout(later)
    later = setTimeout(() => button.replaceChildren(sign("copy")), 1200)
  })
  return button
}

let telling
/** Tells a screen reader what changed. An answer is never read out by itself. */
function tell(words) {
  clearTimeout(telling)
  $("told").textContent = ""
  telling = setTimeout(() => ($("told").textContent = words), 80)
}
/**
 * What went wrong and what to do about it. Without words it goes away. The
 * line it returns is connected for as long as it can be read.
 */
function problem(words = "", tone = "bad") {
  const box = $("error")
  box.hidden = !words
  box.className = `notice ${tone}`
  if (!words) return box.replaceChildren()
  const close = tool("close", "Kapat", () => problem())
  const picture = tone === "bad" ? sign("warn", "bad") : sign("info", "muted")
  const line = make("p", "", words)
  box.replaceChildren(picture, line, close)
  return line
}
/** Why nothing comes now. Nobody can tell a computer that sleeps from a share that was stopped. */
const lostWords = () =>
  navigator.onLine
    ? "Bilgisayarına ulaşılamıyor. Uyanık ve paylaşımı açıksa kendiliğinden bağlanır."
    : "Bu cihaz çevrimdışı. Bağlantı gelince kaldığı yerden sürer."
/** Shows a screen. A problem, and what stands beside it, is where the user is looking. */
function show(name) {
  document.body.dataset.view = name
  problem()
  document.querySelector(`#${name} .place`).append(...$("error").parentElement.children)
}
/** The middle of a screen that has nothing to list. */
function empty(name, title, more, ...acts) {
  return make("div", "empty", sign(name, "muted"), make("h2", "", title), make("p", "", more), ...acts)
}

/** A box as tall as its text, up to the limit in the style sheet. */
function grows(box) {
  const fit = () => {
    if (CSS.supports("field-sizing", "content")) return
    box.style.height = "auto"
    box.style.height = `${box.scrollHeight}px`
  }
  box.addEventListener("input", fit)
  return fit
}
const sleep = (time) => new Promise((done) => setTimeout(done, time))
/** There is a mouse, and with it a real keyboard. */
const fine = () => matchMedia("(pointer: fine)").matches
/** Enter sends where there is a real keyboard. On a phone it is a new line. */
function sendsOnEnter(box, send) {
  box.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing || !fine()) return
    e.preventDefault()
    if (!e.repeat) send()
  })
}
/**
 * Safari leaves the page as tall as it was when the keyboard opens and pushes
 * it out of view instead. The page then takes just the part that is left.
 */
function fitsKeyboard() {
  const view = window.visualViewport
  if (!view) return
  const page = document.documentElement
  const fit = () => {
    const hidden = window.innerHeight - view.height
    const covered = view.scale < 1.02 && (hidden > 1 || view.offsetTop > 1)
    page.classList.toggle("typing", covered && hidden > 120)
    if (covered) {
      page.style.setProperty("--view", `${view.height}px`)
      page.style.setProperty("--shift", `${view.offsetTop}px`)
    } else {
      page.style.removeProperty("--view")
      page.style.removeProperty("--shift")
    }
  }
  view.addEventListener("resize", fit)
  view.addEventListener("scroll", fit)
}
/** Puts the drawings where the page asks for them. */
function drawSigns() {
  for (const spot of document.querySelectorAll("[data-sign]"))
    spot.replaceWith(sign(spot.dataset.sign, spot.className))
}
