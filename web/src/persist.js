// Local persistence for Terrane Web: one IndexedDB record holding the blob
// written by terrane-web's tw_session_save (current terrain plus undo/redo
// stacks). Every error is passed back to the caller; nothing fails silently.

const DB_NAME = "terrane-web";
const STORE = "sessions";
const KEY = "current";

export function persistenceSupported() {
  return typeof indexedDB !== "undefined";
}

function openDb() {
  return new Promise((resolve, reject) => {
    let req;
    try {
      req = indexedDB.open(DB_NAME, 1);
    } catch (err) {
      reject(err);
      return;
    }
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE)) db.createObjectStore(STORE);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error || new Error("could not open IndexedDB"));
    req.onblocked = () => reject(new Error("IndexedDB is blocked by another tab"));
  });
}

function runTx(mode, action) {
  return new Promise((resolve, reject) => {
    openDb().then((db) => {
      let tx;
      try {
        tx = db.transaction(STORE, mode);
      } catch (err) {
        db.close();
        reject(err);
        return;
      }
      const store = tx.objectStore(STORE);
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

/** Store a session blob. `bytes` is a Uint8Array; `meta` is the blob header. */
export async function saveStoredSession(bytes, meta) {
  const record = {
    bytes,
    meta: meta || null,
    savedAt: new Date().toISOString(),
  };
  await runTx("readwrite", (store) => store.put(record, KEY));
  return record;
}

/** Read the stored session record, or null when there is none. */
export async function loadStoredSession() {
  const record = await runTx("readonly", (store) => store.get(KEY));
  if (!record) return null;
  if (!(record.bytes instanceof Uint8Array) && !(record.bytes instanceof ArrayBuffer)) {
    throw new Error("the stored local save is not a byte array");
  }
  const bytes = record.bytes instanceof Uint8Array ? record.bytes : new Uint8Array(record.bytes);
  return { ...record, bytes };
}

/** Remove the stored session record. */
export async function clearStoredSession() {
  await runTx("readwrite", (store) => store.delete(KEY));
}
