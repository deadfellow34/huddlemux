"use strict"
// What an assistant did between the words of its answer, the same on both pages.
// The computer says in one line what a step was about, and sends all of it along for
// whoever opens the step. Without that line only the kind of the step is told.

/** The deeds with their signs and words, as in desktop/src/story/deed.rs. */
const DEEDS = {
  read: ["file", "Dosya okuyor", "Dosya okudu", "dosya okudu"],
  change: ["rename", "Dosya değiştiriyor", "Dosya değiştirdi", "dosya değiştirdi"],
  search: ["search", "Arıyor", "Arama yaptı", "arama yaptı"],
  run: ["shell", "Komut çalıştırıyor", "Komut çalıştırdı", "komut çalıştırdı"],
  fetch: ["globe", "Web sayfası okuyor", "Web sayfası okudu", "web sayfası okudu"],
  look: ["eye", "Görsel inceliyor", "Görsel inceledi", "görsel inceledi"],
  paint: ["image", "Görsel oluşturuyor", "Görsel oluşturdu", "görsel oluşturdu"],
  ask: ["ask", "Soru soruyor", "Soru sordu", "soru sordu"],
  permit: ["shield", "İzin istiyor", "İzin istedi", "izin istedi"],
  use: ["gear", "Araç kullanıyor", "Araç kullandı", "araç kullandı"],
}
/** What the assistants call their tools. */
const KINDS = {
  read: ["Read", "read", "read_file"],
  change: ["Write", "Edit", "edit", "write", "fileChange"],
  search: ["Grep", "Glob", "search", "webSearch"],
  run: ["Bash", "PowerShell", "execute", "commandExecution"],
  fetch: ["fetch"],
  look: ["imageView"],
  paint: ["imageGeneration"],
  ask: ["requestUserInput", "elicitation"],
  permit: ["permissions"],
}
const deedOf = (kind) => Object.keys(KINDS).find((deed) => KINDS[deed].includes(kind)) ?? "use"
const GOING = "Çalışıyor"
const FAILED = ["Hata", "Reddedildi"]

/** "1dk 12sn", as the app writes a length. */
function elapsed(seconds) {
  const [d, h, m, s] = [seconds / 86400, (seconds / 3600) % 24, (seconds / 60) % 60, seconds % 60].map(Math.floor)
  const both = (a, b) => (b[0] ? `${a.join("")} ${b.join("")}` : a.join(""))
  if (seconds < 60) return `${s}sn`
  if (seconds < 3600) return both([m, "dk"], [s, "sn"])
  return seconds < 86400 ? both([h, "sa"], [m, "dk"]) : both([d, "g"], [h, "sa"])
}
/** The command, the file or what was looked for, in one line. */
const hint = ({ about, detail = "" }) => about || detail.replace(/^\S+ · /, "").replaceAll(" · ", ", ")
/** "3 komut çalıştırdı, 2 dosya okudu" */
function summed(steps) {
  const counts = new Map()
  for (const { kind } of steps) counts.set(deedOf(kind), (counts.get(deedOf(kind)) ?? 0) + 1)
  return [...counts].map(([deed, count]) => `${count} ${DEEDS[deed][3]}`).join(", ")
}
/** One step in a line. A command speaks for itself, so its verb is only for ears. */
function stepLine(step) {
  const deed = deedOf(step.kind)
  const [picture, going, done] = DEEDS[deed]
  const bad = FAILED.includes(step.status)
  const verb = make("span", deed === "run" && hint(step) ? "sr" : "", step.status === GOING ? going : done)
  const words = make("span", "", verb)
  if (hint(step)) words.append(" ", make("code", "", hint(step)))
  const seconds = Math.round((step.duration ?? 0) / 1000)
  const more = bad ? step.status : seconds > 0 ? elapsed(seconds) : ""
  return [sign(picture, bad ? "bad" : "muted"), words, make("small", "", more)]
}
/** A step that opens when there is more to see: all of the command and what it printed. */
function stepPiece() {
  const line = make("summary")
  const asked = make("pre", "asked")
  const came = make("pre", "came")
  const more = make("details", "step", line, asked, came)
  const node = make("li")
  const set = (step) => {
    const { input = "", output = "" } = step
    const opens = !!(input || output)
    node.className = [opens && "opens", FAILED.includes(step.status) && "bad"].filter(Boolean).join(" ")
    if (!opens) return node.replaceChildren(...stepLine(step))
    line.replaceChildren(...stepLine(step), sign("down", "turn"))
    asked.textContent = input
    came.textContent = output
    asked.hidden = !input
    came.hidden = !output
    // One that is open stays open while its command goes on.
    if (more.parentNode !== node) node.replaceChildren(more)
  }
  return { node, set }
}

/* The pieces of an answer. Each one can be given its next state. */

function wordsPiece() {
  const node = make("div", "body")
  return { node, set: ({ text }) => render(node, text) }
}
function thoughtPiece() {
  const aside = make("div", "aside")
  const line = make("summary", "", make("span", "", "Düşünce"), sign("down", "turn"))
  return { node: make("details", "think", line, aside), set: ({ text }) => render(aside, text) }
}
function planPiece() {
  const node = make("ul", "plan")
  const row = (text) => {
    const [, state, words] = text.match(/^(Tamamlandı|Sürüyor|Bekliyor) · (.*)$/s) ?? [text, "", text]
    const picture = { Tamamlandı: ["check", "good"], Sürüyor: ["next", "who"] }[state] ?? ["square", "muted"]
    return make("li", state === "Sürüyor" ? "now" : "", sign(...picture), make("span", "", words))
  }
  return { node, set: ({ rows }) => node.replaceChildren(...rows.map(row)) }
}
/** So few steps are shown at once, more of them in one line. */
const FEW = 4
/** Steps in one line. It is open while they are done, or for as long as the reader wants. */
function deedsPiece() {
  const line = make("summary")
  const list = make("ul")
  const node = make("details", "think deeds", line, list)
  let rows = []
  let own = null
  line.onclick = () => (own = !node.open)
  const set = ({ steps }, live) => {
    const now = live && steps.findLast((step) => step.status === GOING)
    const [picture] = DEEDS[deedOf((now || steps[0]).kind)]
    const words = now ? [DEEDS[deedOf(now.kind)][1], hint(now)].filter(Boolean).join(": ") : summed(steps)
    line.replaceChildren(sign(picture, now ? "who" : ""), make("span", "", words), sign("down", "turn"))
    rows = steps.map((step, i) => {
      const row = rows[i] ?? stepPiece()
      const state = JSON.stringify(step)
      if (state !== row.state) row.set(step)
      if (!rows[i]) list.append(row.node)
      return { ...row, state }
    })
    while (list.children.length > rows.length) list.lastElementChild.remove()
    // One alone needs no line that counts it.
    line.hidden = steps.length === 1
    node.classList.toggle("one", line.hidden)
    node.open = line.hidden || (own ?? (live || steps.length <= FEW))
  }
  return { node, set }
}
const PIECES = { words: wordsPiece, thought: thoughtPiece, plan: planPiece, deeds: deedsPiece }
/** Draws an answer piece by piece. One that stays as it was keeps its nodes. */
function flows(box) {
  let known = []
  return (parts, live) => {
    const old = known
    known = parts.map((part, i) => {
      const last = live && i === parts.length - 1
      const same = old[i]?.part.kind === part.kind ? old[i] : PIECES[part.kind]()
      const state = JSON.stringify([part, last])
      if (state !== same.state) same.set(part, last)
      if (same !== old[i]) old[i] ? old[i].node.replaceWith(same.node) : box.append(same.node)
      return { ...same, part, state }
    })
    for (const { node } of old.slice(parts.length)) node.remove()
  }
}

/** Puts one more thing that was done or said at the end of the pieces. */
function join(parts, { text, remark, thought, plan, step }) {
  const last = parts.at(-1)
  if (step) {
    if (last?.kind === "deeds") last.steps.push(step)
    else parts.push({ kind: "deeds", steps: [step] })
  } else if (plan) {
    // The plan has one place. What it says now counts.
    const old = parts.findIndex((part) => part.kind === "plan")
    if (old >= 0) parts.splice(old, 1)
    if (plan.length) parts.push({ kind: "plan", rows: plan })
  } else if (thought?.trim()) parts.push({ kind: "thought", text: thought })
  else if ((text ?? remark)?.trim()) parts.push({ kind: "words", text: (text ?? remark).trim() })
}
/** All that was said in an answer, for the clipboard. */
const said = (parts) =>
  parts.filter((part) => part.kind === "words").map((part) => part.text).join("\n\n")
/** The messages of a chat from what its log tells, one answer for each question. */
function tale(entries) {
  const list = []
  for (const entry of entries) {
    const { user, at, place, files, lost } = entry
    if (user) list.push({ user, at, text: entry.text ?? "", place, files, lost })
    else {
      if (list.at(-1)?.user !== false) list.push({ user: false, parts: [] })
      const answer = list.at(-1)
      join(answer.parts, entry)
      // A part of an answer must not look like all of it.
      if (entry.stopped) answer.error = "Durduruldu"
      answer.at = at ?? answer.at
    }
  }
  return list.map((message) => (message.user ? message : { ...message, text: said(message.parts) }))
}

const coder = new TextEncoder()
const decoder = new TextDecoder()
/** An answer that is being written: its text and what is done meanwhile, as it comes. */
class Running {
  text = ""
  seen = 0
  #rows = new Map()
  /** Takes what is new and returns how the answer looks now. */
  take({ delta, entries = [], told }) {
    this.text += delta
    this.seen = told ?? this.seen
    for (const row of entries) {
      const old = this.#rows.get(row.n)
      const grown = { ...row }
      // Of a text comes only what was added. Its length is told in bytes.
      for (const name of ["remark", "thought"]) {
        if (row[name] === undefined || !row.from) continue
        grown[name] = decoder.decode(coder.encode(old?.[name] ?? "").subarray(0, row.from)) + row[name]
      }
      this.#rows.set(row.n, grown)
    }
    return this.message()
  }
  message() {
    const parts = []
    const bytes = coder.encode(this.text)
    let at = 0
    const say = (end) => {
      if (end > at) join(parts, { text: decoder.decode(bytes.subarray(at, end)) })
      at = Math.max(at, end)
    }
    for (const row of [...this.#rows.values()].sort((a, b) => a.n - b.n)) {
      say(row.after)
      join(parts, row)
    }
    say(bytes.length)
    return { user: false, text: said(parts), parts }
  }
}
