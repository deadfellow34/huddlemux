"use strict"
// Only on the page of `huddlemux remote serve`: what went with a message of the
// user. A picture is asked for when it comes into view, one after the other, and
// lives as a blob in the memory of this page for as long as its chat is open.

/** A larger picture waits for a touch, because a phone may pay for what it loads. */
const LIGHT = 2 * 1024 * 1024
/** So much of all pictures is kept. A phone closes a page that takes too much memory. */
const KEPT = 48 * 1024 * 1024
/** The pause before a picture is asked for once more, in milliseconds. */
const AGAIN = 1500
const PICTURES = ["image/png", "image/jpeg", "image/gif", "image/webp"]
/**
 * The pictures of the open chat from the oldest one on, each with its address, its
 * size and what to do when it goes. The count tells an older chat from this one.
 */
let held = []
let era = 0
/** Pictures are loaded in this line, so that messages are never kept waiting. */
let queue = Promise.resolve()
/** What to do when a picture comes into view. */
const waiting = new Map()
let watcher = null

/** "340 KB", "1,2 MB" */
function weight(bytes) {
  if (bytes < 1000) return `${bytes} B`
  if (bytes < 1e6) return `${Math.round(bytes / 1000)} KB`
  return `${(bytes / 1e6).toLocaleString("tr", { maximumFractionDigits: 1 })} MB`
}
/** Lets go of the oldest pictures until the rest is not larger than this. */
function shrink(most) {
  let size = held.reduce((sum, one) => sum + one.size, 0)
  const gone = []
  for (const one of held) {
    if (size <= most) break
    size -= one.size
    gone.push(one)
  }
  held = held.slice(gone.length)
  for (const { url, lost } of gone) {
    URL.revokeObjectURL(url)
    lost()
  }
}
/** Lets go of all pictures when their chat is left. */
function release() {
  era++
  shrink(-1)
  queue = Promise.resolve()
  waiting.clear()
  watcher?.disconnect()
  watcher = null
}
function whenSeen(node, act) {
  watcher ??= new IntersectionObserver(
    (all) => {
      for (const { target, isIntersecting } of all) {
        const found = isIntersecting && waiting.get(target)
        if (!found) continue
        watcher.unobserve(target)
        waiting.delete(target)
        found()
      }
    },
    { root: $("feed"), rootMargin: "240px 0px" },
  )
  waiting.set(node, act)
  watcher.observe(node)
}
/**
 * Asks for one picture of a message. Null when its chat was left meanwhile. `lost`
 * hears of it when the picture has to go for newer ones.
 */
function fetched(place, index, lost) {
  const own = era
  const asks = () => ask("/picture", { key: room.key, place, index }, picture)
  const load = async () => {
    if (own !== era) return null
    const blob = await asks().catch(async (e) => {
      if (e.why !== "slow") throw e
      // Other pages ask for pictures as well. Their turn is soon over.
      await new Promise((done) => setTimeout(done, AGAIN))
      return own === era ? asks() : null
    })
    if (own !== era) return null
    const { size } = blob
    shrink(KEPT - size)
    const url = URL.createObjectURL(blob)
    held = [...held, { url, size, lost }]
    return url
  }
  const loaded = queue.then(load)
  // One that failed does not stop those behind it. Whoever asked hears of it.
  queue = loaded.catch(() => {})
  return loaded
}
/** A picture, or what the computer said instead. */
async function picture(blob) {
  return PICTURES.includes(blob.type) ? blob : JSON.parse(await blob.text())
}
function imageOf(url, name) {
  const image = make("img")
  image.alt = name
  image.decoding = "async"
  image.src = url
  return image
}
/** The picture as large as the page. It goes like every other panel. */
function enlarge(url, name) {
  sheet(name, imageOf(url, name)).classList.add("large")
}

/** One picture of a message. `place` tells where the message stands now. */
function shot({ name, size }, index, place) {
  const title = name || `Görsel ${index + 1}`
  const button = make("button", "shot")
  button.type = "button"
  let url = ""
  let busy = false
  const says = (sign_, words, bad = "") => {
    button.className = `shot ${bad}`.trim()
    button.replaceChildren(sign(sign_, bad || "muted"), make("small", "", words))
    titled(button, `${title}, ${words}`)
  }
  /** It waits for a touch, or two pictures in view could push each other out for ever. */
  const idle = () => {
    url = ""
    says("image", size ? weight(size) : "Göster")
  }
  const load = async (opens) => {
    if (busy) return
    busy = true
    const own = era
    says("image", "Yükleniyor")
    try {
      const found = await fetched(place(), index, idle)
      if (own !== era) return
      url = found
      const image = imageOf(url, title)
      image.onerror = () => {
        url = ""
        says("warn", "Görsel açılamadı", "bad")
      }
      button.className = "shot seen"
      button.replaceChildren(image)
      titled(button, `${title}, büyüt`)
      if (opens) enlarge(url, title)
    } catch (e) {
      if (own !== era) return
      if (e.why === "ended") return logout(e.message)
      says("warn", e.why ? "Yüklenemedi, yeniden dene" : e.message, "bad")
    } finally {
      busy = false
    }
  }
  button.onclick = () => (url ? enlarge(url, title) : load(true))
  idle()
  if (!(size > LIGHT)) whenSeen(button, () => load(false))
  return button
}
/** Any other file: its name, and how large it is. */
function chip({ name, size }) {
  return make("span", "chip", sign("file", "muted"), make("b", "", name || "Dosya"), make("small", "", size >= 0 ? weight(size) : ""))
}
/** What went with a message. It keeps its nodes while the files are the same. */
function bundle() {
  const node = make("div", "bundle")
  let known = "[[],0]"
  let place = ""
  node.hidden = true
  const set = ({ files = [], lost = 0, place: now = "", pictures = 0 }) => {
    // The place changes when the chat is read again, the pictures do not.
    place = now
    const state = JSON.stringify([files, lost, pictures])
    if (state === known) return
    known = state
    node.hidden = !files.length && !lost && !pictures
    const rows = files.map((file, i) => (file.picture ? shot(file, i, () => place) : chip(file)))
    const gone = lost > 0 ? [make("span", "chip", sign("image", "muted"), make("small", "", `${lost} görsel artık bilgisayarında yok`))] : []
    const sent = pictures && !files.length && !lost ? [make("span", "chip", sign("image"), pictures + " görsel")] : []
    node.replaceChildren(...rows, ...gone, ...sent)
  }
  return { node, set }
}
