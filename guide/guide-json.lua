-- pandoc custom writer: the User's Guide as JSON for the in-app Guide
-- view (UI-048, #84). build-guide.sh runs it after chapter-links.lua,
-- with --file-scope, on the same chapters as the PDF.
--
-- Output:
--   { version, chapters = [ { id, title, label, appendix, html,
--       sections = [ { id, title, level, text } ] } ],
--     terms = [ { name, words } ], see = [ { from, to } ] }
--
-- Ids are "<chapter file>/<heading id>" (register/splits); a chapter's
-- own id is its file name (register). A chapter's first section is its
-- text before the first subheading, under the chapter's id. Section
-- text is plain text for search. Images (::: shot with images/<id>.png)
-- are embedded as data: URIs, so the view needs no files beside it.
-- The callout boxes keep their titles. The build fails on a duplicate id.

local kinds = { tip = 'Kansha Tip', why = 'Why this matters', note = 'Note' }

-- chapters__register.md__splits -> register/splits; a chapter's first
-- heading -> register.
local chapter_ids = {}
local function clean(id)
  local file, rest = id:match('^chapters__([%w%-]+)%.md__(.*)$')
  if not file then return id end
  if chapter_ids[id] then return file end
  return file .. '/' .. rest
end

local b64chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
local function base64(data)
  local out = {}
  for i = 1, #data, 3 do
    local a, b, c = data:byte(i, i + 2)
    local n = (a << 16) | ((b or 0) << 8) | (c or 0)
    local s = {}
    for k = 3, 0, -1 do
      local v = (n >> (6 * k)) & 63
      s[#s + 1] = b64chars:sub(v + 1, v + 1)
    end
    if not b then s[3] = '=' end
    if not c then s[4] = '=' end
    out[#out + 1] = table.concat(s)
  end
  return table.concat(out)
end

local function read(path)
  local f = io.open(path, 'rb')
  if not f then return nil end
  local data = f:read('a')
  f:close()
  return data
end

local function div(d)
  local id = d.identifier:match('([^_]+)$') or ''
  for _, class in ipairs(d.classes) do
    if class == 'shot' then
      local png = read('images/' .. id .. '.png')
      -- A screenshot still to be taken: nothing to show.
      if not png then return {} end
      local caption = pandoc.utils.stringify(d.content)
      local img = '<figure class="shot"><img alt="' .. caption:gsub('&', '&amp;'):gsub('"', '&quot;')
          .. '" src="data:image/png;base64,' .. base64(png) .. '"><figcaption>'
      local blocks = pandoc.List({ pandoc.RawBlock('html', img) })
      blocks:extend(d.content)
      blocks:insert(pandoc.RawBlock('html', '</figcaption></figure>'))
      return blocks
    end
    if kinds[class] then
      local title = d.attributes.title or kinds[class]
      local blocks = pandoc.List({ pandoc.RawBlock('html',
        '<aside class="callout ' .. class .. '"><p class="callout-title">'
        .. title:gsub('&', '&amp;'):gsub('<', '&lt;') .. '</p>') })
      blocks:extend(d.content)
      blocks:insert(pandoc.RawBlock('html', '</aside>'))
      return blocks
    end
  end
end

-- index-terms.txt: terms and their words, and the "see" entries.
local function load_terms()
  local terms, see = {}, {}
  local f = io.open('index-terms.txt', 'r')
  if not f then error('guide-json.lua: index-terms.txt not found') end
  local function trim(s) return (s:gsub('^%s+', ''):gsub('%s+$', '')) end
  for line in f:lines() do
    line = trim(line)
    if line ~= '' and not line:match('^#') then
      local from, to = line:match('^(.-)%s*=>%s*(.+)$')
      if from then
        see[#see + 1] = { from = from, to = to }
      else
        local name, words = line:match('^(.-)%s*=%s*(.+)$')
        if not name then name, words = line, line end
        local list = {}
        for w in (words .. ';'):gmatch('([^;]*);') do
          w = trim(w):gsub('^#%s*', '')
          if w ~= '' then list[#list + 1] = w end
        end
        terms[#terms + 1] = { name = name, words = list }
      end
    end
  end
  f:close()
  return terms, see
end

local plain_opts = pandoc.WriterOptions({ wrap_text = 'wrap-none' })
local function plain(blocks)
  -- One line; table rules dropped.
  local text = pandoc.write(pandoc.Pandoc(blocks), 'plain', plain_opts)
  return (text:gsub('%-%-%-+', ' '):gsub('%s+', ' '):gsub('^ ', ''):gsub(' $', ''))
end

function Writer(doc, opts)
  for _, b in ipairs(doc.blocks) do
    if b.t == 'Header' and b.level == 1 then chapter_ids[b.identifier] = true end
  end
  doc = doc:walk({
    Div = div,
    Header = function(h) h.identifier = clean(h.identifier); return h end,
    Link = function(l)
      if l.target:sub(1, 1) == '#' then l.target = '#' .. clean(l.target:sub(2)) end
      return l
    end,
  })

  local chapters, seen = {}, {}
  local number, letter = 0, 0
  local chapter, section
  local function close_section()
    if section then
      section.text = plain(section.blocks)
      section.blocks = nil
    end
  end
  local function new_section(id, title, level)
    close_section()
    if seen[id] then error('guide-json.lua: duplicate id ' .. id) end
    seen[id] = true
    section = { id = id, title = title, level = level, blocks = pandoc.List() }
    chapter.sections[#chapter.sections + 1] = section
  end
  local function close_chapter()
    close_section()
    if chapter then
      chapter.html = pandoc.write(pandoc.Pandoc(chapter.blocks), 'html5')
      chapter.blocks = nil
      chapters[#chapters + 1] = chapter
    end
    section = nil
  end

  for _, b in ipairs(doc.blocks) do
    if b.t == 'Header' and b.level == 1 then
      close_chapter()
      local appendix = b.classes:includes('appendix') or letter > 0
      local label
      if appendix then
        letter = letter + 1
        label = string.char(64 + letter)
      else
        number = number + 1
        label = tostring(number)
      end
      chapter = {
        id = b.identifier, title = pandoc.utils.stringify(b.content),
        label = label, appendix = appendix, sections = {}, blocks = pandoc.List({ b }),
      }
      new_section(b.identifier, chapter.title, 1)
    elseif chapter then
      chapter.blocks:insert(b)
      if b.t == 'Header' then
        new_section(b.identifier, pandoc.utils.stringify(b.content), b.level)
      else
        section.blocks:insert(b)
      end
    end
  end
  close_chapter()

  local terms, see = load_terms()
  local version = opts.variables and opts.variables.version
  return pandoc.json.encode({
    version = version and tostring(version) or '',
    chapters = chapters, terms = terms, see = see,
  })
end
