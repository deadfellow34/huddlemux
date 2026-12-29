"use strict"
// One chat, the same on both pages: its messages and the reader's place in
// them. The page moves only for a reader who is at the end.

/** A longer question is shown in part, as in the app. */
const LONG_QUESTION = { lines: 16, letters: 1500 }
const QUESTION_HEAD = { lines: 11, letters: 1000 }

/** The beginning of a long question, null for a short one. */
function beginning(text) {
  const lines = text.split("\n")
  if (lines.length <= LONG_QUESTION.lines && text.length <= LONG_QUESTION.letters) return null
  const head = lines.slice(0, QUESTION_HEAD.lines).join("\n")
  return head.slice(0, QUESTION_HEAD.letters).trimEnd()
}
/** "10:41" today, "20 Aralık 10:41" before that. */
function clock(seconds) {
  const [at, now] = [new Date(seconds * 1000), new Date()]
  const day = at.toDateString() === now.toDateString() ? {} : { day: "numeric", month: "long" }
  const year = at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }
  const words = at.toLocaleString("tr", { ...day, ...year, hour: "2-digit", minute: "2-digit" })
  const time = make("time", "", words)
  time.dateTime = at.toISOString()
  return time
}

/** Puts the time of a message in its foot, in place of the one before. */
function stamp(foot, at) {
  foot.querySelector("time")?.remove()
  if (at) foot.prepend(clock(at))
}

/** How Claude Code begins the summary that it goes on with after a full context. */
const RECAP = "This session is being continued from a previous conversation"
/** Whether a message of the user is that summary (chat.rs, recap). */
function recapped({ user, text }) {
  if (!user) return false
  const head = text.slice(0, 2048)
  return head.startsWith(RECAP) || (head.startsWith("<") && head.includes(`\n${RECAP}`))
}
/** What was said before, summed up: one line that opens. */
function recap() {
  const aside = make("div", "aside")
  const line = make("summary", "", make("span", "", "Konuşma özetlendi"), sign("down", "turn"))
  const item = {
    kind: "recap",
    now: {},
    node: make("article", "answer", make("details", "think recap", line, aside)),
    set(next) {
      if (next.text !== item.now.text) render(aside, next.text)
      item.now = next
    },
  }
  return item
}
/** `along` draws what went with the message, on the page that is told of it. */
function question(along) {
  const files = along?.()
  const bubble = make("div", "bubble")
  const foot = make("footer", "foot")
  const line = make("div", "line", copier("Mesajı kopyala", () => item.now.text), bubble)
  const draw = (open) => {
    const { text } = item.now
    const head = beginning(text)
    bubble.replaceChildren(open || head === null ? text : head)
    if (head === null) return
    const more = make("button", "more", open ? "Kısalt" : "Tamamını göster", sign(open ? "less" : "down"))
    more.type = "button"
    more.setAttribute("aria-expanded", String(open))
    more.onclick = () => {
      draw(!open)
      bubble.querySelector(".more").focus({ preventScroll: true })
      if (open) item.node.scrollIntoView({ block: "nearest" })
    }
    bubble.append(more)
  }
  const item = {
    kind: "question",
    now: {},
    node: make("article", "mine", make("h2", "sr", "Sen"), files?.node ?? "", line, foot),
    set(next) {
      const old = item.now
      item.now = next
      if (next.text !== old.text) draw(false)
      line.hidden = !next.text
      files?.set(next)
      if (next.at !== old.at) stamp(foot, next.at)
      foot.hidden = !next.at
    },
  }
  return item
}
/** How an answer ended, when its text does not tell. */
function ended({ text, parts, error, calm }, live, name) {
  // Whoever stops an answer knows why it ends. That is no failure.
  if (error?.startsWith("Durduruldu")) return [make("p", "quiet", error)]
  if (error) {
    const picture = calm ? sign("info", "muted") : sign("warn", "bad")
    return [make("div", calm ? "notice" : "notice bad", picture, make("p", "", error))]
  }
  return live || text || parts?.length ? [] : [make("p", "quiet", `${name} yanıt yazmadan bitirdi`)]
}
/** An answer: what was thought in one line, the text, and how it ended. */
function answer(who) {
  const title = make("span")
  const aside = make("div", "aside")
  const line = make("summary", "", sign(who.mark, "who"), title, sign("down", "turn"))
  const think = make("details", "think", line, aside)
  const body = make("div", "body")
  const flow = make("div", "flow")
  const draw = flows(flow)
  const used = make("span", "used")
  const ending = make("div", "ending")
  const foot = make("footer", "foot", copier("Yanıtı kopyala", () => item.now.text), used)
  const item = {
    kind: "answer",
    now: {},
    node: make("article", "answer", make("h2", "sr", who.name), think, body, flow, ending, foot),
    /** What it has used, once the log tells. */
    spend(told) {
      used.textContent = told ? spentWords(told) : ""
    },
    set(next, live) {
      const old = item.now
      item.now = next
      // With its steps an answer comes in pieces, otherwise in one text.
      if (next.parts || old.parts) draw(next.parts ?? [], live)
      if (!next.parts && (next.text !== old.text || old.parts)) render(body, next.text)
      body.hidden = !!next.parts
      flow.hidden = !next.parts
      if (next.summary !== old.summary) render(aside, next.summary ?? "")
      title.textContent = `${who.name} ${live ? "düşünüyor" : "düşündü"}`
      think.hidden = !next.summary
      item.node.classList.toggle("live", live)
      ending.replaceChildren(...ended(next, live, who.name))
      foot.hidden = live || !next.text
      // The desktop app knows it with the message.
      if ("spend" in next) item.spend(next.spend)
      if (next.at !== old.at) stamp(foot, next.at)
    },
  }
  return item
}

/** The first block that is in view and how far it is from the top. */
function anchored(feed, root) {
  const top = feed.getBoundingClientRect().top
  const all = root.querySelectorAll(".body > *, .bubble")
  let [low, high] = [0, all.length]
  while (low < high) {
    const middle = (low + high) >> 1
    if (all[middle].getBoundingClientRect().bottom > top) high = middle
    else low = middle + 1
  }
  if (!all[low]) return null
  const box = all[low].getBoundingClientRect()
  // Inside a tall block the same share of it stays above the edge.
  return { node: all[low], y: box.top - top, share: box.top < top ? (box.top - top) / box.height : 0 }
}
/** This near to the end is at the end. */
const NEAR = 48
/** Follows a growing chat with a reader who is at the end, and only then. */
class Place {
  #feed
  #root
  #latest
  #arrived
  #atEnd = true
  #last = 0
  #width = 0
  #anchor = null
  /** Something was opened just now. */
  #opened = false
  #keeping = false

  constructor(feed, root, latest, arrived) {
    this.#feed = feed
    this.#root = root
    this.#latest = latest
    this.#arrived = arrived
    feed.addEventListener("scroll", () => this.#scrolled())
    root.addEventListener("click", (e) => e.target.closest("summary, .more") && this.#opens())
    const watch = new ResizeObserver(() => this.#resized())
    watch.observe(feed)
    watch.observe(root.parentElement)
    latest.onclick = () => {
      this.toEnd()
      feed.focus({ preventScroll: true })
    }
  }
  get atEnd() {
    return this.#atEnd
  }
  toEnd() {
    this.#atEnd = true
    this.#feed.scrollTop = this.#feed.scrollHeight
    this.#settle()
  }
  /** Changes the messages without moving what the reader looks at. */
  keep(change) {
    if (this.#keeping) return change()
    this.#keeping = true
    if (!this.#atEnd) this.#anchor = anchored(this.#feed, this.#root)
    try {
      change()
    } finally {
      this.#keeping = false
    }
    this.#restore()
  }

  get #left() {
    return this.#feed.scrollHeight - this.#feed.clientHeight - this.#feed.scrollTop
  }
  #settle() {
    this.#last = this.#feed.scrollTop
    this.#latest.hidden = this.#atEnd
    if (this.#atEnd) this.#arrived()
    else this.#anchor = anchored(this.#feed, this.#root)
  }
  #restore() {
    if (this.#atEnd) return this.toEnd()
    const { node, share, y } = this.#anchor ?? {}
    if (node?.isConnected) {
      const box = node.getBoundingClientRect()
      const moved = box.top - this.#feed.getBoundingClientRect().top - (share ? share * box.height : y)
      // Writing the same place again would stop a finger's swing.
      if (Math.abs(moved) >= 1) this.#feed.scrollTop += moved
    }
    this.#settle()
  }
  #scrolled() {
    const top = this.#feed.scrollTop
    const fits = this.#feed.scrollHeight <= this.#feed.clientHeight + 2
    if (fits || this.#left <= 2 || (top > this.#last && this.#left <= NEAR)) this.#atEnd = true
    else if (top < this.#last) this.#atEnd = false
    this.#settle()
  }
  /** What the reader opens grows below the finger and does not run away. */
  #opens() {
    this.#opened = true
    requestAnimationFrame(() => requestAnimationFrame(() => (this.#opened = false)))
  }
  #resized() {
    const width = this.#feed.clientWidth
    if (this.#opened || this.#left <= 2) {
      this.#atEnd = this.#left <= 2
      this.#settle()
    } else if (this.#atEnd) this.toEnd()
    else if (width !== this.#width) this.#restore()
    this.#width = width
  }
}

/**
 * How many messages fell away at the front, as they do in a long chat. The
 * last two of a list may be new or still grow.
 */
function dropped(items, list) {
  const fits = (from) => {
    const both = Math.min(items.length - from, list.length) - 2
    for (let i = 0; i < both; i++) {
      const { now, kind } = items[from + i]
      if (kind !== kindOf(list[i]) || now.text !== list[i].text) return false
    }
    return true
  }
  let from = 0
  while (from < items.length && !fits(from)) from++
  return from
}
function kindOf(message) {
  if (recapped(message)) return "recap"
  return message.user ? "question" : "answer"
}
/** The messages of the open chat: { user, text, summary, error, calm, at, files }. */
class Conversation {
  #feed
  #root
  #latest
  #along
  #place
  #items = []
  #who = assistant()
  #live = false
  /** An answer has ended and the reader has not seen its end. */
  #fresh = false
  #waiting = null
  #timer = 0
  #pace = 60

  constructor(feed, root, latest, along) {
    this.#feed = feed
    this.#root = root
    this.#latest = latest
    this.#along = along
    this.#place = new Place(feed, root, latest, () => this.#arrived())
  }
  toEnd() {
    this.#place.toEnd()
  }
  keep(change) {
    this.#place.keep(change)
  }
  /** The messages as they are, drawn or not. */
  list() {
    const last = this.#items.length - 1
    return this.#items.map((item, i) => (i === last && this.#waiting) || item.now)
  }
  /** Begins with an empty page for another chat. */
  open(connection) {
    this.#settle()
    this.#who = assistant(connection)
    this.#items = []
    this.#live = this.#fresh = false
    this.#root.replaceChildren()
    this.toEnd()
  }
  /** Shows the chat as it stands. What did not change keeps its nodes. */
  set(list, writing = false) {
    this.#settle()
    this.#fresh ||= this.#live && !writing && !this.#place.atEnd
    this.#live = writing
    this.keep(() => this.#update(list))
    this.#label()
  }
  /** Puts older messages at the top. */
  before(list) {
    const older = list.map((message) => {
      const item = this.#create(message)
      item.set(message, false)
      return item
    })
    this.keep(() => this.#root.prepend(...older.map((item) => item.node)))
    this.#items = [...older, ...this.#items]
  }
  /** The last message goes on. The longer it is, the less often it is drawn. */
  stream(change) {
    if (!this.#items.length) return
    this.#waiting = { ...(this.#waiting ?? this.#items.at(-1).now), ...change }
    this.#timer ||= setTimeout(() => this.#draw(), this.#pace)
  }

  /** Tells each answer what was used from its question to the next one. */
  spend(turns) {
    const asked = this.#items.flatMap((item, i) => (item.kind === "question" ? [i] : []))
    const found = shares(asked.map((i) => this.#items[i].now), turns)
    asked.forEach((from, n) => {
      const end = asked[n + 1] ?? this.#items.length
      const mine = this.#items.slice(from, end).filter((item) => item.kind === "answer")
      // Of an answer that is being written nothing is said yet.
      const open = this.#live && end === this.#items.length
      mine.forEach((item, i) => item.spend(!open && i === mine.length - 1 ? found[n] : null))
    })
  }

  #create(message) {
    const kind = kindOf(message)
    if (kind === "question") return question(this.#along)
    return kind === "recap" ? recap() : answer(this.#who)
  }
  #label() {
    const words = this.#fresh ? "Yanıt hazır, sona git" : this.#live ? "Yanıt sürüyor, sona git" : "En sona git"
    this.#latest.replaceChildren(sign("down", this.#fresh ? "good" : "muted"), words)
  }
  #arrived() {
    if (!this.#fresh) return
    this.#fresh = false
    this.#label()
  }
  #settle() {
    clearTimeout(this.#timer)
    this.#timer = 0
    this.#waiting = null
  }
  #update(list) {
    const from = dropped(this.#items, list)
    for (const { node } of this.#items.slice(0, from)) node.remove()
    const next = list.map((message, i) => {
      const old = this.#items[from + i]
      const item = old?.kind === kindOf(message) ? old : this.#create(message)
      if (!old) this.#root.append(item.node)
      else if (item !== old) old.node.replaceWith(item.node)
      item.set(message, this.#live && i === list.length - 1)
      return item
    })
    for (const { node } of this.#items.slice(from + list.length)) node.remove()
    this.#items = next
  }
  #draw() {
    const start = performance.now()
    const next = this.#waiting
    this.#settle()
    this.#items.at(-1).set(next, true)
    // Reading a size makes the browser lay the text out now, inside the count.
    void this.#feed.scrollHeight
    this.#pace = Math.min(800, Math.max(60, (performance.now() - start) * 5))
  }
}
