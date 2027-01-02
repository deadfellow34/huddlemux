"use strict"
// The page in English. All texts are written in Turkish, as in the app, and are translated at
// the one place where every one of them arrives: in the document. Whoever writes a text does
// not have to think of it. A text that the table does not have is shown as it came.

/** What somebody else has said: messages, requests, code. It stays as it is. */
const THEIRS =
  "pre, code, .body, .bubble, .aside, .plan, .change, .picks, .kept, .file, .asked > h3, .asked > p:not(.quiet), .where > span"
/** Words of ours in the middle of that. */
const OURS = ".more, .sr, .said, figcaption"
/** What has the name that somebody gave to it. Without one it says what it is. */
const NAMED = "#title, .rows b, .crew li > span, .chip > b, .bubble, option"
const NAMELESS = [
  "Yeni sohbet", "Alt ajan", "Dosya", "Fotoğraf", "Paylaşılan klasör", "Ekteki görsele bak.", "Ekteki görsellere bak.",
]
/** Attributes that are read to somebody. */
const SPOKEN = ["title", "aria-label", "placeholder", "alt"]
/** A text of ours is never longer. */
const LONGEST_TEXT = 1000

let english = false

/** "1.234,56 $", "12,3K", "1,2 MB", "%40" or "1dk 12sn" in English. Null for anything else. */
function figure(text) {
  const swapped = (number) => number.replace(/[.,]/g, (mark) => (mark === "." ? "," : "."))
  const [, whole, unit = ""] = text.match(/^(\d{1,3}(?:\.\d{3})*(?:,\d+)?|\d+)( ?(?:K|M|Mr|B|KB|MB|\$))?$/) ?? []
  if (whole) return unit === " $" ? `$${swapped(whole)}` : swapped(whole) + (unit === " Mr" ? "B" : unit)
  if (/^%\d+$/.test(text)) return `${text.slice(1)}%`
  const units = { g: "d", sa: "h", dk: "m", sn: "s" }
  if (/^\d+(g|sa|dk|sn)( \d+(sa|dk|sn))?$/.test(text)) return text.replace(/[a-z]+/g, (unit) => units[unit])
  const [, day, month, rest = ""] = text.match(/^(\d{1,2}) (\p{L}+)((?: \d{4})?(?: \d\d:\d\d)?)$/u) ?? []
  return Object.hasOwn(ENGLISH, month ?? "") ? `${day} ${ENGLISH[month]}${rest}` : null
}

const HOLES = { "{}": "(.+)", "{w}": "(.+)", "{n}": "(\\d[\\d.,]*(?:K|M| Mr)?)" }
/** The rows of the table that have holes. Those that say more come first. */
const FORMS = Object.entries(ENGLISH)
  .filter(([own]) => /\{[nw]?\}/.test(own))
  .map(([own, words]) => {
    const holes = own.match(/\{[nw]?\}/g)
    const fixed = own.split(/\{[nw]?\}/)
    const source = fixed.map((part, i) => part.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&") + (HOLES[holes[i]] ?? ""))
    return { words, holes, length: fixed.join("").length, fits: new RegExp(`^${source.join("")}$`, "s") }
  })
  .sort((a, b) => b.length - a.length)
function filled(text, { words, holes, fits }) {
  const found = text.match(fits)
  if (!found) return null
  return words.replace(/\$(\d)/g, (_, n) => {
    const [hole, part] = [holes[n - 1], found[n]]
    if (hole === "{n}") return figure(part) ?? part
    return hole === "{w}" || NAMELESS.includes(part) ? translated(part) : part
  })
}
function shaped(text, forms = FORMS) {
  for (const form of forms) {
    const words = filled(text, form)
    if (words !== null) return words
  }
  return null
}
const COUNTS = FORMS.filter(({ holes }) => holes.every((hole) => hole === "{n}"))

/** The same words stand alone and in front of others, without a full stop and with one. */
function stopped(text, found) {
  const same = found(text)
  if (same !== null) return same
  if (!text.endsWith(".")) return found(`${text}.`)?.replace(/\.$/, "") ?? null
  const bare = found(text.slice(0, -1))
  return bare === null ? null : `${bare}.`
}
/** A text that holds nothing but words and numbers of ours, or null. */
function certain(text) {
  const row = (own) => (Object.hasOwn(ENGLISH, own) ? ENGLISH[own] : shaped(own, COUNTS))
  return stopped(text, row) ?? figure(text)
}
/** A text of ours with a name in it, or null. */
const naming = (text) => stopped(text, (own) => shaped(own))
/** The sentences of a text. Those that the table has together stay together. */
function sentences(text) {
  const ends = [...[...text.matchAll(/[.?!…] /g)].map(({ index }) => index + 1), text.length]
  const all = []
  for (let from = 0; from < text.length; ) {
    const later = ends.filter((end) => end > from)
    const end = later.findLast((one) => certain(text.slice(from, one)) !== null) ?? later[0]
    all.push(text.slice(from, end))
    from = end + 1
  }
  return all
}
/** Names and words of ours in one line. Only the words are translated. */
function pieces(text, [mark, ...more] = [", ", " + ", " · ", ": "]) {
  const words = certain(text) ?? naming(text)
  if (words !== null || !mark) return words ?? text
  return text.split(mark).map((piece) => pieces(piece, more)).join(mark)
}
function translated(text) {
  const words = certain(text)
  if (words !== null) return words
  for (const [parts, mark] of [[text.split(", "), ", "], [sentences(text), " "]]) {
    const all = parts.map(certain)
    if (!all.includes(null)) return all.join(mark)
  }
  return naming(text) ?? sentences(text).map((one) => pieces(one)).join(" ")
}
/** A text of ours in the language of the page. */
function say(words) {
  const own = english && words.length <= LONGEST_TEXT ? words.trim().replace(/\s+/g, " ") : ""
  const next = own && translated(own)
  if (next === own) return words
  // A line that begins with a number begins with a word in English.
  const line = /^\d/.test(own) ? capital(next) : next
  return words.match(/^\s*/)[0] + line + words.match(/\s*$/)[0]
}

/** What the page has written, by the node, and what was put in its place. */
const written = new WeakMap()
/** Translates a text node or an attribute, or gives it back what the page has written. */
function turn(node, name = "") {
  const now = name ? node.getAttribute(name) : node.data
  const rows = written.get(node) ?? {}
  if (!now || (!english && !rows[name])) return
  const own = rows[name]?.shown === now ? rows[name].own : now
  const shown = mine(node, name, own.trim()) ? say(own) : own
  written.set(node, { ...rows, [name]: { own, shown } })
  if (shown === now) return
  if (name) node.setAttribute(name, shown)
  else node.data = shown
}
function mine(node, name, own) {
  if (name) return !node.matches(".picks")
  const place = node.parentElement
  if (place?.matches(NAMED)) return NAMELESS.includes(own) || /^(Görsel|Alt ajan) \d+$/.test(own)
  const near = place?.closest(`${OURS}, ${THEIRS}`)
  return !!place && (!near || near.matches(OURS))
}
function turnAll(root) {
  if (root.nodeType === Node.TEXT_NODE) return turn(root)
  if (root.nodeType !== Node.ELEMENT_NODE) return
  const spoken = root.querySelectorAll(SPOKEN.map((name) => `[${name}]`).join())
  for (const node of [root, ...spoken]) for (const name of SPOKEN) turn(node, name)
  const texts = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  while (texts.nextNode()) turn(texts.currentNode)
}
const arrivals = new MutationObserver((all) => {
  for (const { type, target, addedNodes, attributeName } of all) {
    if (type === "childList") addedNodes.forEach(turnAll)
    else turn(target, attributeName ?? "")
  }
  // What was written here is no news.
  arrivals.takeRecords()
})
/** English or Turkish, from now on and for what stands there already. */
function speak(yes) {
  arrivals.disconnect()
  english = yes
  document.documentElement.lang = yes ? "en" : "tr"
  turnAll(document.body)
  const what = { childList: true, characterData: true, attributes: true, subtree: true, attributeFilter: SPOKEN }
  if (yes) arrivals.observe(document.body, what)
}
const speaksEnglish = () => /^en\b/i.test(navigator.language ?? "")
