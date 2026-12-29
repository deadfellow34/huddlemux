"use strict"
// Some browsers show notes only through a worker. This one keeps nothing, answers no request
// for the page and hears nothing by itself: the open page tells it what to show.
self.addEventListener("install", () => self.skipWaiting())
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()))
/** A tap on a note leads to its chat, on the page that is open already. */
self.addEventListener("notificationclick", (e) => {
  e.notification.close()
  const { chat } = e.notification.data ?? {}
  const show = async () => {
    const [page] = await self.clients.matchAll({ type: "window", includeUncontrolled: true })
    if (!page) return self.clients.openWindow(`/#chat=${encodeURIComponent(chat ?? "")}`)
    await page.focus()
    page.postMessage({ chat })
  }
  e.waitUntil(show())
})
