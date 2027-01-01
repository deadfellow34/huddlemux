"use strict"
// The page of `huddlemux remote serve`. The code of the share stays in the memory
// of this page and is gone with it. A message is never sent twice.

const talk = new Conversation($("feed"), $("messages"), $("latest"), bundle)
const draft = $("draft")
/** The name of this page for what it is asked. It is gone with the page. */
const who = crypto.randomUUID()
/** What an assistant asks for in the open chat, if this share lets a page answer. */
let permit = null
let approves = null
const card = new PermitCard($("ask"), decide)
const fitDraft = grows(draft)
/** What was written in a chat and not sent. It lives as long as the page. */
const drafts = new Map()
// Brand-new rooms have no indexed transcript yet. Retain their metadata
// separately from search results so their files and drafts can be reopened.
const localChats = new Map()
/** A chat can be reopened while the acknowledgement is still on its way. */
const pendingSends = new Map()
const sendWarnings = new Map()
let code = ""
let noticeScope = ""
/** The share lets its devices write. */
let writable = false
let chats = []
/** The open chat, with the state the computer gave last. */
let room = null
/** What is being done in the open chat: "read", "send", "load" or "". */
let busy = ""
let stopping = false
let away = false
/** Counts the screens. What comes back for an older one is dropped. */
let visit = 0
let pairing = 0
let cancelDictation = () => {}
let listed = 0

const FAR = "Bilgisayarına ulaşılamıyor. Uyanık olduğuna ve iki cihazda da Tailscale’in açık olduğuna bak."
const ENDED =
  "Kod yanlış ya da paylaşım bitmiş. Bilgisayarındaki terminalde yazan güncel kodu gir. Tailscale hesabı iki cihazda da aynı olmalı."
const SLOW = "Çok fazla yanlış kod girildi. Bir süre bekle, sonra kodu yeniden gir."
/**
 * `why` is "far" without a connection, "ended" for a no, "slow" for a picture that has
 * to wait, "" for its own words.
 */
class Failed extends Error {
  constructor(words, why = "") {
    super(words)
    this.why = why
  }
}
/** Every question carries the code in its head, never in an address. */
async function ask(path, args, read) {
  const session = pairing
  const post = {
    method: "POST",
    credentials: "omit",
    headers: { "Content-Type": "application/json", "X-Huddlemux-Code": code },
    body: JSON.stringify({ page: true, ...args }),
  }
  const { status, data: result } = await request(path, post, args.images ? 50000 : 25000, read).catch(() => ({ status: 0 }))
  if (status === 413) throw new Failed("Görseller çok büyük. Daha az görsel ekle.")
  if (status === 403) {
    // A refusal ends access to the whole share, even if the user left
    // the chat while a poll was in flight. A new pairing is independent.
    if (session === pairing && noticeScope) logout(ENDED)
    throw new Failed(ENDED, "ended")
  }
  if (status === 429 && args.images) throw new Failed("Başka görseller yükleniyor. Birazdan yeniden dene.")
  if (status === 429) throw new Failed(SLOW, path === "/picture" ? "slow" : "")
  if (!result) throw new Failed(FAR, "far")
  if (result.error) throw new Failed(result.error)
  return result
}
async function rpc(op, args = {}) {
  const result = await ask("/rpc", { op, ...args })
  if (result.v !== 1)
    throw new Failed("Bilgisayarındaki Huddlemux başka bir sürümde. Sayfayı yenileyip yeniden bağlan.")
  return result
}

/* The code. */

/** Forgets the code and everything that was shown, and says why. */
function logout(words = "") {
  pairing++
  leave()
  const lost = [...drafts.values()].some((text) => text.trim())
  const lostFiles = attachments.any()
  attachments.reset()
  // A list that is still on its way must not come back.
  listed++
  code = ""
  noticeScope = ""
  stood = null
  chats = []
  localChats.clear()
  drafts.clear()
  pendingSends.clear()
  sendWarnings.clear()
  picks.clear()
  talk.open()
  for (const id of ["code", "query", "draft"]) $(id).value = ""
  for (const id of ["rows", "more", "title", "info", "activity", "nothing"]) $(id).replaceChildren()
  peek(false)
  show("gate")
  problem([words, lost ? "Göndermediğin metin bu cihazdan silindi." : "", lostFiles ? "Bekleyen ekler temizlendi." : ""].filter(Boolean).join(" "))
  if (fine()) $("code").focus()
  else $("lead").focus()
}
function peek(open) {
  $("code").type = open ? "text" : "password"
  $("peek").setAttribute("aria-pressed", String(open))
  titled($("peek"), open ? "Kodu gizle" : "Kodu göster")
}
async function login() {
  const typed = $("code").value.replace(/[\s-]/g, "")
  if (!/^\d{6}$/.test(typed)) return problem("Kod 6 rakamdan oluşur. Terminalde yazdığı gibi gir.")
  code = typed
  const own = visit
  allow($("enter"), "Bağlan", "Bağlanıyor")
  problem()
  try {
    await take()
    if (own !== visit) return
    allow($("refresh"), "Listeyi yenile")
    $("code").value = ""
    peek(false)
    list()
    openNote(linkedChat())
  } catch (e) {
    code = ""
    problem(e.message)
  } finally {
    allow($("enter"), "Bağlan")
  }
}

/* The chats. */

/** Leaves the chat. What was written and not sent stays with it. */
function leave() {
  visit++
  cancelDictation()
  hurry()
  if (room) drafts.set(room.key, draft.value)
  attachments.show(null)
  room = null
  approves = null
  busy = ""
  permit = null
  card.hide()
  stopping = away = false
  forget()
  release()
  $("lost").hidden = true
}
/** Reads the list from the computer and draws it. */
async function take() {
  const own = ++listed
  const query = $("query").value.trim()
  let result
  try {
    result = await rpc("list", { query })
  } catch (error) {
    if (own !== listed) return
    throw error
  }
  if (own !== listed) return
  if (noticeScope && noticeScope !== result.share) throw new Failed(ENDED, "ended")
  writable = result.writable
  noticeScope = result.share ?? ""
  $("create").hidden = !writable
  const indexed = new Set(result.sessions.map(chat => chat.key))
  const waiting = []
  for (const [key, chat] of localChats) {
    const kept = chat.submitted || room?.key === key || drafts.get(key)?.trim() || attachments.has(key) ||
      pendingSends.has(key) || sendWarnings.has(key)
    if (indexed.has(key) || !kept) localChats.delete(key)
    else if (!query || room?.key === key) waiting.unshift(chat)
  }
  chats = [...waiting, ...result.sessions]
  drawChats()
  if (!chats.length) $("rows").append(make("li", "", nothing()))
  $("none").hidden = !chats.length
  $("more").textContent = result.notice
}
const folder = (path) => path.split(/[\\/]/).filter(Boolean).pop() ?? path
function nothing() {
  if ($("query").value.trim())
    return empty("search", "Aramana uyan sohbet yok", "Kelimeyi kısalt ya da arama kutusunu temizle.")
  const words = "Bilgisayarında kayıtlı sohbet bulunamadı. Paylaşımı --here ile başlattıysan yalnızca o klasörün sohbetleri görünür."
  return empty("chat", "Burada sohbet yok", words)
}
/** Says that the list is an old one. Goes when it could be read after all. */
let stale
async function rows() {
  const session = pairing
  allow($("refresh"), "Listeyi yenile", "Yenileniyor")
  try {
    await take()
    if (session !== pairing) return
    if (stale?.isConnected) problem()
  } catch (e) {
    if (session !== pairing) return
    // The network may only be gone for a moment. The code stays.
    if (e.why === "ended") logout(e.message)
    else if (code) stale = problem(e.message)
  } finally {
    if (session === pairing) allow($("refresh"), "Listeyi yenile")
  }
}
const rowOf = (key) => $("rows").querySelector(`button[data-chat="${key}"]`)
/** Marks the row of the open chat. */
function current() {
  for (const { key } of chats) rowOf(key)?.setAttribute("aria-current", String(key === room?.key))
}
function list() {
  const from = room?.key
  leave()
  current()
  show("list")
  const spot = rowOf(from) ?? $("shared")
  spot.focus()
}

/* One chat. */

async function enter(chat) {
  if (chat.key === room?.key) return
  leave()
  room = { ...chat, revision: 0, older: "" }
  $("older").hidden = true
  draft.value = drafts.get(chat.key) ?? ""
  current()
  talk.open(chat.connection)
  const { name, tone } = assistant(chat.connection)
  $("title").textContent = chat.title || "Yeni sohbet"
  $("info").textContent = [folder(chat.project), name, chat.model && modelName(chat.model)].filter(Boolean).join(", ")
  $("info").title = chat.project
  $("room").style.setProperty("--who", `var(--${tone})`)
  $("nothing").replaceChildren(make("p", "empty quiet", "Yükleniyor…"))
  // The way back on a phone closes the chat, not the page.
  if (!history.state?.chat) history.pushState({ chat: true }, "")
  show("room")
  $("title").focus()
  named()
  const own = visit
  await read()
  if (own === visit) learn()
  if (own === visit && writable && fine()) draft.focus()
}
/** Reads the newest messages. Goes on with an answer that is being written. */
async function read(words = "") {
  const own = visit
  // Every full reload supersedes both earlier reads and pages for the
  // previous cursor, even while the same chat remains open.
  const generation = (room.generation ?? 0) + 1
  room.generation = generation
  const current = () => own === visit && room?.generation === generation
  allow($("older"), "Önceki mesajları yükle")
  state("read")
  try {
    const result = await rpc("read", { key: room.key })
    if (!current()) return
    // This read may have started before a slow upload reached the server.
    if (room.afterSend) {
      const late = room.afterSend
      delete room.afterSend
      if (result.revision === late.revision) return read(words)
    }
    offline(false)
    room = { ...room, revision: result.revision, older: result.older }
    approves = !!result.approves
    if (looking) looks()
    const messages = until(result.entries ? tale(result.entries) : result.messages, result.turn)
    talk.keep(() => {
      $("older").hidden = !room.older
      talk.set(messages, result.active)
      $("nothing").replaceChildren(...(messages.length || result.active ? [] : [bare()]))
    })
    if (facts) talk.spend(facts.book.turns ?? [])
    if (!result.active && !result.later) clearAgents()
    state("")
    const warning = sendWarnings.get(room.key)
    if (warning && warning !== words) words = [words, warning].filter(Boolean).join(" ")
    if (words) problem(words)
    sendWarnings.delete(room.key)
    if (result.active) watch(result.turn?.text === null ? "load" : "send")
    else if (result.later) heed()
  } catch (e) {
    if (!current()) return
    if (e.why || talk.list().length) return failed(e, () => read(words))
    // A chat that cannot be shown at all leads back to the others.
    list()
    problem(e.message)
  }
}
/**
 * The messages up to the question that is being answered. The log may have a
 * part of the answer already, but all of it comes with what is written now.
 */
function until(list, turn) {
  if (!turn?.text) return list
  const { at, text } = turn
  const place = list.findLastIndex((m) => m.user)
  const last = list[place]
  // A reply already present before the turn began belongs to an earlier
  // question, even if both prompts (or photo captions) are identical.
  const matches = last?.text?.trim() === text.trim()
  const answered = list.slice(place + 1).some(m => m.at && m.at < at)
  const same = matches && !answered && (!last.at || last.at >= at - 2)
  const saved = same ? last : {}
  return [...(same ? list.slice(0, place) : list), { ...saved, user: true, text, at, sent: true, pictures: turn.pictures }]
}
/** Why there are no messages, and how to get some. */
function bare() {
  const words = writable ? "İlk mesajını aşağıya yaz. Modeli kutunun içinden seçebilirsin." : "İlk mesaj yazılınca burada görünür."
  if (!room.acp) return empty("chat", "Sohbet henüz boş", words)
  const title = "Geçmiş asistanda duruyor"
  if (!writable) return empty("chat", title, "Görmek için paylaşımı bilgisayarında yazmaya açık başlat.")
  const button = make("button", "press", "Geçmişi yükle")
  button.type = "button"
  button.id = "load"
  button.onclick = () => begin("load")
  return empty("chat", title, "İstersen yükle, istersen aşağıya yazıp kaldığın yerden sürdür.", button)
}
async function older() {
  if (!room?.older || busy === "read" || busy === "load" || !allowed($("older"))) return
  const own = visit
  const { generation, older: before } = room
  const current = () => own === visit && room?.generation === generation
  const name = "Önceki mesajları yükle"
  allow($("older"), name, "Yükleniyor")
  try {
    const result = await rpc("read", { key: room.key, before })
    if (!current() || room.older !== before) return
    room = { ...room, older: result.older }
    talk.keep(() => {
      talk.before(result.entries ? tale(result.entries) : result.messages)
      if (facts) talk.spend(facts.book.turns ?? [])
      $("older").hidden = !room.older
    })
    if (!room.older) $("feed").focus({ preventScroll: true })
  } catch (e) {
    if (!current() || room.older !== before) return
    if (e.why === "ended") logout(e.message)
    else problem(e.message)
  } finally {
    if (current()) allow($("older"), name)
  }
}

/** Ends the rest between two questions early. */
let hurry = () => {}
const rest = (time) =>
  new Promise((done) => {
    hurry = done
    setTimeout(done, time)
  })
/** Something did not work. Without a connection it is tried again by itself. */
async function failed(e, retry, pause = 2000) {
  if (e.why === "ended") return logout(e.message)
  if (e.why !== "far") {
    state("")
    return problem(e.message)
  }
  const own = visit
  offline(true)
  await rest(pause)
  if (own === visit) retry()
}
function offline(yes) {
  if (away === yes) return
  away = yes
  $("lostwords").textContent = lostWords()
  $("lost").hidden = !yes
  if (!yes) tell("Bağlantı geri geldi")
  controls()
}

const MOST = 96 * 1024
const UNSENT = "Mesajının ulaşıp ulaşmadığı belli değil. Yeniden göndermeden önce son mesajlara bak."
/** What was sent leaves the box, also when its chat was left meanwhile. */
function sent(key, text) {
  if (drafts.get(key) === text) drafts.delete(key)
  if (room?.key !== key || draft.value !== text) return
  draft.value = ""
  fitDraft()
  controls()
}
/** Sends the message, asks for the history that only the provider has, or for another model of it. */
async function begin(op, more = {}) {
  if (!room || busy || away) return
  const own = visit
  const { key, revision } = room
  const original = draft.value
  if (op === "send" && (!writable || pendingSends.has(key) || attachments.waiting(key))) return
  const upload = op === "send" && attachments.pack(room.key, original)
  const text = upload ? upload.text : original
  if (op === "send" && !text.trim()) return
  if (op === "send" && (new TextEncoder().encode(text).length > MOST ||
      new TextEncoder().encode(JSON.stringify(text)).length > MOST + 7000))
    return problem("Mesaj çok uzun, en çok 96 KiB gönderilebilir. Kısaltıp yeniden dene.")
  problem()
  // Until the acknowledgement the revision belongs to the previous turn.
  const starting = { pairing, stop: false }
  room.starting = starting
  state(op)
  if (op === "load") $("nothing").replaceChildren(make("p", "empty quiet", "Geçmiş yükleniyor…"))
  // A phone shows more of the answer without its keyboard.
  if (!fine()) draft.blur()
  let lateWords = ""
  try {
    const along = picks.get(key)
    if (upload) pendingSends.set(key, upload)
    const result = await rpc(op, upload ? { key, revision, text, ...along, ...upload.extra } : { key, revision, ...more })
    if (starting.pairing !== pairing) return
    if (upload) {
      if (pendingSends.get(key) !== upload) return
      const local = localChats.get(key)
      if (local) local.submitted = true
      upload.sent()
      sent(key, original)
      if (own !== visit && along && picks.get(key) === along) picks.delete(key)
    }
    if (own !== visit) {
      if (starting.stop && result.revision === revision + 1) stopTurn(own, key, result.revision)
      return
    }
    if (op === "send") carried(key, along)
    room = { ...room, revision: result.revision, starting: false }
  } catch (e) {
    if (own !== visit) {
      if (upload) lateWords = e.why === "far" ? UNSENT : e.message
      if (starting.stop && starting.pairing === pairing) {
        lateWords = [lateWords, "Durdurma isteği doğrulanamadı. İş sürüyorsa yeniden durdur."].filter(Boolean).join(" ")
        if (!upload) sendWarnings.set(key, lateWords)
      }
      return
    }
    const cancelled = stopping
    room.starting = stopping = false
    if (e.why === "ended") return logout(e.message)
    // Without an answer it may have arrived all the same. The newest messages tell.
    const unsure = op === "send" ? UNSENT : ""
    const warning = cancelled ? "Durdurma isteği doğrulanamadı. İş sürüyorsa yeniden durdur." : ""
    const words = [e.why ? unsure : e.message, warning].filter(Boolean).join(" ")
    if (upload && e.why === "far") sendWarnings.set(key, words)
    return read(words)
  } finally {
    if (upload && pendingSends.get(key) === upload) {
      pendingSends.delete(key)
      // A reopened chat can be left again before either read finishes.
      if (lateWords) sendWarnings.set(key, lateWords)
      if (own !== visit && room?.key === key) {
        if (busy === "read") room.afterSend = { revision }
        else if (!busy && room.revision === revision) read(lateWords)
        else {
          controls()
          if (lateWords) {
            problem(lateWords)
            sendWarnings.delete(key)
          }
        }
      }
    }
  }
  if (op === "send") {
    $("nothing").replaceChildren()
    const now = Math.floor(Date.now() / 1000)
    const pictures = upload.extra.images?.length ?? 0
    talk.set([...talk.list(), { user: true, text, at: now, sent: true, pictures }, { user: false, text: "", parts: [], live: true }], true)
    talk.toEnd()
  }
  if (stopping) stopTurn(own, room.key, room.revision)
  watch(op)
}
/** Asks for what is new until the answer is there. */
async function watch(op, answer = new Running(), offset = 0, pause = 0) {
  const own = visit
  const { key, revision } = room
  if (busy !== op) state(op)
  let result
  try {
    result = await rpc("poll", { key, revision, offset, seen: answer.seen, who, shown: permit?.id })
  } catch (e) {
    if (own !== visit) return
    if (!e.why) return read(e.message)
    const wait = Math.min(30000, Math.max(2000, pause * 2))
    return failed(e, () => watch(op, answer, offset, wait), wait)
  }
  if (own !== visit) return
  offline(false)
  const message = answer.take(result)
  waits(result.permit)
  if (op === "send" && (result.delta || result.entries?.length)) grow(message)
  if (!result.active && !result.left) return finish(op, message, result)
  $("activity").textContent = result.notice.trim() || stageWords(op, message, result.now)
  moves(result.now)
  await rest(document.hidden ? 1200 : 175)
  if (own === visit) watch(op, answer, result.offset)
}
/** The request that waits now. Its text comes once and stays as long as its name does. */
function waits(next = null) {
  const body = next && (next.body ?? (permit?.id === next.id ? permit.body : ""))
  const fresh = body && body !== permit?.body
  permit = body ? { id: next.id, body } : null
  wants()
  if (fresh) tell($("ask").getAttribute("aria-label"))
}
/** `sending`: an answer is on its way. */
function wants(sending = false) {
  const { mark, name } = assistant(room.connection)
  if (permit) card.show(permit, name, mark, away ? "Bağlantı yok" : sending ? "İletiliyor" : "")
  else card.hide()
}
async function decide(id, answer) {
  if (!room || away) return
  const own = visit
  const { key, revision } = room
  wants(true)
  problem()
  try {
    await rpc("decide", { key, revision, who, permit: id, ...answer })
    if (own !== visit) return
    if (permit?.id === id) waits()
    tell("Yanıtın iletildi")
  } catch (e) {
    if (own !== visit) return
    if (e.why === "ended") return logout(e.message)
    wants()
    problem(e.why ? "Yanıtın ulaşıp ulaşmadığı belli değil. İstek hâlâ duruyorsa yeniden dene." : e.message)
  }
}
function grow(message) {
  if (talk.list().at(-1)?.live) return talk.stream(message)
  talk.set([...talk.list(), { ...message, live: true }], true)
}
function finish(op, message, { messages, notice, now, later }) {
  const words = notice.trim()
  waits()
  const before = talk.list().filter((m) => !m.live)
  live = now ?? live
  $("clock").textContent = ""
  if (op === "load" || messages.length) {
    room = { ...room, older: "" }
    $("older").hidden = true
  }
  if (op === "load") {
    // One that began just now has no history. Its assistant has told its models all the same.
    talk.set(messages)
    $("nothing").replaceChildren(...(messages.length ? [] : [bare()]))
    problem(words, "calm")
  } else if (op === "configure") problem(words)
  else {
    const at = Math.floor(Date.now() / 1000)
    // Some assistants bring their whole history before they answer. The
    // question they answer is not in it yet.
    const all = messages.length ? [...messages, ...before.slice(-1).filter((m) => m.user)] : before
    talk.set([...all, { ...message, error: words, calm: !!message.text, at }])
    // Only an ACP assistant keeps the history to itself.
    if (facts?.options) room = { ...room, acp: true }
    if (!room.title) entitle()
  }
  const told = { load: "Geçmiş yüklendi", configure: "Ayar değişti", send: later ? "" : "Yanıt hazır" }
  tell(words || told[op])
  state("")
  learnSoon()
  if (later) heed()
}
let heeds = 0
function clearAgents() {
  if (!live?.agents) return
  live = { ...live, agents: undefined }
  redraw()
}
/** The assistant speaks once more when its sub-agents are done. Only its log has that. */
async function heed() {
  const own = visit
  const turn = ++heeds
  const { key, revision } = room
  const here = () => own === visit && turn === heeds && !busy && room.revision === revision
  let id = `${revision}.later`
  while (id === `${revision}.later`) {
    await rest(3000)
    if (!here()) return
    try {
      const { stands } = await rpc("stands")
      id = stands.find(([chat]) => chat === key)?.[1]
    } catch (e) {
      if (here() && e.why === "ended") return logout(e.message)
    }
    if (!here()) return
  }
  clearAgents()
  // An ACP assistant keeps its history to itself.
  if (!room.acp) await read()
  if (!here()) return
  learnSoon()
  if (id === `${revision}.end`) tell("Yanıt hazır")
}
/** A chat that began here gets its title from its first question. */
async function entitle() {
  const own = visit
  await take().catch(() => {})
  const title = own === visit && chats.find((chat) => chat.key === room.key)?.title
  if (!title) return
  room = { ...room, title }
  $("title").textContent = title
}
async function cancel() {
  if (!allowed($("stop"))) return
  const own = visit
  stopping = true
  controls()
  if (room.starting) room.starting.stop = true
  else await stopTurn(own, room.key, room.revision)
}
async function stopTurn(own, key, revision) {
  const session = pairing
  try {
    await rpc("cancel", { key, revision })
  } catch (e) {
    if (session !== pairing) return
    const words = e.why ? "Durdurma isteği ulaşmadı. Bağlantı gelince yeniden dene." : e.message
    if (own !== visit) {
      if (room?.key !== key) sendWarnings.set(key, words)
      else if (!room.starting && room.revision <= revision) problem(words)
      return
    }
    if (!stopping || room.revision !== revision || room.starting) return
    if (e.why === "ended") return logout(e.message)
    stopping = false
    controls()
    problem(words)
  }
}

/* What can be done now. */

function state(next) {
  if (next === "send" && busy !== "send") tell(`${assistant(room.connection).name} çalışıyor`)
  if (!next) stopping = false
  busy = next
  controls()
}
function stageWords(op, { parts = [] } = {}, now) {
  if (stopping) return "Durduruluyor"
  if (permit) return "Yanıtını bekliyor"
  if (op === "load") return "Yükleniyor"
  if (op === "configure") return "Ayar değiştiriliyor"
  const last = parts.at(-1)
  const step = last?.kind === "deeds" && last.steps.findLast((one) => one.status === GOING)
  const crew = now?.agents?.filter((agent) => agent.status === GOING).length
  const words = step ? DEEDS[deedOf(step.kind)][1] : last?.kind === "words" ? "Yanıt yazılıyor" : now?.thinking ? "Düşünüyor" : "Yanıt bekleniyor"
  return crew ? `${words}, ${crew} alt ajan çalışıyor` : words
}
/** Why nothing can be sent now, or "". */
function unable() {
  if (away) return "Bağlantı gelince gönderebilirsin"
  if (busy === "read") return "Sohbet yükleniyor"
  if (busy) return "Yanıt bitince gönderebilirsin"
  if (pendingSends.has(room.key)) return "Gönderim onayı bekleniyor"
  return attachments.waiting(room.key) || (draft.value.trim() || attachments.has(room.key) ? "" : "Önce bir mesaj yaz")
}
function permissionNotice() {
  if (approves === null) return "İzin ayarı yükleniyor."
  return approves ? "İzin istekleri burada sorulur." : "Yeni izin istekleri reddedilir."
}
function controls() {
  const works = ["send", "load", "configure"].includes(busy)
  const active = document.activeElement
  $("composer").hidden = !writable
  attachments.show(writable ? room.key : null)
  $("stage").hidden = !works
  $("stage").firstElementChild.replaceWith(sign(assistant(room.connection).mark, "who"))
  $("activity").textContent = stageWords(busy, talk.list().find((m) => m.live), live)
  $("submit").hidden = works
  $("stop").hidden = !works
  if (active === $("submit") && works) $("stop").focus()
  if (active === $("stop") && !works) draft.focus({ preventScroll: true })
  allow($("submit"), "Gönder", unable())
  allow($("stop"), "Durdur", stopping ? "Durduruluyor" : away ? "Bağlantı yok" : "")
  allow($("reload"), "Son durumu getir", busy ? "Önce süren iş bitmeli" : "")
  $("room").classList.toggle("watches", !writable)
  wants()
  if (writable) {
    $("note").textContent = `${permissionNotice()} Ücret doğabilir.`
    return
  }
  const how = make("span", "", "Bu paylaşım yalnızca izlemek için. Yazmak istersen bilgisayarında ")
  how.append(make("code", "", "--write"), " ile yeniden başlat.")
  $("note").replaceChildren(sign("eye"), how)
}

const attachments = attachmentTray($("composer"), () => writable ? room?.key : null, () => {
  if (room) allow($("submit"), "Gönder", unable())
})
drawSigns()
fitsKeyboard()
peek(false)
$("none").append(empty("chat", "Bir sohbet seç", "Soldaki listeden seçtiğin sohbet burada açılır."))
$("login").onsubmit = (e) => {
  e.preventDefault()
  if (allowed($("enter"))) login()
}
$("peek").onclick = () => peek($("code").type === "password")
$("search").onsubmit = (e) => {
  e.preventDefault()
  problem()
  rows()
}
$("refresh").onclick = () => allowed($("refresh")) && rows()
$("exit").onclick = () => logout()
$("create").onclick = create
$("details").onclick = $("numbers").onclick = details
$("choose").onclick = choose
$("back").onclick = () => (history.state?.chat ? history.back() : list())
// Only the provider has the whole history of an ACP chat.
$("reload").onclick = () => allowed($("reload")) && (room.acp && writable ? begin("load") : read())
$("older").onclick = older
$("now").onclick = () => hurry()
$("stop").onclick = cancel
$("composer").onsubmit = (e) => {
  e.preventDefault()
  if (allowed($("submit"))) begin("send")
}
sendsOnEnter(draft, () => allowed($("submit")) && begin("send"))
draft.addEventListener("input", () => room && allow($("submit"), "Gönder", unable()))
addEventListener("online", () => hurry())
document.addEventListener("visibilitychange", () => (document.hidden ? look() : hurry()))
/** How the chats stood when somebody looked last. The browser itself remembers the permission. */
let stood = null
async function look() {
  if (!herald.on || !document.hidden || !code) return (stood = null)
  const scope = noticeScope
  try {
    const { stands } = await rpc("stands")
    if (!scope || scope !== noticeScope) return
    const before = stood
    stood = new Map(stands.map(([key, id]) => [key, id]))
    const news = stands.filter(([key, id, kind]) => before && kind && before.get(key) !== id)
    for (const [key, , kind] of news)
      herald.tell({ chat: scope + "." + key, title: chats.find((chat) => chat.key === key)?.title, kind })
  } catch {
    // The next look tells it.
  }
}
setInterval(look, 5000)
function notes(words = herald.lacks()) {
  $("notes").checked = herald.on
  if (words) $("noteswords").textContent = words
}
$("notes").onchange = async () => {
  const yes = $("notes").checked
  if (yes) await herald.start()
  else herald.stop()
  notes(yes && !herald.on ? herald.lacks() || "Bildirimlere izin verilmedi." : "")
}
let noteRequest = 0
async function openNote(id) {
  const scope = noticeScope
  if (!code || !scope || !id.startsWith(scope + ".")) return
  const own = visit, request = ++noteRequest
  const matches = ({ key }) => scope + "." + key === id
  const chat = chats.find(matches)
  if (chat) return enter(chat)
  // Read beyond the current filter without throwing the search away.
  const current = () => scope === noticeScope && own === visit && request === noteRequest
  try {
    const result = await rpc("list", { query: "" })
    if (!current() || result.share !== scope) return
    const found = result.sessions.find(matches)
    if (found) return enter(found)
    problem("Bu sohbet artık listede yok.")
  } catch (e) {
    if (!current()) return
    if (e.why === "ended") return logout(e.message)
    problem(e.message)
  }
}
onNote(openNote)
herald.wake().then(() => notes())
addEventListener("popstate", () => room && list())
// The code must not outlive the page, not even in the memory for "back".
addEventListener("pagehide", () => logout())

/* Language toggle (TR / EN), initialized from browser locale without writing to storage. */
const UI_TR = {
  lead: "Bilgisayarına bağlan",
  codeLabel: "Paylaşım kodu",
  enter: "Bağlan",
  shared: "Sohbetler",
  exit: "Çıkış",
  query: "Başlık, proje ya da asistan",
  older: "Önceki mesajları yükle",
  draft: "Mesaj yaz…",
  now: "Şimdi dene",
}
const UI_EN = {
  lead: "Connect to your computer",
  codeLabel: "Pairing code",
  enter: "Connect",
  shared: "Chats",
  exit: "Sign out",
  query: "Title, project or assistant",
  older: "Load older messages",
  draft: "Write a message…",
  now: "Try now",
}
let uiLang = (navigator.language || "").toLowerCase().startsWith("en") ? "en" : "tr"
function applyLang(lang) {
  uiLang = lang === "en" ? "en" : "tr"
  const t = uiLang === "en" ? UI_EN : UI_TR
  document.documentElement.lang = uiLang
  if ($("lead")) $("lead").textContent = t.lead
  const lbl = document.querySelector('label[for="code"]')
  if (lbl) lbl.textContent = t.codeLabel
  if ($("enter")) $("enter").textContent = t.enter
  if ($("shared")) $("shared").textContent = t.shared
  if ($("exit")) $("exit").textContent = t.exit
  if ($("query")) $("query").placeholder = t.query
  if ($("older")) $("older").textContent = t.older
  if ($("draft")) $("draft").placeholder = t.draft
  if ($("now")) $("now").textContent = t.now
  const nextLabel = uiLang === "en" ? "TR" : "EN"
  if ($("lang")) $("lang").textContent = nextLabel
  if ($("lang-gate")) $("lang-gate").textContent = nextLabel
}
applyLang(uiLang)
for (const id of ["lang", "lang-gate"]) {
  if ($(id)) $(id).onclick = () => applyLang(uiLang === "en" ? "tr" : "en")
}

/* Browser Web Speech API dictation on phone (no storage, no markup). */
const SpeechRec = window.SpeechRecognition || window.webkitSpeechRecognition
if (SpeechRec && $("mic")) {
  const mic = $("mic")
  mic.hidden = false
  let rec = null
  cancelDictation = () => {
    const old = rec
    rec = null
    mic.setAttribute("aria-pressed", "false")
    old?.abort()
  }
  addEventListener("pagehide", cancelDictation)
  mic.onclick = () => {
    if (rec) return rec.stop()
    if (!room || !writable) return
    const own = visit
    const key = room.key
    const current = new SpeechRec()
    rec = current
    current.lang = uiLang === "en" ? "en-US" : "tr-TR"
    current.interimResults = false
    current.maxAlternatives = 1
    mic.setAttribute("aria-pressed", "true")
    current.onresult = (ev) => {
      if (own !== visit || room?.key !== key || rec !== current || !writable) return
      const spoken = ev.results?.[0]?.[0]?.transcript || ""
      if (spoken) {
        draft.value = draft.value ? draft.value + " " + spoken : spoken
        fitDraft()
        allow($("submit"), "Gönder", unable())
      }
    }
    current.onend = current.onerror = () => {
      if (rec !== current) return
      rec = null
      mic.setAttribute("aria-pressed", "false")
    }
    try {
      current.start()
    } catch {
      current.onerror()
    }
  }
}
