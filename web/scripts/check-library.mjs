#!/usr/bin/env node
// Unit check for the web project library model (web/src/library.js).
// Runs under plain node: no browser, no IndexedDB. Covers old-record
// defaults, folder/tag validation, malformed-record normalisation, and
// name/tag/folder search and filter.
// Run: node web/scripts/check-library.mjs

import {
  MAX_TAGS, MAX_TAG_LENGTH, MAX_FOLDER_NAME, cleanFolderName, cleanTag, normalizeTags, validateTags,
  addTag, removeTag, validateFolderName, normalizeFolders, normalizeSlotLibrary, normalizeLibrary,
  folderLabel, enrichSlots, allTags, folderCounts, matchesQuery, filterSlots,
} from "../src/library.js";

let failed = 0;
function check(name, cond, detail = "") {
  if (!cond) failed++;
  console.log(`${cond ? "ok  " : "FAIL"} ${name}${detail ? "  [" + detail + "]" : ""}`);
}
function throws(fn) {
  try { fn(); return null; } catch (err) { return String(err.message || err); }
}

// Old records: slots from the v1.4.0 save format have no folder or tag fields.
const oldSlots = [
  { slot: 1, name: "Slot 1", empty: false, bytes: 1200, savedAt: "2026-12-29T01:00:00Z", grid: [256, 256], undo: 1, redo: 0 },
  { slot: 2, name: "Island", empty: false, bytes: 800, savedAt: "2026-12-29T01:01:00Z", grid: [128, 128], undo: 0, redo: 0 },
  { slot: 3, name: "Slot 3", empty: true, bytes: 0, savedAt: "", grid: null, undo: 0, redo: 0 },
];
const emptyLib = normalizeLibrary(undefined, undefined);
check("old records with no library fields normalise to no folders and no slot entries",
  emptyLib.folders.length === 0 && Object.keys(emptyLib.slots).length === 0);
const enrichedOld = enrichSlots(oldSlots, emptyLib.folders, emptyLib.slots);
check("old slot summaries get folderId null, folderName 'Unfiled' and no tags",
  enrichedOld.every((s) => s.folderId === null && s.folderName === "Unfiled" && Array.isArray(s.tags) && s.tags.length === 0)
    && enrichedOld[1].name === "Island" && enrichedOld[1].bytes === 800,
  enrichedOld.map((s) => `${s.slot}:${s.folderName}/${s.tags.length}`).join(", "));
check("old summaries are copied, not mutated", oldSlots[0].folderId === undefined && oldSlots[0].tags === undefined);
check("normalising null/objects/strings does not throw",
  normalizeLibrary(null, null).folders.length === 0 && normalizeLibrary("bad", 42).folders.length === 0
    && normalizeFolders({ a: 1 }).length === 0 && normalizeSlotLibrary([], []).constructor === Object);

// Folder and tag validation.
check("folder names trim, collapse spaces and cap at 48 characters",
  cleanFolderName("  Alpine   ridge ") === "Alpine ridge" && throws(() => cleanFolderName("   ")) !== null
    && throws(() => cleanFolderName("x".repeat(MAX_FOLDER_NAME + 1))) !== null
    && cleanFolderName("x".repeat(MAX_FOLDER_NAME)).length === MAX_FOLDER_NAME);
check("tags trim, drop a leading # and cap at 32 characters",
  cleanTag("  #Water  demo ") === "Water demo" && throws(() => cleanTag(" # ")) !== null
    && throws(() => cleanTag("y".repeat(MAX_TAG_LENGTH + 1))) !== null);
check("tag lists dedupe case-insensitively, drop invalid entries and cap at 8",
  JSON.stringify(normalizeTags(["Alpine", "alpine", "#Water", "", 7, "x".repeat(40), "Snow", "Rock", "A", "B", "C", "D", "E", "F"]))
    === JSON.stringify(["Alpine", "Water", "Snow", "Rock", "A", "B", "C", "D"]),
  JSON.stringify(normalizeTags(["Alpine", "alpine", "#Water", "", 7, "x".repeat(40), "Snow", "Rock", "A", "B", "C", "D", "E", "F"])));
check("addTag refuses duplicates and the 8-tag limit; removeTag is case-insensitive",
  JSON.stringify(addTag(["Rock"], "Water")) === JSON.stringify(["Rock", "Water"])
    && /already on this slot/.test(throws(() => addTag(["Rock"], "rock")) || "")
    && /already on this slot/.test(throws(() => addTag(["rock"], "ROCK")) || "")
    && /at most 8 tags/.test(throws(() => addTag(["a", "b", "c", "d", "e", "f", "g", "h"], "i")) || "")
    && JSON.stringify(removeTag(["Rock", "Water"], "rock")) === JSON.stringify(["Water"])
    && validateTags(["A", "a", "B"]).length === 2
    && /must be a list/.test(throws(() => validateTags("A")) || ""),
  `MAX_TAGS=${MAX_TAGS}`);

// Folder uniqueness and normalisation, including dangling folder references.
const folders = [{ id: "f-1", name: "Alpine" }, { id: "f-2", name: "Coast" }];
check("validateFolderName refuses empty, duplicate (case-insensitive) and renaming onto another folder",
  validateFolderName(folders, "  Desert ") === "Desert"
    && /already exists/.test(throws(() => validateFolderName(folders, " alpine")) || "")
    && /already exists/.test(throws(() => validateFolderName(folders, "Coast", "f-1")) || "")
    && validateFolderName(folders, "alpine", "f-1") === "alpine");
const dirtyFolders = normalizeFolders([
  { id: "f-1", name: "Alpine" }, { id: "f-1", name: "Duplicate id" }, { id: "f-2", name: "ALPINE" },
  { id: "f-3", name: "Coast" }, null, { id: "", name: "No id" }, { id: "f-4", name: "x".repeat(60) },
]);
check("normalizeFolders drops malformed, duplicate-id and duplicate-name entries",
  JSON.stringify(dirtyFolders) === JSON.stringify([{ id: "f-1", name: "Alpine" }, { id: "f-3", name: "Coast" }]),
  JSON.stringify(dirtyFolders));
const dirtyLib = normalizeLibrary(
  [{ id: "f-1", name: "Alpine" }],
  {
    "1": { folder: "f-1", tags: ["Water", "water", "Snow", ""] },
    "2": { folder: "f-gone", tags: ["#Rock", 9] },
    "3": { tags: "not-a-list" },
    "x": { folder: "f-1", tags: ["Bad key"] },
    "4": { folder: "f-1", tags: [] },
  },
);
check("normalizeSlotLibrary drops dangling folders, bad slots and malformed tags; keeps valid tags",
  JSON.stringify(dirtyLib.slots) === JSON.stringify({ "1": { folder: "f-1", tags: ["Water", "Snow"] }, "2": { folder: null, tags: ["Rock"] }, "4": { folder: "f-1", tags: [] } }),
  JSON.stringify(dirtyLib.slots));
const enrichedDirty = enrichSlots(oldSlots, dirtyLib.folders, dirtyLib.slots);
check("enriching drops folder references that point to deleted folders",
  enrichSlots(oldSlots, [], { "1": { folder: "f-gone", tags: ["x"] } })[0].folderId === null
    && enrichedDirty[0].folderId === "f-1" && enrichedDirty[0].folderName === "Alpine"
    && enrichedDirty[1].folderId === null && enrichedDirty[1].folderName === "Unfiled"
    && JSON.stringify(enrichedDirty[1].tags) === JSON.stringify(["Rock"]),
  JSON.stringify(enrichedDirty.map((s) => ({ slot: s.slot, folder: s.folderId, tags: s.tags }))));
check("folderLabel names known folders and falls back to Unfiled",
  folderLabel(dirtyLib.folders, "f-1") === "Alpine" && folderLabel(dirtyLib.folders, "f-gone") === "Unfiled" && folderLabel([], null) === "Unfiled");

// Search and filter over a small library.
const libFolders = [{ id: "f-a", name: "Alpine" }, { id: "f-c", name: "Coast" }];
const libSlots = {
  "1": { folder: "f-a", tags: ["Alpine", "snow"] },
  "2": { folder: "f-c", tags: ["water", "demo"] },
  "3": { folder: "f-a", tags: ["water"] },
};
const slots = enrichSlots([
  { slot: 1, name: "Alpine ridge", empty: false, bytes: 100 },
  { slot: 2, name: "Island", empty: false, bytes: 200 },
  { slot: 3, name: "Slot 3", empty: true, bytes: 0 },
  { slot: 4, name: "Rocky coast", empty: false, bytes: 300 },
], libFolders, libSlots);
const ids = (list) => list.map((s) => s.slot).join(",");
check("search matches slot names case-insensitively", ids(filterSlots(slots, { query: "RIDGE" })) === "1" && ids(filterSlots(slots, { query: " coast " })) === "4");
check("search also matches tags (partial and case-insensitive)", ids(filterSlots(slots, { query: "wat" })) === "2,3" && ids(filterSlots(slots, { query: "DEMO" })) === "2");
check("tag filter is an exact, case-insensitive match on tags only", ids(filterSlots(slots, { tag: "Water" })) === "2,3" && ids(filterSlots(slots, { tag: "wat" })) === "");
check("folder filter selects a folder, unfiled or all", ids(filterSlots(slots, { folder: "f-a" })) === "1,3" && ids(filterSlots(slots, { folder: "unfiled" })) === "4" && ids(filterSlots(slots, { folder: "all" })) === "1,2,3,4");
check("filters combine (folder + tag + query)", ids(filterSlots(slots, { folder: "f-a", tag: "water", query: "slot" })) === "3" && ids(filterSlots(slots, { folder: "f-c", tag: "water", query: "alpine" })) === "");
check("an empty library or empty query returns the expected rows", filterSlots([], {}).length === 0 && ids(filterSlots(slots, {})) === "1,2,3,4" && matchesQuery(slots[1], ""));
check("allTags lists each tag once, sorted, and folderCounts counts per folder",
  JSON.stringify(allTags(slots)) === JSON.stringify(["Alpine", "demo", "snow", "water"])
    && folderCounts(slots).get("f-a") === 2 && folderCounts(slots).get("f-c") === 1 && folderCounts(slots).get(null) === 1,
  `${allTags(slots).join("|")} / ${[...folderCounts(slots).entries()].map(([k, v]) => `${k}:${v}`).join(",")}`);

console.log(`\n${failed ? "FAILED" : "passed"}: project library model checks${failed ? ` (${failed} failed)` : ""}`);
if (failed) process.exitCode = 1;
