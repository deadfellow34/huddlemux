/* How the open chat stands: what is done now, and the numbers of its details. */

/** The open details. */
let looking = null

/** What the assistant waits for. The computer tells a permission from a question. */
function waits(name) {
  const permission = room.stage === "İzin bekleniyor"
  return permission ? `${name} izin bekliyor` : `${name} senden yanıt bekliyor`
}

function stage() {
  const { mark, name } = assistant(room.provider)
  const words = room.waiting ? `${waits(name)}. Bilgisayarında yanıtla.` : room.stage || "Hazırlanıyor"
  // The card for a permission says the same. The way to stop still has to stand somewhere.
  $("stage").hidden = !room.busy || (!!room.permit && (room.write || !room.cancel))
  $("stage").classList.toggle("wait", room.waiting)
  $("stage").firstElementChild.replaceWith(room.waiting ? sign("shield", "wait") : sign(mark, "who"))
  $("stagewords").textContent = room.permit ? `${waits(name)}.` : words
  beats()
}
/** How long the assistant has been working. */
function beats() {
  const { since } = room?.facts ?? {}
  const seconds = since && room.busy ? Math.floor(Date.now() / 1000) - since : 0
  $("clock").textContent = seconds > 0 ? elapsed(seconds) : ""
}
const figures = () => ({ ...room.facts, now: Math.floor(Date.now() / 1000) })
function stands() {
  $("details").hidden = !room.facts
  $("numbers").replaceChildren(...(room.facts ? glance(figures()) : []))
  beats()
  if (looking) looks()
}
function looks() {
  looking.querySelector(".scroll").replaceChildren(...factParts(figures()))
}
function details() {
  if (looking || !room?.facts) return
  looking = sheet("Ayrıntılar")
  looking.addEventListener("close", () => (looking = null))
  looks()
}
/** Nothing is known of the chat, or there is none. */
function unknown() {
  putAway()
  $("details").hidden = true
  $("numbers").replaceChildren()
  $("clock").textContent = ""
}
