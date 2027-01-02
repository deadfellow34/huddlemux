"use strict"
// Only on the page of `huddlemux remote serve`: how the open chat stands, and with
// which assistant, model and effort it goes on.

/** What the computer told of the open chat last, and what a running answer says of itself. */
let facts = null
let live = null
/** What was picked for the next message, by chat. It lives as long as the page. */
const picks = new Map()
/** The open details. */
let looking = null
let learnt = 0
let learns
/** The assistants whose quota was asked for since the page was opened. */
const asked = new Set()
let asks = false
/** A quota that was told longer ago is asked for anew, once. */
const OLD = 600
/** How often the numbers move while an answer is written. */
const MOVES = 6000
/** What goes on without an answer, as what a script has started, is asked for so often. */
const FOLLOWS = 12000
const goesOn = ({ status }) => status === GOING || status === "Bekliyor"

const standing = () => ({ ...facts, context: live?.context?.used ? live.context : facts.context, agents: live?.agents })
function forget() {
  clearTimeout(learns)
  facts = live = null
  learnt = 0
  asks = false
  putAway()
  $("numbers").replaceChildren()
  $("clock").textContent = ""
}
/** Asks how the chat stands. When it does not work the old numbers stay. */
async function learn(fresh = false) {
  clearTimeout(learns)
  if (!room || away) return
  const own = visit
  learnt = Date.now()
  if (fresh) asked.add(room.connection)
  asks ||= fresh
  if (fresh) redraw()
  const result = await rpc("facts", { key: room.key, fresh }).catch(() => null)
  if (own !== visit) return
  if (fresh) asks = false
  facts = result?.facts ?? facts
  if (result?.facts && !busy) rested(result.facts.agents)
  if (outlives()) learns = setTimeout(follow, FOLLOWS)
  if (!facts) return
  redraw()
  const { book, now, asks: may } = facts
  // A long log is read in parts.
  if (result && !book.whole) {
    clearTimeout(learns)
    learns = setTimeout(learn, 700)
  }
  if (may && !asked.has(room.connection) && now - facts.asked > OLD) learn(true)
}
/** After an answer the chat can go on elsewhere, so only the computer knows how full it is. It
 * tells how the sub-agents stand as well. When it does not, nobody follows them any more. */
function rested(rows) {
  const lost = (one) => (goesOn(one) ? { ...one, status: "Son durum bilinemiyor" } : one)
  const agents = rows ?? live?.agents?.map(lost)
  if (live || agents) live = { ...live, context: null, agents }
}
const outlives = () => !busy && !!live?.agents?.some(goesOn)
/** Goes on asking for them while somebody looks at the page. */
function follow() {
  if (outlives() && !document.hidden) learn()
}
/** The end of an answer reaches the log a moment later. */
function learnSoon() {
  clearTimeout(learns)
  learns = setTimeout(learn, 900)
}
function moves(now) {
  live = now ?? live
  $("clock").textContent = live?.seconds > 0 ? elapsed(live.seconds) : ""
  if (facts) $("numbers").replaceChildren(...glance(standing()))
  if (looking) looks()
  if (Date.now() - learnt > MOVES) learn()
}
function redraw() {
  if (!facts) return
  $("numbers").replaceChildren(...glance(standing()))
  talk.keep(() => talk.spend(facts.book.turns ?? []))
  named()
  if (looking) looks()
}

/* The details. */

function looks() {
  const again = tool("refresh", asks ? "Kota soruluyor" : "Kotayı yenile", () => asks || learn(true))
  again.setAttribute("aria-disabled", String(asks))
  const all = facts ? factParts(standing(), facts.asks ? again : null) : [make("p", "quiet", "Yükleniyor…")]
  const words = writable
    ? `Ücret doğabilir. Önceden izinli araçlar ve proje hook’ları çalışır. ${permissionNotice()}`
    : "Bu paylaşım yalnızca izlemek için."
  const place = [fact("Bilgisayar", location.hostname.split(".")[0]), make("p", "quiet", words)]
  const active = document.activeElement?.title
  looking.querySelector(".scroll").replaceChildren(...all, part("Paylaşım", null, ...place))
  if (active === say(again.title)) again.focus({ preventScroll: true })
}
function details() {
  if (looking) return
  looking = sheet("Ayrıntılar")
  looking.addEventListener("close", () => (looking = null))
  looks()
  if (facts) learn()
}

/* The model and the effort. */

/** What the next message goes with. */
const next = () => ({ model: facts.picked ? facts.model : "auto", effort: facts.effort, ...picks.get(room.key) })
/** What went along with a message is now how the chat goes on. */
function carried(key, along) {
  if (!along) return
  if (picks.get(key) === along) picks.delete(key)
  const { model, effort } = along
  if (facts) facts = { ...facts, effort, picked: model !== "auto", model: model === "auto" ? facts.model : model }
  named()
}
function named() {
  const button = $("choose")
  const words = () => {
    if (!facts) return "Model"
    if (facts.options) {
      const { now, all } = facts.options.model
      return all.find(([id]) => id === now)?.[1] || now || "Model seç"
    }
    const { model, effort } = next()
    const name = modelName(model === "auto" ? facts.model : model)
    return effort && effort !== "auto" ? `${name}, ${effortName(effort)}` : name
  }
  button.replaceChildren(make("span", "", words()), sign("down"))
  titled(button, `Model ve çaba: ${words()}`)
}
function choice(words, more, on, act) {
  const inside = make("span", "", words, more ? make("small", "", more) : "")
  const button = make("button", "", inside, on ? sign("check") : "")
  button.type = "button"
  button.setAttribute("aria-pressed", String(on))
  button.onclick = act
  return button
}
/** The levels of the model that is picked. Ultracode comes on top of one. */
const levels = (model) => (facts.models.find(([id]) => id === (model === "auto" ? facts.model : model)) ?? facts.models[0])?.[1].split(" ").filter(Boolean) ?? []
function pickModel(model) {
  const { level, ultra } = effortParts(next().effort)
  const able = levels(model)
  const kept = [able.includes(level) && level, ultra && able.includes(ULTRA) && ULTRA].filter(Boolean)
  picks.set(room.key, { model, effort: kept.join("+") || "auto" })
}
function pickEffort(level, ultra) {
  const both = [level === "auto" ? "" : level, ultra ? ULTRA : ""].filter(Boolean)
  picks.set(room.key, { model: next().model, effort: both.join("+") || "auto" })
}
function ownChoices(again) {
  const { model, effort } = next()
  const listed = facts.models.some(([id]) => id === model)
  const all = [["auto"], ...(listed || model === "auto" ? [] : [[model]]), ...facts.models]
  const row = ([id]) => {
    const more = id === "auto" ? "Asistanın kendi seçtiği model" : NEWEST.includes(id) ? "Her zaman en yenisi" : ""
    return choice(modelName(id), more, id === model, () => again(() => pickModel(id)))
  }
  const able = levels(model)
  const { level, ultra } = effortParts(effort)
  const now = level === "auto" ? "" : level
  const pickable = ["auto", ...able.filter((word) => word !== ULTRA)]
  const step = (word) =>
    choice(effortName(word), "", word === (now || "auto"), () => again(() => pickEffort(word, ultra)))
  const parts = [part("Model", null, make("div", "choices", ...all.map(row)))]
  if (pickable.length > 1) parts.push(part("Çaba", null, make("div", "choices side-by-side", ...pickable.map(step))))
  if (able.includes(ULTRA)) {
    const turn = () => again(() => pickEffort(now || "auto", !ultra))
    const about = "Büyük işlerde alt ajanlarla çalışır, çok daha fazla token harcar."
    parts.push(make("div", "choices", choice("Ultracode", about, ultra, turn)))
  }
  return [...parts, make("p", "quiet", "Sonraki mesajından itibaren geçerli olur.")]
}
/** An ACP assistant tells what it offers once it was started, and changes it itself. */
function offeredChoices() {
  const { model, effort } = facts.options
  const list = (title, kind, { now, all }) => {
    const act = (id) => () => {
      putAway()
      if (id !== now) begin("configure", { kind, value: id })
    }
    return part(title, null, make("div", "choices", ...all.map(([id, name]) => choice(name || id, "", id === now, act(id)))))
  }
  const parts = []
  if (model.all.length) parts.push(list("Model", "model", model))
  if (effort.all.length) parts.push(list("Çaba", "effort", effort))
  if (parts.length) return parts
  const button = make("button", "press", "Modelleri getir")
  button.type = "button"
  button.onclick = () => {
    putAway()
    begin("load")
  }
  return [make("p", "quiet", "Bu asistan modellerini başlatılınca bildirir."), button]
}
function choose() {
  if (!facts) return
  if (facts.options && busy) return problem("Bu asistanda model, yanıt bitince seçilir.", "calm")
  const box = sheet("Model ve çaba")
  const draw = () => {
    const place = [...box.querySelectorAll(".choices button")].indexOf(document.activeElement)
    box.querySelector(".scroll").replaceChildren(...(facts.options ? offeredChoices() : ownChoices(again)))
    if (place >= 0) box.querySelectorAll(".choices button")[place]?.focus({ preventScroll: true })
  }
  const again = (change) => {
    change()
    draw()
    named()
  }
  draw()
}

/* A new chat. */

/** The folders of the chats that are shared, each with a chat that stands for it. */
function folders() {
  const all = new Map()
  for (const { key, project } of chats) if (!all.has(project)) all.set(project, key)
  const names = [...all.keys()].map(folder)
  return [...all].map(([path, key], i) => ({ key, path, name: names.indexOf(names[i]) === names.lastIndexOf(names[i]) ? names[i] : path }))
}
async function create() {
  if (!allowed($("create"))) return
  const own = visit
  allow($("create"), "Yeni sohbet", "Açılıyor")
  const { assistants, why } = await rpc("assistants").catch((e) => ({ why: e }))
  allow($("create"), "Yeni sohbet")
  if (own !== visit) return
  if (why) return why.why === "ended" ? logout(why.message) : problem(why.message)
  const able = assistants.filter((one) => one.installed)
  const last = chats[0]?.connection
  let who = (able.find((one) => one.connection === last) ?? able[0])?.connection
  const place = make("select", "field")
  place.setAttribute("aria-label", "Klasör")
  for (const { key, name } of folders()) place.append(new Option(name, key))
  if (!place.options.length) place.append(new Option("Paylaşılan klasör", ""))
  const go = make("button", "press first", "Sohbeti aç")
  go.type = "button"
  const box = sheet("Yeni sohbet")
  const draw = () => {
    const row = ({ connection, installed }) => {
      const { name, tone: colour, mark } = assistant(connection)
      const act = () => {
        if (!installed) return
        who = connection
        draw()
      }
      const button = choice(name, installed ? "" : "Bilgisayarında kurulu değil", connection === who, act)
      button.prepend(sign(mark, installed ? colour : "muted"))
      button.setAttribute("aria-disabled", String(!installed))
      return button
    }
    const rows = make("div", "choices", ...assistants.map(row))
    box.querySelector(".scroll").replaceChildren(part("Asistan", null, rows), part("Klasör", null, place), go)
  }
  go.onclick = async () => {
    if (!allowed(go) || !who) return
    allow(go, "Sohbeti aç", "Açılıyor")
    try {
      const { sessions } = await rpc("new", { connection: who, ...(place.value && { key: Number(place.value) }) })
      if (own !== visit) return
      box.close()
      const chat = { ...sessions[0], local: true }
      localChats.set(chat.key, chat)
      chats = [chat, ...chats.filter(row => row.key !== chat.key)]
      drawChats()
      $("none").hidden = false
      enter(chat)
    } catch (e) {
      if (own !== visit) return
      box.close()
      if (e.why === "ended") logout(e.message)
      else problem(e.message)
    }
  }
  draw()
}
