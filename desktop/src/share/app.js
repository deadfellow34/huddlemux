"use strict"
// The page a device opens when the desktop app shares chats. The computer
// decides what the device may do. The page shows it. What it asks for happens once.

const talk = new Conversation($("feed"), $("messages"), $("latest"), pictureCount)
const draft = $("draft")
const fitDraft = grows(draft)
/** What was written in chats and not sent, with their titles. It lives as long as the page. */
const drafts = new Map()
/** Shows the computer that an order comes from this page. */
let proof = ""
let deadline = 0
let lastLease = 0
let checkedDeadline = 0
let checkingExpired = false
// Reading state does not extend the idle window. A second tab may have renewed it.
async function refreshLease() {
  const token = proof
  if (!token || !deadline) return
  const since = Date.now()
  if (deadline - since <= 15000) checkedDeadline = deadline
  try {
    const data = await api("state", undefined, token, SHORT)
    if (proof !== token) return
    if (data.csrf !== token) return gate("ended")
    lease(data, since)
  } catch (error) {
    if (error.status === 403 && proof === token) gate("ended")
  }
}
async function checkExpiry(resumed = false) {
  if (checkingExpired) return
  const left = deadline - Date.now()
  if (proof && deadline && left <= 0) {
    // This tab may have slept through a renewal elsewhere. Hide private
    // content while the server confirms the current session (at most SHORT).
    checkingExpired = true
    document.documentElement.hidden = true
    try {
      await refreshLease()
    } finally {
      checkingExpired = false
      expiry()
      document.documentElement.hidden = false
    }
    return
  }
  if (proof && deadline && (resumed || (deadline !== checkedDeadline && left <= 15000))) refreshLease()
  expiry()
}
function lease(data, since) {
  if (data.csrf !== proof || !Number.isFinite(data.expires_ms) || since < lastLease) return
  lastLease = since
  const next = since + data.expires_ms
  if (Math.abs(next - deadline) < 2000 && checkedDeadline === deadline) checkedDeadline = next
  deadline = next
  expiry()
}
function unsentText() {
  const entries = [...drafts.values(), ...stranded]
  if (room && draft.value.trim()) entries.push({ text: draft.value })
  return entries.map(({ text }) => text).join("\n\n")
}
function expiry() {
  const box = $("expiry")
  const left = deadline - Date.now()
  if (proof && deadline && left <= 0) {
    if (!checkingExpired) gate("ended")
    return
  }
  const soon = proof && deadline && left <= 120000
  box.hidden = !proof || (!soon && $("sure").hidden)
  if (box.hidden) return
  const none = !unsentText()
  $("copyDrafts").hidden = $("saveDrafts").hidden = none
  const words = soon ? "Erişim iki dakikadan kısa süre içinde sona erecek." : "Erişim sona erecek."
  const line = none ? words : words + " Taslaklarını şimdi al."
  if ($("expiryWords").textContent !== say(line)) $("expiryWords").textContent = line
}
/** Requests that this device may answer itself. */
const card = new PermitCard($("ask"), (id, answer) => {
  const done = () => tell("Yanıtın iletildi")
  if (room?.permit?.id === id) act(`sessions/${room.id}/approvals/${id}`, { turn: room.turn, ...answer }, done)
})
/** The chats this device may see, as they were listed last. */
let chats = []
/** The open chat, as the computer described it last. */
let room = null
let events = null
/** What the stream brought while the chat was being read anew. */
let early = null
/** Counts the screens. What comes back for an older one is dropped. */
let visit = 0
let asked = 0
let listed = 0
let retry = 0
let pause = 0
let away = false

/** Status 403: no. 409: the chat has changed. 0: nothing came back. */
class Refused extends Error {
  constructor(status) {
    super(`status ${status}`)
    this.status = status
  }
}
async function api(path, body, token = proof, patience = 20000) {
  const headers = { "Content-Type": "application/json", "X-Huddlemux-CSRF": token }
  const post = body && { method: "POST", body: JSON.stringify(body), headers }
  const { status, data } = await request(`/api/v1/${path}`, post, patience).catch(() => ({ status: 0 }))
  if (data) return data
  // Any other answer comes from the network in between, not from Huddlemux.
  throw new Refused([403, 409, 413, 429].includes(status) ? status : 0)
}
/** A small question to a computer that is there is answered in no time. */
const SHORT = 8000
/** Whether this device is still let in: 200, 403, or 0 without a connection. */
const standing = (token = proof) =>
  api("state", undefined, token, SHORT).then(
    data => !token || data.csrf === token ? 200 : 403,
    (e) => e.status,
  )

/* Before the device is let in. */

/** Forgets everything that was shown and says why. */
function gate(name) {
  const { lead, hint, act = "" } = GATES[name]
  const more = erased()
  leave()
  chats = []
  proof = ""
  listed++
  deadline = lastLease = checkedDeadline = nextActivity = 0
  $("error").after($("expiry"))
  $("expiry").hidden = $("sure").hidden = true
  $("disconnect").hidden = false
  drafts.clear()
  attachments.reset()
  hush()
  offer([])
  owed.clear()
  newest.clear()
  card.hide()
  draft.value = ""
  talk.open()
  tell("")
  for (const id of ["items", "title", "info", "wish", "nothing"]) $(id).replaceChildren()
  for (const id of ["file", "stagewords"]) $(id).textContent = ""
  $("lead").textContent = lead
  $("hint").textContent = `${hint} ${more}`.trim()
  $("hint").hidden = false
  $("steps").hidden = name !== "first"
  $("match").hidden = name !== "compare"
  for (const id of ["begin", "again"]) $(id).hidden = act !== id
  show("gate")
  $("lead").focus()
}
/** Which words of the user go together with the access. */
function erased() {
  if ([...owed.values()].some(({ words }) => words === MESSAGE))
    return "Bekleyen mesajın ulaşmamış olabilir, metni bu cihazdan silindi. Eşleşince sohbete bak."
  if (attachments.any()) return "Göndermediğin ekler ve taslaklar bu cihazdan silindi."
  const kept = drafts.size || stranded.length || (room && draft.value.trim())
  return kept ? "Göndermediğin metin bu cihazdan silindi." : ""
}
/** "1dk 39sn", as the computer writes it beside the number. */
function lasts(seconds) {
  const [minutes, rest] = [Math.floor(seconds / 60), seconds % 60]
  return [minutes && `${minutes}dk`, (rest || !minutes) && `${rest}sn`].filter(Boolean).join(" ")
}
/** Shows the number that both screens must have, and how long it is good. */
function compare(code, end) {
  gate("compare")
  const own = visit
  $("code").replaceChildren(make("span", "", code.slice(0, 3)), make("span", "", code.slice(3)))
  tell(`Sayı ${[...code].join(" ")}`)
  const count = () => {
    if (own !== visit) return
    const left = lasts(Math.max(0, Math.ceil((end - Date.now()) / 1000)))
    $("left").textContent = `${left} geçerli. Eşleşince sohbetlerin burada açılır.`
    setTimeout(count, 1000)
  }
  count()
  return own
}
async function pair() {
  allow($("begin"), "Eşleştirme iste", "İsteniyor")
  try {
    const { code, seconds } = await api("pair", {}, "pair")
    const end = Date.now() + seconds * 1000
    await claim(compare(code, end), end)
  } catch (e) {
    if (e.status === 403 && (await inside())) return await start()
    gate(e.status === 403 ? "full" : "far")
  } finally {
    allow($("begin"), "Eşleştirme iste")
  }
}
/** Another tab of this browser may have brought the device in just now. */
async function inside() {
  await sleep(300)
  return (await standing()) === 200
}
/** Asks until somebody at the computer has decided. */
async function claim(own, end) {
  for (let first = true; own === visit; first = false) {
    if (Date.now() >= end) return gate("late")
    try {
      const since = Date.now()
      const data = await api("claim", {}, "pair")
      const { csrf } = data
      if (own !== visit) return
      if (csrf) {
        proof = csrf
        lease(data, since)
        if (!proof) return
        listenNews()
        return list()
      }
    } catch (e) {
      const entered = e.status && (await inside())
      if (own !== visit) return
      if (entered) return start()
      // Nobody refuses within a moment. Then the browser did not keep the
      // cookie. A short break of the network does not end the waiting.
      if (e.status) return gate(first ? "cookies" : end - Date.now() < 2000 ? "late" : "refused")
    }
    await sleep(1250)
  }
}
async function start() {
  const own = visit
  try {
    const since = Date.now()
    const data = await api("state")
    if (own !== visit) return
    proof = data.csrf
    lease(data, since)
    if (!proof) return
  } catch (e) {
    if (own !== visit) return
    return gate(e.status === 403 ? "first" : "far")
  }
  listenNews()
  await list()
  // A phone drops pages it does not show. The way back leads to the same chat.
  const wanted = linkedChat() || history.state?.chat
  const last = chats.find(({ id }) => id === wanted)
  if (last) enter(last)
}

/* The chats. */

/** Leaves the chat. What was written and not sent stays with it. */
function leave() {
  if (!$("sure").hidden) {
    $("error").after($("expiry"))
    $("sure").hidden = true
    $("disconnect").hidden = false
  }
  visit++
  drop()
  const { id, title, gone } = room ?? {}
  if (id && draft.value.trim()) drafts.set(id, { title, text: draft.value })
  attachments.show(null)
  room = null
  away = false
  unknown()
  $("lost").hidden = true
  // The list was read when the chat was closed. It may not come again soon.
  if (gone) strand()
}
function drop() {
  clearTimeout(retry)
  events?.close()
  events = early = null
}
async function list(words = "") {
  const from = room?.id
  leave()
  current()
  show("list")
  problem(words, "calm")
  const spot = rowOf(from) ?? $("shared")
  spot.focus()
  await rows()
}
/** Says that the list is an old one. Goes when it could be read after all. */
let stale
/** Reads the list anew. An old one stays when there is no connection. */
async function rows(quiet = false) {
  const own = ++listed
  let found
  try {
    found = (await api("projects")).sessions
  } catch (e) {
    if (own !== listed || !proof) return
    if (e.status) return gate("ended")
    // An order on its way does not wait for somebody to press a button.
    if (owed.size && (!room || room.gone)) later()
    if (!chats.length) $("items").replaceChildren(make("li", "", empty("warn", GATES.far.lead, FAR, again())))
    else if (!quiet) stale = problem("Liste yenilenemedi. Bağlantına ve bilgisayarındaki paylaşıma bak, sonra yeniden dene.")
    return
  }
  if (own !== listed || !proof) return
  if (stale?.isConnected) problem()
  chats = found
  attachments.retain(new Set(chats.map(chat => chat.id)))
  strand()
  resume()
  refill($("items"), chats.map(row), $("shared"))
  $("none").hidden = !chats.length
  if (chats.length) return
  const more = "Paylaştığın sekmeler kapanmış. Bilgisayarında Uzak erişim sayfasını açıp sohbetleri yeniden seç."
  $("items").append(make("li", "", empty("chat", "Paylaşılan sohbet yok", more)))
}
function again() {
  const button = make("button", "press", "Yeniden dene")
  button.type = "button"
  button.onclick = () => list()
  return button
}
const row = (chat) =>
  chatRow({ ...chat, connection: chat.provider }, chat.id === room?.id, () => enter(chat))
/** The row of a chat in the list as it stands now. */
const rowOf = (id) => $("items").children[chats.findIndex((chat) => chat.id === id)]?.firstChild
/** Marks the row of the open chat. */
function current() {
  for (const { id } of chats) rowOf(id)?.setAttribute("aria-current", String(id === room?.id))
}

/* One chat. */

async function enter(chat) {
  if (chat.id === room?.id) return
  leave()
  room = { ...chat, before: Infinity }
  draft.value = drafts.get(chat.id)?.text ?? ""
  drafts.delete(chat.id)
  current()
  strip(make("p", "empty quiet", "Yükleniyor…"))
  // The way back on a phone closes the chat, not the page.
  history[history.state?.chat ? "replaceState" : "pushState"]({ chat: chat.id }, "")
  show("room")
  $("title").focus()
  const own = visit
  await refresh()
  if (own === visit && room.write && fine()) draft.focus()
}
/** Shows the name of the chat, and in place of all the rest why there is no more. */
function strip(why) {
  head()
  unknown()
  talk.open(room.provider)
  for (const id of ["older", "limit", "stage", "permit", "compose", "create", "cancel"]) $(id).hidden = true
  card.hide()
  $("note").replaceChildren()
  $("nothing").replaceChildren(why)
}
/** The chat as it stands, back to the oldest message that is shown. */
async function load({ id, before: shown }, current, tries = 3) {
  const snap = await api(`sessions/${id}`)
  const first = Math.min(shown, snap.before)
  let { messages, before } = snap
  while (before > first) {
    if (!current()) return
    const page = await api(`sessions/${id}/before/${before}`)
    if (!current()) return
    // Two states of one chat do not fit together.
    if (page.rev !== snap.rev) return tries ? load({ id, before: shown }, current, tries - 1) : snap
    messages = [...page.messages, ...messages]
    before = page.before
  }
  return { ...snap, messages: messages.slice(first - before), before: first }
}
/** Reads the chat anew. The stream stays open meanwhile and its news wait. */
async function refresh() {
  const [own, ask] = [visit, ++asked]
  const current = () => own === visit && ask === asked
  clearTimeout(retry)
  early ??= []
  loadingOlder(true)
  let snap
  try {
    snap = await load(room, current)
  } catch (e) {
    if (current()) await unread(e, own, ask)
    return
  } finally {
    if (current()) loadingOlder(false)
  }
  if (!current()) return
  draw(snap)
  if (!events || events.readyState === EventSource.CLOSED) listen()
  // Nothing waits when the line was given up meanwhile.
  const frames = early ?? []
  early = null
  for (const frame of frames) take(frame)
}
// A new snapshot supersedes any pending page, including its loading indicator.
function loadingOlder(yes) {
  allow($("older"), "Önceki mesajları yükle", yes ? "Yükleniyor" : "")
}
/** A no may only mean that this one chat is not shared any more. */
async function unread(e, own, ask) {
  const status = e.status ? await standing() : 0
  if (own !== visit || ask !== asked) return
  if (status === 200) return closed()
  if (status) return gate("ended")
  offline(true)
  later()
}
/**
 * The chat is not shared any more. Of all of it only a text in the box stays, to
 * be copied. Whether a message has arrived can be asked without the chat: `rows`.
 */
function closed(sent = "") {
  const { id, title, project, provider } = room
  attachments.clear(id)
  attachments.show(null)
  $("attach").hidden = true
  const [gone, more] = ["artık paylaşılmıyor", "Görmek istersen bilgisayarında yeniden paylaş."]
  if (!draft.value.trim()) return list(`${sent} “${title || "Yeni sohbet"}” ${gone}. ${more}`.trim())
  drop()
  offline(false)
  room = { id, title, project, provider, gone: true }
  strip(empty("chat", `Sohbet ${gone}`, more))
  $("compose").hidden = $("send").hidden = false
  allow($("send"), "Gönder", `Sohbet ${gone}`)
  const rest = `${sent} Kutudaki metin gönderilemez. Gerekiyorsa şimdi ya da çıkınca kopyala.`.trim()
  $("note").textContent = owing()?.words === MESSAGE ? "Mesajının ulaşıp ulaşmadığına bakılıyor." : rest
  tell(`Sohbet ${gone}`)
  rows(true)
}
/** Tries again by itself, less often each time. */
function later() {
  clearTimeout(retry)
  pause = Math.min(30000, Math.max(2000, pause * 2))
  retry = setTimeout(() => (room ? refresh() : rows(true)), pause)
}
function head() {
  const { name, tone } = assistant(room.provider)
  $("title").textContent = room.title || "Yeni sohbet"
  $("info").textContent = [room.project, name, room.model].filter(Boolean).join(", ")
  $("room").style.setProperty("--who", `var(--${tone})`)
}
function draw({ messages, ...snap }) {
  const old = room
  room = snap
  pause = 0
  head()
  talk.keep(() => {
    $("older").hidden = !room.before
    $("limit").hidden = !!room.before || !room.limited
    $("nothing").replaceChildren(...(messages.length ? [] : [bare()]))
    talk.set(messages, room.busy && !!room.stage)
  })
  offline(false)
  controls()
  stands()
  report(old, messages.at(-1))
  if (old.title !== room.title) rows(true)
  resume()
}
function bare() {
  const words = room.write
    ? "İlk mesajını aşağıya yaz, yanıt burada çıkar."
    : "Bilgisayarında ilk mesajı yazınca burada görünür."
  return empty("chat", "Sohbet henüz boş", words)
}
/** Says that something changed, not what was written. */
function report(old, last) {
  const { name } = assistant(room.provider)
  if (room.waiting && !old.waiting) tell(waits(name))
  else if (room.busy && !old.busy) tell(`${name} çalışıyor`)
  else if (!room.busy && old.busy) tell(last?.error || "Yanıt hazır")
}
/** Follows the chat from the state that is shown. */
function listen() {
  const source = new EventSource(`/api/v1/sessions/${room.id}/events/${room.event}`)
  events = source
  heard = Date.now()
  source.onopen = () => source === events && offline(false)
  source.onerror = () => source === events && broken(source)
  source.onmessage = (e) => {
    if (source !== events) return
    heard = Date.now()
    take({ ...JSON.parse(e.data), number: Number(e.lastEventId) })
  }
}
/** When the computer was heard last. */
let heard = 0
const SILENCE = 12000
/**
 * A computer that falls asleep hangs nothing up, and a line may die without a
 * word. After a silence the page asks where the chat stands. That says no
 * more than the stream does and does not count as somebody being here.
 */
async function pulse() {
  if (document.hidden || early || !events || Date.now() - heard < SILENCE) return
  heard = Date.now()
  const [own, ask, source] = [visit, asked, events]
  const current = () => own === visit && ask === asked && source === events
  try {
    const { event } = await api(`sessions/${room.id}/before/0`, undefined, proof, SHORT)
    await sleep(1500)
    // By now the stream itself should have told.
    if (current() && room.event < event) wake()
  } catch (e) {
    if (!current()) return
    drop()
    return unread(e, own, ask)
  }
}
function take(frame) {
  if (early) return early.push(frame)
  const { number, kind, data } = frame
  if (number <= room.event) return
  if (kind === "reset" || number !== room.event + 1) return refresh()
  room = { ...room, event: number }
  if (kind === "append") return talk.stream({ text: (talk.list().at(-1)?.text ?? "") + data })
  if (kind === "facts") {
    room = { ...room, facts: data }
    return stands()
  }
  room = { ...room, stage: data.stage }
  talk.stream({ summary: data.summary })
  stage()
}
/** The browser asks for the stream again by itself, unless it was told no. */
let checkingStream = 0
async function broken(source) {
  const attempt = ++checkingStream
  const status = await standing()
  if (source !== events || attempt !== checkingStream) return
  if (status === 403) return gate("ended")
  // EventSource can recover on the very same object during the check.
  if (source.readyState === EventSource.OPEN) return
  if (status === 0) offline(true)
  if (source.readyState !== EventSource.CLOSED) return
  if (status) refresh()
  else later()
}
/** What is shown stays. Only the line below says that it may be old. */
function offline(yes) {
  const task = owing()
  const more = task && ((!task.wanted() && task.words.late) || task.words.lost)
  const words = [lostWords(), more].filter(Boolean).join(" ")
  // It is read out again whenever it is written.
  if (yes && $("lostwords").textContent !== say(words)) $("lostwords").textContent = words
  if (away === yes) return
  away = yes
  $("lost").hidden = !yes
  if (!yes) tell("Bağlantı geri geldi")
  controls()
}
/** A line that was open while the page slept may be dead and not know it. */
function wake() {
  if (news?.readyState === EventSource.CLOSED) listenNews()
  if (room) {
    drop()
    refresh()
  } else if (document.body.dataset.view === "list") rows(true)
  else if (!$("again").hidden) start()
}
/** The computer has described the open chat at least once. */
const known = () => room?.rev !== undefined

/* What this device may do now. */

function permit() {
  const { mark, name } = assistant(room.provider)
  const { read, body } = room.permit ?? {}
  const wait = away ? "Bağlantı yok" : owing() ? "İşlem sürüyor" : ""
  if (body) card.show(room.permit, name, mark, wait)
  else card.hide()
  $("permit").hidden = !room.permit || !!body
  $("wish").replaceChildren(sign(mark, "who"), read ? `${name} bir dosya okumak istiyor` : `${name} izin istiyor`)
  $("file").textContent = read ?? ""
  $("file").hidden = $("allow").hidden = !read
  $("detail").hidden = !!read
}
/** Why nothing can be sent now, or "". */
function unable() {
  if (owing()) return away ? "Bağlantı bekleniyor" : "Gönderiliyor"
  if (away) return "Bağlantı gelince gönderebilirsin"
  if (room.busy) return "Yanıt bitince gönderebilirsin"
  return attachments.waiting(room.id) || (draft.value.trim() || attachments.has(room.id) ? "" : "Önce bir mesaj yaz")
}
function controls() {
  if (!known()) return
  const stops = !!(room.busy && room.cancel)
  const active = document.activeElement
  const opens = $("compose").hidden && room.write
  $("compose").hidden = $("create").hidden = !room.write
  $("attach").hidden = !room.write
  attachments.show(room.write ? room.id : null)
  // The box may still have the height of another text. One that is hidden has none at all.
  if (opens) fitDraft()
  // Without a box to write in, the way to stop stands beside what goes on.
  const home = room.write ? $("compose") : $("stage")
  if ($("cancel").parentElement !== home) home.append($("cancel"))
  stage()
  permit()
  $("send").hidden = stops
  $("cancel").hidden = !stops
  if (active === $("send") && stops) $("cancel").focus()
  if (active === $("cancel") && !stops) (room.write ? draft : $("feed")).focus({ preventScroll: true })
  const wait = away ? "Bağlantı yok" : owing() ? "İşlem sürüyor" : ""
  allow($("send"), "Gönder", unable())
  allow($("cancel"), "Durdur", room.stage === "Durduruluyor" ? "Durduruluyor" : wait)
  allow($("create"), "Yeni sohbet", wait)
  allow($("allow"), "Bir kez izin ver", wait)
  allow($("deny"), "Reddet", wait)
  note()
}
function note() {
  $("room").classList.toggle("watches", !room.write)
  if (room.write) {
    const cost = "Doğrudan API, kullanım ücretlendirilebilir."
    $("note").textContent = room.busy ? "Yanıt bitince gönderebilirsin." : cost
    return
  }
  const how = room.provider.endsWith("API")
    ? "Bu cihaz mesaj gönderemez. İstersen bilgisayarında ona Mesaj göndersin hakkını ver."
    : "Bu sohbete buradan yazılamaz. Yazmak için bilgisayarını kullan."
  $("note").replaceChildren(sign("eye"), make("span", "", how))
}

/* Orders to the computer. */

/**
 * Orders whose end is not known yet, by their chats. The computer knows each of
 * them by its number and never carries one out twice, however often it comes.
 */
const owed = new Map()
/** The open chat waits for the end of one. */
const owing = () => owed.get(room?.id)
/** The number of the newest order of each kind in each chat, by its path. */
const newest = new Map()
/** An order is taken at once. A long text takes its time, and so may a slow line. */
const patience = ({ size, tries }) => Math.min(20000, (5000 + size / 20) * 2 ** (tries - 1))

/** Sends an order and asks what became of it. After a break it is the same order again. */
async function carry(task) {
  const { op, path, body } = task
  const token = proof
  const current = () => token === proof && owed.get(task.id) === task
  const asked = `operations/${op}`
  const end = () => api(asked, {}, token, SHORT)
  const given = task.tries > 0 && !task.wanted()
  if (!given) task.tries++
  const sent = given ? end() : api(path, body, token, body.images ? 50000 : patience(task))
  let receipt = await sent.catch(async (e) => {
    if (!current()) throw e
    // An earlier try may have been carried out before the chat or a right was taken back.
    const known = [403, 413, 429].includes(e.status) && task.tries > 1 ? await end() : { state: "void" }
    if (known.state === "void") throw e
    return known
  })
  for (let i = 0; i < 25 && receipt.state === "queued"; i++) {
    await sleep(250)
    if (!current()) return receipt
    receipt = await api(asked, undefined, token, SHORT).catch(async (e) => {
      if (!current()) throw e
      const status = e.status && (await standing(token))
      if (status !== 200) throw new Refused(status)
      return { state: "unknown" }
    })
  }
  return receipt
}
const CHANGED = "Sohbet bu sırada değişti, istediğin yapılmadı. Son duruma bakıp yeniden dene."
const RIGHTS = "Bu cihazın hakları değişmiş ya da sohbet artık paylaşılmıyor, istediğin yapılmadı."
/** What is said about an order while the line is gone, when it was given up, and when nobody knows.
 * `late` is for a message that will not be sent again, `slow` for one that was tried often enough,
 * `gone` for what was not done in a chat that is closed, `done` for what was. */
const ACT = {
  lost: "Bağlantı gelince istediğinin yapılıp yapılmadığına bakılır.",
  void: "Bağlantı koptuğu için istediğin yapılmadı. Hâlâ istiyorsan yeniden dene.",
  gone: "Sohbet artık paylaşılmıyor, istediğin yapılmadı.",
  unsure: "Bunun yapılıp yapılmadığı belli değil. Yeniden denemeden önce sohbetin son durumuna bak.",
}
const MESSAGE = {
  upload_failed: "Görseller kaydedilemedi. Dosyaları ve bilgisayardaki boş alanı denetle.",
  lost: "Mesajın duruyor. Ulaşmadıysa ve bağlantı on dakika içinde gelirse bir kez gönderilir.",
  late: "Bağlantı gelince mesajının ulaşıp ulaşmadığına bakılır, kendiliğinden yeniden gönderilmez.",
  void: "Bağlantı koptuğu için mesajın gitmedi. Kutudaki metin hazırsa şimdi gönder.",
  slow: "Mesajın birkaç denemede ulaşmadı ve gönderilmedi. Bağlantın bu uzunluğa yetmiyor olabilir, metni kısaltıp yeniden dene.",
  gone: "Sohbet artık paylaşılmıyor, mesajın gitmedi.",
  done: "Mesajın ulaştı.",
  unsure: "Mesajının ulaşıp ulaşmadığı belli değil. Yeniden göndermeden önce son mesajlara bak.",
}
/** A press on a button is not carried out long after it, nor is a message sent. */
const FRESH = 60000
const WAITS = 600000
/** So often an order is sent. The computer waits ten seconds for one, so a long text may never get through. */
const TRIES = 3
/** Does one thing at a time in a chat. `done` gets the receipt when it was done. */
async function act(path, more, done = () => {}, words = ACT, kept = null) {
  if (owing() || away || !known()) return
  const { id, rev, title } = room
  const op = crypto.randomUUID()
  const body = { op, rev, ...more }
  const until = Date.now() + (kept ? WAITS : FRESH)
  const wanted = () => task.tries < TRIES && Date.now() < until && (!kept || kept())
  const task = { id, title, op, path, body, size: bytes(JSON.stringify(body)), tries: 0, done, words, wanted }
  owed.set(id, task)
  newest.set(path, op)
  await settle(task)
}
/** The computer answers again. What was on its way is taken up, in whatever chat. */
function resume() {
  for (const task of owed.values()) if (!task.going) settle(task)
}
async function settle(task) {
  const here = () => room?.id === task.id
  task.going = true
  if (here()) {
    problem()
    controls()
  }
  let words = ""
  let receipt = null
  let lost = false
  try {
    receipt = await carry(task)
    const state = receipt.state === "void" && task.tries >= TRIES && task.words.slow ? "slow" : receipt.state
    if (state === "conflict") words = CHANGED
    else if (state !== "accepted") words = task.words[state] ?? task.words.unsure
  } catch (e) {
    // The device may be out. Then nobody can say what became of the order.
    if (owed.get(task.id) !== task) return
    const status = e.status === 403 ? await standing() : e.status
    if (status === 403 && owed.get(task.id) === task) return gate("ended")
    lost = !status
    words = status === 409 ? CHANGED : RIGHTS
    if (status === 413) words = "Görseller çok büyük. Daha az görsel ekle."
    if (status === 429) words = "Başka görseller yükleniyor. Birazdan yeniden dene."
  }
  task.going = false
  // The device may be out by now, and its orders with it.
  if (owed.get(task.id) !== task) return
  // What becomes of it is asked as soon as the computer answers again.
  if (lost) return here() ? severed() : later()
  owed.delete(task.id)
  if (here()) controls()
  if (!words) {
    task.done(receipt)
    return here() && room.gone && closed(task.words.done)
  }
  await explain(task, words)
}
/** Says why an order was not carried out, with the name of its chat when that is not open. */
async function explain(task, words) {
  const here = () => room?.id === task.id
  // The chat may be closed or the device out by now, and its user elsewhere before that is known.
  if (here()) await (room.gone ? closed() : refresh())
  // The list may be older than the news.
  if (!here() && proof) await rows(true)
  // Who has asked for the same again meanwhile hears what becomes of that.
  if (!proof || newest.get(task.path) !== task.op) return
  const gone = here() ? room.gone : !chats.some(({ id }) => id === task.id)
  if (gone && words !== task.words.unsure) words = task.words.gone
  problem(here() ? words : `“${task.title || "Yeni sohbet"}” sohbeti: ${words}`)
}
/** Nothing came back in time. The stream may be dead as well and not know it. */
function severed() {
  events?.close()
  offline(true)
  later()
}
const MOST = 96 * 1024
const bytes = (text) => new TextEncoder().encode(text).length
/** Why this text cannot be sent at all, or "". */
function refused(text) {
  if (text.trimStart().startsWith("/"))
    return "Komutlar yalnızca bilgisayarında çalışır. Baştaki / işaretini silip yeniden gönder."
  // Signs that are written as two in an order count twice there.
  if (bytes(text) > MOST || bytes(JSON.stringify(text)) > MOST + 7000)
    return "Mesaj çok uzun, en çok 96 KiB gönderilebilir. Kısaltıp yeniden dene."
  return ""
}
async function send() {
  if (!known() || !room.write || !allowed($("send")) || unable()) return
  const original = draft.value
  const { id, model } = room
  const upload = attachments.pack(id, original)
  const { text } = upload
  const words = refused(text)
  if (words) return problem(words)
  // A phone shows more of the answer without its keyboard.
  if (!fine()) draft.blur()
  talk.toEnd()
  const kept = () => upload.unchanged() && (room?.id === id ? draft.value : drafts.get(id)?.text ?? "") === original
  const done = () => {
    upload.sent()
    if (drafts.get(id)?.text === original) drafts.delete(id)
    if (room?.id !== id || draft.value !== original) return
    draft.value = ""
    fitDraft()
    controls()
  }
  // Whoever changes the text meanwhile does not want the old one sent.
  await act(`sessions/${id}/messages`, { text, model, ...upload.extra }, done, MESSAGE, kept)
}
async function create() {
  if (!allowed($("create"))) return
  const own = visit
  const { id, project, provider } = room
  await act(`projects/${id}/sessions`, {}, async ({ created }) => {
    if (own !== visit) return
    await enter({ id: created, title: "", project, provider })
    rows(true)
  })
}
const decide = (button, yes) =>
  allowed(button) &&
  room.permit &&
  act(`sessions/${room.id}/approvals/${room.permit.id}`, { turn: room.turn, allow: yes })
async function older() {
  if (!allowed($("older"))) return
  const [own, ask] = [visit, asked]
  const current = () => own === visit && ask === asked
  const { id, before } = room
  loadingOlder(true)
  try {
    const page = await api(`sessions/${id}/before/${before}`)
    if (!current()) return
    if (page.rev !== room.rev) return await refresh()
    talk.keep(() => {
      talk.before(page.messages)
      room = { ...room, before: page.before }
      $("older").hidden = !room.before
      $("limit").hidden = !!room.before || !room.limited
    })
    if (!room.before) $("feed").focus({ preventScroll: true })
  } catch (e) {
    if (current()) await unread(e, own, ask)
  } finally {
    if (current()) loadingOlder(false)
  }
}
/** The news of all shared chats, while the user wants them. */
let news = null
function hush() {
  news?.close()
  news = null
}
function listenNews() {
  hush()
  if (!proof || !herald.on) return
  const source = new EventSource("/api/v1/news/now")
  news = source
  source.onmessage = (e) => source === news && herald.tell(JSON.parse(e.data))
}
/** Shows what the switch for the notes can do on this device. */
function notes(words = herald.lacks()) {
  $("notes").checked = herald.on
  if (words) $("noteswords").textContent = words
}
async function toggleNotes() {
  const yes = $("notes").checked
  if (yes) await herald.start()
  else herald.stop()
  memory.set(herald.on ? "on" : "off", "notes")
  notes(yes && !herald.on ? herald.lacks() || "Bildirimlere izin verilmedi." : "")
  listenNews()
  if (!herald.on && proof) api("news/off", {}).catch(() => {})
}
async function disconnect() {
  const token = proof
  try {
    await api("disconnect", {})
  } catch (e) {
    if (proof !== token) return
    if (e.status) return gate("ended")
    return problem("Bilgisayarına ulaşılamadı, erişim sürüyor. Bağlantı gelince yeniden dene ya da erişimi bilgisayarından kes.")
  }
  if (proof === token) gate("left")
}

/** The two switches are all that this device remembers. A browser may forbid even that. */
const memory = {
  get(name = "summary") {
    try {
      return localStorage.getItem(name)
    } catch {
      return null
    }
  },
  set(value, name = "summary") {
    try {
      localStorage.setItem(name, value)
    } catch {
      problem("Tarayıcın bu seçimi saklamıyor. Sayfa yenilenince eski haline döner.", "calm")
    }
  },
}
function summaries() {
  $("messages").classList.toggle("unthinking", !$("summaries").checked)
}
/** Tells the computer once a minute that somebody is here. */
let nextActivity = 0
async function here(event) {
  if ($("expiry").contains(event?.target)) return
  if (!proof || Date.now() < nextActivity) return
  nextActivity = Date.now() + 60000
  const token = proof
  try {
    const since = Date.now()
    const result = await api("activity", {})
    if (proof === token) lease(result, since)
  } catch (e) {
    if (e.status && proof === token) gate("ended")
  }
}
/** Asks once more before the device lets go, where the thumb already is. */
function sure(yes) {
  if (yes) $("sure").prepend($("expiry"))
  else $("error").after($("expiry"))
  $("sure").hidden = !yes
  $("disconnect").hidden = yes
  expiry()
  $(yes ? "stay" : "disconnect").focus({ preventScroll: true })
  $(yes ? "sure" : "disconnect").scrollIntoView({ block: "nearest" })
}

const attachments = attachmentTray($("compose"), () => room?.write ? room.id : null, () => {
  if (known()) allow($("send"), "Gönder", unable())
})
drawSigns()
fitsKeyboard()
$("none").append(empty("chat", "Bir sohbet seç", "Soldaki listeden seçtiğin sohbet burada açılır."))
$("begin").onclick = () => allowed($("begin")) && pair()
$("again").onclick = start
$("reload").onclick = () => rows()
$("back").onclick = () => (history.state?.chat ? history.back() : list())
$("create").onclick = create
$("older").onclick = older
$("now").onclick = wake
$("allow").onclick = () => decide($("allow"), true)
$("deny").onclick = () => decide($("deny"), false)
$("details").onclick = $("numbers").onclick = details
$("cancel").onclick = () => allowed($("cancel")) && act(`sessions/${room.id}/turns/${room.turn}/cancel`)
$("compose").onsubmit = (e) => {
  e.preventDefault()
  send()
}
sendsOnEnter(draft, send)
draft.addEventListener("input", () => known() && allow($("send"), "Gönder", unable()))
$("disconnect").onclick = () => sure(true)
$("stay").onclick = () => sure(false)
$("leave").onclick = disconnect
$("summaries").checked = memory.get() !== "off"
$("summaries").onchange = () => {
  summaries()
  memory.set($("summaries").checked ? "on" : "off")
}
summaries()
$("notes").onchange = toggleNotes
onNote((id) => {
  const chat = proof && chats.find((chat) => chat.id === id)
  if (chat) enter(chat)
})
if (memory.get("notes") === "on") herald.wake().then(() => (notes(), listenNews()))
else notes()
for (const kind of ["pointerdown", "keydown", "wheel"]) document.addEventListener(kind, here, { passive: true })
addEventListener("online", wake)
$("copyDrafts").onclick = async () => {
  if (!proof) return
  const token = proof
  try {
    await navigator.clipboard.writeText(unsentText())
    if (proof === token) problem("Kopyalandı", "calm")
  } catch {
    if (proof === token) problem("Kopyalanamadı. Taslakları bu cihaza indirebilirsin.")
  }
}
$("saveDrafts").onclick = () => {
  if (!proof || !unsentText()) return
  const link = document.createElement("a")
  const url = URL.createObjectURL(new Blob([unsentText()], { type: "text/plain;charset=utf-8" }))
  link.setAttribute("href", url)
  link.download = "huddlemux-drafts.txt"
  link.click()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}
setInterval(checkExpiry, 1000)
setInterval(pulse, 4000)
setInterval(beats, 1000)
let slept = 0
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    slept = Date.now()
  } else {
    checkExpiry(true).then(() => {
      if (proof && Date.now() - slept > 15000) wake()
    })
  }
})
addEventListener("popstate", () => {
  if (!proof) return
  const next = chats.find(({ id }) => id === history.state?.chat)
  if (next) enter(next)
  else if (room) list()
})
speak(speaksEnglish())
start()
