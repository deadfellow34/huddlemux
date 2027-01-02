"use strict"
// What an assistant asks for, drawn whole on a phone, and the answer to it. The computer
// sends one text. The page draws that text and answers with its hash, so an answer always
// belongs to what was shown. What is not understood is shown as it came.

/** The names of the fields, as on the card in the app (desktop/src/permit/wish.rs). */
const FIELDS = {
  "cwd": "Klasör",
  "workdir": "Klasör",
  "Cwd": "Klasör",
  "path": "Dosya",
  "file_path": "Dosya",
  "filePath": "Dosya",
  "Path": "Dosya",
  "reason": "Gerekçe",
  "justification": "Gerekçe",
  "description": "Açıklama",
  "toolSummary": "Açıklama",
  "pattern": "Aranan",
  "glob": "Dosya kalıbı",
  "include": "Dosya kalıbı",
  "url": "Adres",
  "query": "Sorgu",
  "prompt": "İstek",
  "timeout": "Süre sınırı (ms)",
  "replace_all": "Hepsini değiştir",
  "replaceAll": "Hepsini değiştir",
  "run_in_background": "Arka planda çalışır",
  "environmentId": "Ortam",
  "additionalPermissions": "Ek izinler",
  "networkApprovalContext": "Ağ erişimi",
}
/** Numbers of the protocol and rules for later, which an answer from here never sets. */
const SILENT = [
  "itemId",
  "threadId",
  "turnId",
  "approvalId",
  "startedAtMs",
  "commandActions",
  "availableDecisions",
  "proposedExecpolicyAmendment",
  "proposedNetworkPolicyAmendments",
]
/** What an action does, before "istiyor" (desktop/src/permit.rs). */
const WISHES = {
  "Komut": "bir komut çalıştırmak",
  "Bash": "bir komut çalıştırmak",
  "execute": "bir komut çalıştırmak",
  "Dosya değişikliği": "dosya değiştirmek",
  "Edit": "dosya değiştirmek",
  "MultiEdit": "dosya değiştirmek",
  "edit": "dosya değiştirmek",
  "Write": "bir dosya yazmak",
  "delete": "dosya silmek",
  "move": "dosya taşımak",
  "Read": "bir dosya okumak",
  "read": "bir dosya okumak",
  "Grep": "dosyalarda arama yapmak",
  "Glob": "dosyalarda arama yapmak",
  "search": "dosyalarda arama yapmak",
  "WebFetch": "bir web sayfasını açmak",
  "fetch": "bir web sayfasını açmak",
  "WebSearch": "web’de arama yapmak",
  "Ağ erişimi": "ağdaki bir sunucuya bağlanmak",
  "Ek izinler": "bu tur için ek izin",
  "MCP aracı": "bir MCP aracını kullanmak",
}
/** A card that has just come may lie under a finger that wanted something else. */
const GUARD = 700

/** Signs that leave no mark or turn the text around them, as the app knows them (unseen in
 * src/stream.rs). In the JSON of a request they can stand escaped and come out only here. */
const UNSEEN =
  /[\ufe00-\ufe0f]{2,}|[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u2028-\u202e\u2060-\u206f\u3164\ufeff\uffa0\ufff0-\ufffb\u{1bca0}-\u{1bca3}\u{1d173}-\u{1d17a}\u{e0000}-\u{e0fff}]/gu
const nameOf = (c) => `<U+${c.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")}>`
/** Such signs by their names. `kept` are those that are plain to see where the text stands. */
function unhidden(text, kept = "\n") {
  const told = (signs) => {
    if (kept.includes(signs)) return signs
    const [first, ...more] = signs
    return more.length ? first + more.map(nameOf).join("") : nameOf(first)
  }
  return String(text).replace(UNSEEN, told)
}
/** Text that must be read exactly as it is. */
const exact = (text, kind = "") => make("pre", `exact ${kind}`.trim(), unhidden(text))
const labelled = (name, node) => make("div", "field-row", make("span", "", unhidden(name)), node)
function plainly(value) {
  if (value === true) return "Evet"
  if (value === false) return "Hayır"
  return typeof value === "string" ? value : JSON.stringify(value, null, 1)
}
/** Lines with a sign in front, in the colours of a change. */
function changeOf(lines) {
  const tones = { "+": "plus", "-": "minus", "@": "quiet" }
  // A line that ends as Windows ends it says nothing more by that. Inside of one the sign stays.
  const plain = (line) => unhidden(line.replace(/\r+$/, ""), "\t")
  return make("div", "change", ...lines.map((line) => make("span", tones[line[0]] ?? "", `${plain(line)}\n`)))
}
/** The old and the new text as one change. The lines that stay are shown as well. */
function swapped(before, after) {
  const [old, now] = [before.split("\n"), after.split("\n")]
  const most = Math.min(old.length, now.length)
  let head = 0
  while (head < most && old[head] === now[head]) head++
  let tail = 0
  while (tail < most - head && old.at(-1 - tail) === now.at(-1 - tail)) tail++
  const signed = (list, mark) => list.map((line) => mark + line)
  return changeOf([
    ...signed(old.slice(0, head), " "),
    ...signed(old.slice(head, old.length - tail), "-"),
    ...signed(now.slice(head, now.length - tail), "+"),
    ...signed(old.slice(old.length - tail), " "),
  ])
}
const isText = (value) => typeof value === "string"
const isObject = (value) => !!value && typeof value === "object" && !Array.isArray(value)

/** The fields of a request. Each one is drawn, those without a name of ours under their own. */
function fieldParts(fields) {
  const left = new Map(Object.entries(fields).filter(([key]) => !SILENT.includes(key)))
  const parts = []
  const take = (key) => {
    const value = left.get(key)
    left.delete(key)
    return value
  }
  const { command } = fields
  if (isText(command)) parts.push(exact(take("command"), "command"))
  const file = ["file_path", "filePath", "path", "Path"].find((key) => isText(fields[key]))
  if (file) parts.push(labelled(FIELDS[file], exact(take(file), "path")))
  const pairs = [["old_string", "new_string"], ["oldString", "newString"]]
  for (const [old, now] of pairs) if (isText(fields[old]) && isText(fields[now])) parts.push(swapped(take(old), take(now)))
  if (isText(fields.content)) parts.push(changeOf(take("content").split("\n").map((line) => `+${line}`)))
  if (Array.isArray(fields.edits) && fields.edits.every(isObject)) for (const edit of take("edits")) parts.push(...fieldParts(edit))
  if (Array.isArray(fields.changes)) parts.push(...changeParts(take("changes")))
  for (const [key, value] of left) parts.push(labelled(FIELDS[key] ?? key, exact(plainly(value), typeof value === "boolean" ? "value said" : "value")))
  return parts
}
/** The files that Codex wants to change: a place, a kind and a patch or the whole text. */
function changeParts(changes) {
  const kinds = { add: ["Yeni dosya", "+"], delete: ["Silinecek dosya", "-"], update: ["Dosya", ""] }
  return changes.flatMap((change) => {
    const { path, diff, kind, ...rest } = isObject(change) ? change : {}
    const known = isObject(kind) && Object.hasOwn(kinds, kind.type) && isText(path) && isText(diff)
    if (!known || Object.keys(rest).length) return [exact(JSON.stringify(change, null, 1))]
    const [name, mark] = kinds[kind.type]
    const lines = diff.split("\n").map((line) => mark + line)
    const { type, move_path: to, ...odd } = kind
    const more = [to && labelled("Yeni yeri", exact(to, "path")), Object.keys(odd).length && exact(JSON.stringify(odd))]
    return [labelled(name, exact(path, "path")), ...more.filter(Boolean), changeOf(lines)]
  })
}
/** The whole request. When the parts do not say the same as the text, the text is shown too. */
function wishParts({ detail, known }) {
  if (!known) return [exact(detail)]
  let value
  try {
    value = JSON.parse(detail)
  } catch {
    const patch = /^(@@|\+\+\+|---) /m.test(detail)
    return [patch ? changeOf(detail.split("\n")) : exact(detail)]
  }
  const parts = isObject(value) ? fieldParts(value) : Array.isArray(value) ? changeParts(value) : [exact(detail)]
  // Two fields of one name, for example: only the last one is left of them here.
  const same = JSON.stringify(value) === detail
  return same ? parts : [...parts, labelled("İsteğin tam metni", exact(detail))]
}
function wishTitle(chat, { action, plan, questions, by }) {
  const name = by || chat
  if (questions?.length) return `${name} sana soruyor`
  if (plan) return `${name} bir plan hazırladı`
  const [, server, does] = action.match(/^mcp__(.+?)__(.+)$/) ?? []
  if (server) return `${name}, ${server} sunucusunun ${does} aracını kullanmak istiyor`
  if (Object.hasOwn(WISHES, action)) return `${name} ${WISHES[action]} istiyor`
  return `${name} izin istiyor: ${action}`
}
async function hashOf(text) {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))
  return [...new Uint8Array(hash)].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}

/** The choices of one question, and at its end always the words of the user. */
class QuestionPart {
  constructor(question, changed) {
    const { title, text, options, many, free } = question
    this.many = many
    this.picks = options.map(({ label, detail }) => this.choice(label, detail, changed))
    this.own = make("textarea", "field")
    for (const [name, value] of [["rows", "2"], ["autocomplete", "off"], ["spellcheck", "false"], ["aria-label", "Kendi yanıtın"], ["placeholder", "Yanıtını yaz…"]])
      this.own.setAttribute(name, value)
    this.own.oninput = changed
    const list = make("div", "picks", ...this.picks)
    list.setAttribute("role", many ? "group" : "radiogroup")
    list.setAttribute("aria-label", text || title)
    if (free && options.length) {
      this.words = this.choice("Kendi yanıtın", "", changed)
      this.words.lastChild.className = "said"
      list.append(this.words)
    }
    if (!free) this.own.hidden = true
    const only = !free && make("p", "quiet", "Bu soru yalnızca listedeki yanıtları kabul ediyor.")
    this.node = make("section", "asked", ...[title && make("h3", "", unhidden(title)), text && make("p", "", unhidden(text)), list, this.own, only].filter(Boolean))
    this.follow()
  }
  choice(label, detail, changed) {
    const button = make("button", "pick", make("i"), make("span", "", unhidden(label), ...(detail ? [make("small", "", unhidden(detail))] : [])))
    button.type = "button"
    button.dataset.label = label
    button.setAttribute("role", this.many ? "checkbox" : "radio")
    button.setAttribute("aria-checked", "false")
    button.onclick = () => {
      const on = button.getAttribute("aria-checked") === "true"
      if (!this.many) for (const other of button.parentElement.children) other.setAttribute("aria-checked", "false")
      button.setAttribute("aria-checked", String(this.many ? !on : true))
      this.follow()
      if (button === this.words && !this.own.hidden) this.own.focus()
      changed()
    }
    return button
  }
  follow() {
    if (this.words) this.own.hidden = this.words.getAttribute("aria-checked") !== "true"
  }
  row() {
    const picked = this.picks.filter((pick) => pick.getAttribute("aria-checked") === "true")
    const words = this.own.hidden ? "" : this.own.value.trim()
    const labels = picked.map((pick) => pick.dataset.label)
    return words && !labels.includes(words) ? [...labels, words] : labels
  }
}

/** The card. `send` gets the name of the request and what is said to it. */
class PermitCard {
  constructor(box, send) {
    this.box = box
    this.send = send
    this.body = ""
  }
  hide() {
    this.box.hidden = true
    this.box.replaceChildren()
    this.body = this.id = ""
    this.asked = null
  }
  /** `why`: nothing can be sent now. */
  show({ id, body }, name, mark, why = "") {
    if (id !== this.id) {
      // The next request can have the same words. What was tapped was for the one before.
      this.sure = false
      this.since = performance.now()
    }
    this.id = id
    if (body !== this.body) this.draw(body, name, mark)
    this.why = why
    this.follow()
  }
  draw(body, name, mark) {
    this.body = body
    this.asked = JSON.parse(body)
    this.since = performance.now()
    this.read = this.sure = this.drawn = false
    this.noting = false
    const { questions = [], plan, careful, computer, chat, folder, outside, local } = this.asked
    const title = make("h2", "", sign(mark, "who"), unhidden(wishTitle(name, this.asked)))
    const from = [computer, chat && `“${chat}” sohbeti`].filter(Boolean).join(", ")
    const place = make("p", "where", unhidden(from), make("span", "", unhidden(folder)))
    if (outside) place.append(make("b", "", "Bu projenin dışında"))
    this.parts = local ? [] : questions.map((question) => new QuestionPart(question, () => this.follow()))
    const text = make("div", "body")
    if (plan) render(text, unhidden(this.asked.detail, "\n\t"))
    const inside = questions.length ? this.parts.map(({ node }) => node) : plan ? [text] : wishParts(this.asked)
    if (local) inside.push(make("p", "quiet", "Bu yanıt gizli kalmalı, telefondan verilmez. Bilgisayarında yanıtla."))
    const wish = make("div", "wish", ...inside)
    const care = careful && make("p", "care", sign("warn", "wait"), make("span", "", careful))
    this.note = make("textarea", "field")
    for (const [key, value] of [["rows", "2"], ["autocomplete", "off"], ["spellcheck", "false"], ["aria-label", "Neden"], ["placeholder", `${name} ne yapsın?`]])
      this.note.setAttribute(key, value)
    this.note.oninput = () => this.follow()
    const button = (words, kind, act) => {
      const node = make("button", `press ${kind}`.trim(), words)
      node.type = "button"
      node.onclick = () => allowed(node) && performance.now() - this.since > GUARD && act()
      return node
    }
    this.no = button("Reddet", "", () => this.refuse())
    this.why_not = button("Nedeniyle reddet", "", () => this.reason(true))
    this.back = button("Vazgeç", "", () => this.reason(false))
    this.yes = button("", "first", () => this.agree())
    this.hint = make("p", "quiet")
    const acts = make("div", "acts", this.hint, this.no, this.why_not, this.back, this.yes)
    this.box.replaceChildren(...[title, place, wish, care, this.note, acts].filter(Boolean))
    this.box.setAttribute("aria-label", title.textContent)
    // The card itself is what scrolls, so it has to begin at its top again.
    this.box.tabIndex = 0
    this.box.onscroll = () => this.follow()
    this.box.hidden = false
    this.box.scrollTop = 0
    // Its height is known only after it stands on the page, in the language of the page.
    requestAnimationFrame(() => {
      this.drawn = true
      this.follow()
    })
  }
  /** Whether the end of the request was in view. */
  seen() {
    const { scrollTop, clientHeight, scrollHeight } = this.box
    this.long ||= scrollHeight > clientHeight + 4
    this.read ||= this.drawn && clientHeight > 0 && scrollTop + clientHeight >= scrollHeight - 4
    return this.read
  }
  /** Asks a second time for what is long or can do harm. */
  heavy() {
    const { careful, questions } = this.asked
    return !questions?.length && !!(careful || this.long)
  }
  follow() {
    if (!this.asked) return
    const { questions = [], plan, words, local } = this.asked
    const seen = this.seen()
    const asks = questions.length > 0
    const once = plan ? "Planı onayla" : "Bir kez izin ver"
    const reading = this.heavy() && !seen
    const name = this.noting ? "Reddet ve ilet" : asks ? "Yanıtla" : this.sure ? "Evet, izin ver" : once
    const open = asks && !this.parts.some((part) => part.row().length)
    const lacks = this.noting ? !this.note.value.trim() && "Önce nedenini yaz" : reading ? "Önce sonuna kadar oku" : open && "Önce bir yanıt seç"
    this.yes.textContent = name
    this.yes.hidden = !!local
    allow(this.yes, name, this.why || lacks || "")
    this.no.textContent = asks ? "Yanıtlama" : "Reddet"
    allow(this.no, this.no.textContent, this.why)
    this.no.hidden = this.noting
    this.why_not.hidden = this.noting || !words
    this.back.hidden = this.note.hidden = !this.noting
    this.hint.textContent = reading ? "İzin vermek için isteği sonuna kadar kaydır." : this.sure ? "Emin misin? İzin verirsen hemen yapılır." : ""
    this.hint.hidden = !this.hint.textContent
  }
  reason(on) {
    this.noting = on
    this.sure = false
    this.follow()
    if (on) this.note.focus()
  }
  refuse() {
    this.give({ allow: false })
  }
  agree() {
    const { questions = [] } = this.asked
    if (this.noting) return this.give({ allow: false, note: this.note.value.trim() })
    if (questions.length) return this.give({ answers: this.parts.map((part) => part.row()) })
    if (this.heavy() && !this.sure) {
      this.sure = true
      // The second tap is one of its own, not the end of a double one.
      this.since = performance.now()
      this.follow()
      return tell("Emin misin? İzin verirsen hemen yapılır.")
    }
    this.give({ allow: true, ...(this.heavy() && { read: true }) })
  }
  async give(answer) {
    const { id, body } = this
    const digest = await hashOf(body)
    // Another request may stand here by now.
    if (id === this.id && body === this.body) this.send(id, { digest, ...answer })
  }
}
