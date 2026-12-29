// Project library model for Terrane Web over the named IndexedDB save slots.
//
// Pure helpers only (no IndexedDB, no DOM) so they can be unit-tested under
// node: folder and tag validation, normalisation of old or malformed library
// records (records with no folder/tag fields get empty defaults), enriching
// slot summaries, and name/tag/folder search and filter.
//
// Storage shape in the meta store:
//   libraryFolders -> [ { id: "f-...", name: "Alpine" }, ... ]
//   librarySlots   -> { "1": { folder: "f-..." | null, tags: ["water", "demo"] } }
// Nothing here changes the 512 MiB per-slot session budget.

export const MAX_FOLDER_NAME = 48;
export const MAX_FOLDERS = 32;
export const MAX_TAG_LENGTH = 32;
export const MAX_TAGS = 8;

function collapse(text) {
  return String(text == null ? "" : text).trim().replace(/\s+/g, " ");
}

/** Validate and clean a folder name (1..48 characters, single spaces). */
export function cleanFolderName(name) {
  const n = collapse(name);
  if (!n) throw new Error("folder name must not be empty");
  if (n.length > MAX_FOLDER_NAME) throw new Error(`folder name is ${n.length} characters, above the ${MAX_FOLDER_NAME} character limit`);
  return n;
}

/** Validate and clean one tag (1..32 characters, single spaces). */
export function cleanTag(raw) {
  const t = collapse(raw).replace(/^#+/, "");
  if (!t) throw new Error("tag must not be empty");
  if (t.length > MAX_TAG_LENGTH) throw new Error(`tag is ${t.length} characters, above the ${MAX_TAG_LENGTH} character limit`);
  return t;
}

/** Deduplicate (case-insensitive, first spelling wins), drop invalid entries, cap at MAX_TAGS. */
export function normalizeTags(list) {
  const out = [];
  const seen = new Set();
  if (!Array.isArray(list)) return out;
  for (const raw of list) {
    if (typeof raw !== "string") continue;
    const t = collapse(raw).replace(/^#+/, "");
    if (!t || t.length > MAX_TAG_LENGTH) continue;
    const key = t.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(t);
    if (out.length >= MAX_TAGS) break;
  }
  return out;
}

/** Validate a full tag list for setSlotTags: every tag valid, duplicates collapsed, count capped. */
export function validateTags(list) {
  if (!Array.isArray(list)) throw new Error("tags must be a list");
  const cleaned = list.map(cleanTag);
  if (cleaned.length > MAX_TAGS) throw new Error(`a slot holds at most ${MAX_TAGS} tags`);
  return normalizeTags(cleaned);
}

/** Add a tag to a slot's tag list, refusing duplicates and invalid values. */
export function addTag(tags, raw) {
  const list = normalizeTags(tags);
  const t = cleanTag(raw);
  if (list.some((x) => x.toLowerCase() === t.toLowerCase())) {
    throw new Error(`tag '${t}' is already on this slot`);
  }
  if (list.length >= MAX_TAGS) throw new Error(`a slot holds at most ${MAX_TAGS} tags`);
  return [...list, t];
}

/** Remove a tag (case-insensitive); returns a new list. */
export function removeTag(tags, raw) {
  const key = collapse(raw).toLowerCase();
  return normalizeTags(tags).filter((x) => x.toLowerCase() !== key);
}

/** Check a new or renamed folder against the existing folders; returns the clean name. */
export function validateFolderName(folders, name, exceptId = null) {
  const clean = cleanFolderName(name);
  const list = Array.isArray(folders) ? folders : [];
  if (!exceptId && list.length >= MAX_FOLDERS) throw new Error(`at most ${MAX_FOLDERS} folders can be created`);
  const lower = clean.toLowerCase();
  for (const f of list) {
    if (!f || f.id === exceptId) continue;
    if (String(f.name || "").toLowerCase() === lower) throw new Error(`a folder named '${f.name}' already exists`);
  }
  return clean;
}

/** Normalise stored folders: drop malformed entries, duplicate ids and duplicate names. */
export function normalizeFolders(raw) {
  const out = [];
  const ids = new Set();
  const names = new Set();
  if (!Array.isArray(raw)) return out;
  for (const f of raw) {
    if (!f || typeof f !== "object") continue;
    const id = typeof f.id === "string" ? f.id.trim() : "";
    const name = collapse(f.name);
    if (!id || !name || name.length > MAX_FOLDER_NAME) continue;
    const key = name.toLowerCase();
    if (ids.has(id) || names.has(key)) continue;
    ids.add(id);
    names.add(key);
    out.push({ id, name });
    if (out.length >= MAX_FOLDERS) break;
  }
  return out;
}

/**
 * Normalise the stored per-slot library map. Old records have no entry at all;
 * malformed entries fall back to "unfiled, no tags". Folder references are
 * checked against the normalised folder list.
 */
export function normalizeSlotLibrary(raw, folders) {
  const out = {};
  const known = new Set((folders || []).map((f) => f.id));
  if (!raw || typeof raw !== "object") return out;
  for (const key of Object.keys(raw)) {
    if (!/^\d+$/.test(key)) continue;
    const slot = Number(key);
    if (!Number.isInteger(slot) || slot < 1) continue;
    const entry = raw[key] && typeof raw[key] === "object" ? raw[key] : {};
    const folder = typeof entry.folder === "string" && known.has(entry.folder) ? entry.folder : null;
    const tags = normalizeTags(entry.tags);
    if (folder !== null || tags.length) out[String(slot)] = { folder, tags };
  }
  return out;
}

/** Normalise both stored library records together. */
export function normalizeLibrary(rawFolders, rawSlots) {
  const folders = normalizeFolders(rawFolders);
  const slots = normalizeSlotLibrary(rawSlots, folders);
  return { folders, slots };
}

/** Human folder label ("Unfiled" when no folder). */
export function folderLabel(folders, folderId) {
  if (!folderId) return "Unfiled";
  const f = (folders || []).find((x) => x.id === folderId);
  return f ? f.name : "Unfiled";
}

/** Copy slot summaries and attach folderId, folderName and tags (defaults for old records). */
export function enrichSlots(slots, folders, slotLib) {
  const lib = slotLib || {};
  const known = new Set((folders || []).map((f) => f.id));
  return (slots || []).map((s) => {
    const entry = lib[String(s.slot)] || { folder: null, tags: [] };
    const folderId = typeof entry.folder === "string" && known.has(entry.folder) ? entry.folder : null;
    return {
      ...s,
      folderId,
      folderName: folderLabel(folders, folderId),
      tags: Array.isArray(entry.tags) ? entry.tags.slice() : [],
    };
  });
}

/** All distinct tags across the slots, sorted case-insensitively (first spelling kept). */
export function allTags(slots) {
  const map = new Map();
  for (const s of slots || []) {
    for (const t of s.tags || []) {
      const key = String(t).toLowerCase();
      if (!map.has(key)) map.set(key, t);
    }
  }
  return [...map.values()].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase()));
}

/** Count the slots in each folder; unfiled slots are counted under `null`. */
export function folderCounts(slots) {
  const counts = new Map();
  for (const s of slots || []) {
    const key = s.folderId || null;
    counts.set(key, (counts.get(key) || 0) + 1);
  }
  return counts;
}

/** True when the slot name or one of its tags contains the query (case-insensitive). */
export function matchesQuery(slot, query) {
  const q = collapse(query).toLowerCase();
  if (!q) return true;
  if (String(slot.name || "").toLowerCase().includes(q)) return true;
  return (slot.tags || []).some((t) => String(t).toLowerCase().includes(q));
}

/**
 * Filter enriched slot summaries.
 * filter.folder: "all" (default), "unfiled", or a folder id.
 * filter.tag: "" (any) or a tag (case-insensitive exact match).
 * filter.query: text matched against the slot name and its tags.
 */
export function filterSlots(slots, filter = {}) {
  const folder = filter.folder || "all";
  const tag = collapse(filter.tag).toLowerCase();
  const query = collapse(filter.query);
  return (slots || []).filter((s) => {
    if (folder === "unfiled") { if (s.folderId) return false; }
    else if (folder !== "all") { if (s.folderId !== folder) return false; }
    if (tag && !(s.tags || []).some((t) => String(t).toLowerCase() === tag)) return false;
    return matchesQuery(s, query);
  });
}
