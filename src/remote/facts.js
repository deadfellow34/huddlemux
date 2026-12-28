"use strict"
// How a chat stands, the same on both pages: how full it is, what is left of the
// quota, what it has used and with what it works. The words are those of the app.

/** "245K", as the app writes a count. */
function many(n) {
  const short = (tenths, unit) => `${String(tenths / 10).replace(".", ",")}${unit}`
  if (n < 1000) return String(n)
  const thousands = Math.round(n / 100)
  if (thousands < 10000) return short(thousands, "K")
  const millions = Math.round(n / 100000)
  return millions < 10000 ? short(millions, "M") : short(Math.round(n / 100000000), " Mr")
}
const dotted = (n) => String(n).replace(/\B(?=(\d{3})+$)/g, ".")
/** What was used, from the row that the computer sends. */
function tally([input, output, read, write, total, sub, , usd, unpriced]) {
  return { input, output, cache: read + write, total, sub, usd, unpriced }
}
/** "0,42 $", or nothing when no model has a known price. */
function price({ usd, unpriced }) {
  if (!(usd > 0)) return ""
  const [whole, cents] = Math.max(usd, 0.01).toFixed(2).split(".")
  return `${unpriced ? "en az " : ""}${dotted(whole)},${cents} $`
}
const NEWEST = ["opus", "sonnet", "haiku", "fable"]
const capital = (word) => word.charAt(0).toUpperCase() + word.slice(1)
/** Models by the name people use for them, as in desktop/src/titles.rs. */
function modelName(id) {
  if (!id || id === "auto" || id === "otomatik") return "Otomatik"
  if (NEWEST.includes(id)) return capital(id)
  const claude = id.match(/^claude-([a-z]+)-(\d{1,2})(?:-(\d{1,2}))?(?:-\d{8})?$/)
  if (claude) return `${capital(claude[1])} ${claude.slice(2).filter(Boolean).join(".")}`
  const gpt = id.match(/^gpt-(\d[^-]*)((?:-[a-z]+)*)$/)
  return gpt ? [`GPT-${gpt[1]}`, ...gpt[2].split("-").filter(Boolean).map(capital)].join(" ") : id
}
const LEVELS = {
  auto: "Otomatik",
  none: "Kapalı",
  minimal: "En düşük",
  low: "Düşük",
  medium: "Orta",
  high: "Yüksek",
  xhigh: "Çok yüksek",
  max: "En yüksek",
}
const ULTRA = "ultracode"
/** Ultracode is no level. It comes on top of one, as "high+ultracode". */
function effortParts(effort = "") {
  const words = effort.split("+")
  return { level: words.find((word) => word && word !== ULTRA) ?? "", ultra: words.includes(ULTRA) }
}
function effortName(effort) {
  const { level, ultra } = effortParts(effort)
  const name = Object.hasOwn(LEVELS, level) ? LEVELS[level] : capital(level)
  return [name, ultra ? "Ultracode" : ""].filter(Boolean).join(" + ") || "Otomatik"
}

/** A panel over the page. It goes with its button, with a touch beside it and with the way back. */
function sheet(title, ...inside) {
  const close = tool("close", "Kapat", () => box.close())
  const box = make("dialog", "sheet", make("header", "", make("h2", "", title), close), make("div", "scroll", ...inside))
  box.setAttribute("aria-label", title)
  box.onclick = (e) => e.target === box && box.close()
  box.onclose = () => box.remove()
  document.body.append(box)
  box.showModal()
  return box
}
const putAway = () => document.querySelectorAll("dialog").forEach((box) => box.close())

/** Quiet as long as nothing runs out. */
const tone = (used) => (used >= 90 ? "bad" : used >= 75 ? "wait" : "")
function bar(share, kind) {
  const inside = make("i")
  inside.style.setProperty("width", `${Math.min(100, Math.max(share > 0 ? 2 : 0, share))}%`)
  return make("span", `meter ${kind}`.trim(), inside)
}
/** How full the context is, in percent. Nothing before the assistant has said how much fits. */
function full({ used, size } = {}) {
  return used > 0 && size > 0 && used <= size ? (used * 100) / size : null
}
const percent = (n) => `%${Math.round(n)}`
/** Some assistants name a group of models in front of the time. */
const quotaName = ({ name }) => name.replaceAll(" · ", ", ")

/** What stands below the box to write in: the few numbers that change while one works. */
function glance({ context, quota = [], book }) {
  const cell = (name, value, meter) => make("span", "cell", make("small", "", name), make("b", "", value), meter ?? "")
  const all = []
  const share = full(context ?? {})
  if (share !== null) all.push(cell("Bağlam", `${percent(share)} dolu`, bar(share, tone(share))))
  else if (context?.used) all.push(cell("Bağlam", many(context.used)))
  for (const row of quota.slice(0, 2)) {
    const left = 100 - row.used
    all.push(cell(quotaName(row).split(", ").at(-1), `${percent(left)} kaldı`, bar(left, tone(row.used))))
  }
  const used = book?.stats && tally(book.stats)
  if (used?.total) all.push(cell("Harcanan", price(used) || many(used.total)))
  return all
}

function part(title, beside, ...inside) {
  return make("section", "part", make("header", "", make("h3", "", title), beside ?? ""), ...inside)
}
const fact = (name, value) => make("p", "fact", make("span", "", name), make("b", "", value))
const line = (left, right, kind = "") => make("p", "pair", make("b", kind, left), make("span", kind, right))
const small = (words) => make("p", "quiet", words)

function contextPart({ context }) {
  const share = full(context ?? {})
  if (share === null) {
    const words = "Ne kadarının dolduğu ilk yanıttan sonra görünür."
    return part("Bağlam", null, ...(context?.used ? [line(`${many(context.used)} token`, "")] : []), small(words))
  }
  const about = context.estimated ? "yaklaşık " : ""
  const numbers = `${about}${many(context.used)} / ${many(context.size)} token`
  return part("Bağlam", null, line(`${percent(share)} dolu`, numbers, tone(share)), bar(share, tone(share)))
}
function quotaPart({ quota = [], now }, again) {
  const rows = quota.map((row) => {
    const left = 100 - row.used
    const reset = row.reset > now ? `${elapsed(Math.max(60, Math.floor((row.reset - now) / 60) * 60))} sonra yenilenir` : ""
    const words = line(quotaName(row), `${percent(left)} kaldı`, "")
    words.lastChild.className = tone(row.used)
    return make("div", "row", words, bar(left, tone(row.used)), ...(reset ? [small(reset)] : []))
  })
  if (!rows.length && !again) return ""
  return part("Kota", again, ...(rows.length ? rows : [small("Henüz bilinmiyor.")]))
}
function spentPart({ book }) {
  if (!book?.stats) return ""
  const used = tally(book.stats)
  if (!used.total) return ""
  const split = `${many(Math.max(0, used.input - used.cache))} giren, ${many(used.cache)} önbellek, ${many(used.output)} çıkan`
  const known = !book.whole ? "Hesaplanıyor…" : book.partial_coverage ? "Kısmi" : ""
  const all = [line(`${many(used.total)} token`, known), small(split)]
  if (price(used)) all.push(fact("API fiyatı", price(used)))
  if (book.agents) all.push(fact("Alt ajanlar", `${dotted(book.agents)} ajan, ${many(used.sub)} token`))
  if (book.seconds) all.push(fact("Çalışma", elapsed(book.seconds)))
  if (price(used)) all.push(small("Tutar API fiyatıyla hesaplandı, aboneliğinden kesilmez."))
  return part("Bu sohbette harcanan", null, ...all)
}
/** Kinds of tools that are listed. The others are added up. */
const TOOLS = 24
function toolsPart({ book }) {
  if (!book?.tools?.length) return ""
  const chip = ([name, count]) => make("li", "", name, make("span", "", `×${dotted(count)}`))
  const sum = (rows) => rows.reduce((all, [, count]) => all + count, 0)
  const rest = sum(book.tools.slice(TOOLS))
  const shown = [...book.tools.slice(0, TOOLS), ...(rest ? [["Diğer", rest]] : [])]
  const count = make("span", "quiet", `${dotted(sum(book.tools))} kez`)
  return part("Araçlar", count, make("ul", "chips", ...shown.map(chip)))
}
function agentsPart({ agents = [] }) {
  if (!agents.length) return ""
  const row = ({ title, role, model, status, ms, tokens, tools }) => {
    const numbers = [status, ms >= 1000 ? elapsed(Math.floor(ms / 1000)) : "", tokens ? `${many(tokens)} token` : "", tools ? `${tools} araç` : ""]
    const who = [role, modelName(model)].filter((word) => word && word !== "Otomatik").join(", ")
    const about = [who, ...numbers].filter(Boolean).join(", ")
    return make("li", "", sign("chat", status === GOING ? "who" : "muted"), make("span", "", title || role || "Alt ajan", make("small", "", about)))
  }
  return part("Alt ajanlar", make("span", "quiet", String(agents.length)), make("ul", "crew", ...agents.map(row)))
}
function chatPart({ connection, model, effort, dir, project }) {
  const rows = [["Proje", project], ["Asistan", connection.replace(" · ", ", ")], ["Model", modelName(model)], ["Çaba", effort && effortName(effort)], ["Klasör", dir]]
  return part("Sohbet", null, ...rows.filter(([, value]) => value).map(([name, value]) => fact(name, value)))
}
/** All that is known of a chat. `again` is the button that asks for the quota anew. */
const factParts = (facts, again) =>
  [contextPart(facts), quotaPart(facts, again), spentPart(facts), toolsPart(facts), agentsPart(facts), chatPart(facts)].filter(Boolean)

/** So far apart the log and this page can tell the time of the same question. */
const CLOSE = 2
const SENT = 90
/** What each answer used, from its question to the next one, as in desktop/src/ledger.rs. */
function shares(questions, turns) {
  const place = ({ at, sent }) => {
    if (!at) return -1
    const away = turns.map((turn) => Math.abs(turn[0] - at))
    const near = away.indexOf(Math.min(...away))
    return away[near] <= (sent ? SENT : CLOSE) ? near : -1
  }
  const places = questions.map(place)
  return places.map((from, i) => {
    const next = i + 1 < places.length ? places[i + 1] : turns.length
    // Without a place for the next question this answer would take more than its own.
    if (from < 0 || next < 0) return null
    const used = { total: 0, usd: 0, unpriced: false, tools: 0 }
    for (const [, tools, stats] of turns.slice(from, next)) {
      const more = tally(stats)
      used.total += more.total
      used.usd += more.usd
      used.unpriced ||= more.unpriced
      used.tools += tools
    }
    return used.total ? used : null
  })
}
const spentWords = (used) =>
  [`${many(used.total)} token`, price(used), used.tools ? `${used.tools} araç` : ""].filter(Boolean).join(", ")
