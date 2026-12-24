"use strict"
// What stands on the page while the device is not let in or when a chat is gone,
// and what can be done then.

const FAR =
  "Bilgisayarın uyanık, Huddlemux açık ve iki cihazda da aynı Tailscale hesabı bağlı olmalı. Paylaşım durduysa bilgisayarında yeniden başlat."
const GATES = {
  first: {
    lead: "Bu cihazı eşleştir",
    hint: "Bilgisayarında paylaştığın sohbetler burada açılır. Önce bu cihazı bir kez onayla.",
    act: "begin",
  },
  compare: {
    lead: "Sayıları karşılaştır",
    hint: "Bilgisayarında Ayarlar’dan Uzak erişim sayfasını aç. Oradaki sayı bununla aynıysa Eşleştir’e bas.",
  },
  late: {
    lead: "Sayının süresi doldu",
    hint: "İki dakika içinde onaylanmadı. Yeniden iste, yeni bir sayı çıkar.",
    act: "begin",
  },
  refused: {
    lead: "Eşleştirme reddedildi",
    hint: "Bu cihaz eşleşmedi. Bilgisayarında yanlışlıkla reddettiysen yeniden iste.",
    act: "begin",
  },
  cookies: {
    lead: "Tarayıcın çerezleri engelliyor",
    hint: "Huddlemux bu cihazı bir çerezle tanır. Tarayıcının ayarlarından çerezlere izin ver, sonra yeniden iste.",
    act: "begin",
  },
  full: {
    lead: "Şu anda eşleştirilemiyor",
    hint: "Paylaşım bitmiş, kısa sürede çok istek gelmiş ya da bağlı cihaz sayısı dolmuş olabilir. Bilgisayarında Uzak erişim sayfasına bak, bir dakika sonra yeniden dene.",
    act: "begin",
  },
  ended: {
    lead: "Erişim sona erdi",
    hint: "Paylaşım durdu, süresi doldu ya da bu cihazın erişimi kesildi. Bilgisayarında paylaşımın açık olduğuna bak, sonra yeniden eşleştir.",
    act: "begin",
  },
  left: {
    lead: "Erişimi kestin",
    hint: "Bu cihaz artık sohbetlerini göremez. Yeniden bakmak istersen eşleştirme iste.",
    act: "begin",
  },
  far: { lead: "Bilgisayarına ulaşılamıyor", hint: FAR, act: "again" },
}

/** Texts whose chats are not shared any more. They wait until their owner puts them away. */
let stranded = []
/** Offers the first of them to be copied. It goes along to every screen: `show`. */
function offer(texts) {
  const [box, before] = [$("unsent"), stranded[0]]
  stranded = texts
  const [first] = texts
  // What is being read or copied is not drawn anew when another one comes.
  if (first === before) return
  box.hidden = !first
  if (!first) return box.replaceChildren()
  const { title, text } = first
  const words = `“${title || "Yeni sohbet"}” artık paylaşılmıyor. Kutusunda kalan metni gerekiyorsa kopyala, kapatınca kaybolur.`
  const close = tool("close", "Kapat", () => offer(stranded.slice(1)))
  const copy = copier("Metni kopyala", () => text)
  box.replaceChildren(sign("info", "muted"), make("p", "", words), close, make("p", "kept", text), copy)
  tell(words)
}
/** Without its chat a text has no box to come back to. One that is on its way waits for its end. */
function strand() {
  for (const [id, kept] of drafts) {
    if (owed.get(id)?.body.text === kept.text || chats.some((chat) => chat.id === id)) continue
    drafts.delete(id)
    offer([...stranded, kept])
  }
}
