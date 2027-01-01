"use strict"
// Shared by the paired desktop page and remote serve. Files never leave this
// page until Send. A pending read belongs to one draft, even after navigation.
function attachmentTray(form, current, refresh) {
  const drafts = new Map()
  const strip = $("attachments")
  const button = $("attach")
  const max = 4
  const limit = 768 * 1024
  const textLimit = 64 * 1024
  // Keep file order within each draft, even if another chat's read stalls.
  const queues = new Map()
  let visible = null
  const rows = id => drafts.get(id) ?? []
  const has = id => rows(id).length > 0
  const held = (id, row) => rows(id).includes(row)
  function release(row) {
    row.cancel?.()
    if (row.url) URL.revokeObjectURL(row.url)
  }
  function localImage(url, alt) {
    if (!url.startsWith("blob:")) throw new Error("Fotoğraf açılamadı.")
    const image = make("img")
    image.alt = alt
    image.src = url
    return image
  }
  const waiting = id => {
    if (rows(id).some(row => row.error)) return "Eklenemeyen dosyayı kaldır."
    return rows(id).some(row => row.pending) ? "Ekler hazırlanıyor" : ""
  }

  function show(id) {
    if (id === visible) return
    visible = id
    draw()
  }
  function draw() {
    const all = rows(visible)
    strip.hidden = !all.length
    strip.replaceChildren(...all.map(row => {
      const view = make("button", "view-attachment")
      view.type = "button"
      const label = row.error || (row.pending ? "Hazırlanıyor" : row.name)
      if (row.url) {
        view.append(localImage(row.url, ""))
      } else {
        view.append(sign(row.error ? "warn" : row.pending ? "image" : "file"), make("span", "", label))
      }
      titled(view, row.error || (row.pending ? label : row.name + ", önizle"))
      view.disabled = row.pending
      view.onclick = () => {
        if (row.error) {
          row.notice = problem(row.error)
          return
        }
        const content = row.url ? localImage(row.url, row.name) : make("pre", "", row.text)
        sheet(row.name, content).classList.add("attachment-preview")
      }
      const remove = tool("close", row.name + " ekini kaldır", () => {
        const id = visible
        const rest = rows(id).filter(other => other !== row)
        if (rest.length) drafts.set(id, rest)
        else drafts.delete(id)
        if (row.notice?.isConnected) problem()
        release(row)
        draw()
        refresh()
        button.focus({ preventScroll: true })
      })
      remove.classList.add("remove-attachment")
      remove.replaceChildren(make("span", "", remove.firstElementChild))
      return make("div", row.error ? "attachment bad" : "attachment", view, remove)
    }))
  }
  function clear(id) {
    rows(id).forEach(release)
    drafts.delete(id)
    if (visible === id) draw()
  }
  function reset() {
    choosing = null
    for (const id of drafts.keys()) clear(id)
    show(null)
  }
  function retain(ids) {
    for (const id of drafts.keys()) if (!ids.has(id)) clear(id)
  }

  const blobOf = (canvas, mime, quality) => new Promise((ok, fail) =>
    canvas.toBlob(b => b ? ok(b) : fail(new Error("Fotoğraf hazırlanamadı.")), mime, quality))
  // Draw the oriented pixels again, leaving location and other camera metadata behind.
  async function shrinkImage(file, read) {
    const source = URL.createObjectURL(file)
    const canvas = document.createElement("canvas")
    try {
      const img = localImage(source, "")
      if (!img.complete) await read(new Promise((done, failed) => {
        img.onload = done
        img.onerror = () => failed(new Error("Fotoğraf açılamadı. JPEG veya PNG olarak dene."))
      }))
      const w = img.naturalWidth, h = img.naturalHeight
      if (!w || !h || w * h > 64000000) return null
      await read(img.decode())
      let scale = Math.min(1, 2048 / Math.max(w, h))
      for (let attempt = 0; attempt < 5; attempt++) {
        canvas.width = Math.max(1, Math.round(w * scale))
        canvas.height = Math.max(1, Math.round(h * scale))
        const ctx = canvas.getContext("2d")
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height)
        if (!attempt && file.type === "image/png") {
          const png = await read(blobOf(canvas, "image/png"))
          if (png.size <= limit) return png
        }
        ctx.globalCompositeOperation = "destination-over"
        ctx.fillStyle = "#fff"
        ctx.fillRect(0, 0, canvas.width, canvas.height)
        const jpeg = await read(blobOf(canvas, "image/jpeg", attempt ? 0.81 : 0.9))
        if (jpeg.size <= limit) return jpeg
        scale *= 0.78
      }
      return null
    } finally {
      URL.revokeObjectURL(source)
      canvas.width = canvas.height = 0
    }
  }
  function base64(blob) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader()
      reader.onerror = reader.onabort = () => reject(new Error("Fotoğraf okunamadı."))
      reader.onload = () => resolve(reader.result.split(",")[1])
      reader.readAsDataURL(blob)
    })
  }
  async function prepare(file, row, id) {
    if (!held(id, row)) return
    // A cloud-backed file can stall indefinitely. Once discarded it must
    // release the queue, including when a new pairing reuses this chat id.
    const cancelled = new Promise((_, reject) => {
      row.cancel = () => reject(new Error("Dosya kaldırıldı."))
    })
    const read = operation => Promise.race([operation, cancelled])
    try {
      if (!file.size) throw new Error("Boş bir dosya eklenemez.")
      if (/\.(txt|md|csv|json|log|tsv|yaml|yml)$/i.test(file.name)) {
        if (file.size > textLimit) throw new Error("Metin dosyası en çok 64 KiB olabilir.")
        const bytes = await read(file.arrayBuffer())
        const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes)
        if (!text.trim() || text.includes("\0")) throw new Error("Dosyada okunabilir metin yok.")
        row.text = text
      } else {
        const supported = file.type ? /^image\/(png|jpeg|webp|gif|heic|heif|avif)$/i.test(file.type) :
          /\.(png|jpe?g|webp|gif|heic|heif|avif)$/i.test(file.name)
        if (!supported) {
          throw new Error("Bu dosya türü desteklenmiyor. Fotoğraf veya metin dosyası seç.")
        }
        if (file.size > 32 * 1024 * 1024) throw new Error("Fotoğraf en çok 32 MiB olabilir.")
        const blob = await shrinkImage(file, read)
        if (!blob) throw new Error("Fotoğraf çok büyük. Daha küçük bir görsel seç.")
        row.data = await read(base64(blob))
        if (!held(id, row)) return
        row.url = URL.createObjectURL(blob)
      }
    } catch (error) {
      row.error = error.name === "Error" ? error.message : "Dosya okunamadı. JPEG, PNG veya UTF-8 metin dosyası seç."
    } finally {
      delete row.cancel
    }
    row.pending = false
    if (!held(id, row) || visible !== id) return
    draw()
    refresh()
    if (row.error) row.notice = problem(row.error)
    else if (!waiting(id)) tell("Ekler hazır")
  }
  function add(files, id) {
    if (id == null || id !== current() || !files.length) return
    const all = rows(id)
    if (files.length + all.length > max) return problem("Bir mesaja en çok 4 ek koyabilirsin.")
    const count = [...drafts.values()].reduce((n, list) => n + list.length, 0)
    if (count + files.length > 16) return problem("Diğer sohbetlerde bekleyen ekleri gönder veya kaldır.")
    drafts.set(id, all)
    let serial = queues.get(id) ?? Promise.resolve()
    for (const file of files) {
      const name = file.name.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g, "").slice(0, 128) || "Fotoğraf"
      const row = { name, pending: true }
      all.push(row)
      serial = serial.then(() => prepare(file, row, id))
    }
    queues.set(id, serial)
    serial.finally(() => {
      if (queues.get(id) === serial) queues.delete(id)
    })
    draw()
    refresh()
  }

  const choices = [
    ["photos", "image", "Fotoğraf seç", "Galeriden bir veya birkaç görsel"],
    ["camera", "camera", "Fotoğraf çek", "Kamerayı aç"],
    ["documents", "file", "Metin dosyası", "İçeriği mesaja ekle (en çok 64 KiB)"],
  ]
  let choosing = null
  for (const [key] of choices) {
    const input = $(key)
    input.onchange = () => {
      const files = Array.from(input.files)
      input.value = ""
      const id = choosing
      choosing = null
      add(files, id)
    }
  }
  button.onclick = () => {
    const id = current()
    if (id == null) return
    const options = choices.map(([key, mark, title, words]) => {
      const option = make("button", "", sign(mark), make("span", "", title, make("small", "", words)))
      option.type = "button"
      option.onclick = () => {
        box.close()
        if (id !== current()) return
        choosing = id
        $(key).click()
      }
      return option
    })
    const box = sheet("Ekle", make("div", "attachment-options", ...options),
      make("small", "quiet", "En çok 4 ek. Fotoğraflar gönderilmeden önce bu cihazda küçültülür."))
  }
  form.addEventListener("paste", e => {
    if (!e.clipboardData?.files.length) return
    e.preventDefault()
    add(Array.from(e.clipboardData.files), current())
  })
  form.addEventListener("dragover", e => e.preventDefault())
  form.addEventListener("drop", e => {
    if (!e.dataTransfer?.files.length) return
    e.preventDefault()
    add(Array.from(e.dataTransfer.files), current())
  })
  function pack(id, draft) {
    const selected = rows(id).slice()
    const images = selected.filter(row => row.data).map(row => row.data)
    const notes = selected.filter(row => row.text).map(row => "Dosya: " + row.name + "\n" + row.text)
    const text = notes.length ? [draft, ...notes].filter(s => s.trim()).join("\n\n") :
      draft.trim() || !images.length ? draft : images.length === 1 ? "Ekteki görsele bak." : "Ekteki görsellere bak."
    const unchanged = () => rows(id).length === selected.length && selected.every((row, i) => rows(id)[i] === row)
    const sent = () => {
      const rest = rows(id).filter(row => !selected.includes(row))
      if (rest.length) drafts.set(id, rest)
      else drafts.delete(id)
      selected.forEach(release)
      if (visible === id) draw()
    }
    return { text, extra: images.length ? { images } : {}, sent, unchanged }
  }
  return { show, has, waiting, pack, clear, retain, reset, any: () => drafts.size > 0 }
}

// Desktop shares expose only the count, never a local path or raw image data.
function pictureCount() {
  const node = make("div", "picture-count")
  const set = ({ pictures = 0 }) => {
    node.hidden = !pictures
    node.replaceChildren(sign("image"), pictures + " görsel")
  }
  return { node, set }
}
