
"use strict"
// Only on the page of `huddlemux remote serve`: chats that stand on top of the list and those
// that were put away. The computer keeps both, so another phone or a window sees the same.

/** What was put away is shown. */
let shelf = false
/** The chat whose buttons are open. */
let chosenRow = null

/** The list in its parts. A search looks in what was put away as well. */
function shelves() {
  const pinned = chats.filter((chat) => chat.pin && !chat.away)
  const rest = chats.filter((chat) => !chat.pin && !chat.away)
  const gone = chats.filter((chat) => chat.away)
  const open = shelf || !!$("query").value.trim()
  const parts = pinned.length ? [make("li", "shelf", "Sabitlenenler"), ...pinned.map(rowFor)] : []
  if (pinned.length && rest.length) parts.push(make("li", "shelf", "Diğer sohbetler"))
  parts.push(...rest.map(rowFor))
  if (gone.length) parts.push(archive(gone.length, open), ...(open ? gone.map(rowFor) : []))
  return parts
}
function archive(count, open) {
  const fold = make("button", "shelf", sign(open ? "down" : "next"), `Arşiv (${count})`)
  fold.type = "button"
  fold.dataset.chat = "archive"
  fold.setAttribute("aria-expanded", String(open))
  fold.onclick = () => {
    shelf = !open
    drawChats()
  }
  return make("li", "", fold)
}
function drawChats() {
  refill($("rows"), shelves(), $("shared"))
}
/** A chat, with what can be done with it behind the dots. */
function rowFor(chat) {
  const { key, project } = chat
  const row = chatRow({ ...chat, id: key, project: folder(project) }, key === room?.key, () => enter(chat))
  row.firstChild.title = project
  if (!writable || chat.local) return row
  row.className = "line"
  const open = chosenRow === key
  const dots = tool("more", `${chat.title || "Yeni sohbet"}: sabitle ya da arşivle`, () => {
    chosenRow = open ? null : key
    drawChats()
  })
  dots.dataset.chat = `more-${key}`
  dots.setAttribute("aria-expanded", String(open))
  row.append(dots)
  if (open)
    row.append(
      make(
        "div",
        "marks",
        marker(chat, "pin", chat.pin ? "Sabitlemeyi kaldır" : "Sabitle", "pin"),
        marker(chat, "away", chat.away ? "Arşivden çıkar" : "Arşivle", chat.away ? "restore" : "archive"),
      ),
    )
  return row
}
function marker(chat, what, words, name) {
  const button = make("button", "press", sign(name), words)
  button.type = "button"
  button.dataset.chat = `${what}-${chat.key}`
  button.onclick = () => markChat(chat, what, words)
  return button
}
async function markChat(chat, what, words) {
  const session = pairing
  const on = !chat[what]
  const own = listed
  problem()
  try {
    await rpc("mark", { key: chat.key, what, on })
  } catch (e) {
    if (session !== pairing) return
    if (e.why === "ended") return logout(e.message)
    return problem(e.message)
  }
  if (session !== pairing || !code) return
  // The list may have come anew meanwhile.
  const now = own === listed ? chat : chats.find(({ key }) => key === chat.key)
  if (now) now[what] = on
  chosenRow = null
  drawChats()
  tell(`${words}: ${chat.title || "Yeni sohbet"}`)
}
