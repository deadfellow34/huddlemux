"use strict"
// Draws a small part of Markdown with text nodes only. A chat is data: there
// is no HTML in it, no link that can be followed and no picture to load.

/** A longer text is shown as it came. */
const MOST_LETTERS = 256000
const MOST_LINES = 2500
/** Longer lines and paragraphs are not searched for marks. */
const LONG_LINE = 2000
const LONG_TEXT = 20000
/** Lists and quotes inside each other. */
const DEEPEST = 6
const MOST_CELLS = 32

const FENCE = /^ *(`{3,}|~{3,}) *([^`]*)$/
const HEADING = /^ {0,3}(#{1,6}) +(.+)$/
const RULE = /^ {0,3}(?:(?:- *){3,}|(?:\* *){3,}|(?:_ *){3,})$/
const QUOTE = /^ {0,3}> ?/
const POINT = /^( *)([-*+]|\d{1,9}[.)])( +|$)/
const LETTER = /[\p{L}\p{N}]/u

/** What a fence names its language, as desktop/src/paint.rs reads it. */
const LANGUAGES = {
  text: "Metin",
  txt: "Metin",
  plaintext: "Metin",
  plain: "Metin",
  rust: "Rust",
  rs: "Rust",
  python: "Python",
  py: "Python",
  python3: "Python",
  javascript: "JavaScript",
  js: "JavaScript",
  mjs: "JavaScript",
  cjs: "JavaScript",
  typescript: "TypeScript",
  ts: "TypeScript",
  jsx: "JSX",
  tsx: "TSX",
  go: "Go",
  golang: "Go",
  java: "Java",
  kotlin: "Kotlin",
  kt: "Kotlin",
  swift: "Swift",
  c: "C",
  h: "C",
  cpp: "C++",
  "c++": "C++",
  cc: "C++",
  hpp: "C++",
  cs: "C#",
  csharp: "C#",
  "c#": "C#",
  php: "PHP",
  ruby: "Ruby",
  rb: "Ruby",
  sql: "SQL",
  json: "JSON",
  jsonc: "JSON",
  yaml: "YAML",
  yml: "YAML",
  toml: "TOML",
  html: "HTML",
  xml: "XML",
  css: "CSS",
  scss: "SCSS",
  bash: "Terminal",
  sh: "Terminal",
  zsh: "Terminal",
  shell: "Terminal",
  console: "Terminal",
  terminal: "Terminal",
  powershell: "PowerShell",
  ps1: "PowerShell",
  pwsh: "PowerShell",
  diff: "Fark",
  patch: "Fark",
  markdown: "Markdown",
  md: "Markdown",
  dockerfile: "Dockerfile",
  docker: "Dockerfile",
}
function language(info) {
  const word = info.trim().split(/[,\s{:]/)[0]
  const known = word.toLowerCase()
  return Object.hasOwn(LANGUAGES, known) ? LANGUAGES[known] : word || "Kod"
}

/**
 * Code, bold, italic, struck, links and pictures, escaped signs. Every part
 * is bounded, so that text full of openers without an end stays cheap.
 */
const SPAN = new RegExp(
  [
    /(?<tick>`{1,32})(?<code>[^`]|[^`][^]{0,800}?[^`])\k<tick>(?!`)/,
    /\*\*\*(?<both>\S|\S[^]{0,800}?\S)\*\*\*/,
    /(?<two>\*\*|__)(?<bold>\S|\S[^]{0,800}?\S)\k<two>/,
    /(?<one>[*_])(?<italic>[^\s*_]|[^\s*_][^]{0,800}?[^\s*_])\k<one>/,
    /~~(?<struck>[^~]{1,500})~~/,
    /!?\[(?<label>[^\]]{0,500})\]\((?<address>[^()\s]{1,1000})(?: +"[^"]{0,200}")?\)/,
    /\\(?<sign>[!-/:-@[-`{-~])/,
  ]
    .map((part) => part.source)
    .join("|"),
)
/** "snake_case_name" and "2*3*4" are words, not marks. */
function insideWord(text, match) {
  const end = match.index + match[0].length
  return LETTER.test(text[match.index - 1] ?? "") || LETTER.test(text[end] ?? "")
}
/** The reader sees where a link leads. It is only text, so it leads nowhere. */
function drawLink(label, address, depth) {
  const node = document.createElement("span")
  const same = !label || label === address
  inline(node, same ? address : label, depth + 1)
  if (!same) node.append(` (${address})`)
  return node
}
/** One marked part as a node or a text, or null when the signs mean nothing. */
function marked(match, text, depth) {
  const { code, both, two, bold, one, italic, struck, label, address, sign } = match.groups
  const wrapped = (tag, words) => {
    const node = document.createElement(tag)
    inline(node, words, depth + 1)
    return node
  }
  if (code !== undefined) {
    // Spaces keep a backtick apart from the marks around it.
    return make("code", "", /^ .*\S.* $/s.test(code) ? code.slice(1, -1) : code)
  }
  if (both !== undefined) return make("strong", "", wrapped("em", both))
  if (bold !== undefined) return two === "__" && insideWord(text, match) ? null : wrapped("strong", bold)
  if (one !== undefined) return insideWord(text, match) ? null : wrapped("em", italic)
  if (struck !== undefined) return wrapped("s", struck)
  return sign ?? drawLink(label, address, depth)
}
function inline(parent, text, depth = 0) {
  if (depth > 3 || text.length > LONG_TEXT) {
    parent.append(text)
    return
  }
  const spans = new RegExp(SPAN, "g")
  let done = 0
  for (let match = spans.exec(text); match; match = spans.exec(text)) {
    const node = marked(match, text, depth)
    if (node === null) {
      spans.lastIndex = match.index + (match.groups.one ?? match.groups.two).length
      continue
    }
    if (match.index > done) parent.append(text.slice(done, match.index))
    parent.append(node)
    done = spans.lastIndex
  }
  if (done < text.length) parent.append(text.slice(done))
}

const blank = (line) => !line.trim()
const indent = (line) => line.length - line.replace(/^ +/, "").length
/** Whether a line ends the code that a fence began. */
function closes(line, fence) {
  const end = line.trim()
  return end.length >= fence.length && !end.replaceAll(fence[0], "")
}
/** A tab before a line counts as four spaces, except in code. */
function evened(lines) {
  let fence = ""
  return lines.map((line) => {
    if (fence) {
      if (closes(line, fence)) fence = ""
      return line
    }
    const even = line.replace(/^[ \t]+/, (space) => space.replaceAll("\t", "    "))
    if (even.length <= LONG_LINE) fence = even.match(FENCE)?.[1] ?? ""
    return even
  })
}
function cells(line) {
  const inner = line.trim().replaceAll("\\|", "\u0000").replace(/^\||\|$/g, "")
  return inner.split("|").map((cell) => cell.replaceAll("\u0000", "|").trim())
}
/** The line under the head of a table tells how each column is aligned. */
function columns(lines, i) {
  const next = lines[i + 1]
  if (!lines[i].includes("|") || !next?.includes("-") || next.length > LONG_LINE) return null
  const marks = cells(next)
  if (marks.length !== cells(lines[i]).length || !marks.every((s) => /^:?-+:?$/.test(s))) return null
  return marks.slice(0, MOST_CELLS).map((s) => {
    if (!s.endsWith(":")) return ""
    return s.startsWith(":") ? "middle" : "right"
  })
}
/** What kind of block begins here, or "" when a paragraph just goes on. */
function begins(lines, i) {
  const line = lines[i]
  if (line.length > LONG_LINE) return ""
  if (FENCE.test(line)) return "code"
  if (HEADING.test(line)) return "heading"
  if (RULE.test(line)) return "rule"
  if (QUOTE.test(line)) return "quote"
  if (POINT.test(line)) return "list"
  return columns(lines, i) ? "table" : ""
}
/** A year at the start of a line is no list, unless it stands alone. */
function interrupts(lines, i) {
  const name = begins(lines, i)
  return name && (name !== "list" || /^ *(?:[-*+]|1[.)]) +\S/.test(lines[i]))
}
/** A list goes on over empty lines while a point or indented text follows. */
function listEnd(lines, start) {
  const base = indent(lines[start])
  const ordered = /\d/.test(lines[start][base])
  let end = start + 1
  for (let i = end; i < lines.length; i++) {
    const line = lines[i]
    if (blank(line)) continue
    if (indent(line) <= base + 1) {
      const point = line.length <= LONG_LINE && !RULE.test(line) && line.match(POINT)
      if (point && /\d/.test(point[2]) !== ordered) break
      if (!point && (blank(lines[i - 1]) || begins(lines, i))) break
    }
    end = i + 1
  }
  return end
}
function blockEnd(lines, start, name) {
  const until = (goesOn) => {
    let end = start + 1
    while (end < lines.length && goesOn(lines[end], end)) end++
    return end
  }
  switch (name) {
    case "heading":
    case "rule":
      return start + 1
    case "code": {
      const [, fence] = lines[start].match(FENCE)
      return Math.min(lines.length, until((line) => !closes(line, fence)) + 1)
    }
    case "quote":
      return until((line, i) => QUOTE.test(line) || (!blank(line) && !begins(lines, i)))
    case "table":
      return until((line, i) => i === start + 1 || line.includes("|"))
    case "list":
      return listEnd(lines, start)
    case "indented": {
      let end = until((line) => blank(line) || indent(line) >= 4)
      while (blank(lines[end - 1])) end--
      return end
    }
    default:
      return until((line, i) => !blank(line) && !interrupts(lines, i))
  }
}
function blocks(lines) {
  const found = []
  let i = 0
  while (i < lines.length) {
    if (blank(lines[i])) {
      i++
      continue
    }
    const name = begins(lines, i) || (indent(lines[i]) >= 4 ? "indented" : "text")
    const end = blockEnd(lines, i, name)
    found.push({ name, lines: lines.slice(i, end) })
    i = end
  }
  return found
}

/** A line goes on in the next one, unless it asks for a new line. */
function joined(lines) {
  const last = lines.length - 1
  const parts = lines.map((line, i) => {
    const words = line.trim()
    if (i === last) return words
    if (words.endsWith("\\")) return `${words.slice(0, -1)}\n`
    return words + (line.endsWith("  ") ? "\n" : " ")
  })
  return parts.join("")
}
/** Code that is still being written grows in its place. */
const growing = new WeakMap()
function drawCode(lines, fenced) {
  const [, fence, info] = fenced ? lines[0].match(FENCE) : [0, "", ""]
  const depth = fenced ? indent(lines[0]) : 4
  const read = (lines) => {
    const closed = fenced && lines.length > 1 && closes(lines.at(-1), fence)
    const inner = fenced ? lines.slice(1, closed ? -1 : undefined) : lines
    return inner.map((line) => line.slice(Math.min(depth, indent(line)))).join("\n")
  }
  const name = language(info)
  const code = make("code", "", read(lines))
  const text = make("pre", "wide", code)
  text.setAttribute("role", "group")
  text.setAttribute("aria-label", name)
  const copy = copier("Kodu kopyala", () => code.textContent)
  const block = make("figure", "code", make("figcaption", "", make("span", "", name), copy), text)
  growing.set(block, (next) => {
    if (!fenced || next.name !== "code" || next.lines[0] !== lines[0]) return false
    code.textContent = read(next.lines)
    return true
  })
  return block
}
function drawTable(lines) {
  const sides = columns(lines, 0)
  const last = sides.length - 1
  const drawRow = (line, tag) => {
    const all = cells(line)
    const row = sides.map((side, i) => {
      const cell = make(tag, side)
      // More cells than the head has: their words must not be lost.
      inline(cell, i === last ? all.slice(i).join(" | ") : (all[i] ?? ""))
      return cell
    })
    return make("tr", "", ...row)
  }
  const head = make("thead", "", drawRow(lines[0], "th"))
  const body = make("tbody", "", ...lines.slice(2).map((line) => drawRow(line, "td")))
  const box = make("div", "table wide", make("table", "", head, body))
  box.setAttribute("role", "group")
  box.setAttribute("aria-label", "Tablo")
  return box
}
/** The points of a list, each with its own lines moved to the left edge. */
function points(lines) {
  const base = indent(lines[0])
  const all = []
  let inner = 0
  for (const line of lines) {
    const point = line.length <= LONG_LINE && line.match(POINT)
    if (point && point[1].length <= base + 1) {
      const gap = point[3].length > 4 ? 1 : Math.max(1, point[3].length)
      inner = point[1].length + point[2].length + gap
      all.push({ mark: point[2], lines: [line.slice(inner)] })
    } else {
      all.at(-1).lines.push(line.slice(Math.min(inner, indent(line))))
    }
  }
  return all
}
function drawPoint(lines, depth) {
  const task = lines[0].match(/^\[([ xX])\] +/)
  if (!task) return fill(make("li"), lines, depth + 1)
  const done = task[1] !== " "
  const words = fill(make("div"), [lines[0].slice(task[0].length), ...lines.slice(1)], depth + 1)
  const state = make("span", "sr", done ? "Bitti: " : "Bekliyor: ")
  return make("li", done ? "task done" : "task", sign(done ? "check" : "square"), state, words)
}
function drawList(lines, depth) {
  const all = points(lines)
  const ordered = /\d/.test(all[0].mark)
  const list = make(ordered ? "ol" : "ul", "", ...all.map((point) => drawPoint(point.lines, depth)))
  if (ordered) list.start = parseInt(all[0].mark, 10)
  return list
}
function drawText(tag, text) {
  const node = document.createElement(tag)
  inline(node, text)
  return node
}
function drawBlock({ name, lines }, depth) {
  switch (name) {
    case "code":
    case "indented":
      return drawCode(lines, name === "code")
    case "heading": {
      const [, level, words] = lines[0].match(HEADING)
      // The names of the chat and of the message are the headings above.
      return drawText(`h${Math.min(6, level.length + 2)}`, words.trim().replace(/ #+$/, ""))
    }
    case "rule":
      return make("hr")
    case "quote": {
      const inner = lines.map((line) => line.replace(QUOTE, ""))
      return fill(make("blockquote"), inner, depth + 1)
    }
    case "list":
      return drawList(lines, depth)
    case "table":
      return drawTable(lines)
    default:
      return drawText("p", joined(lines))
  }
}
function fill(root, lines, depth) {
  if (depth > DEEPEST) root.append(make("p", "", joined(lines)))
  else root.append(...blocks(lines).map((block) => drawBlock(block, depth)))
  return root
}

const wide = (node) => (node.matches(".wide") ? [node] : [...node.querySelectorAll(".wide")])
/** What can be scrolled sideways can be reached with the keyboard as well. */
function reach(node) {
  for (const box of wide(node)) {
    if (box.scrollWidth > box.clientWidth) box.tabIndex = 0
    else box.removeAttribute("tabindex")
  }
}
const drawn = new WeakMap()
/** The blocks of a text. The ones that did not change keep their nodes. */
function redrawn(old, lines) {
  return blocks(lines).map((block, i) => {
    const source = `${block.name}\n${block.lines.join("\n")}`
    if (old[i]?.source === source) return old[i]
    if (old[i] && growing.get(old[i].node)?.(block)) return { source, node: old[i].node }
    return { source, node: drawBlock(block, 0) }
  })
}
/**
 * Shows a text. While an answer grows only its last block is drawn anew, so a
 * selection above it stays and a table does not scroll back.
 */
function render(root, raw) {
  const lines = raw.split("\n")
  const plain = raw.length > MOST_LETTERS || lines.length > MOST_LINES
  root.classList.toggle("plain", plain)
  if (plain) {
    drawn.delete(root)
    root.textContent = raw
    return
  }
  const old = drawn.get(root) ?? []
  const next = redrawn(old, evened(lines))
  const same = next.findIndex((block, i) => block.node !== old[i]?.node)
  const kept = same < 0 ? next.length : same
  const aside = old[kept] ? wide(old[kept].node).map((box) => box.scrollLeft) : []
  if (!old.length) root.replaceChildren()
  for (const { node } of old.slice(kept)) node.remove()
  root.append(...next.slice(kept).map((block) => block.node))
  if (next[kept]) wide(next[kept].node).forEach((box, i) => (box.scrollLeft = aside[i] ?? 0))
  for (const { node } of next.slice(Math.max(0, kept - 1))) reach(node)
  drawn.set(root, next)
}
