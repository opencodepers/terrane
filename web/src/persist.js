// Local persistence for Terrane Web: IndexedDB records holding the blob
// written by terrane-web's tw_session_save (current terrain plus undo/redo
// stacks). Three save slots keep separate terrains; the active slot is stored
// in a small meta store. Every error is passed back to the caller; nothing
// fails silently.

const DB_NAME = "terrane-web";
const DB_VERSION = 2;
const STORE = "sessions";
const META = "meta";
const LEGACY_KEY = "current";
export const SLOT_COUNT = 3;

const slotKey = (slot) => `slot-${slot}`;

export function persistenceSupported() {
  return typeof indexedDB !== "undefined";
}

export function validSlot(slot) {
  return Number.isInteger(slot) && slot >= 1 && slot <= SLOT_COUNT;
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

function runTx(mode, action, storeName = STORE) {
  return new Promise((resolve, reject) => {
    openDb().then((db) => {
      let tx;
      try {
        tx = db.transaction(storeName, mode);
      } catch (err) {
        db.close();
        reject(err);
        return;
      }
      const store = tx.objectStore(storeName);
      let result;
      let requestError = null;
      try {
        const req = action(store);
        if (req) req.onsuccess = () => { result = req.result; };
      } catch (err) {
        requestError = err;
      }
      tx.oncomplete = () => { db.close(); if (requestError) reject(requestError); else resolve(result); };
      tx.onerror = () => { const err = requestError || tx.error || new Error("IndexedDB transaction failed"); db.close(); reject(err); };
      tx.onabort = () => { const err = requestError || tx.error || new Error("IndexedDB transaction aborted"); db.close(); reject(err); };
    }).catch(reject);
  });
}

function asBytes(record, what) {
  if (!(record.bytes instanceof Uint8Array) && !(record.bytes instanceof ArrayBuffer)) {
    throw new Error(`the stored local save ${what} is not a byte array`);
  }
  return record.bytes instanceof Uint8Array ? record.bytes : new Uint8Array(record.bytes);
}

/** Active slot number (1-based); defaults to 1. */
export async function getActiveSlot() {
  const value = await runTx("readonly", (store) => store.get("activeSlot"), META);
  return validSlot(value) ? value : 1;
}

/** Remember the active slot number. */
export async function setActiveSlot(slot) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot (1..${SLOT_COUNT})`);
  await runTx("readwrite", (store) => store.put(slot, "activeSlot"), META);
  return slot;
}

/** Store a session blob in a slot. `bytes` is a Uint8Array; `meta` is the blob header. */
export async function saveStoredSession(bytes, meta, slot = 1) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot (1..${SLOT_COUNT})`);
  const record = {
    bytes,
    meta: meta || null,
    savedAt: new Date().toISOString(),
    slot,
  };
  await runTx("readwrite", (store) => store.put(record, slotKey(slot)));
  return record;
}

/** Read a slot's session record, or null when it is empty. */
export async function loadStoredSession(slot = 1) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot (1..${SLOT_COUNT})`);
  let record = await runTx("readonly", (store) => store.get(slotKey(slot)));
  if (!record && slot === 1) {
    // Fallback for a version 1 database that has not been migrated yet.
    record = await runTx("readonly", (store) => store.get(LEGACY_KEY));
  }
  if (!record) return null;
  return { ...record, slot, bytes: asBytes(record, `slot ${slot}`) };
}

/** Remove one slot's session record. */
export async function clearStoredSession(slot = 1) {
  if (!validSlot(slot)) throw new Error(`slot ${slot} is not a valid save slot (1..${SLOT_COUNT})`);
  await runTx("readwrite", (store) => {
    store.delete(slotKey(slot));
    if (slot === 1) store.delete(LEGACY_KEY);
  });
}

/** Summary of all slots (bytes, grid, undo/redo counts, saved time), without the blobs. */
export async function listStoredSessions() {
  const out = [];
  for (let slot = 1; slot <= SLOT_COUNT; slot++) {
    const record = await runTx("readonly", (store) => store.get(slotKey(slot)));
    if (!record) {
      out.push({ slot, empty: true, bytes: 0, savedAt: "", grid: null, undo: 0, redo: 0 });
      continue;
    }
    const bytes = record.bytes instanceof Uint8Array || record.bytes instanceof ArrayBuffer
      ? (record.bytes.byteLength ?? record.bytes.length)
      : 0;
    const meta = record.meta || {};
    out.push({
      slot,
      empty: bytes === 0,
      bytes,
      savedAt: record.savedAt || "",
      grid: meta.grid || null,
      undo: Array.isArray(meta.undo) ? meta.undo.length : 0,
      redo: Array.isArray(meta.redo) ? meta.redo.length : 0,
    });
  }
  return out;
}

/** Remove every slot's session record (used by tests and a full reset). */
export async function clearAllSessions() {
  await runTx("readwrite", (store) => {
    for (let slot = 1; slot <= SLOT_COUNT; slot++) store.delete(slotKey(slot));
    store.delete(LEGACY_KEY);
  });
}
