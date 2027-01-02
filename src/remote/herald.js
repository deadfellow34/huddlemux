"use strict"
// Tells of a chat that needs its user while the page is not in view. Only the title of the
// chat and the kind of the news get onto the screen, which may be locked.

const herald = {
  on: false,
  worker: null,
  /** Why this browser cannot, or "". */
  lacks() {
    if (!("Notification" in window) || !("serviceWorker" in navigator))
      return "Bu tarayıcı bildirim göstermiyor. iPhone’da önce sayfayı Ana Ekran’a ekle, sonra oradan aç."
    if (Notification.permission === "denied") return "Bildirimler tarayıcında kapalı. Tarayıcının site ayarlarından aç."
    return ""
  },
  /** Asks the browser, which it allows only on a tap. */
  async start() {
    if (this.lacks()) return false
    const given = Notification.permission === "granted" ? "granted" : await Notification.requestPermission()
    if (given !== "granted") return false
    return this.wake()
  },
  /** Goes on without a question when it was allowed before. */
  async wake() {
    if (this.lacks() || Notification.permission !== "granted") return false
    try {
      await navigator.serviceWorker.register("/worker.js")
      this.worker = await navigator.serviceWorker.ready
      this.on = true
    } catch {
      this.on = false
    }
    return this.on
  },
  stop() {
    this.on = false
  },
  /** One note for each chat: the newest news of it takes the place of the last. */
  async tell({ chat, title, kind }) {
    if (!this.on || !document.hidden) return
    const options = { body: say(kind), tag: `chat-${chat}`, renotify: true, data: { chat } }
    await this.worker.showNotification(title || say("Yeni sohbet"), options).catch(() => {})
  },
}
/** Hears from the worker which chat was chosen on a note. */
const onNote = (open) =>
  navigator.serviceWorker?.addEventListener("message", ({ data }) => typeof data?.chat === "string" && open(data.chat))
/** The chat that a link from another app names, once. The address then forgets it. */
function linkedChat() {
  const chat = new URLSearchParams(location.hash.slice(1)).get("chat") ?? ""
  if (location.hash) history.replaceState(history.state, "", location.pathname)
  return chat
}
