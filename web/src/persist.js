// Local persistence for Terrane Web: IndexedDB records holding the worker's
// session. Each session is stored as separate project snapshots (current
// terrain, undo stack, redo stack) so a 2048x2048 session with four map-bearing
// undo snapshots does not need one combined encode copy. Slots have names;
// slots 1..SLOT_COUNT always exist, extra named slots can be created. Old
// single-record sessions (TSES blobs, version 1 "current" and version 2
// numbered slots) stay readable and are migrated on access. Every error is
// passed back to the caller; nothing fails silently.

import {
  normalizeLibrary, enrichSlots, validateFolderName, validateTags, addTag, removeTag, MAX_TAGS,
} from "./library.js";

const DB_NAME = "terrane-web";
const DB_VERSION = 3;
const STORE = "sessions";
const PARTS = "parts";
const META = "meta";
const LEGACY_KEY = "current";
const NAMES_KEY = "slotNames";
const ACTIVE_KEY = "activeSlot";
const FOLDERS_KEY = "libraryFolders";
const SLOTS_KEY = "librarySlots";
export const SLOT_COUNT = 3;
export const SLOT_BUDGET_BYTES = 512 << 20;
const MAX_NAME = 64;

const slotKey = (slot) => `slot-${slot}`;
const partPrefix = (slot) => `${slot}:`;

export function persistenceSupported() {
  return typeof indexedDB !== "undefined";
}

export function validSlot(slot) {
  return Number.isInteger(slot) && slot >= 1;
}

function reqP(req) {
  return new Promise((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error || new Error("IndexedDB request failed"));
  });
}

function openDb() {
  return new Promise((resolve, reject) => {
    let req;
    try {
      req = indexedDB.open(DB_NAME, DB_VERSION);
    } catch (err) {
      reject(err);
      return;
    }
    req.onupgradeneeded = () => {
      const db = req.result;
      const tx = req.transaction;
      if (!db.objectStoreNames.contains(STORE)) db.createObjectStore(STORE);
      if (!db.objectStoreNames.contains(PARTS)) db.createObjectStore(PARTS);
      if (!db.objectStoreNames.contains(META)) db.createObjectStore(META);
      // Version 1 stored one record under "current"; move it to slot 1.
      if (tx && db.objectStoreNames.contains(STORE)) {
        try {
          const store = tx.objectStore(STORE);
          const get = store.get(LEGACY_KEY);
          get.onsuccess = () => {
            const rec = get.result;
            if (rec) {
              store.put(rec, slotKey(1));
              store.delete(LEGACY_KEY);
            }
          };
        } catch (err) {
          // A failed migration must not block opening the database; slot 1
          // stays empty and the page reports no saved session.
        }
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error || new Error("could not open IndexedDB"));
    req.onblocked = () => reject(new Error("IndexedDB is blocked by another tab"));
  });
}

async function runStores(mode, names, fn) {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    let tx;
    try {
      tx = db.transaction(names, mode);
    } catch (err) {
      db.close();
      reject(err);
      return;
    }
    const stores = {};
    for (const n of names) stores[n] = tx.objectStore(n);
    let value;
    let failure = null;
    let settled = false;
    const finish = (err) => {
      if (settled) return;
      settled = true;
      db.close();
      if (err) reject(err); else resolve(value);
    };
    tx.oncomplete = () => finish(null);
    tx.onerror = () => finish(failure || tx.error || new Error("IndexedDB transaction failed"));
    tx.onabort = () => finish(failure || tx.error || new Error("IndexedDB transaction aborted"));
    Promise.resolve()
      .then(() => fn(stores))
      .then((v) => { value = v; })
      .catch((err) => {
        failure = err;
        try { tx.abort(); } catch (e) { finish(err); }
      });
  });
}

// A legacy "current" record can appear in an already version 3 database when
// an old tab wrote it; move it to slot 1 before any read or write.
let readyPromise = null;
function ready() {
  if (!readyPromise) {
    readyPromise = (async () => {
      const db = await openDb();
      try {
        await new Promise((resolve, reject) => {
          const tx = db.transaction([STORE], "readwrite");
          const store = tx.objectStore(STORE);
          const getCur = store.get(LEGACY_KEY);
          getCur.onsuccess = () => {
            const rec = getCur.result;
            if (!rec) return;
            const getSlot = store.get(slotKey(1));
            getSlot.onsuccess = () => {
              if (!getSlot.result) store.put({ ...rec, slot: 1 }, slotKey(1));
              store.delete(LEGACY_KEY);
            };
          };
          tx.oncomplete = () => resolve();
          tx.onerror = () => reject(tx.error || new Error("IndexedDB migration failed"));
          tx.onabort = () => reject(tx.error || new Error("IndexedDB migration aborted"));
        });
      } finally {
        db.close();
      }
    })().catch((err) => {
      readyPromise = null;
      throw err;
    });
  }
  return readyPromise;
}

function asBytes(value, what) {
  if (value instanceof Uint8Array) return value;
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  throw new Error(`${what} is not a byte array`);
}

function byteLength(value) {
  if (value instanceof Uint8Array || value instanceof ArrayBuffer) return value.byteLength;
  return 0;
}

async function readNames() {
  return runStores("readonly", [META], async (s) => {
    const names = await reqP(s[META].get(NAMES_KEY));
    return names && typeof names === "object" ? names : {};
  });
}

function effectiveName(names, slot) {
  return names[slot] || `Slot ${slot}`;
}

function cleanName(name) {
  const n = String(name == null ? "" : name).trim().replace(/\s+/g, " ");
  if (!n) throw new Error("slot name must not be empty");
  if (n.length > MAX_NAME) throw new Error(`slot name is ${n.length} characters, above the ${MAX_NAME} character limit`);
  return n;
}

function nameTaken(names, slot, name, extraSlots) {
  const lower = name.toLowerCase();
  const all = new Set([...Object.keys(names).map(Number), ...(extraSlots || [])]);
  for (let i = 1; i <= SLOT_COUNT; i++) all.add(i);
  for (const s of all) {
    if (s === slot) continue;
    if (effectiveName(names, s).toLowerCase() === lower) return s;
  }
  return 0;
}

/** Active slot number (1-based); defaults to 1. */
export async function getActiveSlot() {
  await ready();
  const value = await runStores("readonly", [META], async (s) => reqP(s[META].get(ACTIVE_KEY)));
  return validSlot(value) ? value : 1;
}

/** Remember the active slot number. */
export async function setActiveSlot(slot) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  await runStores("readwrite", [META], async (s) => { await reqP(s[META].put(slot, ACTIVE_KEY)); });
  return slot;
}

/**
 * Store a session as separate snapshot blobs in a slot, one snapshot at a
 * time. `getPart(kind, index)` is called for the current terrain, each undo
 * snapshot and each redo snapshot; every blob is written in its own
 * transaction under a new generation prefix, and only after all blobs are in
 * place is the slot's metadata record switched to that generation (one
 * transaction that also removes older generations). A failure or a stale
 * session (the caller's `canCommit()` returns false) leaves the previous saved
 * session untouched.
 */
export async function saveStoredParts(slot, meta, getPart, opts = {}) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  const gen = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  const P = `${slot}:g${gen}:`;
  const undoCount = Number(opts.undoCount) || 0;
  const redoCount = Number(opts.redoCount) || 0;
  let total = 0;
  let currentLen = 0;
  const undoLens = [];
  const redoLens = [];
  const cleanup = async () => {
    try {
      await runStores("readwrite", [PARTS], async (s) => {
        const keys = await reqP(s[PARTS].getAllKeys());
        for (const key of keys) {
          if (typeof key === "string" && key.startsWith(P)) await reqP(s[PARTS].delete(key));
        }
      });
    } catch (e) { /* best effort */ }
  };
  const put = async (name, bytes, what) => {
    const b = asBytes(bytes, what);
    total += b.byteLength;
    if (total > SLOT_BUDGET_BYTES) {
      throw new Error(`local save refused before writing: the session needs ${total.toLocaleString("en-US")} bytes, above the ${SLOT_BUDGET_BYTES >> 20} MiB per-slot budget; the last saved session is kept`);
    }
    await runStores("readwrite", [PARTS], async (s) => { await reqP(s[PARTS].put(b, P + name)); });
    return b.byteLength;
  };
  try {
    currentLen = await put("current", await getPart("current", 0), "current snapshot");
    for (let i = 0; i < undoCount; i++) {
      undoLens.push(await put(`undo:${i}`, await getPart("undo", i), `undo[${i}] snapshot`));
    }
    for (let i = 0; i < redoCount; i++) {
      redoLens.push(await put(`redo:${i}`, await getPart("redo", i), `redo[${i}] snapshot`));
    }
    if (opts.canCommit && !opts.canCommit()) {
      const err = new Error("session changed while it was being stored");
      err.stale = true;
      throw err;
    }
    const savedAt = new Date().toISOString();
    const record = {
      format: 3,
      slot,
      savedAt,
      gen,
      meta: {
        ...(meta || {}),
        format: 3,
        grid: meta && meta.grid ? meta.grid : null,
        undo: undoLens,
        redo: redoLens,
        current: currentLen,
        bytes: total,
      },
    };
    await runStores("readwrite", [STORE, PARTS, META], async (s) => {
      await reqP(s[STORE].put(record, slotKey(slot)));
      if (slot === 1) await reqP(s[STORE].delete(LEGACY_KEY));
      const keys = await reqP(s[PARTS].getAllKeys());
      const prefix = partPrefix(slot);
      for (const key of keys) {
        if (typeof key === "string" && key.startsWith(prefix) && !key.startsWith(P)) await reqP(s[PARTS].delete(key));
      }
      const names = (await reqP(s[META].get(NAMES_KEY))) || {};
      if (!names[slot]) {
        const def = `Slot ${slot}`;
        if (!nameTaken(names, slot, def)) {
          names[slot] = def;
          await reqP(s[META].put(names, NAMES_KEY));
        }
      }
    });
    return { bytes: total, savedAt, gen, meta: record.meta };
  } catch (err) {
    await cleanup();
    throw err;
  }
}

/**
 * Read a slot's session: `{ slot, format, legacy, meta, savedAt, bytes,
 * parts? }`. New records return separate `parts` blobs; old records return a
 * single `bytes` TSES blob (`legacy: true`) for the worker's old loader.
 */
export async function loadStoredSession(slot = 1) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  const out = await runStores("readonly", [STORE, PARTS], async (s) => {
    let record = await reqP(s[STORE].get(slotKey(slot)));
    if (!record && slot === 1) record = await reqP(s[STORE].get(LEGACY_KEY));
    if (!record) return null;
    if (record.format === 3 && !record.bytes) {
      const meta = record.meta || {};
      const undoLens = Array.isArray(meta.undo) ? meta.undo : [];
      const redoLens = Array.isArray(meta.redo) ? meta.redo : [];
      const P = record.gen ? `${slot}:g${record.gen}:` : partPrefix(slot);
      const currentBlob = await reqP(s[PARTS].get(`${P}current`));
      if (!currentBlob) throw new Error(`slot ${slot} is missing its current snapshot; the local save is incomplete`);
      const current = asBytes(currentBlob, `slot ${slot} current snapshot`);
      const undo = [];
      for (let i = 0; i < undoLens.length; i++) {
        const blob = await reqP(s[PARTS].get(`${P}undo:${i}`));
        if (!blob) throw new Error(`slot ${slot} is missing undo[${i}]; the local save is incomplete`);
        undo.push(asBytes(blob, `slot ${slot} undo[${i}] snapshot`));
      }
      const redo = [];
      for (let i = 0; i < redoLens.length; i++) {
        const blob = await reqP(s[PARTS].get(`${P}redo:${i}`));
        if (!blob) throw new Error(`slot ${slot} is missing redo[${i}]; the local save is incomplete`);
        redo.push(asBytes(blob, `slot ${slot} redo[${i}] snapshot`));
      }
      const bytes = current.byteLength + undo.reduce((a, b) => a + b.byteLength, 0) + redo.reduce((a, b) => a + b.byteLength, 0);
      return { slot, format: 3, legacy: false, meta, savedAt: record.savedAt || "", bytes, parts: { current, undo, redo } };
    }
    const blob = asBytes(record.bytes, `slot ${slot}`);
    return { slot, format: record.format || 2, legacy: true, meta: record.meta || null, savedAt: record.savedAt || "", bytes: blob.byteLength, blob };
  });
  return out;
}

/** Remove one slot's stored data (name is handled by deleteSlot/renameSlot). */
export async function clearStoredSession(slot = 1) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  await runStores("readwrite", [STORE, PARTS], async (s) => {
    await reqP(s[STORE].delete(slotKey(slot)));
    if (slot === 1) await reqP(s[STORE].delete(LEGACY_KEY));
    const keys = await reqP(s[PARTS].getAllKeys());
    const P = partPrefix(slot);
    for (const key of keys) {
      if (typeof key === "string" && key.startsWith(P)) await reqP(s[PARTS].delete(key));
    }
  });
}

/** Summary of all slots (name, bytes, grid, undo/redo counts, saved time), without the snapshot blobs. */
export async function listStoredSessions() {
  await ready();
  const names = await readNames();
  const library = await getLibrary();
  const records = await runStores("readonly", [STORE], async (s) => {
    const keys = await reqP(s[STORE].getAllKeys());
    const out = [];
    for (const key of keys) {
      if (typeof key !== "string" || !/^slot-\d+$/.test(key)) continue;
      out.push({ key, value: await reqP(s[STORE].get(key)) });
    }
    return out;
  });
  const slots = new Map();
  for (let i = 1; i <= SLOT_COUNT; i++) {
    slots.set(i, { slot: i, name: effectiveName(names, i), empty: true, bytes: 0, savedAt: "", grid: null, undo: 0, redo: 0, masks: [], splat: null });
  }
  for (const { key, value } of records) {
    if (!value) continue;
    const slot = Number(key.slice(5));
    if (!validSlot(slot)) continue;
    const meta = value.meta || {};
    const bytes = value.bytes !== undefined ? byteLength(value.bytes) : Number(meta.bytes) || 0;
    const grid = meta.grid || null;
    const undo = Array.isArray(meta.undo) ? meta.undo.length : Number(meta.undo) || 0;
    const redo = Array.isArray(meta.redo) ? meta.redo.length : Number(meta.redo) || 0;
    const masks = Array.isArray(meta.masks) ? meta.masks : [];
    const splat = meta.splat && Array.isArray(meta.splat.materials) ? meta.splat : null;
    slots.set(slot, { slot, name: effectiveName(names, slot), empty: bytes === 0, bytes, savedAt: value.savedAt || "", grid, undo, redo, masks, splat });
  }
  for (const key of Object.keys(names)) {
    const slot = Number(key);
    if (!validSlot(slot) || slots.has(slot)) continue;
    slots.set(slot, { slot, name: effectiveName(names, slot), empty: true, bytes: 0, savedAt: "", grid: null, undo: 0, redo: 0 });
  }
  const sorted = [...slots.values()].sort((a, b) => a.slot - b.slot);
  return enrichSlots(sorted, library.folders, library.slots);
}

/** Create a new named slot (id above the default slots) and return it; optional folder id. */
export async function createSlot(name, folderId = null) {
  const clean = cleanName(name);
  await ready();
  return runStores("readwrite", [STORE, META], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    if (folderId != null && !lib.folders.some((f) => f.id === folderId)) throw new Error(`folder '${folderId}' does not exist`);
    const keys = await reqP(s[STORE].getAllKeys());
    let max = SLOT_COUNT;
    for (const k of keys) {
      const m = typeof k === "string" ? /^slot-(\d+)$/.exec(k) : null;
      if (m) max = Math.max(max, Number(m[1]));
    }
    for (const k of Object.keys(names)) max = Math.max(max, Number(k) || 0);
    const takenBy = nameTaken(names, 0, clean, []);
    if (takenBy) throw new Error(`a slot named '${effectiveName(names, takenBy)}' already exists (slot ${takenBy})`);
    const slot = max + 1;
    names[slot] = clean;
    await reqP(s[META].put(names, NAMES_KEY));
    if (folderId != null) {
      lib.slots[String(slot)] = { folder: folderId, tags: [] };
      await reqP(s[META].put(lib.folders, FOLDERS_KEY));
      await reqP(s[META].put(lib.slots, SLOTS_KEY));
    }
    return { slot, name: clean, folderId: folderId || null };
  });
}

/** Rename an existing slot; names are unique and 1..64 characters. */
export async function renameSlot(slot, name) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  const clean = cleanName(name);
  await ready();
  return runStores("readwrite", [STORE, META], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    const keys = await reqP(s[STORE].getAllKeys());
    const exist = slot <= SLOT_COUNT || names[slot] || keys.includes(slotKey(slot));
    if (!exist) throw new Error(`slot ${slot} does not exist`);
    const takenBy = nameTaken(names, slot, clean, []);
    if (takenBy) throw new Error(`a slot named '${effectiveName(names, takenBy)}' already exists (slot ${takenBy})`);
    names[slot] = clean;
    await reqP(s[META].put(names, NAMES_KEY));
    return { slot, name: clean };
  });
}

/**
 * Delete a slot: default slots 1..SLOT_COUNT are cleared and get their default
 * name back; extra named slots are removed completely. Returns the new active
 * slot when the deleted slot was active.
 */
export async function deleteSlot(slot) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  const removed = slot > SLOT_COUNT;
  await clearStoredSession(slot);
  const nextActive = await runStores("readwrite", [META], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    const had = names[slot];
    delete names[slot];
    await reqP(s[META].put(names, NAMES_KEY));
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    if (lib.slots[String(slot)]) {
      delete lib.slots[String(slot)];
      await reqP(s[META].put(lib.slots, SLOTS_KEY));
    }
    let active = await reqP(s[META].get(ACTIVE_KEY));
    if (active === slot || !validSlot(active)) {
      active = 1;
      await reqP(s[META].put(active, ACTIVE_KEY));
      return { active, nameRemoved: Boolean(had) };
    }
    return { active, nameRemoved: Boolean(had) };
  });
  return { slot, removed, cleared: true, active: nextActive.active, nameRemoved: nextActive.nameRemoved };
}

// ---------------------------------------------------------------------------
// Project library: folders and tags over the named slots. Stored as additive
// meta records next to slotNames, so old databases and old slot records open
// unchanged (missing folder/tag fields read as unfiled with no tags) and the
// 512 MiB per-slot budget is untouched.
// ---------------------------------------------------------------------------

/** Current library: `{ folders: [{ id, name }], slots: { "<slot>": { folder, tags } } }`. */
export async function getLibrary() {
  await ready();
  return runStores("readonly", [META], async (s) => {
    return normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
  });
}

async function slotExistsIn(s, slot, names) {
  if (!validSlot(slot)) return false;
  if (slot <= SLOT_COUNT || names[slot]) return true;
  const rec = await reqP(s[STORE].get(slotKey(slot)));
  return Boolean(rec);
}

function newFolderId(folders) {
  let id;
  do {
    id = `f-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
  } while (folders.some((f) => f.id === id));
  return id;
}

/** Create a folder; names are unique (case-insensitive) and 1..48 characters. */
export async function createFolder(name) {
  await ready();
  return runStores("readwrite", [META], async (s) => {
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const clean = validateFolderName(lib.folders, name);
    const folder = { id: newFolderId(lib.folders), name: clean };
    lib.folders.push(folder);
    await reqP(s[META].put(lib.folders, FOLDERS_KEY));
    return folder;
  });
}

/** Rename a folder; slot folder links follow the id and are kept. */
export async function renameFolder(id, name) {
  await ready();
  return runStores("readwrite", [META], async (s) => {
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const folder = lib.folders.find((f) => f.id === id);
    if (!folder) throw new Error(`folder '${id}' does not exist`);
    const clean = validateFolderName(lib.folders, name, id);
    folder.name = clean;
    await reqP(s[META].put(lib.folders, FOLDERS_KEY));
    return { id, name: clean };
  });
}

/** Delete a folder; its slots become unfiled and keep their names, data and tags. */
export async function deleteFolder(id) {
  await ready();
  return runStores("readwrite", [META], async (s) => {
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const idx = lib.folders.findIndex((f) => f.id === id);
    if (idx < 0) throw new Error(`folder '${id}' does not exist`);
    lib.folders.splice(idx, 1);
    let moved = 0;
    for (const key of Object.keys(lib.slots)) {
      if (lib.slots[key].folder === id) {
        lib.slots[key].folder = null;
        moved++;
      }
    }
    await reqP(s[META].put(lib.folders, FOLDERS_KEY));
    await reqP(s[META].put(normalizeLibrary(lib.folders, lib.slots).slots, SLOTS_KEY));
    return { id, removed: true, movedToUnfiled: moved };
  });
}

/** Move a slot into a folder (or to Unfiled with null). Tags stay attached. */
export async function moveSlotToFolder(slot, folderId) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  return runStores("readwrite", [META, STORE], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    if (!(await slotExistsIn(s, slot, names))) throw new Error(`slot ${slot} does not exist`);
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const target = folderId == null || folderId === "" ? null : String(folderId);
    if (target !== null && !lib.folders.some((f) => f.id === target)) throw new Error(`folder '${target}' does not exist`);
    const entry = lib.slots[String(slot)] || { folder: null, tags: [] };
    entry.folder = target;
    lib.slots[String(slot)] = entry;
    await reqP(s[META].put(normalizeLibrary(lib.folders, lib.slots).slots, SLOTS_KEY));
    return { slot, folderId: target };
  });
}

/** Add one tag to a slot; duplicates and over-long tags are refused with a message. */
export async function addSlotTag(slot, raw) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  return runStores("readwrite", [META, STORE], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    if (!(await slotExistsIn(s, slot, names))) throw new Error(`slot ${slot} does not exist`);
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const entry = lib.slots[String(slot)] || { folder: null, tags: [] };
    entry.tags = addTag(entry.tags, raw);
    lib.slots[String(slot)] = entry;
    await reqP(s[META].put(normalizeLibrary(lib.folders, lib.slots).slots, SLOTS_KEY));
    return { slot, tags: entry.tags.slice() };
  });
}

/** Remove one tag from a slot (case-insensitive). */
export async function removeSlotTag(slot, raw) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  return runStores("readwrite", [META, STORE], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    if (!(await slotExistsIn(s, slot, names))) throw new Error(`slot ${slot} does not exist`);
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const entry = lib.slots[String(slot)] || { folder: null, tags: [] };
    entry.tags = removeTag(entry.tags, raw);
    lib.slots[String(slot)] = entry;
    await reqP(s[META].put(normalizeLibrary(lib.folders, lib.slots).slots, SLOTS_KEY));
    return { slot, tags: entry.tags.slice() };
  });
}

/** Replace a slot's full tag list (validated: 1..32 characters each, at most MAX_TAGS). */
export async function setSlotTags(slot, tags) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot`);
  await ready();
  return runStores("readwrite", [META, STORE], async (s) => {
    const names = (await reqP(s[META].get(NAMES_KEY))) || {};
    if (!(await slotExistsIn(s, slot, names))) throw new Error(`slot ${slot} does not exist`);
    const lib = normalizeLibrary(await reqP(s[META].get(FOLDERS_KEY)), await reqP(s[META].get(SLOTS_KEY)));
    const entry = lib.slots[String(slot)] || { folder: null, tags: [] };
    entry.tags = validateTags(tags);
    lib.slots[String(slot)] = entry;
    await reqP(s[META].put(normalizeLibrary(lib.folders, lib.slots).slots, SLOTS_KEY));
    return { slot, tags: entry.tags.slice() };
  });
}

export { MAX_TAGS };

/** Remove every slot's stored data and names (used by tests and a full reset). */
export async function clearAllSessions() {
  await ready();
  await runStores("readwrite", [STORE, PARTS, META], async (s) => {
    await reqP(s[STORE].clear());
    await reqP(s[PARTS].clear());
    await reqP(s[META].clear());
  });
}
